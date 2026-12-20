//! One usage record for every HTTP request this source sends, in the store of the machine or
//! CI job that sent it.
//!
//! The record and the store are [`onevcs_usage`]'s, which states what each field means; this
//! module fills one in. Nothing here needs a request of its own: every field is read from the
//! request sent, the response received and this source's own accounting.
//!
//! **A followed redirect is a request too.** Both of this source's clients are built with
//! redirects off, and [`GitHubProjectsSource::exchange`] follows them instead, because a
//! client's own redirect policy is told a hop's status and next address but never its headers,
//! which hold what that hop left of the quota. What is followed is what the clients followed
//! before: [`Redirects`] holds each one's rule and limit.
//!
//! A record is written when its answer has been read, and otherwise when what was known of it
//! is dropped, so a request whose caller gave up on it is recorded too.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::Mutex;
use std::time::Duration;

use chrono::{DateTime, Utc};
use onevcs_usage::{
    Cost, CostBasis, CostUnit, Credential, Fingerprint, Kind, Outcome, RateLimit, RateLimitKind,
    RateLimitSource, Record,
};
use reqwest::header::{
    AUTHORIZATION, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, HeaderMap, HeaderValue,
    LOCATION, PROXY_AUTHORIZATION, REFERER, TRANSFER_ENCODING, WWW_AUTHENTICATE,
};
use reqwest::{Client, Method, Request, RequestBuilder, Response, StatusCode, Url};
use secrecy::ExposeSecret;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::accounting::{self, Basis, Spend};
use crate::{GitHubProjectsSource, Limiter};

/// The writer every record names.
const TOOL: &str = "onetaskgraph";
/// The label naming the configured source a request was sent by.
const SOURCE_LABEL: &str = "onetaskgraph.source";
/// The label naming what was being done: the command line's verb, or the operation a program
/// linking this crate called.
const VERB_LABEL: &str = "onetaskgraph.verb";
/// The route every GraphQL request is recorded under, whatever address the API is served at.
const GRAPHQL_ROUTE: &str = "/graphql";

static PROCESS_VERB: Mutex<Option<String>> = Mutex::new(None);

tokio::task_local! {
    static OPERATION: &'static str;
}

/// Name what this process is doing, as each usage record's `onetaskgraph.verb` label: a command
/// line calls it once with the verb it was given, and every request any GitHub Projects source
/// of the process then sends is recorded under that.
///
/// A program that never calls it has each request recorded under the [`TaskSource`] method it
/// called.
///
/// [`TaskSource`]: onetaskgraph_plugin_api::TaskSource
pub fn set_usage_verb(verb: impl Into<String>) {
    *PROCESS_VERB
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(verb.into());
}

/// Run `work` as the library operation `name`, which its requests are recorded under. One
/// operation calling another stays the one its caller asked for.
// llmlint: ignore[invalid_states_unrepresentable] `name` is the `TaskSource` method it is called in, spelled there as a literal and only ever written as a label; an enum would restate all eighty method names of that trait in a second list for nothing to read.
pub(crate) async fn operation<T>(name: &'static str, work: impl Future<Output = T>) -> T {
    let outermost = OPERATION.try_with(|outer| *outer).unwrap_or(name);
    OPERATION.scope(outermost, work).await
}

fn verb() -> Option<String> {
    PROCESS_VERB
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .or_else(|| OPERATION.try_with(|name| (*name).to_owned()).ok())
}

/// The variables a spawned plugin needs to write into the store this process writes into, under
/// the same machine, CI job, labels and manager session. None of them holds a credential or
/// anything derived from one.
///
/// The store is named by its resolved directory, so the child needs no home directory to find
/// it.
#[must_use]
pub fn usage_environment() -> Vec<(&'static str, String)> {
    let mut variables = onevcs_usage::child_env();
    // Only a name this process was given: the child finds the same host name itself, and only
    // if it records, where asking here would start a process outside Linux on every spawn.
    if let Ok(machine) = std::env::var(onevcs_usage::MACHINE_ENV) {
        variables.push((onevcs_usage::MACHINE_ENV, machine));
    }
    // Empty names no store, which is also what this process found.
    let root = onevcs_usage::root().and_then(|root| root.into_os_string().into_string().ok());
    variables.push((onevcs_usage::DIR_ENV, root.unwrap_or_default()));
    if let Ok(disabled) = std::env::var(onevcs_usage::DISABLE_ENV) {
        variables.push((onevcs_usage::DISABLE_ENV, disabled));
    }
    // Taken apart whole, so a field the record gains is one this has to name.
    if let Some(onevcs_usage::Ci {
        repository,
        workflow,
        job,
        run_id,
        run_attempt,
        instance,
        runner_os,
    }) = onevcs_usage::ci()
    {
        variables.extend([
            ("GITHUB_ACTIONS", "true".to_owned()),
            ("GITHUB_REPOSITORY", repository),
            ("GITHUB_WORKFLOW", workflow),
            ("GITHUB_JOB", job),
            ("GITHUB_RUN_ID", run_id),
            ("GITHUB_RUN_ATTEMPT", run_attempt),
            (onevcs_usage::CI_INSTANCE_ENV, instance),
            ("RUNNER_OS", runner_os),
        ]);
    }
    variables
}

/// What a request asks, as its record tells the two APIs apart.
#[derive(Debug, Clone)]
pub(crate) enum Asked {
    /// A GraphQL document, by its name.
    Document(String),
    /// Anything else.
    Rest,
}

impl Asked {
    fn kind(&self) -> Kind {
        match self {
            Self::Document(_) => Kind::Graphql,
            Self::Rest => Kind::Rest,
        }
    }

    /// The GraphQL `document`, under the name it declares, or where it declares none — as no
    /// document of this source's does — under `inventoried`, its name in
    /// [`graphql::DOCUMENTS`](crate::graphql::DOCUMENTS).
    pub(crate) fn document(document: &str, inventoried: &str) -> Self {
        let declared = ["query", "mutation"]
            .into_iter()
            .find_map(|keyword| document.trim_start().strip_prefix(keyword))
            .and_then(|rest| rest.split(['(', '{', '@']).next())
            .map(str::trim)
            .filter(|name| !name.is_empty());
        Self::Document(declared.unwrap_or(inventoried).to_owned())
    }
}

/// Which redirects a client's requests follow.
#[derive(Debug, Clone)]
pub(crate) enum Redirects {
    /// The API client's: anywhere, up to ten.
    Any,
    /// The attachment client's: up to nine, each to a destination this source trusts with an
    /// attachment, a loopback fixture's own origin included.
    Trusted { fixture: Option<Url> },
}

/// Why a redirect is not followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotFollowed {
    TooManyHops,
    TooManyAttachmentHops,
    UntrustedAttachment,
    NotHttp,
}

impl std::fmt::Display for NotFollowed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TooManyHops => "too many redirects",
            Self::TooManyAttachmentHops => "too many attachment redirects",
            Self::UntrustedAttachment => "attachment redirect destination is not trusted",
            Self::NotHttp => "URL scheme is not allowed",
        })
    }
}

/// The most redirects the API client follows.
const API_REDIRECTS: usize = 10;

impl Redirects {
    /// Whether the redirect to `next`, after the `visited` addresses already asked, is followed,
    /// or why it is not.
    fn admit(&self, next: &Url, visited: usize) -> Result<(), NotFollowed> {
        match self {
            Self::Any if visited > API_REDIRECTS => Err(NotFollowed::TooManyHops),
            Self::Any => Ok(()),
            Self::Trusted { fixture } => {
                crate::assets::admit_redirect(fixture.as_ref(), next, visited)
            }
        }
    }
}

/// Why a request came to no answer.
#[derive(Debug)]
pub(crate) enum SendError {
    /// The request, or one a redirect led to, could not be completed.
    Transport(reqwest::Error),
    /// The answer redirected somewhere this source does not go.
    Redirect { from: Url, why: NotFollowed },
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport(error) => error.fmt(f),
            Self::Redirect { from, why } => {
                write!(f, "error following redirect for url ({from}): {why}")
            }
        }
    }
}

impl std::error::Error for SendError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Transport(error) => std::error::Error::source(error),
            Self::Redirect { .. } => None,
        }
    }
}

/// One request sent, and what is known of it so far. Dropping it writes its record.
pub(crate) struct Sent<'a> {
    source: &'a GitHubProjectsSource,
    asked: Asked,
    verb: Option<String>,
    method: Method,
    url: Url,
    credential: Option<Credential>,
    at: DateTime<Utc>,
    started: Duration,
    progress: Progress,
}

/// How far a request got.
enum Progress {
    /// It left, and nothing has come back.
    Waiting,
    /// No connection could be made for it, so there was no request to record.
    NeverLeft,
    /// Its response arrived, at `at` on the source's clock.
    Answered { at: Duration, answer: Answered },
}

/// What a response's headers said of the window it was charged to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Window {
    Exhausted,
    NotKnownExhausted,
}

/// What a response said of the request it answers.
struct Answered {
    status: StatusCode,
    limits: accounting::RateLimit,
    window: Window,
    /// Set where GitHub refused it for a rate limit, with the limit where it said which.
    refusal: Option<Option<Limiter>>,
    reported_cost: Option<u64>,
}

impl Sent<'_> {
    /// Its response's headers arrived.
    fn answered(&mut self, response: &Response) {
        let header = |name: &str| response.headers().get(name)?.to_str().ok();
        self.progress = Progress::Answered {
            at: self.source.clock.now(),
            answer: Answered {
                status: response.status(),
                limits: accounting::RateLimit::read(|name| header(name).map(str::to_owned)),
                window: if header("x-ratelimit-remaining") == Some("0") {
                    Window::Exhausted
                } else {
                    Window::NotKnownExhausted
                },
                refusal: None,
                reported_cost: None,
            },
        };
    }

    /// Its response was read whole: write its record, with what `body` says of a rate limit and
    /// of its own cost.
    pub(crate) fn read(mut self, body: &[u8], reported_cost: Option<u64>) {
        let (kind, now) = (self.asked.kind(), self.source.clock.now());
        if let Progress::Answered { at, answer } = &mut self.progress {
            *at = now;
            answer.reported_cost = reported_cost;
            answer.refusal = refusal(kind, answer.status, answer.window, body);
        }
    }

    fn record(&self) -> Record {
        let kind = self.asked.kind();
        let (route, repository) = match kind {
            Kind::Graphql => (GRAPHQL_ROUTE.to_owned(), None),
            Kind::Rest => addressed(&self.url),
        };
        let source = onevcs_usage::rate_limit_source(&route);
        let (ended, answer) = match &self.progress {
            Progress::Answered { at, answer } => (*at, Some(answer)),
            Progress::Waiting | Progress::NeverLeft => (self.source.clock.now(), None),
        };
        let refusal = answer.and_then(|answer| answer.refusal);
        let outcome = match answer {
            None => Outcome::Unanswered,
            Some(_) if refusal.is_some() => Outcome::RateLimited,
            Some(answer) if answer.status.as_u16() < 400 => Outcome::Answered,
            Some(_) => Outcome::Refused,
        };
        let took = ended.saturating_sub(self.started);
        Record {
            schema_version: onevcs_usage::SCHEMA_VERSION,
            at: instant(self.at),
            machine: onevcs_usage::machine(),
            tool: TOOL.to_owned(),
            tool_version: env!("CARGO_PKG_VERSION").to_owned(),
            caller: caller(),
            kind,
            method: self.method.to_string(),
            route,
            operation: match &self.asked {
                Asked::Document(name) => Some(name.clone()),
                Asked::Rest => None,
            },
            repository,
            status: answer.map(|answer| answer.status.as_u16()),
            outcome,
            ambiguous: false,
            rate_limit_kind: refusal.flatten().map(|limiter| match limiter {
                Limiter::Primary => RateLimitKind::Primary,
                Limiter::Secondary => RateLimitKind::Secondary,
            }),
            cost: cost(
                kind,
                outcome,
                source,
                answer.and_then(|answer| answer.reported_cost),
            ),
            credential: self.credential.clone(),
            rate_limit: answer.and_then(|answer| reading(&answer.limits, source)),
            duration_ms: u64::try_from(took.as_millis()).ok(),
            ci: onevcs_usage::ci(),
            // `record()` answers these itself.
            manager_session: None,
            labels: BTreeMap::new(),
            labels_truncated: false,
            labels_removed: 0,
            fields_truncated: false,
        }
    }
}

impl Drop for Sent<'_> {
    fn drop(&mut self) {
        // The store's own refusal, asked before a record is built: building one asks for the
        // host name, which outside Linux starts a process.
        let disabled =
            std::env::var_os(onevcs_usage::DISABLE_ENV).is_some_and(|value| value == "1");
        if disabled || matches!(self.progress, Progress::NeverLeft) {
            return;
        }
        let mut labels = vec![(SOURCE_LABEL, self.source.name.as_str())];
        labels.extend(self.verb.as_deref().map(|verb| (VERB_LABEL, verb)));
        onevcs_usage::with_labels(&labels, || onevcs_usage::record(&self.record()));
    }
}

/// A response, and the request it answers, whose record is written once the answer is read.
pub(crate) struct Exchanged<'a> {
    pub(crate) response: Response,
    pub(crate) sent: Sent<'a>,
}

impl GitHubProjectsSource {
    /// [`Self::exchange`] for a request of the API client's.
    pub(crate) async fn api_exchange(
        &self,
        client: &Client,
        request: RequestBuilder,
        asked: Asked,
    ) -> Result<Exchanged<'_>, SendError> {
        let request = request.build().map_err(SendError::Transport)?;
        self.exchange(client, request, asked, &Redirects::Any).await
    }

    /// Send `request` through `client`, which follows no redirect itself, and follow each one
    /// `redirects` admits: the last response, every request before it already recorded.
    pub(crate) async fn exchange(
        &self,
        client: &Client,
        request: Request,
        asked: Asked,
        redirects: &Redirects,
    ) -> Result<Exchanged<'_>, SendError> {
        let verb = verb();
        let original = request.url().clone();
        let (mut request, mut asked) = (request, asked);
        let mut visited = 0;
        loop {
            // Kept for a redirect to send again; every body here is held whole, so each clones.
            let again = request.try_clone();
            let mut sent = Sent {
                source: self,
                verb: verb.clone(),
                method: request.method().clone(),
                url: request.url().clone(),
                credential: request
                    .headers()
                    .contains_key(AUTHORIZATION)
                    .then(|| credential(self.token.expose_secret()))
                    .flatten(),
                asked: asked.clone(),
                at: Utc::now(),
                started: self.clock.now(),
                progress: Progress::Waiting,
            };
            let response = match client.execute(request).await {
                Ok(response) => response,
                Err(error) => {
                    if error.is_connect() || error.is_builder() {
                        sent.progress = Progress::NeverLeft;
                    }
                    // The address first asked, as the client named it: one a redirect led to
                    // may be signed.
                    return Err(SendError::Transport(error.with_url(original)));
                }
            };
            sent.answered(&response);
            let Some((to, asking)) =
                again.and_then(|request| redirected(request, &asked, &response))
            else {
                return Ok(Exchanged { response, sent });
            };
            visited += 1;
            let from = sent.url.clone();
            if let Err(why) = redirects.admit(to.url(), visited) {
                return Err(SendError::Redirect { from, why });
            }
            if !matches!(to.url().scheme(), "http" | "https") {
                return Err(SendError::Redirect {
                    from,
                    why: NotFollowed::NotHttp,
                });
            }
            (request, asked) = (to, asking);
        }
    }
}

/// The request `response` redirects `request` to, or `None` where it redirects nowhere: as a
/// browser, and the client this stands in for, would send it. This source sends only `GET` and
/// `POST`.
fn redirected(
    mut request: Request,
    asked: &Asked,
    response: &Response,
) -> Option<(Request, Asked)> {
    let mut asked = asked.clone();
    let drops_body = match response.status() {
        StatusCode::MOVED_PERMANENTLY | StatusCode::FOUND => request.method() == Method::POST,
        StatusCode::SEE_OTHER => true,
        StatusCode::TEMPORARY_REDIRECT | StatusCode::PERMANENT_REDIRECT => false,
        _ => return None,
    };
    let location = response.headers().get(LOCATION)?;
    let from = request.url().clone();
    // One that names no address, or is no text, leaves the redirect as the answer.
    let to = from
        .join(std::str::from_utf8(location.as_bytes()).ok()?)
        .ok()?;
    if drops_body {
        *request.method_mut() = Method::GET;
        *request.body_mut() = None;
        for name in [
            CONTENT_TYPE,
            CONTENT_LENGTH,
            CONTENT_ENCODING,
            TRANSFER_ENCODING,
        ] {
            request.headers_mut().remove(name);
        }
        // Without its document it asks GraphQL nothing.
        asked = Asked::Rest;
    }
    let headers = request.headers_mut();
    if from.host_str() != to.host_str()
        || from.port_or_known_default() != to.port_or_known_default()
    {
        for name in [AUTHORIZATION, COOKIE, PROXY_AUTHORIZATION, WWW_AUTHENTICATE] {
            headers.remove(name);
        }
    }
    refer(headers, from, &to);
    *request.url_mut() = to;
    Some((request, asked))
}

/// Name the address a redirect came from, unless that would tell a plain-HTTP server of an
/// HTTPS one.
fn refer(headers: &mut HeaderMap, mut from: Url, to: &Url) {
    headers.remove(REFERER);
    if from.scheme() == "https" && to.scheme() == "http" {
        return;
    }
    // Neither fails for an address something was just fetched from.
    let _ = from.set_username("");
    let _ = from.set_password(None);
    from.set_fragment(None);
    if let Ok(from) = HeaderValue::from_str(from.as_str()) {
        headers.insert(REFERER, from);
    }
}

/// Whether GitHub refused a request for a rate limit, and for which, as the record's contract
/// reads one: a 403 or a 429 this source reads as a limit, or a GraphQL answer of any status
/// holding an error of type `RATE_LIMITED`.
fn refusal(kind: Kind, status: StatusCode, window: Window, body: &[u8]) -> Option<Option<Limiter>> {
    let text = String::from_utf8_lossy(body);
    let limiter = Limiter::classify(status, window == Window::Exhausted, &text);
    let forbidden = matches!(
        status,
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS
    );
    let typed = || {
        kind == Kind::Graphql
            && text.contains("RATE_LIMITED")
            && serde_json::from_str::<Value>(&text).is_ok_and(|answer| {
                answer["errors"].as_array().is_some_and(|errors| {
                    errors.iter().any(|error| error["type"] == "RATE_LIMITED")
                })
            })
    };
    ((forbidden && limiter.is_some()) || typed()).then_some(limiter)
}

/// What a request cost, on this source's own accounting of one, with `GET /rate_limit` apart:
/// GitHub charges nothing for it.
fn cost(kind: Kind, outcome: Outcome, source: RateLimitSource, reported_cost: Option<u64>) -> Cost {
    let (unit, budget) = match kind {
        Kind::Graphql => (CostUnit::Points, accounting::Budget::Graphql),
        Kind::Rest => (CostUnit::Requests, accounting::Budget::Rest),
    };
    if source == RateLimitSource::RateLimitEndpoint && outcome != Outcome::RateLimited {
        return Cost {
            unit,
            amount: 0,
            basis: CostBasis::Uncharged,
        };
    }
    let spend = Spend::of(budget, outcome == Outcome::RateLimited, reported_cost);
    Cost {
        unit,
        amount: u32::try_from(spend.amount()).unwrap_or(u32::MAX),
        basis: match spend.basis() {
            Basis::Counted => CostBasis::Counted,
            Basis::Reported => CostBasis::Reported,
            Basis::Modelled => CostBasis::LowerBound,
            Basis::NotRun => CostBasis::NotRun,
        },
    }
}

/// The whole of one window's reading, or `None` where the response named less than that.
fn reading(limits: &accounting::RateLimit, source: RateLimitSource) -> Option<RateLimit> {
    let whole = |figure: Option<u64>| figure.and_then(|figure| u32::try_from(figure).ok());
    Some(RateLimit {
        resource: limits.resource()?.to_owned(),
        limit: whole(limits.limit())?,
        remaining: whole(limits.remaining())?,
        used: whole(limits.used_by_the_account())?,
        reset: whole(limits.reset())?,
        source,
    })
}

/// `url` as a route, which names no repository, number or query value, and the repository it
/// is of.
fn addressed(url: &Url) -> (String, Option<String>) {
    let mut segments: Vec<&str> = url.path().split('/').collect();
    let repository = match segments.as_slice() {
        ["", "repos", owner, name, ..] if !owner.is_empty() && !name.is_empty() => {
            Some(format!("{owner}/{name}"))
        }
        _ => None,
    };
    if repository.is_some() {
        segments[2] = "{owner}";
        segments[3] = "{repo}";
    }
    for segment in &mut segments {
        if !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit()) {
            *segment = "{n}";
        }
    }
    let mut route = segments.join("/");
    let keys: BTreeSet<&str> = url
        .query()
        .unwrap_or_default()
        .split('&')
        .filter_map(|pair| pair.split('=').next())
        .filter(|key| !key.is_empty())
        .collect();
    if !keys.is_empty() {
        route.push('?');
        route.push_str(&keys.into_iter().collect::<Vec<_>>().join("&"));
    }
    (route, repository)
}

/// Each kind of token by its prefix, as the record's schema names them.
// llmlint: ignore[invalid_states_unrepresentable] The record's contract makes a token's type free-form text, so that a kind GitHub adds later needs no new schema version; these words are that contract's, read nowhere but in the record.
const TOKEN_KINDS: [(&str, &str); 5] = [
    ("ghp_", "classic-pat"),
    ("github_pat_", "fine-grained-pat"),
    ("gho_", "oauth"),
    ("ghu_", "user-to-server"),
    ("ghs_", "installation"),
];

/// `token` told apart from others without revealing it.
fn credential(token: &str) -> Option<Credential> {
    let token_type = TOKEN_KINDS
        .into_iter()
        .find_map(|(prefix, kind)| token.starts_with(prefix).then_some(kind))
        .unwrap_or("unknown");
    let digits: String = Sha256::digest(token)[..4]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Some(Credential {
        fingerprint: Fingerprint::try_from(digits).ok()?,
        token_type: token_type.to_owned(),
    })
}

/// The file name of the running program, which Linux marks once it has been replaced.
fn caller() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|path| {
            let name = path.file_name()?.to_string_lossy();
            Some(name.trim_end_matches(" (deleted)").to_owned())
        })
        .unwrap_or_else(|| "unknown".to_owned())
}

fn instant(at: DateTime<Utc>) -> time::OffsetDateTime {
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(at.timestamp_micros()) * 1_000)
        .unwrap_or(time::OffsetDateTime::UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_is_named_by_itself_and_otherwise_by_the_inventory() {
        for (document, name) in [
            ("query($id:ID!){node(id:$id){id}}", "reading an item"),
            ("query{viewer{login}}", "reading an item"),
            (
                "mutation Close($id:ID!){closeIssue{clientMutationId}}",
                "Close",
            ),
        ] {
            let Asked::Document(asked) = Asked::document(document, "reading an item") else {
                panic!("a document is recorded as one");
            };
            assert_eq!(asked, name);
        }
    }

    /// The schema the linked `onevcs-usage` publishes, from the package cargo built.
    fn published_schema() -> Value {
        let output = std::process::Command::new(env!("CARGO"))
            .args(["metadata", "--format-version", "1", "--locked", "--offline"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .expect("cargo runs");
        assert!(output.status.success(), "{output:?}");
        let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
        let manifest = metadata["packages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|package| package["name"] == "onevcs-usage")
            .and_then(|package| package["manifest_path"].as_str())
            .expect("the package is in the graph");
        let schema = std::path::Path::new(manifest).with_file_name("schema/record.v1.json");
        serde_json::from_slice(&std::fs::read(schema).unwrap()).unwrap()
    }

    #[test]
    fn a_token_is_told_apart_exactly_as_the_published_record_says() {
        let schema = published_schema();
        let kinds = schema["$defs"]["Credential"]["properties"]["type"]["description"]
            .as_str()
            .expect("the schema describes a token's kind");
        // `kind` (`prefix`), each pair; the last word is what any other token is.
        let quoted: Vec<&str> = kinds.split('`').skip(1).step_by(2).collect();
        let (other, pairs) = quoted.split_last().unwrap();
        let published: Vec<(&str, &str)> = pairs.chunks(2).map(|pair| (pair[1], pair[0])).collect();
        assert_eq!(published, TOKEN_KINDS, "{kinds}");
        // SHA-256 of "abc", as FIPS 180-2 publishes it, begins ba7816bf.
        let told = credential("abc").unwrap();
        assert_eq!(
            (told.fingerprint.as_str(), told.token_type.as_str()),
            ("ba7816bf", *other)
        );
        let fingerprint = schema["$defs"]["Fingerprint"]["description"]
            .as_str()
            .unwrap();
        assert!(
            fingerprint.starts_with("The first 8 hex digits of the SHA-256 of a token"),
            "{fingerprint}"
        );
    }

    #[test]
    fn a_redirect_names_where_it_came_from_and_never_tells_plain_http_of_https() {
        let referer = |from: &str, to: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(REFERER, HeaderValue::from_static("http://earlier.example/"));
            refer(
                &mut headers,
                Url::parse(from).unwrap(),
                &Url::parse(to).unwrap(),
            );
            headers
                .get(REFERER)
                .map(|value| value.to_str().unwrap().to_owned())
        };
        assert_eq!(
            referer(
                "https://user:secret@a.example/x?y=1#z",
                "https://b.example/"
            )
            .as_deref(),
            Some("https://a.example/x?y=1")
        );
        assert_eq!(referer("https://a.example/x", "http://b.example/"), None);
    }

    #[test]
    fn a_route_names_no_repository_number_or_query_value() {
        for (url, route, repository) in [
            (
                "https://api.github.com/repos/acme/work/issues/7?per_page=1&after=secret",
                "/repos/{owner}/{repo}/issues/{n}?after&per_page",
                Some("acme/work"),
            ),
            (
                "https://api.github.com/repositories/42",
                "/repositories/{n}",
                None,
            ),
            ("https://api.github.com/rate_limit", "/rate_limit", None),
        ] {
            let (read, of) = addressed(&Url::parse(url).unwrap());
            assert_eq!((read.as_str(), of.as_deref()), (route, repository), "{url}");
        }
    }
}
