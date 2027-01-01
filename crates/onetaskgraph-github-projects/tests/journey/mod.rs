//! One whole session of the GitHub Projects journey, against whichever API it is pointed at.
//!
//! The journey is here rather than in `tests/live.rs` because it is driven twice, and both
//! drives have to be the same code. `tests/live.rs` points it at GitHub itself with a
//! credential; `tests/plugin.rs` points it at this crate's own loopback fixture board, with
//! no credential and no third-party API, and counts what the whole session cost. A session
//! measured from a second, hand-assembled tally would measure the tally.
//!
//! The board comes from `GH_PROJECTS_OWNER` and `GH_PROJECTS_NUMBER`, and the repository this
//! source creates its issues in comes from `GH_PROJECTS_REPOSITORY`, or the lane skips:
//! requiring both to be named is what keeps a credentialed write lane off a board and a
//! repository nobody nominated. Clearing residue is a separate thing — self-healing after an
//! interrupted run — and it happens at the END of a run, over artifacts whose own stamps say
//! they are nobody's live work. See [`sweep_orphans`].
//!
//! The artifact this lane writes is a real issue, because a project is an issue and a task is
//! its sub-issue, so leaving no residue means deleting the board item **and** the issue. The
//! credential therefore needs to be able to delete an issue in `GH_PROJECTS_REPOSITORY`.

pub mod budget;
pub mod quota;
pub mod run_board;

use std::{
    collections::BTreeMap,
    io::Write as _,
    sync::{Arc, LazyLock},
};

use onetaskgraph_github_projects::accounting::{
    Accounting, Endpoint, Method, Mode, Outcome, RateLimit, Request, ResponseOutcome,
};
use onetaskgraph_github_projects::{
    Variables, graphql, node_count, point_cost, search_batch_largest_round, worst_case_point_cost,
};
use onetaskgraph_plugin_api::{
    Capabilities, CommentBody, DependencyEdge, DependencyEndpoint, DependencyKind,
    DependencySupport, Direction, Document, DocumentQuery, ItemKind, ItemWrite, LabelFilter,
    MetadataKey, NativeId, NewComment, PageRequest, Priority, Project, ProjectFilter, ProjectQuery,
    SourceError, SourceName, Status, StatusCategory, Support, Task, TaskQuery, TaskSource,
    TaskUpdate, TextFields, TextQuery,
};
use serde_json::{Value, json};

use onetaskgraph_github_live::{
    BOARD_WORKLOAD_DOCUMENT, CORE_REPOSITORY, DELETE_FIELD_DOCUMENT, RESIDUE_ITEMS_DOCUMENT,
    RunStatus, fielded_stamp,
};
use onetaskgraph_live::artifact::{CiStamp, Run, Sweep, now_micros};
use onetaskgraph_live::{Credential, Session};

use crate::lane::{
    ARTIFACT_PREFIX, Admission, LiveSecret, Own, Writer, admit, artifact_stamp, is_orphan_label,
    is_orphan_title, live_write_config, rest_outcome, run_then_cleanup,
};

/// Everything this run costs GitHub, this lane's own calls and the source's alike.
///
/// A static rather than an argument threaded through the twenty helpers below: this target
/// holds one test, so there is exactly one session to account for, and a parameter nothing
/// could ever pass anything else to is a parameter that only obscures which calls are
/// counted. What makes the total the *session's* rather than the source's share of it is
/// that both halves record here — the schema verification, the board and field lookups, the
/// residue sweep and the cleanup below, and every request
/// [`Plugin::build_recording_into`](onetaskgraph_github_projects::Plugin) has the source
/// send.
pub static SESSION: LazyLock<Arc<Accounting>> =
    LazyLock::new(|| Arc::new(Accounting::with_query_prices()));

/// Which API this journey's own calls go to, and which one the source it builds does.
///
/// One indirection rather than a literal at each call site, because the journey is driven
/// twice against two APIs and *the same code* has to be what runs both times. A drive that
/// re-spelled a call to reach a fixture would be measuring a second journey.
///
/// `source` is what the source under test is configured with — absent for GitHub, whose
/// endpoint the source already defaults to, and present for a fixture board, which the
/// source has to be told about.
pub struct Endpoints {
    /// Where this journey posts its own GraphQL documents.
    pub graphql: String,
    /// The host every REST endpoint template below hangs off.
    pub rest_host: String,
    /// What the built source is configured to reach, when that is not GitHub.
    pub source: Option<Value>,
    /// How long after a change the change-kind leg waits before it reads a task's token: the
    /// plugin gives none until the change is more than `change_token::SETTLED` behind the
    /// server's `Date`. Nothing for a stand-in whose `Date` is already well past every change.
    pub settle: std::time::Duration,
    /// How long the journey waits for GitHub's issue search to report the fixture it wrote:
    /// [`FIXTURE_WAIT`] for GitHub, and [`STAND_IN_FIXTURE_WAIT`], the same wait scaled down,
    /// for a stand-in.
    pub fixture_wait: FixtureWait,
}

impl Endpoints {
    /// GitHub itself, which is what the credentialed lane drives.
    pub fn github() -> Self {
        Self {
            graphql: "https://api.github.com/graphql".to_owned(),
            rest_host: "https://api.github.com".to_owned(),
            source: None,
            // Six seconds past the margin, not two: GitHub has stamped a change's time a few
            // seconds after the write that made it returned, and a read inside that slack is
            // withheld and asked again, each ask a point of `github-live-session-points`. The
            // wait costs time and no request.
            settle: onetaskgraph_github_projects::change_token::SETTLED
                .to_std()
                .expect("a positive margin")
                + std::time::Duration::from_secs(6),
            fixture_wait: FIXTURE_WAIT,
        }
    }
    /// Only explicit loopback URLs may replace GitHub in entry-point regressions.
    /// Real invocations retain the API hosts and the full settling margin above.
    pub fn configured() -> Result<Self, String> {
        let read = |name: &str| match std::env::var(name) {
            Ok(value) => Ok(Some(value)),
            Err(std::env::VarError::NotPresent) => Ok(None),
            Err(error) => Err(error.to_string()),
        };
        let graphql = read("GITHUB_LIVE_TEST_GRAPHQL")?;
        let rest = read("GITHUB_LIVE_TEST_REST")?;
        match (graphql, rest) {
            (None, None) => Ok(Self::github()),
            (Some(graphql), Some(rest)) => Self::loopback(&graphql, &rest),
            _ => Err("both loopback endpoint variables must be supplied".into()),
        }
    }

    pub fn loopback(graphql: &str, rest: &str) -> Result<Self, String> {
        let validate = |value: &str, path: &str| {
            let url = reqwest::Url::parse(value).map_err(|error| error.to_string())?;
            let local = url
                .host_str()
                .and_then(|host| {
                    host.trim_matches(['[', ']'])
                        .parse::<std::net::IpAddr>()
                        .ok()
                })
                .is_some_and(|host| host.is_loopback());
            if url.scheme() != "http"
                || !local
                || url.port().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
                || url.path() != path
            {
                return Err(
                    "live test endpoints must be plain HTTP loopback URLs with an explicit port"
                        .to_owned(),
                );
            }
            Ok(url)
        };
        let graphql = validate(graphql, "/graphql")?;
        let rest = validate(rest, "/")?;
        Ok(Self {
            graphql: graphql.to_string(),
            rest_host: rest.origin().ascii_serialization(),
            source: Some(
                json!({"endpoint":graphql.as_str(),"pacing":{"min_mutation_interval_ms":0,"retry_budget_ms":0}}),
            ),
            // The double supplies a Date past SETTLED; the token itself still checks 60 seconds.
            settle: std::time::Duration::ZERO,
            fixture_wait: STAND_IN_FIXTURE_WAIT,
        })
    }

    pub fn attachment_prefix(&self) -> String {
        if self.source.is_some() {
            format!(
                "{}/user-attachments/assets/",
                reqwest::Url::parse(&self.graphql)
                    .expect("validated endpoint")
                    .origin()
                    .ascii_serialization()
            )
        } else {
            "https://github.com/user-attachments/assets/".into()
        }
    }
}

static ENDPOINTS: std::sync::OnceLock<Endpoints> = std::sync::OnceLock::new();

/// Point this journey at an API, before [`run`] drives it.
///
/// Once per test binary: one binary drives one session, and a journey that could be
/// re-pointed halfway through would report one session's cost across two APIs.
pub fn against(endpoints: Endpoints) {
    assert!(
        ENDPOINTS.set(endpoints).is_ok(),
        "this journey is pointed at one API per test binary"
    );
}

fn endpoints() -> &'static Endpoints {
    ENDPOINTS.get_or_init(Endpoints::github)
}

/// Wait on GitHub's clock, and only on GitHub's.
///
/// GitHub stamps every write to the whole second and lists what was just written a moment
/// later, so the journey waits a second between two writes that must read as different
/// seconds, and before listing what it has just deleted. A stand-in stamps each write with a
/// later tick of its own and lists exactly what it holds, so against one there is nothing to
/// wait for: the same journey, at the same checks, without the wall-clock time.
async fn github_pause(duration: std::time::Duration) {
    if endpoints().source.is_none() {
        tokio::time::sleep(duration).await;
    }
}

/// The configuration the source under test is built from, for one board.
///
/// Everything the credentialed lane builds is here plus whatever [`Endpoints::source`]
/// carries, so a fixture drive builds the same source the live one does and only reaches
/// somewhere else.
pub fn source_config(mut config: Value) -> Value {
    if let (Some(extra), Some(object)) = (endpoints().source.as_ref(), config.as_object_mut()) {
        for (key, value) in extra.as_object().expect("a source configuration object") {
            object.insert(key.clone(), value.clone());
        }
    }
    config
}

/// Print one line where a *passing* run can be read.
///
/// Straight to the process's stderr rather than through `eprintln!`, which the test harness
/// captures and then discards for every test that passed. A session report nobody sees on a
/// green run is an instrument nobody switched on, which is the failure this whole accounting
/// exists to prevent.
pub fn say(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// Prints this run's session report when the run ends, however it ends.
///
/// A `Drop` rather than a line at the end of the test, because every check in this lane
/// reports a failure by panicking — the schema verification, the reconciliation with GitHub,
/// the board lookup, the residue sweep, the journey itself — and a line at the end is only
/// reached by the ones that do not fail. The run whose cost is most worth reading is the run
/// that broke, so this has to survive an unwind rather than sit after it. Held from the
/// moment this lane knows it is running, so a skip prints nothing.
struct ReportWhateverHappens;

impl Drop for ReportWhateverHappens {
    fn drop(&mut self) {
        say(&SESSION.snapshot().report());
    }
}

async fn graphql(token: &str, query: &str, query_name: &str) -> Result<Value, String> {
    graphql_variables(token, query, query_name, json!({})).await
}

async fn graphql_variables(
    token: &str,
    query: &str,
    query_name: &str,
    variables: Value,
) -> Result<Value, String> {
    graphql_answer(token, query, query_name, variables)
        .await
        .map_err(Refusal::into_message)
}

/// How one GraphQL call failed, kept apart by whether GitHub answered it at all.
///
/// The distinction is what a retry is decided on, so it is a type rather than a reading of
/// the message: a call GitHub never answered — no response, or a 5xx from its gateway — says
/// nothing about whether a mutation landed behind it, and one it answered does.
enum Refusal {
    /// No response, or a server error: whatever the call asked for may or may not have
    /// happened.
    Unanswered(String),
    /// GitHub answered, refusing; the parsed response when it was one, for the `data` a
    /// GraphQL refusal may still carry beside its `errors`.
    Answered(String, Option<Value>),
}

impl Refusal {
    fn into_message(self) -> String {
        match self {
            Refusal::Unanswered(message) | Refusal::Answered(message, _) => message,
        }
    }
}

async fn graphql_answer(
    token: &str,
    query: &str,
    query_name: &str,
    variables: Value,
) -> Result<Value, Refusal> {
    graphql_answer_at(token, query, query_name, variables, 1).await
}

fn valid_graphql_errors(response: &Value) -> bool {
    response
        .get("errors")
        .and_then(Value::as_array)
        .is_some_and(|errors| {
            !errors.is_empty()
                && errors
                    .iter()
                    .all(|error| error.get("message").is_some_and(Value::is_string))
        })
}

async fn graphql_answer_at(
    token: &str,
    query: &str,
    query_name: &str,
    variables: Value,
    attempt: u32,
) -> Result<Value, Refusal> {
    // Held to this session's own board before anything is sent: see `run_board`.
    if let Err(refusal) = run_board::admit(query, &variables) {
        return Err(Refusal::Answered(refusal, None));
    }
    let priced = SESSION.priced_document(query);
    let query = priced.as_ref();
    let sending =
        |reported_cost| Request::graphql(query, &variables, Some(query_name), reported_cost);
    let response = match reqwest::Client::new()
        .post(&endpoints().graphql)
        .header("user-agent", "onetaskgraph-live-test")
        .bearer_auth(token)
        .json(&json!({"query":query,"variables":variables}))
        .send()
        .await
    {
        Ok(response) => response,
        Err(error) => {
            // A request that never reached GitHub carries no headers to read, and is a
            // refusal rather than a rate limit: nothing said it was one.
            SESSION.record(
                sending(None)
                    .finished(Outcome::Refused, RateLimit::default())
                    .with_execution(
                        Some(query.to_owned()),
                        ResponseOutcome::TransportError,
                        attempt,
                    ),
            );
            return Err(Refusal::Unanswered(format!(
                "{query_name} query could not reach GitHub: {error}"
            )));
        }
    };
    let status = response.status();
    let limits = rate_limit_headers(&response);
    let exhausted = budget_exhausted(&response);
    let served = response
        .headers()
        .get(reqwest::header::DATE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = match response.text().await {
        Ok(body) => body,
        Err(error) => {
            SESSION.record(
                sending(None)
                    .finished(Outcome::Refused, limits)
                    .with_execution(
                        Some(query.to_owned()),
                        ResponseOutcome::TransportError,
                        attempt,
                    ),
            );
            return Err(Refusal::Unanswered(format!(
                "{query_name} query returned no readable body: {error}"
            )));
        }
    };
    let parsed = serde_json::from_str::<Value>(&body);
    if let Ok(answer) = &parsed {
        run_board::learn(answer);
    }
    // An actual alias is selected separately from the hypothetical reconciliation price.
    let reported_cost = parsed.as_ref().ok().and_then(|response| {
        if query.contains("actualCost:rateLimit(dryRun:false)") {
            response
                .pointer("/data/actualCost/cost")
                .and_then(Value::as_u64)
        } else if !query.contains("dryRun:true") {
            response
                .pointer("/data/rateLimit/cost")
                .and_then(Value::as_u64)
        } else {
            None
        }
    });
    let errors = parsed
        .as_ref()
        .ok()
        .and_then(|response| response.get("errors"))
        .filter(|errors| {
            !errors.is_null() && errors.as_array().is_none_or(|errors| !errors.is_empty())
        });
    let protocol = ResponseOutcome::of_graphql_reply(status, parsed.as_ref().ok());
    let ended = if errors.is_some() {
        Outcome::Refused
    } else {
        Outcome::of_response(status, exhausted, &body)
    };
    SESSION.record(
        sending(reported_cost)
            .finished(ended, limits)
            .with_execution(Some(query.to_owned()), protocol, attempt),
    );
    if query == onetaskgraph_github_live::quota::PAGE_SIZE_PROBE_DOCUMENT
        && variables["first"].as_u64() == Some(101)
        && protocol == ResponseOutcome::GraphqlError
        && reported_cost.is_none()
    {
        quota::model_last_page_size_refusal().map_err(Refusal::Unanswered)?;
    }
    if !status.is_success() {
        let problem = format!("{query_name} query failed: HTTP {status}");
        return Err(if status.is_server_error() {
            Refusal::Unanswered(problem)
        } else {
            Refusal::Answered(problem, None)
        });
    }
    if errors.is_some() && !parsed.as_ref().is_ok_and(valid_graphql_errors) {
        return Err(Refusal::Answered(
            format!("{query_name} returned an invalid GraphQL errors envelope"),
            None,
        ));
    }
    if let Some(errors) = errors {
        // GitHub may answer data beside its errors — a count among them — and a refusal that
        // names it says what the read saw without asking again.
        let beside = parsed
            .as_ref()
            .ok()
            .and_then(|response| response.get("data"))
            .filter(|data| !data.is_null())
            .map(|data| format!("; beside them it answered {data}"))
            .unwrap_or_default();
        return Err(Refusal::Answered(
            format!("{query_name} query was rejected by GitHub: {errors}{beside}"),
            parsed.ok(),
        ));
    }
    if protocol == ResponseOutcome::TransportError {
        return Err(Refusal::Answered(
            format!(
                "{query_name} GraphQL response must be an object with a data object or valid errors"
            ),
            None,
        ));
    }
    let mut response = parsed.map_err(|error| {
        Refusal::Answered(
            format!("{query_name} query returned invalid JSON: {error}"),
            None,
        )
    })?;
    let object = response.as_object_mut().ok_or_else(|| {
        Refusal::Answered(
            format!("{query_name} GraphQL response must be an object"),
            None,
        )
    })?;
    if let Some(served) = served {
        object.insert("_served".into(), json!(served));
    }

    Ok(response)
}

/// The rate-limit facts one response's own headers carried, as the accounting records them.
fn rate_limit_headers(response: &reqwest::Response) -> RateLimit {
    RateLimit::read(|name| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    })
}

/// Whether a response's own `x-ratelimit-remaining` says the budget is exactly spent, read
/// off the raw header the way the source's own limiter reads it.
///
/// Raw rather than [`RateLimit::exhausted`] on the record above, and the difference is not
/// academic: the accounting drops the three allowance figures together when they cannot all
/// be true, and GitHub has been observed refusing a call with `x-ratelimit-remaining: 0`
/// beside an `x-ratelimit-used` above the whole allowance. Read off the record, that refusal
/// has no exhausted budget to explain it and is recorded as an ordinary refusal; read off
/// the header, it is the rate-limited refusal it was, which is what `budget::recheck` has to
/// see to decline the session rather than let it fail.
fn budget_exhausted(response: &reqwest::Response) -> bool {
    response
        .headers()
        .get("x-ratelimit-remaining")
        .and_then(|value| value.to_str().ok())
        == Some("0")
}

/// GitHub's own node count and price for every document this source sends, against this
/// workspace's.
///
/// **GitHub is the authority here and this workspace is not.** The offline calculations in
/// `tests/node_count.rs` and `tests/point_cost.rs` are what actually stop a regression
/// merging — no network, no credential, so they run on every platform and on a pull request
/// from a fork — but an arithmetic checked only against itself goes on agreeing with itself
/// after GitHub changes the rules. `rateLimit(dryRun: true)` answers with GitHub's own
/// `nodeCount`, documented in its schema as *"The maximum number of nodes this query may
/// return"*, and with its own `cost`, the rate-limit points that document would spend —
/// both **without executing the query**, so this converts "we implemented GitHub's rules
/// correctly" from an assumption into an observation.
///
/// It costs no request that was not already being sent, and no extra field: the probe below
/// selects `cost` beside `nodeCount` on one document, and both figures are read off that one
/// answer.
///
/// It reads the account's allowance either side, because whether asking is free is itself a
/// thing to observe: driven while this was written, the remaining allowance did not move
/// across such a call, and that is one observation rather than a guarantee. What a run
/// reports is what that run saw.
///
/// `rateLimit` is a field of `Query`, so a **mutation** cannot be asked at all. What is
/// checked instead is the approved one-point mutation model. GitHub documents a minimum
/// call price, not an exact primary mutation tariff; the session record labels it Modelled.
async fn reconcile_node_counts_and_point_costs(token: &str) -> Result<(), String> {
    let (limit, before) = account_allowance(token, "before").await?;
    let mut asked = 0_usize;
    let mut strategy = PricingStrategy::Aliases;
    for (document, doing) in graphql::DOCUMENTS {
        if Mode::of_document(document) == Mode::Write {
            // A mutation is skipped because `rateLimit` is a field of `Query` and there is
            // no way to ask GitHub about one at all — neither for its node count nor for its
            // price. What holds a mutation is the offline pin: `tests/node_count.rs` and
            // `tests/point_cost.rs` both reach it through `graphql::DOCUMENTS`, and this
            // checks the one property that needs no answer from GitHub.
            let ours = worst_case_point_cost(document).map_err(|error| {
                format!("the document for {doing} could not be priced: {error}")
            })?;
            if ours != onetaskgraph_github_live::quota::MODELLED_MUTATION_POINTS {
                return Err(format!(
                    "the mutation for {doing} computes {ours} points, and GitHub cannot be \
                     asked about a mutation — `rateLimit` is a field of Query. This differs \
                     from the approved Modelled one-point-per-request basis; ask the manager \
                     before changing that pricing agreement"
                ));
            }
            continue;
        }
        let response = reconciliation_response(token, document, doing, &mut strategy).await?;
        match strategy {
            PricingStrategy::Aliases => {
                say(&format!(
                    "pricing reconciliation while {doing}: hypothetical node_count={:?} cost={:?}; executed actual_cost={:?}",
                    response
                        .pointer("/data/rateLimit/nodeCount")
                        .and_then(Value::as_u64),
                    response
                        .pointer("/data/rateLimit/cost")
                        .and_then(Value::as_u64),
                    response
                        .pointer("/data/actualCost/cost")
                        .and_then(Value::as_u64)
                ));
            }
            PricingStrategy::Executed => say(&format!(
                "executed read-only reconciliation while {doing}: node_count={:?}; actual_cost={:?}",
                response
                    .pointer("/data/rateLimit/nodeCount")
                    .and_then(Value::as_u64),
                response
                    .pointer("/data/rateLimit/cost")
                    .and_then(Value::as_u64),
            )),
        }
        reconciled(doing, document, &response)?;
        asked += 1;
    }
    let (_, after) = account_allowance(token, "after").await?;
    say(&format!(
        "node-count and point-cost reconciliation: {asked} documents agreed with GitHub's own \
         nodeCount and cost under {strategy:?}; the account's GraphQL allowance read {before} of {limit} \
         before and {after} after, a movement of {} across the whole reconciliation (the \
         account's, shared with everything else this credential does)",
        before.saturating_sub(after)
    ));
    Ok(())
}

/// Whether GitHub supports separate hypothetical and executed price aliases.
#[derive(Debug)]
enum PricingStrategy {
    Aliases,
    Executed,
}

async fn reconciliation_response(
    token: &str,
    document: &str,
    doing: &str,
    strategy: &mut PricingStrategy,
) -> Result<Value, String> {
    let name = format!("node-count and point-cost reconciliation while {doing}");
    let attempt = if matches!(strategy, PricingStrategy::Aliases) {
        2
    } else {
        1
    };
    if matches!(strategy, PricingStrategy::Aliases) {
        match graphql_answer(
            token,
            &with_rate_limit_probe(document)?,
            &name,
            dry_run_variables(document),
        )
        .await
        {
            Ok(answer)
                if answer
                    .pointer("/data/actualCost/cost")
                    .and_then(Value::as_u64)
                    .is_some() =>
            {
                return Ok(answer);
            }
            Ok(_) | Err(Refusal::Answered(_, _)) => {
                // The original request remains recorded, including an unavailable actual
                // price. A fallback cannot make a missing-price session numerically complete.
                *strategy = PricingStrategy::Executed;
                say(
                    "GitHub did not support both pricing aliases; using executed read-only reconciliation",
                );
            }
            Err(refusal) => return Err(refusal.into_message()),
        }
    }
    let opening = document
        .find('{')
        .ok_or("a reconciliation document has no selection set")?;
    let executed = format!(
        "{}rateLimit{{cost nodeCount limit remaining}} {}",
        &document[..=opening],
        &document[opening + 1..]
    );
    match graphql_answer_at(
        token,
        &executed,
        &name,
        dry_run_variables(document),
        attempt,
    )
    .await
    {
        Ok(answer) => Ok(answer),
        // An execution error resolving a deliberately nonexistent node may preserve the
        // sibling rateLimit's actual price and planned node count; reconcile those facts.
        Err(Refusal::Answered(_, Some(answer)))
            if answer
                .pointer("/data/rateLimit/cost")
                .and_then(Value::as_u64)
                .is_some()
                && answer
                    .pointer("/data/rateLimit/nodeCount")
                    .and_then(Value::as_u64)
                    .is_some() =>
        {
            Ok(answer)
        }
        Err(refusal) => Err(refusal.into_message()),
    }
}

/// What GitHub's own answer about one document says against this workspace's figures, or
/// the failure it is.
///
/// One place the verdict is spelled, and one caller: the loop above, whichever API it is
/// pointed at. Both of this workspace's figures are computed here from the document's own
/// text, so what reaches it from outside is GitHub's half alone — read off the response, so
/// a board or an API that answers something else is what makes this refuse.
/// `tests/reconciliation_gate.rs` is that being watched happen, against a loopback board
/// configured to report a price this workspace does not compute.
///
/// **A `dryRun` probe's `cost` is what the probed document *would* spend, not what the call
/// carrying the probe spent.** That is why it is read here, at the reconciliation, and
/// deliberately not picked up as a call's own cost where this module records what a request
/// spent — the same field, two different purposes, and the accounting is entitled to
/// neither of them.
///
/// # Errors
///
/// Returns the failure naming both figures when GitHub's node count or GitHub's price
/// disagrees with this workspace's, when the answer carries neither, or when the document
/// cannot be counted or priced at all.
fn reconciled(doing: &str, document: &str, answer: &Value) -> Result<(), String> {
    let sizes = reconciliation_page_sizes();
    let ours_nodes = node_count(document, &sizes)
        .map_err(|error| format!("the document for {doing} could not be counted: {error}"))?;
    let ours_points = point_cost(document, &sizes)
        .map_err(|error| format!("the document for {doing} could not be priced: {error}"))?;
    let github = |field: &str| {
        answer
            .pointer(&format!("/data/rateLimit/{field}"))
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("GitHub answered no {field} for the document for {doing}"))
    };
    let theirs_nodes = github("nodeCount")?;
    let theirs_points = github("cost")?;
    if theirs_nodes != ours_nodes {
        return Err(format!(
            "GitHub says the document for {doing} may return {theirs_nodes} nodes and this \
             workspace computes {ours_nodes}; GitHub is the authority, so the calculation \
             or the page sizes it is driven with are what is wrong"
        ));
    }
    if theirs_points != ours_points {
        return Err(format!(
            "GitHub prices the document for {doing} at {theirs_points} points and this \
             workspace computes {ours_points}; GitHub is the authority, so the calculation \
             or the page sizes it is driven with are what is wrong"
        ));
    }
    Ok(())
}

/// The account's GraphQL allowance right now, and what the whole allowance is.
///
/// `dryRun` is deliberately absent: this call is a real one, so the `cost` it reports is its
/// own and the accounting attributes it as GitHub's own figure rather than as this
/// repository's lower bound.
async fn account_allowance(token: &str, when: &str) -> Result<(u64, u64), String> {
    let response = graphql_variables(
        token,
        "query{rateLimit{cost limit remaining resetAt}}",
        &format!("account allowance {when} the reconciliation"),
        json!({}),
    )
    .await?;
    let read = |field: &str| {
        response
            .pointer(&format!("/data/rateLimit/{field}"))
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("GitHub reported no rateLimit {field}"))
    };
    Ok((read("limit")?, read("remaining")?))
}

/// GitHub's own node-count and price probe, added to a production document as a second root
/// field.
///
/// `rateLimit` returns one object of scalars and **no connection**, so it adds nothing to
/// either figure of the operation it joins: it contributes nothing to the node count, and
/// nothing to the aggregate GitHub prices the call from — a connection is what that
/// aggregate sums over, and this has none. So what GitHub answers for the joined document
/// is the production document's own count and the production document's own price, rather
/// than numbers about the probe. `dryRun: true` is what keeps the rest of the document from
/// running, which is why this is only ever done to a query.
fn with_rate_limit_probe(document: &str) -> Result<String, String> {
    let opening = document
        .find('{')
        .ok_or_else(|| format!("this document has no selection set to probe: {document}"))?;
    Ok(format!(
        "{}rateLimit(dryRun:true){{cost nodeCount limit remaining}} actualCost:rateLimit(dryRun:false){{cost}} {}",
        &document[..=opening],
        &document[opening + 1..]
    ))
}

/// The page sizes the reconciliation binds every document's page-size variables to, and prices
/// this workspace's own figures under: the largest request this source sends of each document.
///
/// That is every page at its largest, which is what the offline bound is computed under: the
/// batched search's largest round, [`search_batch_largest_round`], is every slot asking a whole
/// page, since its slots read each hit's scalar fields alone, and `tests/point_cost.rs` holds
/// every round it sends to it. The offline worst case of every document stays
/// [`onetaskgraph_github_projects::largest_page_sizes`], held by `tests/node_count.rs` and
/// `tests/point_cost.rs`.
#[must_use]
pub fn reconciliation_page_sizes() -> Variables {
    search_batch_largest_round()
}

/// A value for every variable a document declares, for a run GitHub will not execute.
///
/// The page sizes are [`reconciliation_page_sizes`].
/// Every other variable takes a value of the right type and no meaning at all, because
/// `dryRun: true` computes the count without resolving one of them.
pub fn dry_run_variables(document: &str) -> Value {
    let mut variables = serde_json::Map::new();
    let mut bind = |name: &str, value: Value| {
        if document.contains(&format!("${name}:")) {
            variables.insert(name.to_owned(), value);
        }
    };
    for (name, size) in reconciliation_page_sizes() {
        bind(&name, json!(size));
    }
    bind("after", Value::Null);
    bind("id", json!("node-count-reconciliation"));
    // A batch read names each of its slots, every one an id; the probe resolves none of them.
    for slot in 0..onetaskgraph_github_projects::DETAIL_BATCH {
        bind(&format!("id{slot}"), json!("node-count-reconciliation"));
    }
    // The document-comment query prices a full page of documents, with every slot enabled.
    for slot in 0..onetaskgraph_github_projects::MAX_PAGE_SIZE {
        bind(&format!("id{slot}"), json!("node-count-reconciliation"));
        bind(&format!("send{slot}"), json!(true));
        bind(&format!("after{slot}"), Value::Null);
    }
    // A read by issue reference names each of its slots, every one an issue of a repository.
    for slot in 0..onetaskgraph_github_projects::REFERENCE_BATCH {
        bind(&format!("owner{slot}"), json!("github"));
        bind(&format!("name{slot}"), json!("docs"));
        bind(&format!("number{slot}"), json!(1));
    }
    // A copy's batched read of several origins asks every one of its slots, and its read of the
    // board items it created reads every one of its slots, so the probe prices each at the
    // worst case the offline bound computes; so does the batch's read of a project's children.
    for slot in 0..onetaskgraph_github_projects::ORIGIN_BATCH {
        bind(
            &format!("filter{slot}"),
            json!(format!("{ORIGIN_FIELD}:\"node-count-reconciliation\"")),
        );
        bind(&format!("search{slot}"), json!("repo:github/docs is:issue"));
        bind(&format!("ask{slot}"), json!(true));
    }
    for slot in 0..onetaskgraph_github_projects::COPY_DETAIL_BATCH {
        bind(&format!("read{slot}"), json!(true));
    }
    // A lookup of the people an assignee write names, in its inventoried one-person form, asks
    // for a login GitHub knows, so the probe prices the lookup it would answer.
    bind("login0", json!("octocat"));
    // A batched search asks every one of its search slots and its origin slots, each at the
    // page its largest round asks (`reconciliation_page_sizes`).
    for slot in 0..onetaskgraph_github_projects::SEARCH_BATCH {
        bind(&format!("search{slot}"), json!("repo:github/docs is:issue"));
        bind(&format!("ask{slot}"), json!(true));
        bind(&format!("after{slot}"), Value::Null);
    }
    for slot in 0..onetaskgraph_github_projects::SEARCH_BATCH_ORIGINS {
        bind(
            &format!("filter{slot}"),
            json!(format!("{ORIGIN_FIELD}:\"node-count-reconciliation\"")),
        );
        bind(&format!("origin{slot}"), json!(true));
        bind(&format!("itemsAfter{slot}"), Value::Null);
    }
    bind("statusName", json!("Status"));
    bind("project", json!("node-count-reconciliation"));
    bind("children", json!(true));
    bind("statusField", json!("Status"));
    bind("priorityField", json!("Priority"));
    bind("originField", json!(ORIGIN_FIELD));
    bind("board", json!("node-count-reconciliation"));
    bind("statusHeld", json!(true));
    bind("priorityHeld", json!(true));
    // A light read of a whole project, and the read of what it found moved, hold one of each of
    // their slots in the inventoried form.
    for slot in onetaskgraph_github_projects::PLAN_SLOTS {
        bind(&format!("{slot}0"), json!("node-count-reconciliation"));
    }
    bind("comments", json!(true));
    bind("search", json!("repo:github/docs is:issue"));
    bind(
        "filter",
        json!(format!("{ORIGIN_FIELD}:\"node-count-reconciliation\"")),
    );
    bind("type", json!("ISSUE"));
    bind("duplicates", json!(true));
    bind("owner", json!("github"));
    bind("name", json!("docs"));
    bind("number", json!(1));
    bind("repositoryOwner", json!("github"));
    bind("repositoryName", json!("docs"));
    Value::Object(variables)
}

/// The one board text field this source keeps a copy's origin in.
const ORIGIN_FIELD: &str = "onetaskgraph.origin";

pub async fn writable_fields(token: &str, project_id: &str) -> Result<Vec<Value>, String> {
    let mut after = Value::Null;
    let mut fields = Vec::new();
    loop {
        let response = graphql_variables(
            token,
            "query($id:ID!,$after:String){node(id:$id){... on ProjectV2{fields(first:100,after:$after){nodes{... on ProjectV2SingleSelectField{id name options{name}} ... on ProjectV2Field{id name}}pageInfo{hasNextPage endCursor}}}}}",
            "writable field discovery",
            json!({"id":project_id,"after":after}),
        )
        .await?;
        let connection = response
            .pointer("/data/node/fields")
            .ok_or_else(|| "writable field discovery returned no fields connection".to_owned())?;
        fields.extend(
            connection
                .get("nodes")
                .and_then(Value::as_array)
                .ok_or_else(|| "writable field discovery nodes is not an array".to_owned())?
                .iter()
                .cloned(),
        );
        if connection
            .pointer("/pageInfo/hasNextPage")
            .and_then(Value::as_bool)
            != Some(true)
        {
            return Ok(fields);
        }
        let next = connection
            .pointer("/pageInfo/endCursor")
            .and_then(Value::as_str)
            .ok_or_else(|| "writable field discovery has no advancing cursor".to_owned())?;
        if after.as_str() == Some(next) {
            return Err("writable field discovery cursor did not advance".to_owned());
        }
        after = Value::String(next.to_owned());
    }
}

/// Creates the board's origin field if `fields` does not already hold one.
///
/// It takes the field list rather than reading one, because the two things this journey
/// needs off that list — whether the origin field is there, and what the board's first
/// `Status` option is called — were two separate walks of the same connection and one
/// answers both. Nothing this creates can change what the other reads: the `Status` field
/// was on the board before this ran.
pub async fn ensure_origin_field(
    token: &str,
    project_id: &str,
    fields: &[Value],
) -> Result<bool, String> {
    if fields
        .iter()
        .any(|field| field.get("name").and_then(Value::as_str) == Some(ORIGIN_FIELD))
    {
        return Ok(false);
    }
    let response = graphql_variables(
        token,
        "mutation($input:CreateProjectV2FieldInput!){createProjectV2Field(input:$input){projectV2Field{... on ProjectV2Field{id name}}}}",
        "live origin field creation",
        json!({"input":{"projectId":project_id,"dataType":"TEXT","name":ORIGIN_FIELD}}),
    )
    .await?;
    if response
        .pointer("/data/createProjectV2Field/projectV2Field/name")
        .and_then(Value::as_str)
        != Some(ORIGIN_FIELD)
    {
        return Err("GitHub did not confirm creation of the live origin field".to_owned());
    }
    Ok(true)
}

fn live_write_status(fields: &[Value]) -> Result<String, String> {
    let options = fields
        .iter()
        .find(|field| field.get("name").and_then(Value::as_str) == Some("Status"))
        .and_then(|field| field.get("options"))
        .and_then(Value::as_array)
        .ok_or_else(|| "live project has no selectable Status option".to_owned())?;
    for required in ["Done", "Cancelled"] {
        if !options
            .iter()
            .any(|option| option.get("name").and_then(Value::as_str) == Some(required))
        {
            return Err(format!(
                "live project has no {required:?} Status option required by the shipped mapping"
            ));
        }
    }
    options
        .first()
        .and_then(|option| option.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "live project has no selectable Status option".to_owned())
}

async fn remove_live_origin_field(token: &str, project_id: &str) -> Result<(), String> {
    for _ in 0..10 {
        let field_ids = writable_fields(token, project_id)
            .await?
            .into_iter()
            .filter(|field| field.get("name").and_then(Value::as_str) == Some(ORIGIN_FIELD))
            .map(|field| {
                field
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| "live origin field has no id".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        if field_ids.is_empty() {
            return Ok(());
        }
        for field_id in field_ids {
            graphql_variables(
                token,
                "mutation($input:DeleteProjectV2FieldInput!){deleteProjectV2Field(input:$input){projectV2Field{... on ProjectV2Field{id}}}}",
                "live origin field cleanup",
                json!({"input":{"fieldId":field_id}}),
            )
            .await?;
        }
        github_pause(std::time::Duration::from_secs(1)).await;
    }
    Err("live origin field cleanup left the temporary field behind".to_owned())
}

/// One artifact this lane wrote: its board item, and the issue behind it when there is one.
type Artifact = (String, Option<String>);

async fn artifact_item_ids(
    token: &str,
    project_id: &str,
    matches: &dyn Fn(&str) -> bool,
) -> Result<Vec<Artifact>, String> {
    let mut after = Value::Null;
    let mut found = Vec::new();
    loop {
        let response = graphql_variables(
            token,
            "query($id:ID!,$after:String){node(id:$id){... on ProjectV2{items(first:100,after:$after){nodes{id content{... on DraftIssue{title} ... on Issue{__typename id title}}}pageInfo{hasNextPage endCursor}}}}}",
            "live artifact lookup",
            json!({"id":project_id,"after":after}),
        )
        .await?;
        let connection = response
            .pointer("/data/node/items")
            .ok_or_else(|| "live artifact lookup returned no items connection".to_owned())?;
        let nodes = connection
            .get("nodes")
            .and_then(Value::as_array)
            .ok_or_else(|| "live artifact lookup nodes is not an array".to_owned())?;
        for node in nodes {
            let Some(title) = node.pointer("/content/title").and_then(Value::as_str) else {
                continue;
            };
            if matches(title) {
                let issue = (node.pointer("/content/__typename").and_then(Value::as_str)
                    == Some("Issue"))
                .then(|| node.pointer("/content/id").and_then(Value::as_str))
                .flatten()
                .map(str::to_owned);
                found.push((
                    node.get("id")
                        .and_then(Value::as_str)
                        .ok_or_else(|| "live artifact has no project item id".to_owned())?
                        .to_owned(),
                    issue,
                ));
            }
        }
        if connection
            .pointer("/pageInfo/hasNextPage")
            .and_then(Value::as_bool)
            != Some(true)
        {
            return Ok(found);
        }
        let next = connection
            .pointer("/pageInfo/endCursor")
            .and_then(Value::as_str)
            .ok_or_else(|| "live artifact lookup has no advancing cursor".to_owned())?;
        if after.as_str() == Some(next) {
            return Err("live artifact lookup cursor did not advance".to_owned());
        }
        after = Value::String(next.to_owned());
    }
}

/// Deletes every board item `matches` names, and the issue behind each one.
///
/// **A delete that fails does not fail the cleanup on its own, and the listing above is why
/// it does not have to.** An item this run listed can be gone by the time the delete lands —
/// another run swept it, somebody removed it by hand, the board is answering a read of
/// itself that is behind — and GitHub answers a delete of what is no longer there by
/// refusing it. That refusal is the outcome the delete was asking for, and treating it as a
/// failure once killed a whole journey over an item that had already gone.
///
/// So a refusal is *remembered* rather than returned, and the next round asks the board what
/// is actually left. What decides is the board: nothing matching means done, however many
/// deletes were refused getting there, and something still matching after every round fails
/// naming both what is left and what GitHub said about it. Nothing here has to know how
/// GitHub spells "already gone" — which is what would otherwise have to be guessed at, and
/// what would then go stale the day that spelling changed.
async fn remove_live_artifacts(
    token: &str,
    project_id: &str,
    matches: &dyn Fn(&str) -> bool,
) -> Result<(), String> {
    let mut refused = Vec::new();
    for _ in 0..10 {
        let item_ids = artifact_item_ids(token, project_id, matches).await?;
        if item_ids.is_empty() {
            return Ok(());
        }
        refused.clear();
        for (item_id, issue_id) in item_ids {
            let taken = match graphql_variables(
                token,
                "mutation($input:DeleteProjectV2ItemInput!){deleteProjectV2Item(input:$input){deletedItemId}}",
                "live artifact cleanup",
                json!({"input":{"projectId":project_id,"itemId":item_id}}),
            )
            .await
            {
                Ok(response) => {
                    let confirmed = response
                        .pointer("/data/deleteProjectV2Item/deletedItemId")
                        .and_then(Value::as_str)
                        == Some(item_id.as_str());
                    if !confirmed {
                        refused.push(format!(
                            "GitHub did not confirm deletion of project item {item_id}"
                        ));
                    }
                    confirmed
                }
                Err(problem) => {
                    refused.push(problem);
                    false
                }
            };
            // Taking the item off the board leaves the issue in the repository, and this
            // lane's whole claim is that it leaves no residue anywhere.
            //
            // Only after a delete this run's own call was confirmed, and that is the
            // difference between tolerating a race and losing an issue. A confirmed delete
            // says the item WAS there, so the issue behind it is there too and a refusal
            // now is a real failure — the board will not report that issue again, so
            // nothing below would catch it. A delete that was refused says the item had
            // already gone, and whoever took it took its issue the same way this lane does.
            if taken && let Some(issue_id) = issue_id {
                delete_issue(token, &issue_id).await?;
            }
        }
        github_pause(std::time::Duration::from_secs(1)).await;
    }
    Err(format!(
        "live artifact cleanup left project items: {}{}",
        artifact_item_ids(token, project_id, matches)
            .await?
            .into_iter()
            .map(|(item, _)| item)
            .collect::<Vec<_>>()
            .join(", "),
        if refused.is_empty() {
            String::new()
        } else {
            format!("; GitHub refused: {}", refused.join("; "))
        }
    ))
}

/// Deletes the issue behind a board item this run has just taken off the board.
///
/// **A call GitHub never answered is not an answer about the issue, so it is asked again.**
/// GitHub has answered this very mutation `504 Gateway Timeout` on a run whose journey had
/// passed, and a timeout says nothing about whether the delete landed behind it. The board
/// cannot settle it either, because the item is already off the board and no listing names
/// the issue again. So a [`Refusal::Unanswered`] call is retried, and once one has been, what
/// decides is the repository: [`issue_is_gone`] reads the issue back, and an issue that is no
/// longer there is the outcome this delete was asking for, whichever attempt took it.
///
/// An answer counts as the delete only when its payload says so — `deleteIssue` naming, by a
/// non-empty id, the repository the issue left; one that comes back without errors and without that is no
/// evidence either way, so the repository decides it too.
///
/// A refusal GitHub answered on the *first* attempt fails the cleanup at once, as it always
/// did — an issue this run never saw a delete of go is not one to explain away — and so does
/// an issue still there after every attempt, naming what each kind of failure said.
async fn delete_issue(token: &str, issue_id: &str) -> Result<(), String> {
    const ATTEMPTS: u64 = 3;
    let mut unanswered = None;
    let mut answered = None;
    for attempt in 1..=ATTEMPTS {
        match graphql_answer_at(
            token,
            "mutation($input:DeleteIssueInput!){deleteIssue(input:$input){repository{id}}}",
            "live artifact issue cleanup",
            json!({"input":{"issueId":issue_id}}),
            u32::try_from(attempt).expect("three cleanup attempts fit u32"),
        )
        .await
        {
            Ok(response)
                if response
                    .pointer("/data/deleteIssue/repository/id")
                    .and_then(Value::as_str)
                    .is_some_and(|repository| !repository.is_empty()) =>
            {
                return Ok(());
            }
            Ok(response) => {
                answered = Some(format!(
                    "GitHub answered the delete without confirming it: {response}"
                ));
                break;
            }
            Err(Refusal::Answered(problem, _)) if unanswered.is_none() => return Err(problem),
            Err(Refusal::Answered(problem, _)) => {
                answered = Some(problem);
                break;
            }
            Err(Refusal::Unanswered(problem)) => {
                unanswered = Some(problem);
                if attempt < ATTEMPTS {
                    tokio::time::sleep(std::time::Duration::from_secs(attempt)).await;
                }
            }
        }
    }
    if issue_is_gone(token, issue_id).await? {
        return Ok(());
    }
    Err(match (answered, unanswered) {
        (Some(answered), Some(unanswered)) => format!(
            "issue {issue_id} is still in the repository: {answered}, after an attempt GitHub \
             never answered ({unanswered})"
        ),
        (Some(answered), None) => {
            format!("issue {issue_id} is still in the repository: {answered}")
        }
        (None, unanswered) => format!(
            "issue {issue_id} is still in the repository after {ATTEMPTS} attempts GitHub never \
             answered; the last: {}",
            unanswered.unwrap_or_default()
        ),
    })
}

/// Whether the repository no longer holds the issue `issue_id`, read rather than inferred.
///
/// `Query.node` is nullable and answers null for an id naming no object — but GraphQL also
/// nulls a field whose resolver failed, a permission refusal among them, so a null is read as
/// "not there" only when every error beside it is GitHub saying the id resolves to no node:
/// the same refusal, read the same way, that the plugin's own `UNRESOLVABLE_NODE` reads as
/// naming nothing. A null beside any other error, an answer with no `data.node` at all, or a
/// call GitHub did not answer, settles nothing and is reported as the failure it is — and so
/// does a node that is not the issue asked about, which is an answer to some other question.
async fn issue_is_gone(token: &str, issue_id: &str) -> Result<bool, String> {
    let response = match graphql_answer(
        token,
        "query($id:ID!){node(id:$id){id}}",
        "live artifact issue presence",
        json!({"id":issue_id}),
    )
    .await
    {
        Ok(response) | Err(Refusal::Answered(_, Some(response))) => response,
        Err(refusal) => return Err(refusal.into_message()),
    };
    let unresolvable = |error: &Value| {
        error
            .get("message")
            .and_then(Value::as_str)
            .is_some_and(|message| {
                message
                    .to_ascii_lowercase()
                    .contains("could not resolve to a node")
            })
    };
    match response.pointer("/data/node") {
        Some(Value::Null)
            if match response.get("errors") {
                None => true,
                Some(Value::Array(errors)) => errors.iter().all(unresolvable),
                Some(_) => false,
            } =>
        {
            Ok(true)
        }
        Some(Value::Null) => Err(format!(
            "live artifact issue presence of {issue_id} answered null for a reason other than \
             there being no such node: {response}"
        )),
        Some(node) if node.get("id").and_then(Value::as_str) == Some(issue_id) => Ok(false),
        Some(node) => Err(format!(
            "live artifact issue presence of {issue_id} answered a node that is not it: {node}"
        )),
        None => Err(format!(
            "live artifact issue presence of {issue_id} answered no data.node: {response}"
        )),
    }
}

/// A live assertion that returns rather than panics.
///
/// Every check inside the journey below has to reach `run_then_cleanup` as an `Err`: a
/// panic would unwind past the cleanup and leave this run's projects, tasks, issues and
/// label on the board for the next run to find.
macro_rules! ensure {
    ($condition:expr, $($message:tt)+) => {
        if !$condition {
            return Err(format!($($message)+));
        }
    };
}

/// The HTTP client's spelling of a method the accounting names.
///
/// One conversion in one place, so a call says its method once and both the request and the
/// record it leaves take that same one.
fn client_method(method: Method) -> reqwest::Method {
    match method {
        Method::Get => reqwest::Method::GET,
        Method::Head => reqwest::Method::HEAD,
        Method::Post => reqwest::Method::POST,
        Method::Put => reqwest::Method::PUT,
        Method::Patch => reqwest::Method::PATCH,
        Method::Delete => reqwest::Method::DELETE,
    }
}

/// One REST call to GitHub, for the label lifecycle GraphQL puts behind a schema preview.
///
/// **`endpoint` is the one spelling of what is called.** It is GitHub's own template — `GET
/// /repos/{owner}/{repo}/labels` — and the URL this sends to is built from it here by
/// filling `parameters` in, so the name the session report carries cannot come to describe a
/// call this lane no longer makes. A template with a parameter nobody filled in is a
/// failure naming it rather than a request to a literal `{repo}`. That template is also why
/// no board content reaches the report: what is named is the shape, never the repository or
/// the label a run happened to touch.
///
/// A REST call draws on a different budget from the GraphQL ones beside it, which is why the
/// accounting keeps the two apart.
async fn rest(
    token: &str,
    method: Method,
    endpoint: &str,
    parameters: &[(&str, &str)],
    query: &str,
    body: Option<Value>,
    what: &str,
) -> Result<Value, String> {
    // Refused here rather than recorded: an endpoint the accounting will not name is a
    // mis-spelled call site, and this lane learns that before it sends anything.
    let named = Endpoint::parse(method, endpoint).ok_or_else(|| {
        format!("{what} names {endpoint}, which is not spelled like a GitHub endpoint template")
    })?;
    let mut path = endpoint.to_owned();
    for (name, value) in parameters {
        path = path.replace(&format!("{{{name}}}"), value);
    }
    if let Some(unfilled) = path.find('{') {
        return Err(format!(
            "{what} left {} unfilled in the endpoint {endpoint}",
            &path[unfilled..]
        ));
    }
    let url = format!("{}{path}{query}", endpoints().rest_host);
    let mut request = reqwest::Client::new()
        .request(client_method(method), &url)
        .header("user-agent", "onetaskgraph-live-test")
        .header("accept", "application/vnd.github+json")
        .bearer_auth(token);
    if let Some(body) = body {
        request = request.json(&body);
    }
    record_rest_response(&SESSION, &named, request.send().await, what).await
}

/// Record what one REST call produced, and hand its body back.
///
/// Separate from the request above because the allowance read in [`budget`] is the one REST
/// call this lane makes that cannot go through it — it is made before the journey has been
/// pointed at an API, against a host and an accounting it is handed, so that the four
/// branches of the precondition can be driven against four stand-ins inside one test
/// binary. What must not be duplicated is *this*: which outcome a response is recorded
/// under, and the rate-limit facts read off it. Two spellings of that would let a session
/// report describe one call the way it describes none of the others.
pub async fn record_rest_response(
    into: &Accounting,
    endpoint: &Endpoint,
    sent: reqwest::Result<reqwest::Response>,
    what: &str,
) -> Result<Value, String> {
    let sending = || Request::rest(endpoint.clone());
    let response = match sent {
        Ok(response) => response,
        Err(error) => {
            into.record(sending().finished(Outcome::Refused, RateLimit::default()));
            return Err(format!("{what} could not reach GitHub: {error}"));
        }
    };
    let status = response.status();
    let limits = rate_limit_headers(&response);
    let exhausted = budget_exhausted(&response);
    let outcome = |outcome: Outcome| sending().finished(outcome, limits.clone());
    let text = match response.text().await {
        Ok(text) => text,
        Err(error) => {
            into.record(outcome(Outcome::Refused));
            return Err(format!("{what} returned no readable body: {error}"));
        }
    };
    // Decoded first, so what is recorded is what this call really produced: a `2xx` whose
    // body could not be read did not answer, and `rest_outcome` is where that is decided.
    let decoded = if text.trim().is_empty() {
        Ok(Value::Null)
    } else {
        serde_json::from_str(&text)
    };
    into.record(outcome(rest_outcome(
        status,
        exhausted,
        &text,
        decoded.is_ok(),
    )));
    if !status.is_success() {
        return Err(format!("{what} failed with HTTP {status}: {text}"));
    }
    decoded.map_err(|error| format!("{what} returned invalid JSON: {error}"))
}

/// The `{owner}` and `{repo}` every endpoint here names, out of one `owner/name`.
///
/// `live_lane` has already refused a `GH_PROJECTS_REPOSITORY` that is not spelled that way,
/// so the split cannot fail by the time anything reaches here; a value that somehow was not
/// leaves `{repo}` empty and `rest` refuses the call naming the endpoint rather than sending
/// it somewhere else.
fn repository_parameters(repository: &str) -> Vec<(&str, &str)> {
    let (owner, name) = repository.split_once('/').unwrap_or((repository, ""));
    vec![("owner", owner), ("repo", name)]
}

/// Creates the one repository label this run filters by, and reports its node id.
async fn create_artifact_label(
    token: &str,
    repository: &str,
    name: &str,
) -> Result<String, String> {
    let created = rest(
        token,
        Method::Post,
        "/repos/{owner}/{repo}/labels",
        &repository_parameters(repository),
        "",
        Some(json!({"name":name,"color":"ededed",
                    "description":"temporary onetaskgraph live-lane label"})),
        "live label creation",
    )
    .await?;
    created
        .get("node_id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("live label creation returned no node id: {created}"))
}

async fn attach_artifact_label(token: &str, issue_id: &str, label_id: &str) -> Result<(), String> {
    let response = graphql_variables(
        token,
        "mutation($input:AddLabelsToLabelableInput!){addLabelsToLabelable(input:$input){labelable{... on Issue{id}}}}",
        "live label attachment",
        json!({"input":{"labelableId":issue_id,"labelIds":[label_id]}}),
    )
    .await?;
    if response
        .pointer("/data/addLabelsToLabelable/labelable/id")
        .and_then(Value::as_str)
        != Some(issue_id)
    {
        return Err(format!(
            "GitHub did not confirm attaching the live label to issue {issue_id}"
        ));
    }
    Ok(())
}

/// Send one sub-issue relationship mutation — `document` is the plugin's own `ADD_SUB_ISSUE` or
/// `REMOVE_SUB_ISSUE` — between the project `parent` and the task `child`.
async fn refile(
    token: &str,
    document: &str,
    parent: &NativeId,
    child: &NativeId,
) -> Result<(), String> {
    let root = if document == graphql::ADD_SUB_ISSUE {
        "addSubIssue"
    } else {
        "removeSubIssue"
    };
    let response = graphql_variables(
        token,
        document,
        "live project membership change",
        json!({"input":{"issueId":parent.0,"subIssueId":child.0}}),
    )
    .await?;
    if response
        .pointer(&format!("/data/{root}/subIssue/id"))
        .and_then(Value::as_str)
        != Some(child.0.as_str())
    {
        return Err(format!(
            "GitHub did not confirm {root} of {} under {}",
            child.0, parent.0
        ));
    }
    Ok(())
}

/// Write `value` into the board's origin text field on the issue `issue_id`'s item, the way a
/// person editing that field on the board would.
async fn rewrite_origin_field(
    token: &str,
    board: &str,
    issue_id: &str,
    value: &str,
) -> Result<(), String> {
    let field_id = writable_fields(token, board)
        .await?
        .into_iter()
        .find(|field| field.get("name").and_then(Value::as_str) == Some(ORIGIN_FIELD))
        .and_then(|field| field.get("id").and_then(Value::as_str).map(str::to_owned))
        .ok_or_else(|| "the live board holds no origin field to rewrite".to_owned())?;
    let items = graphql_variables(
        token,
        "query LiveBoardItem($id:ID!){node(id:$id){... on Issue{projectItems(first:20){nodes{id project{id}}}}}}",
        "live board item lookup",
        json!({"id":issue_id}),
    )
    .await?;
    let item_id = items
        .pointer("/data/node/projectItems/nodes")
        .and_then(Value::as_array)
        .and_then(|nodes| {
            nodes
                .iter()
                .find(|node| node.pointer("/project/id").and_then(Value::as_str) == Some(board))
        })
        .and_then(|node| node.get("id").and_then(Value::as_str))
        .ok_or_else(|| format!("issue {issue_id} has no item on the live board"))?
        .to_owned();
    let response = graphql_variables(
        token,
        "mutation($input:UpdateProjectV2ItemFieldValueInput!){updateProjectV2ItemFieldValue(input:$input){projectV2Item{id}}}",
        "live board text field write",
        json!({"input":{"projectId":board,"itemId":item_id,"fieldId":field_id,"value":{"text":value}}}),
    )
    .await?;
    if response
        .pointer("/data/updateProjectV2ItemFieldValue/projectV2Item/id")
        .and_then(Value::as_str)
        != Some(item_id.as_str())
    {
        return Err(format!(
            "GitHub did not confirm writing the origin field of {issue_id}"
        ));
    }
    Ok(())
}

/// Every label of the repository `matches` names, walked to exhaustion.
async fn listed_labels(
    token: &str,
    repository: &str,
    matches: &dyn Fn(&str) -> bool,
) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for number in 1..=50 {
        let listed = rest(
            token,
            Method::Get,
            "/repos/{owner}/{repo}/labels",
            &repository_parameters(repository),
            &format!("?per_page=100&page={number}"),
            None,
            "live label lookup",
        )
        .await?;
        let nodes = listed
            .as_array()
            .ok_or_else(|| "live label lookup did not return a list of labels".to_owned())?;
        names.extend(
            nodes
                .iter()
                .filter_map(|node| node.get("name").and_then(Value::as_str))
                .filter(|name| matches(name))
                .map(str::to_owned),
        );
        if nodes.len() < 100 {
            break;
        }
    }
    Ok(names)
}

async fn remove_artifact_labels(
    token: &str,
    repository: &str,
    matches: &dyn Fn(&str) -> bool,
) -> Result<(), String> {
    let names = listed_labels(token, repository, matches).await?;
    let mut refused = Vec::new();
    for name in &names {
        // Safe unescaped: `matches` accepts only the grammar `LABEL_PREFIX` documents.
        let mut parameters = repository_parameters(repository);
        parameters.push(("name", name));
        if let Err(problem) = rest(
            token,
            Method::Delete,
            "/repos/{owner}/{repo}/labels/{name}",
            &parameters,
            "",
            None,
            "live label cleanup",
        )
        .await
        {
            refused.push(problem);
        }
    }
    // The repository decides, for the reason the board does one function up: a label
    // another deleter took between this listing and this delete is refused by GitHub, and
    // that refusal is the outcome the delete was asking for. So what is asked at the end is
    // whether any is still there, not whether every call was answered.
    if refused.is_empty() {
        return Ok(());
    }
    let left = listed_labels(token, repository, matches).await?;
    if left.is_empty() {
        return Ok(());
    }
    Err(format!(
        "live label cleanup left labels: {}; GitHub refused: {}",
        left.join(", "),
        refused.join("; ")
    ))
}

/// Everything one run of this lane created, removed whether its journey passed or failed.
///
/// Three stores, because a run writes to three: the board holds its items, the repository
/// holds the issues behind them and the label they filter by, and the board's own field
/// set holds the origin field the write path needs. Every one of them is swept, and every
/// failure is reported rather than the first, because residue left in one is residue the
/// next run has to heal.
///
/// **Scoped to this process and nothing wider** — by its whole stamp, which [`Own`] records
/// as each title and label is named. This is what leaves a concurrent session's in-flight
/// items where they are, a second process of the same CI attempt's included; what recovers an
/// *interrupted* run's is [`sweep_orphans`] for a machine stamp and the scheduled janitor for
/// a CI one, each a different decision made on a different piece of evidence.
///
/// # The origin field, which this scoping does not reach
///
/// `onetaskgraph.origin` is the board's, not this run's: a session that finds it absent
/// creates it and removes it again here, and a session that found it there reuses it and
/// leaves it. Two sessions on one board can therefore have the first delete the field the
/// second is still writing through. Nothing here fixes that — the fix belongs to the
/// field's own lifecycle — and it is stated so that it is a known bound rather than a
/// surprise. It is not a bound this lane's exclusivity used to cover either: the hosted
/// check runs on more than one runner and a seat file on one machine says nothing about
/// another, so two credentialed runs have always been able to meet here.
pub async fn remove_live_state(
    token: &str,
    project_id: &str,
    repository: &str,
    own: &Own,
    remove_origin_field: bool,
) -> Result<(), String> {
    let item_result = remove_live_artifacts(token, project_id, &|title| {
        own.title_carries_issued_stamp(title)
    })
    .await;
    let label_result = remove_artifact_labels(token, repository, &|name| {
        own.label_carries_issued_stamp(name)
    })
    .await;
    let field_result = if remove_origin_field {
        remove_live_origin_field(token, project_id).await
    } else {
        Ok(())
    };
    let problems = [item_result, label_result, field_result]
        .into_iter()
        .filter_map(Result::err)
        .collect::<Vec<_>>();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("; additionally, "))
    }
}

/// What an *interrupted* earlier run left behind, and nothing a live run owns.
///
/// A process killed between its writes and its cleanup never reaches [`remove_live_state`],
/// so its items, its issues and its label stay on somebody's real board. Recovering them is
/// what this is for, and the whole difficulty is telling them from the artifacts of a run
/// that is still going.
///
/// `sweep` is that decision and it is not this lane's: `onetaskgraph_live::artifact` holds
/// it, both hosted lanes derive from it, and what authorises a removal is positive evidence
/// that no live run owns the artifact — the registration lock of the run that wrote it,
/// released by the kernel when that process ended. An artifact of a run that is still going
/// is never taken, whatever its age, and neither is one whose machine this sweep cannot ask.
/// A CI-stamped artifact is never taken here at all — the machine reader refuses that form —
/// because no lock on a hosted runner outlives it; the scheduled janitor removes those once
/// GitHub reports the run that wrote them `completed`.
///
/// **It runs after the journey rather than before it, and that ordering is the point.**
/// A sweep at startup was what deleted a concurrent session's in-flight board items, and
/// there is nothing a start can do that an end cannot: teardown already runs whether the
/// journey passed or failed, and an orphan an hour old will still be an orphan then.
pub async fn sweep_orphans(
    token: &str,
    project_id: &str,
    repository: &str,
    sweep: &Sweep,
) -> Result<(), String> {
    let item_result =
        remove_live_artifacts(token, project_id, &|title| is_orphan_title(sweep, title)).await;
    let label_result =
        remove_artifact_labels(token, repository, &|name| is_orphan_label(sweep, name)).await;
    let problems = [item_result, label_result]
        .into_iter()
        .filter_map(Result::err)
        .collect::<Vec<_>>();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("; additionally, "))
    }
}

/// The lane's board pre-flight: reads the nominated board's node id, removing first any
/// board field a finished CI run left, so the board is judged as the board.
///
/// The board's measurement — how many items and fields
/// it holds — is judged against the registered workload, and **a field a finished CI run left
/// is not the board's**: [`clear_finished_runs_fields`] removes each one first, by the
/// janitor's own ownership rule, and the count judged is the board's without them. A field
/// whose run is still going, or whose run cannot be read, is neither removed nor left out, so
/// a board holding one is refused exactly as before.
pub async fn preflight_board(
    token: &str,
    owner: &str,
    project_number: u32,
    repository: &str,
) -> Result<String, String> {
    let response = graphql_variables(
        token,
        BOARD_WORKLOAD_DOCUMENT,
        "nominated board lookup",
        json!({"owner":owner,"number":project_number}),
    )
    .await?;
    let board = response.pointer("/data/repositoryOwner/projectV2");
    let project_id = board
        .and_then(|board| board.get("id"))
        .and_then(Value::as_str)
        .ok_or_else(|| {
            format!(
                "GH_PROJECTS_OWNER={owner} with GH_PROJECTS_NUMBER={project_number} names no \
                 project this credential can see"
            )
        })?;
    // The id goes into every later request, so it is held to what the janitor admits of one.
    if project_id.is_empty() || project_id.chars().any(char::is_control) {
        return Err(format!(
            "the nominated board answered an unusable id: {project_id:?}"
        ));
    }
    let project_id = project_id.to_owned();
    // The whole measurement is read before anything is removed, so a board that cannot be
    // judged is refused with nothing written.
    // A board answering no fields at all is one whose field count was not reported, and
    // says so in the words the workload's own refusal uses.
    let fields = board
        .and_then(|board| board.get("fields"))
        .ok_or("initial board field count was not reported")?;
    let field_total = fields
        .get("totalCount")
        .and_then(Value::as_u64)
        .ok_or("initial board field count was not reported")?;
    let item_total = board
        .and_then(|board| board.pointer("/items/totalCount"))
        .and_then(Value::as_u64)
        .ok_or("initial board item count was not reported")?;
    let removed_fields = clear_finished_runs_fields(token, fields).await?;
    // Items are listed only when they are what would refuse the board: within the registered
    // workload a finished run's items cost the journey nothing, and listing them every
    // session would cost every session a walk of the board.
    let removed_items =
        if item_total > onetaskgraph_github_live::quota::reference_workload().initial_items {
            clear_finished_runs_items(token, &project_id, repository).await?
        } else {
            0
        };
    quota::observe_initial_board(
        Some(item_total.saturating_sub(removed_items)),
        Some(field_total.saturating_sub(removed_fields)),
    )?;
    Ok(project_id)
}

/// Whether the Actions run a CI stamp names reads `completed`, read from GitHub now — or why
/// nothing shows that it does: a run still going, a read that failed, or a status
/// [`RunStatus`] does not declare. The janitor's ownership rule, the lane's one spelling of it.
async fn owning_run_completed(token: &str, run: u64) -> Result<(), String> {
    let (owner, repo) = CORE_REPOSITORY
        .split_once('/')
        .expect("the core repository is spelled owner/name");
    let run_id = run.to_string();
    let read = rest(
        token,
        Method::Get,
        "/repos/{owner}/{repo}/actions/runs/{run_id}",
        &[("owner", owner), ("repo", repo), ("run_id", &run_id)],
        "",
        None,
        "residue owner run read",
    )
    .await;
    match (&read, read.as_ref().ok().and_then(RunStatus::read)) {
        (_, Some(RunStatus::Completed)) => Ok(()),
        (_, Some(status)) => Err(format!("reads {}", status.spelling())),
        (Err(error), None) => Err(format!("could not be read ({error})")),
        (Ok(value), None) => Err(format!("answered no status this lane knows ({value})")),
    }
}

/// A board item the pre-flight may remove: its id, the issue behind it, and its title.
struct ResidueItem {
    item: String,
    issue: String,
    title: String,
}

/// Every CI-stamped issue on the board in `repository`, the one this lane writes its issues
/// to, walked to exhaustion; any other item — a draft, a pull request, an issue of another
/// repository, whatever its title says — is nobody's residue to read.
async fn ci_stamped_issues(
    token: &str,
    project_id: &str,
    repository: &str,
) -> Result<Vec<(u64, ResidueItem)>, String> {
    let mut after = Value::Null;
    let mut found = Vec::new();
    for _ in 0..100 {
        let response = graphql_variables(
            token,
            RESIDUE_ITEMS_DOCUMENT,
            "residue item lookup",
            json!({"id":project_id,"after":after}),
        )
        .await?;
        let connection = response
            .pointer("/data/node/items")
            .ok_or("residue item lookup returned no items connection")?;
        for node in connection
            .get("nodes")
            .and_then(Value::as_array)
            .ok_or("residue item lookup nodes is not an array")?
        {
            // As the janitor reads a page: `null` content is an item this credential cannot
            // see, which is nobody's residue to read; a missing field is a page that did not
            // answer the query, and refuses.
            let content = node.get("content").ok_or_else(|| {
                format!("residue item lookup answered an item without content: {node}")
            })?;
            if content.is_null() {
                continue;
            }
            let kind = content
                .get("__typename")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    format!("residue item lookup answered content without its type: {node}")
                })?;
            if kind != "Issue" {
                continue;
            }
            let owner = content
                .pointer("/repository/nameWithOwner")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    format!("residue item lookup answered an issue without its repository: {node}")
                })?;
            if owner != repository {
                continue;
            }
            let Some(run) = content
                .get("title")
                .and_then(Value::as_str)
                .and_then(artifact_stamp)
                .and_then(CiStamp::read)
                .map(|stamp| stamp.run().run_id())
            else {
                continue;
            };
            // Both ids go into removals, so each is held to what the janitor admits of one.
            let usable = |value: Option<&Value>| {
                value
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty() && !id.chars().any(char::is_control))
                    .map(str::to_owned)
            };
            let (Some(item), Some(issue)) = (usable(node.get("id")), usable(content.get("id")))
            else {
                return Err(format!(
                    "the board answered a stamped issue without usable ids: {node}"
                ));
            };
            found.push((
                run,
                ResidueItem {
                    item,
                    issue,
                    title: content["title"].as_str().unwrap_or_default().to_owned(),
                },
            ));
        }
        // Only an explicit answer ends the walk: a list that may be incomplete authorises nothing.
        match connection
            .pointer("/pageInfo/hasNextPage")
            .and_then(Value::as_bool)
        {
            Some(false) => return Ok(found),
            Some(true) => {}
            None => return Err("residue item lookup did not say whether it was complete".into()),
        }
        let next = connection
            .pointer("/pageInfo/endCursor")
            .and_then(Value::as_str)
            .filter(|next| !next.is_empty() && after.as_str() != Some(next))
            .ok_or("residue item lookup has no advancing cursor")?;
        after = Value::String(next.to_owned());
    }
    Err("residue item lookup did not end within 100 pages".to_owned())
}

/// Removes every board item a CI stamp names whose run reads `completed` — and the issue
/// behind it — and says which; answers how many items it removed.
///
/// The same rule as [`clear_finished_runs_fields`], over the janitor's candidates: an issue in
/// the repository this lane writes to, whose title carries a CI stamp. Each is taken off the
/// board and then deleted, as the lane's own cleanup takes its artifacts. An item whose run is
/// still going or cannot be read is left on the board, said to be kept, and counted.
///
/// # Errors
///
/// The board could not be listed, or GitHub refused or did not confirm a removal.
pub async fn clear_finished_runs_items(
    token: &str,
    project_id: &str,
    repository: &str,
) -> Result<u64, String> {
    let mut stamped: BTreeMap<u64, Vec<ResidueItem>> = BTreeMap::new();
    for (run, item) in ci_stamped_issues(token, project_id, repository).await? {
        stamped.entry(run).or_default().push(item);
    }
    let mut removed = 0;
    for (run, items) in stamped {
        if let Err(why) = owning_run_completed(token, run).await {
            for item in items {
                say(&format!(
                    "board pre-flight kept item {}: run {run} {why}, so nothing shows it is \
                     residue, and it is counted",
                    item.title
                ));
            }
            continue;
        }
        for item in items {
            let answer = graphql_variables(
                token,
                "mutation($input:DeleteProjectV2ItemInput!){deleteProjectV2Item(input:$input){deletedItemId}}",
                "residue item removal",
                json!({"input":{"projectId":project_id,"itemId":item.item}}),
            )
            .await?;
            if answer
                .pointer("/data/deleteProjectV2Item/deletedItemId")
                .and_then(Value::as_str)
                != Some(item.item.as_str())
            {
                return Err(format!(
                    "residue item removal: GitHub did not confirm removing {}: {answer}",
                    item.title
                ));
            }
            delete_issue(token, &item.issue).await?;
            removed += 1;
            say(&format!(
                "board pre-flight removed item {} and its issue: residue of run {run}, which \
                 reads completed, so it is not counted",
                item.title
            ));
        }
    }
    Ok(removed)
}

/// Removes every board field a CI stamp names whose run reads `completed`, and says which.
///
/// The janitor's rule, applied before the lane measures the board: the stamp's run is read
/// from GitHub (`GET /repos/{owner}/{repo}/actions/runs/{run_id}` of [`CORE_REPOSITORY`],
/// which a cancelled run answers `completed` exactly as a succeeded or a failed one does), and
/// only a completed run's field goes. One still going — this run's earlier attempt included,
/// since a re-run reads in progress — or one whose read fails or says something
/// [`RunStatus`] does not declare, keeps its field and is said to. A machine-stamped field is
/// its machine's lock sweep's and is never read here. Answers how many fields it removed.
///
/// # Errors
///
/// The field list did not answer what the measurement selected, or GitHub refused or did not
/// confirm a removal.
pub async fn clear_finished_runs_fields(token: &str, fields: &Value) -> Result<u64, String> {
    if fields
        .pointer("/pageInfo/hasNextPage")
        .and_then(Value::as_bool)
        != Some(false)
    {
        return Err(
            "the board's fields did not come back on one page, so a field a finished run \
             left cannot be told from the board's own"
                .to_owned(),
        );
    }
    let nodes = fields
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or("the board's field names were not reported")?;
    let mut stamped: BTreeMap<u64, Vec<(&str, &str)>> = BTreeMap::new();
    for node in nodes {
        // A field of a kind neither fragment selects answers `{}`, and the lane makes none.
        if node.as_object().is_some_and(serde_json::Map::is_empty) {
            continue;
        }
        // The id goes into a removal, so it is held to what the janitor admits of one.
        let (Some(id), Some(name)) = (
            node.get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty() && !id.chars().any(char::is_control)),
            node.get("name").and_then(Value::as_str),
        ) else {
            return Err(format!(
                "the board answered a field without a usable id and a name: {node}"
            ));
        };
        if let Some(stamp) = fielded_stamp(name).and_then(CiStamp::read) {
            stamped
                .entry(stamp.run().run_id())
                .or_default()
                .push((id, name));
        }
    }
    let mut removed = 0;
    for (run, fields) in stamped {
        if let Err(why) = owning_run_completed(token, run).await {
            for (_, name) in fields {
                say(&format!(
                    "board pre-flight kept field {name}: run {run} {why}, so nothing shows it \
                     is residue, and it is counted"
                ));
            }
            continue;
        }
        for (id, name) in fields {
            delete_board_field(token, id, "residue field removal").await?;
            removed += 1;
            say(&format!(
                "board pre-flight removed field {name}: residue of run {run}, which reads \
                 completed, so it is not counted"
            ));
        }
    }
    Ok(removed)
}

/// Removes one board field, refusing unless GitHub's answer names that field.
async fn delete_board_field(token: &str, field: &str, what: &str) -> Result<(), String> {
    let answer = graphql_variables(
        token,
        DELETE_FIELD_DOCUMENT,
        what,
        json!({"input": {"fieldId": field}}),
    )
    .await?;
    if answer
        .pointer("/data/deleteProjectV2Field/projectV2Field/id")
        .and_then(Value::as_str)
        == Some(field)
    {
        Ok(())
    } else {
        Err(format!(
            "{what}: GitHub did not confirm removing field {field}: {answer}"
        ))
    }
}

fn named_type(value: &Value) -> Option<&str> {
    value
        .get("name")
        .and_then(Value::as_str)
        .or_else(|| value.get("ofType").and_then(named_type))
}

fn type_signature(value: &Value) -> Option<String> {
    match value.get("kind").and_then(Value::as_str)? {
        "NON_NULL" => Some(format!("{}!", type_signature(value.get("ofType")?)?)),
        "LIST" => Some(format!("[{}]", type_signature(value.get("ofType")?)?)),
        _ => value.get("name").and_then(Value::as_str).map(str::to_owned),
    }
}

/// Every mutation this source sends, with the input and payload type GitHub gives it.
///
/// A `const` rather than a literal inside the check, because it is the whole of what this
/// journey believes GitHub's mutation surface to be: the credentialed drive holds GitHub to
/// it, and the fixture drive answers introspection *from* it, so the stand-in cannot answer
/// a contract the real check is not making.
pub const MUTATION_CONTRACT: [(&str, &str, &str); 19] = [
    ("createIssue", "CreateIssueInput", "CreateIssuePayload"),
    (
        "addProjectV2ItemById",
        "AddProjectV2ItemByIdInput",
        "AddProjectV2ItemByIdPayload",
    ),
    ("addSubIssue", "AddSubIssueInput", "AddSubIssuePayload"),
    (
        "removeSubIssue",
        "RemoveSubIssueInput",
        "RemoveSubIssuePayload",
    ),
    ("addBlockedBy", "AddBlockedByInput", "AddBlockedByPayload"),
    (
        "removeBlockedBy",
        "RemoveBlockedByInput",
        "RemoveBlockedByPayload",
    ),
    (
        "deleteProjectV2Item",
        "DeleteProjectV2ItemInput",
        "DeleteProjectV2ItemPayload",
    ),
    ("deleteIssue", "DeleteIssueInput", "DeleteIssuePayload"),
    (
        "createProjectV2Field",
        "CreateProjectV2FieldInput",
        "CreateProjectV2FieldPayload",
    ),
    (
        "deleteProjectV2Field",
        "DeleteProjectV2FieldInput",
        "DeleteProjectV2FieldPayload",
    ),
    ("updateIssue", "UpdateIssueInput", "UpdateIssuePayload"),
    (
        "updateProjectV2DraftIssue",
        "UpdateProjectV2DraftIssueInput",
        "UpdateProjectV2DraftIssuePayload",
    ),
    (
        "updateProjectV2ItemFieldValue",
        "UpdateProjectV2ItemFieldValueInput",
        "UpdateProjectV2ItemFieldValuePayload",
    ),
    ("addComment", "AddCommentInput", "AddCommentPayload"),
    (
        "updateIssueComment",
        "UpdateIssueCommentInput",
        "UpdateIssueCommentPayload",
    ),
    (
        "deleteIssueComment",
        "DeleteIssueCommentInput",
        "DeleteIssueCommentPayload",
    ),
    // A session's own board: the copy it works on, its deletion, and the template's drafts.
    (
        "copyProjectV2",
        "CopyProjectV2Input",
        "CopyProjectV2Payload",
    ),
    (
        "deleteProjectV2",
        "DeleteProjectV2Input",
        "DeleteProjectV2Payload",
    ),
    (
        "addProjectV2DraftIssue",
        "AddProjectV2DraftIssueInput",
        "AddProjectV2DraftIssuePayload",
    ),
];

/// Every input and payload type those mutations reach, and the one board type a write reads
/// to tell its fields apart, with the fields each must carry — the whole of the type contract
/// the introspection holds GitHub to.
///
/// The `bool` is whether the type is an input — GitHub spells an input type's members
/// `inputFields` and an output type's `fields`, and asking for the wrong one answers null.
pub const CONTRACT_TYPES: [(&str, bool, &[&str]); 42] = [
    ("CreateIssueInput", true, &["repositoryId", "title", "body"]),
    (
        "AddProjectV2ItemByIdInput",
        true,
        &["projectId", "contentId"],
    ),
    ("AddSubIssueInput", true, &["issueId", "subIssueId"]),
    ("RemoveSubIssueInput", true, &["issueId", "subIssueId"]),
    (
        "UpdateProjectV2DraftIssueInput",
        true,
        &["draftIssueId", "title", "body"],
    ),
    (
        "UpdateIssueInput",
        true,
        &["id", "title", "body", "stateInput"],
    ),
    ("IssueStateUpdateInput", true, &["value", "stateReason"]),
    (
        "UpdateProjectV2ItemFieldValueInput",
        true,
        &["projectId", "itemId", "fieldId", "value"],
    ),
    (
        "ProjectV2FieldValue",
        true,
        &["text", "singleSelectOptionId"],
    ),
    ("AddBlockedByInput", true, &["issueId", "blockingIssueId"]),
    (
        "RemoveBlockedByInput",
        true,
        &["issueId", "blockingIssueId"],
    ),
    ("DeleteProjectV2ItemInput", true, &["projectId", "itemId"]),
    ("DeleteIssueInput", true, &["issueId"]),
    (
        "CreateProjectV2FieldInput",
        true,
        &["projectId", "dataType", "name"],
    ),
    ("DeleteProjectV2FieldInput", true, &["fieldId"]),
    ("AddCommentInput", true, &["subjectId", "body"]),
    ("UpdateIssueCommentInput", true, &["id", "body"]),
    ("DeleteIssueCommentInput", true, &["id"]),
    ("CreateIssuePayload", false, &["issue"]),
    ("AddProjectV2ItemByIdPayload", false, &["item"]),
    ("AddSubIssuePayload", false, &["issue", "subIssue"]),
    ("RemoveSubIssuePayload", false, &["issue", "subIssue"]),
    ("UpdateProjectV2DraftIssuePayload", false, &["draftIssue"]),
    ("UpdateIssuePayload", false, &["issue"]),
    (
        "UpdateProjectV2ItemFieldValuePayload",
        false,
        &["projectV2Item"],
    ),
    ("AddBlockedByPayload", false, &["issue", "blockingIssue"]),
    ("RemoveBlockedByPayload", false, &["issue", "blockingIssue"]),
    ("DeleteProjectV2ItemPayload", false, &["deletedItemId"]),
    ("DeleteIssuePayload", false, &["repository"]),
    ("CreateProjectV2FieldPayload", false, &["projectV2Field"]),
    ("DeleteProjectV2FieldPayload", false, &["projectV2Field"]),
    ("AddCommentPayload", false, &["commentEdge", "subject"]),
    ("UpdateIssueCommentPayload", false, &["issueComment"]),
    ("DeleteIssueCommentPayload", false, &["clientMutationId"]),
    // Not a mutation type, but what a write reads to tell a text field a projected metadata
    // value can be written to from a number or date field of the same GraphQL type, and what
    // `sources fields` reads to report a conflict — so GitHub is held to it here too.
    ("ProjectV2Field", false, &["id", "name", "dataType"]),
    (
        "CopyProjectV2Input",
        true,
        &["projectId", "ownerId", "title", "includeDraftIssues"],
    ),
    ("DeleteProjectV2Input", true, &["projectId"]),
    ("AddProjectV2DraftIssueInput", true, &["projectId", "title"]),
    ("CopyProjectV2Payload", false, &["projectV2"]),
    ("DeleteProjectV2Payload", false, &["projectV2"]),
    ("AddProjectV2DraftIssuePayload", false, &["projectItem"]),
    // What the janitor's listing of a session's leftover board copies answers in.
    (
        "ProjectV2Connection",
        false,
        &["nodes", "pageInfo", "totalCount"],
    ),
];

/// Every enum a read or a write names a member of, with the members it names.
///
/// `ProjectV2FieldType.TEXT` is what tells a board text field a projected metadata value can be
/// written to, so GitHub is held to that member as the input and payload types above are held
/// to theirs. `IssueTimelineItemsItemType`'s members are the relationship events every read
/// counts for a task's change token, so GitHub is held to every one: a member it renamed or
/// dropped would leave a count that never moves. Both are asked in the first introspection
/// document beside its types, so they cost no request of their own.
pub const CONTRACT_ENUMS: [(&str, &[&str]); 2] = [
    ("ProjectV2FieldType", &["TEXT"]),
    (
        "IssueTimelineItemsItemType",
        &[
            "BLOCKED_BY_ADDED_EVENT",
            "BLOCKED_BY_REMOVED_EVENT",
            "BLOCKING_ADDED_EVENT",
            "BLOCKING_REMOVED_EVENT",
            "PARENT_ISSUE_ADDED_EVENT",
            "PARENT_ISSUE_REMOVED_EVENT",
        ],
    ),
];

/// How many times one document may select a given introspection field.
///
/// GitHub's own number, stated in its refusal of a document that went over — `__Type.fields
/// (14), __Type.inputFields (15)`, `INTROSPECTION_LIMIT_EXCEEDED`, and no data at all. The
/// cap reaches the member selections and not the roots: that refusal counted twenty-nine
/// `__type` roots without objecting to them.
///
/// **GitHub owns it and GitHub's own refusal is the drift gate.** Nothing offline can
/// observe the cap, so there is no artifact to pin it against; what there is instead is
/// [`verify_contract_schema`] running against the real API on every credentialed run, where
/// a cap GitHub lowers refuses these documents and states the new number. Drift the other
/// way costs a few requests that were never wrong. This is the one spelling of it — the
/// offline guard in `tests/plugin.rs` reads this constant rather than the number.
// llmlint: ignore[contracts_have_one_source_or_a_drift_gate] The rule asks for a gate on drift in both directions and GitHub publishes no readable form of this cap — no schema field, no header, no documented figure — only the refusal it answers a document over the cap with. So a lowered cap is caught, by that refusal, in the required check; a raised one is unobservable except by deliberately sending a document over the current cap to see whether it is now accepted, which spends a request of a shared budget every run to learn something that changes nothing, because being under a raised cap is conservative rather than wrong.
pub const INTROSPECTION_FIELD_LIMIT: usize = 2;

/// The mutation contract and the draft membership read, in as few documents as the cap allows.
///
/// **Batched rather than one request per type, and the reason is what a session costs.**
/// GitHub allows any number of aliased root fields on one query, and `__type` is not a
/// connection, so a document here adds nothing to the node count. Thirty-four mutation
/// types, the `Mutation` root and `DraftIssue` — eighteen `inputFields` selections and
/// eighteen `fields` ones — become nine documents instead of thirty-six requests.
/// Nothing is narrowed: every name, input, payload, member and type signature the checks
/// below hold GitHub to is still asked for, and [`verify_contract_schema`] answers from all nine as
/// though they were one.
///
/// The alias is the type's own name, which is already a GraphQL identifier, so the answer is
/// keyed by the thing it describes — and each document carries its own aliases alone, which
/// is what lets the answers merge without colliding.
#[must_use]
pub fn contract_schema_documents() -> Vec<String> {
    let mut selected_fields = vec![
        String::from(
            "Mutation:__type(name:\"Mutation\"){fields{name type{name ofType{name}}args{name \
         type{name ofType{name}}}}}",
        ),
        String::from(
            "DraftIssue:__type(name:\"DraftIssue\"){fields{name type{kind name \
         ofType{kind name ofType{kind name}}}args{name type{kind name \
         ofType{kind name ofType{kind name}}}}}}",
        ),
        // A copy's owner id, and the listing — with its arguments — the janitor finds a
        // session's leftover board copies by.
        String::from(
            "User:__type(name:\"User\"){fields{name type{kind name \
         ofType{kind name ofType{kind name}}}args{name type{kind name \
         ofType{kind name ofType{kind name}}}}}}",
        ),
    ];
    let mut selected_input_fields = Vec::new();
    for (type_name, input, _) in CONTRACT_TYPES {
        let selection = if input { "inputFields" } else { "fields" };
        let selected = format!(
            "{type_name}:__type(name:\"{type_name}\"){{{selection}{{name type{{kind name \
             ofType{{kind name ofType{{kind name}}}}}}}}}}"
        );
        if input {
            selected_input_fields.push(selected);
        } else {
            selected_fields.push(selected);
        }
    }
    let mut selected_fields = selected_fields.into_iter();
    let mut selected_input_fields = selected_input_fields.into_iter();
    let mut documents = Vec::new();
    loop {
        let roots = selected_input_fields
            .by_ref()
            .take(INTROSPECTION_FIELD_LIMIT)
            .chain(selected_fields.by_ref().take(INTROSPECTION_FIELD_LIMIT))
            .collect::<Vec<_>>();
        if roots.is_empty() {
            return documents;
        }
        let mut roots = roots.concat();
        if documents.is_empty() {
            for (enum_name, _) in CONTRACT_ENUMS {
                roots.push_str(&format!(
                    "{enum_name}:__type(name:\"{enum_name}\"){{enumValues{{name}}}}"
                ));
            }
        }
        documents.push(format!("query MutationContract{{{roots}}}"));
    }
}

/// `after_the_first_call` runs once the first introspection document has been answered or
/// refused and before its result is acted on. That first document is the session's first
/// real call, and this is where `budget::recheck` reads its headers: a session the account
/// cannot afford is declined there, on that one call, rather than reported here as a schema
/// that drifted because GitHub refused to answer it.
async fn verify_contract_schema<Recheck: std::future::Future<Output = ()>>(
    token: &str,
    after_the_first_call: impl FnOnce() -> Recheck,
) -> Result<(), String> {
    let mut answered = serde_json::Map::new();
    let mut after_the_first_call = Some(after_the_first_call);
    for document in contract_schema_documents() {
        let response = graphql(token, &document, "contract schema introspection").await;
        if let Some(recheck) = after_the_first_call.take() {
            recheck().await;
        }
        let response = response?;
        let data = response
            .pointer("/data")
            .and_then(Value::as_object)
            .ok_or_else(|| "contract schema introspection returned no data".to_owned())?;
        for (alias, members) in data {
            answered.insert(alias.clone(), members.clone());
        }
    }
    let response = Value::Object(serde_json::Map::from_iter([(
        "data".to_owned(),
        Value::Object(answered),
    )]));
    let fields = response
        .pointer("/data/Mutation/fields")
        .and_then(Value::as_array)
        .ok_or_else(|| "mutation contract introspection returned no fields".to_owned())?;
    let draft_fields = response
        .pointer("/data/DraftIssue/fields")
        .and_then(Value::as_array)
        .ok_or_else(|| "GitHub schema has no DraftIssue fields".to_owned())?;
    let memberships = draft_fields
        .iter()
        .find(|field| field.get("name").and_then(Value::as_str) == Some("projectV2Items"))
        .ok_or_else(|| "GitHub DraftIssue has no projectV2Items field".to_owned())?;
    if memberships.get("type").and_then(type_signature).as_deref()
        != Some("ProjectV2ItemConnection!")
    {
        return Err("GitHub DraftIssue.projectV2Items changed its return type".to_owned());
    }
    for (name, expected) in [("first", "Int"), ("after", "String")] {
        let actual = memberships
            .get("args")
            .and_then(Value::as_array)
            .and_then(|args| {
                args.iter()
                    .find(|arg| arg.get("name").and_then(Value::as_str) == Some(name))
            })
            .and_then(|arg| arg.get("type"))
            .and_then(type_signature);
        if actual.as_deref() != Some(expected) {
            return Err(format!(
                "GitHub DraftIssue.projectV2Items({name}:) changed: expected {expected}, got {actual:?}"
            ));
        }
    }
    let user_fields = response
        .pointer("/data/User/fields")
        .and_then(Value::as_array)
        .ok_or_else(|| "GitHub schema has no User fields".to_owned())?;
    let user_field = |name: &str| {
        user_fields
            .iter()
            .find(|field| field.get("name").and_then(Value::as_str) == Some(name))
            .ok_or_else(|| format!("GitHub User has no {name} field"))
    };
    if user_field("id")?
        .get("type")
        .and_then(type_signature)
        .as_deref()
        != Some("ID!")
    {
        return Err("GitHub User.id changed its type".to_owned());
    }
    let boards = user_field("projectsV2")?;
    if boards.get("type").and_then(type_signature).as_deref() != Some("ProjectV2Connection!") {
        return Err("GitHub User.projectsV2 changed its return type".to_owned());
    }
    for (name, expected) in [("after", "String"), ("first", "Int"), ("query", "String")] {
        let actual = boards
            .get("args")
            .and_then(Value::as_array)
            .and_then(|args| {
                args.iter()
                    .find(|arg| arg.get("name").and_then(Value::as_str) == Some(name))
            })
            .and_then(|arg| arg.get("type"))
            .and_then(type_signature);
        if actual.as_deref() != Some(expected) {
            return Err(format!(
                "GitHub User.projectsV2({name}:) changed: expected {expected}, got {actual:?}"
            ));
        }
    }
    for (field_name, input_name, payload_name) in MUTATION_CONTRACT {
        let field = fields
            .iter()
            .find(|field| field.get("name").and_then(Value::as_str) == Some(field_name))
            .ok_or_else(|| format!("GitHub mutation schema has no {field_name} field"))?;
        let input = field
            .get("args")
            .and_then(Value::as_array)
            .and_then(|args| {
                args.iter()
                    .find(|argument| argument.get("name").and_then(Value::as_str) == Some("input"))
            })
            .and_then(|argument| argument.get("type"))
            .and_then(named_type);
        if input != Some(input_name) {
            return Err(format!(
                "GitHub mutation {field_name} input changed: expected {input_name}, got {input:?}"
            ));
        }
        let payload = field.get("type").and_then(named_type);
        if payload != Some(payload_name) {
            return Err(format!(
                "GitHub mutation {field_name} payload changed: expected {payload_name}, got {payload:?}"
            ));
        }
    }
    for (enum_name, members) in CONTRACT_ENUMS {
        let values = response
            .pointer(&format!("/data/{enum_name}/enumValues"))
            .and_then(Value::as_array)
            .ok_or_else(|| format!("GitHub schema has no {enum_name} enum values"))?;
        for member in members {
            if !values
                .iter()
                .any(|value| value.get("name").and_then(Value::as_str) == Some(member))
            {
                return Err(format!("GitHub enum {enum_name} has no {member} member"));
            }
        }
    }
    for (type_name, input, expected_fields) in CONTRACT_TYPES {
        let selection = if input { "inputFields" } else { "fields" };
        let fields = response
            .pointer(&format!("/data/{type_name}/{selection}"))
            .and_then(Value::as_array)
            .ok_or_else(|| format!("GitHub mutation schema has no {type_name} {selection}"))?;
        for expected in expected_fields {
            if !fields
                .iter()
                .any(|field| field.get("name").and_then(Value::as_str) == Some(expected))
            {
                return Err(format!(
                    "GitHub mutation type {type_name} has no {expected} field"
                ));
            }
        }
        for (field_name, expected_type) in contract_field_types(type_name) {
            let field = fields
                .iter()
                .find(|field| field.get("name").and_then(Value::as_str) == Some(field_name))
                .ok_or_else(|| {
                    format!("GitHub mutation type {type_name} has no {field_name} field")
                })?;
            let actual = field.get("type").and_then(type_signature);
            if actual.as_deref() != Some(expected_type) {
                return Err(format!(
                    "GitHub mutation type {type_name}.{field_name} changed: expected {expected_type}, got {actual:?}"
                ));
            }
        }
    }
    Ok(())
}

pub fn contract_field_types(type_name: &str) -> &'static [(&'static str, &'static str)] {
    match type_name {
        "CreateIssueInput" => &[
            ("repositoryId", "ID!"),
            ("title", "String!"),
            ("body", "String"),
        ],
        "AddProjectV2ItemByIdInput" => &[("projectId", "ID!"), ("contentId", "ID!")],
        "AddSubIssueInput" => &[("issueId", "ID!"), ("subIssueId", "ID")],
        "RemoveSubIssueInput" => &[("issueId", "ID!"), ("subIssueId", "ID!")],
        "UpdateProjectV2DraftIssueInput" => &[
            ("draftIssueId", "ID!"),
            ("title", "String"),
            ("body", "String"),
        ],
        "UpdateIssueInput" => &[
            ("id", "ID!"),
            ("title", "String"),
            ("body", "String"),
            ("stateInput", "IssueStateUpdateInput"),
        ],
        // The two facts this redesign rests on: an issue's state moves with its title and
        // body in one mutation, and the reason is what tells done from cancelled.
        "IssueStateUpdateInput" => &[
            ("value", "IssueState!"),
            ("stateReason", "IssueClosedStateReason"),
        ],
        "UpdateProjectV2ItemFieldValueInput" => &[
            ("projectId", "ID!"),
            ("itemId", "ID!"),
            ("fieldId", "ID!"),
            ("value", "ProjectV2FieldValue!"),
        ],
        "ProjectV2FieldValue" => &[("text", "String"), ("singleSelectOptionId", "String")],
        "AddBlockedByInput" | "RemoveBlockedByInput" => {
            &[("issueId", "ID!"), ("blockingIssueId", "ID!")]
        }
        "DeleteProjectV2ItemInput" => &[("projectId", "ID!"), ("itemId", "ID!")],
        "DeleteIssueInput" => &[("issueId", "ID!")],
        "CreateProjectV2FieldInput" => &[
            ("projectId", "ID!"),
            ("dataType", "ProjectV2CustomFieldType!"),
            ("name", "String!"),
        ],
        "DeleteProjectV2FieldInput" => &[("fieldId", "ID!")],
        "AddCommentInput" => &[("subjectId", "ID!"), ("body", "String!")],
        "UpdateIssueCommentInput" => &[("id", "ID!"), ("body", "String!")],
        "DeleteIssueCommentInput" => &[("id", "ID!")],
        "AddCommentPayload" => &[("commentEdge", "IssueCommentEdge"), ("subject", "Node")],
        "UpdateIssueCommentPayload" => &[("issueComment", "IssueComment")],
        "DeleteIssueCommentPayload" => &[("clientMutationId", "String")],
        "CreateIssuePayload" | "UpdateIssuePayload" => &[("issue", "Issue")],
        "AddProjectV2ItemByIdPayload" => &[("item", "ProjectV2Item")],
        "AddSubIssuePayload" | "RemoveSubIssuePayload" => {
            &[("issue", "Issue"), ("subIssue", "Issue")]
        }
        "UpdateProjectV2DraftIssuePayload" => &[("draftIssue", "DraftIssue")],
        "UpdateProjectV2ItemFieldValuePayload" => &[("projectV2Item", "ProjectV2Item")],
        "AddBlockedByPayload" | "RemoveBlockedByPayload" => {
            &[("issue", "Issue"), ("blockingIssue", "Issue")]
        }
        "DeleteProjectV2ItemPayload" => &[("deletedItemId", "ID")],
        "DeleteIssuePayload" => &[("repository", "Repository")],
        "CreateProjectV2FieldPayload" | "DeleteProjectV2FieldPayload" => {
            &[("projectV2Field", "ProjectV2FieldConfiguration")]
        }
        "ProjectV2Field" => &[("dataType", "ProjectV2FieldType!")],
        "CopyProjectV2Input" => &[
            ("projectId", "ID!"),
            ("ownerId", "ID!"),
            ("title", "String!"),
            ("includeDraftIssues", "Boolean"),
        ],
        "DeleteProjectV2Input" => &[("projectId", "ID!")],
        "AddProjectV2DraftIssueInput" => &[("projectId", "ID!"), ("title", "String!")],
        "CopyProjectV2Payload" | "DeleteProjectV2Payload" => &[("projectV2", "ProjectV2")],
        "AddProjectV2DraftIssuePayload" => &[("projectItem", "ProjectV2Item")],
        "ProjectV2Connection" => &[("pageInfo", "PageInfo!"), ("totalCount", "Int!")],
        _ => &[],
    }
}

fn page(cursor: Option<onetaskgraph_plugin_api::Cursor>) -> PageRequest {
    PageRequest {
        cursor,
        limit: onetaskgraph_github_live::quota::BOARD_WALK_PAGE_SIZE,
    }
}

/// The one board, repository and naming this run may write under.
struct LiveRun {
    token: String,
    repository: String,
    project_id: String,
    /// What this process writes under and what it has written: every artifact below is named
    /// through it, which is what its own cleanup finds them by — and, for a machine stamp,
    /// what a later run's sweep looks this run up by before deciding anything about them.
    own: Own,
    stamp_micros: u64,
    status_option: String,
}

impl LiveRun {
    /// The title of this run's `offset`-th artifact.
    ///
    /// One stamp per artifact, so every title this run writes is unique and every one of
    /// them reads as this process's own to [`Own::title_carries_issued_stamp`].
    fn title(&self, offset: u64) -> String {
        self.own.title(self.stamp_micros + offset)
    }

    /// The prefix no other item on the board carries, which is what lets the listings
    /// below assert an exact set rather than a containment.
    fn prefix(&self) -> String {
        format!("{ARTIFACT_PREFIX}{}", self.own.writer().stamp_prefix())
    }
}

fn artifact_project(title: &str, status: &Status) -> Project {
    Project {
        version: None,
        id: NativeId("live-source-item".into()),
        title: title.to_owned(),
        content: Some("temporary credentialed write; the live lane removes this".into()),
        status: status.clone(),
        labels: vec![],
        url: None,
        location: None,
        created_at: None,
        updated_at: None,
        metadata: BTreeMap::new(),
        repositories: vec![],
        classification: Default::default(),
    }
}

/// The one document this run writes.
///
/// It states no title template, so the source records the one that adds nothing, titles the
/// issue with this title alone and reads it back as a document by that record — which is the
/// round trip this leg of the lane is for.
fn artifact_document(title: &str, project: Option<NativeId>) -> Document {
    Document {
        version: None,
        id: NativeId("live-source-item".into()),
        title: title.to_owned(),
        content: Some("temporary credentialed write; the live lane removes this".into()),
        project,
        labels: vec![],
        url: None,
        location: None,
        created_at: None,
        updated_at: None,
        metadata: BTreeMap::new(),
        repositories: vec![],
        classification: Default::default(),
    }
}

fn artifact_task(
    title: &str,
    content: String,
    status: &Status,
    project: Option<NativeId>,
    metadata: BTreeMap<String, Value>,
) -> Task {
    Task {
        version: None,
        id: NativeId("live-source-item".into()),
        key: None,
        title: title.to_owned(),
        content: Some(content),
        status: status.clone(),
        priority: Priority::None,
        labels: vec![],
        project,
        url: None,
        location: None,
        created_at: None,
        updated_at: None,
        metadata,
        repositories: vec![],
        delivers: Vec::new(),
        delivered_by: Vec::new(),
        classification: Default::default(),
        assignees: None,
    }
}

/// The edge a written item records as one it depends on.
///
/// Only `to` decides where the relationship goes: the source names the near end from the
/// item it is writing, which has no id of its own until GitHub creates it.
fn blocks(far: &NativeId, kind: ItemKind) -> DependencyEdge {
    DependencyEdge {
        from: DependencyEndpoint::from_native(NativeId("live-source-item".into()), kind),
        to: DependencyEndpoint::from_native(far.clone(), kind),
        kind: DependencyKind::Blocks,
    }
}

fn sorted(mut titles: Vec<String>) -> Vec<String> {
    titles.sort();
    titles
}

/// When GitHub last saw the issue `id` change, read by its own node id — strongly consistent,
/// unlike the search.
async fn issue_updated_at(
    source: &dyn TaskSource,
    id: &NativeId,
    when: &str,
) -> Result<chrono::DateTime<chrono::Utc>, String> {
    source
        .get_task(id)
        .await
        .map_err(|error| format!("live read of an issue {when} failed: {error}"))?
        .and_then(|task| task.updated_at)
        .ok_or_else(|| format!("GitHub reported no updatedAt for {} {when}", id.0))
}

async fn task_titles(
    source: &dyn TaskSource,
    query: &TaskQuery,
    what: &str,
) -> Result<Vec<String>, String> {
    Ok(sorted(
        source
            .query_tasks(query, &page(None))
            .await
            .map_err(|error| format!("live {what} failed: {error}"))?
            .items
            .into_iter()
            .map(|task| task.title)
            .collect(),
    ))
}

async fn document_titles(
    source: &dyn TaskSource,
    query: &DocumentQuery,
    what: &str,
) -> Result<Vec<String>, String> {
    Ok(sorted(
        source
            .query_documents(query, &page(None))
            .await
            .map_err(|error| format!("live {what} failed: {error}"))?
            .items
            .into_iter()
            .map(|document| document.title)
            .collect(),
    ))
}

async fn project_titles(
    source: &dyn TaskSource,
    query: &ProjectQuery,
    what: &str,
) -> Result<Vec<String>, String> {
    Ok(sorted(
        source
            .query_projects(query, &page(None))
            .await
            .map_err(|error| format!("live {what} failed: {error}"))?
            .items
            .into_iter()
            .map(|project| project.title)
            .collect(),
    ))
}

/// One page of the nominated board's items, asked for at exactly `first`.
///
/// Reads nothing this lane needs; what it establishes is whether GitHub's own connection
/// accepts that page size, which is what `max_page_size` claims to describe.
async fn board_items_page(token: &str, project_id: &str, first: u32) -> Result<Value, Refusal> {
    graphql_answer(
        token,
        onetaskgraph_github_live::quota::PAGE_SIZE_PROBE_DOCUMENT,
        "board page size probe",
        json!({"id":project_id,"first":first}),
    )
    .await
}

/// Read the two GitHub representations a terminal status write must keep aligned.
async fn terminal_status_parts(
    token: &str,
    project_id: &str,
    issue_id: &NativeId,
) -> Result<(String, String, String), String> {
    let data = graphql_variables(
        token,
        "query TerminalStatus($id:ID!){node(id:$id){... on Issue{state stateReason projectItems(first:100){nodes{project{id} fieldValues(first:100){nodes{... on ProjectV2ItemFieldSingleSelectValue{name field{... on ProjectV2SingleSelectField{name}}}}}}}}}}",
        "terminal status read-back",
        json!({"id":issue_id.0}),
    )
    .await?;
    let issue = data
        .pointer("/data/node")
        .ok_or_else(|| format!("terminal status read-back found no issue {}", issue_id.0))?;
    let option = issue
        .pointer("/projectItems/nodes")
        .and_then(Value::as_array)
        .and_then(|items| {
            items.iter().find(|item| {
                item.pointer("/project/id").and_then(Value::as_str) == Some(project_id)
            })
        })
        .and_then(|item| item.pointer("/fieldValues/nodes"))
        .and_then(Value::as_array)
        .and_then(|values| {
            values.iter().find(|value| {
                value.pointer("/field/name").and_then(Value::as_str) == Some("Status")
            })
        })
        .and_then(|value| value.get("name"))
        .and_then(Value::as_str)
        .ok_or_else(|| {
            format!(
                "issue {} has no Status option on the nominated board",
                issue_id.0
            )
        })?;
    let state = issue
        .get("state")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("issue {} has no state", issue_id.0))?;
    let reason = issue
        .get("stateReason")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("issue {} has no close reason", issue_id.0))?;
    Ok((option.to_owned(), state.to_owned(), reason.to_owned()))
}

/// How many times [`await_on_board`] asks, and how long it sleeps after each attempt that
/// did not see the item: `interval` after the first, then twice the sleep before, up to
/// `longest`, for the reason [`PollBackoff`] states.
#[derive(Clone, Copy, Debug)]
pub struct BoardWait {
    pub attempts: u32,
    pub interval: std::time::Duration,
    pub longest: std::time::Duration,
}

impl BoardWait {
    /// The sleep after the attempt that followed a sleep of `previous`, if one did.
    fn after(self, previous: Option<std::time::Duration>) -> std::time::Duration {
        previous.map_or(self.interval, |previous| (previous * 2).min(self.longest))
    }

    /// Every sleep between two attempts, in order; their sum is how long the wait asks for.
    pub fn sleeps(self) -> Vec<std::time::Duration> {
        let mut sleeps: Vec<std::time::Duration> = Vec::new();
        for _ in 1..self.attempts {
            sleeps.push(self.after(sleeps.last().copied()));
        }
        sleeps
    }
}

/// The journey's own wait: thirty seconds, as when it asked every second, in six attempts.
pub const BOARD_WAIT: BoardWait = BoardWait {
    attempts: 6,
    interval: std::time::Duration::from_secs(2),
    longest: std::time::Duration::from_secs(8),
};

/// The journey's wait for a document it created to be found by a title search: about a
/// minute, twice [`BOARD_WAIT`]'s, because GitHub's issue search indexes a new issue on its own
/// schedule and one run waited out twenty seconds of it with the issue certainly written.
pub const DOCUMENT_WAIT: BoardWait = BoardWait {
    attempts: 10,
    interval: BOARD_WAIT.interval,
    longest: BOARD_WAIT.longest,
};

/// Waits until a title search reports exactly the one document titled `title`.
///
/// The first search is `writer`'s, which is what a session that finds the document at once
/// has always sent. Every later one is a **fresh** source's: a source answers a search it
/// was already asked from the answer it holds for the command, so asking `writer` again
/// would repeat its first miss without asking GitHub — which is how one run waited twenty
/// seconds on an issue GitHub had by then certainly indexed. A search that answers without
/// it is one more attempt, not the end of the wait; an error ends the wait at once. A wait
/// that never sees it fails naming the titles its last search did report, so a lagging
/// index reads differently from a search that found something else.
pub async fn await_document_listed(
    writer: &dyn TaskSource,
    rebuilt: &dyn Fn() -> Box<dyn TaskSource>,
    query: &DocumentQuery,
    title: &str,
    wait: BoardWait,
) -> Result<(), String> {
    let wanted = vec![title.to_owned()];
    let mut last = Vec::new();
    let mut slept = None;
    for attempt in 0..wait.attempts {
        last = if attempt == 0 {
            document_titles(writer, query, "document settling read").await?
        } else {
            document_titles(rebuilt().as_ref(), query, "document settling read").await?
        };
        if last == wanted {
            return Ok(());
        }
        let sleep = wait.after(slept);
        tokio::time::sleep(sleep).await;
        slept = Some(sleep);
    }
    Err(format!(
        "the board never reported the document this run created ({title:?}); its last title \
         search reported {last:?}"
    ))
}

/// Waits until the board itself reports an item this run just created.
///
/// `addProjectV2ItemById` returns before GitHub's own `ProjectV2.items` connection lists
/// the new item, and a write naming that item as a dependency resolves the far end
/// through exactly that connection — so a fixture that referenced it the moment it was
/// created would be refused for an item which by then certainly exists.
///
/// It asks a **fresh** source, and it asks with an unconstrained listing, and both halves
/// of that are the point. A read by id resolves that id against GitHub directly and is
/// answered the instant the issue exists, which says nothing about the board connection
/// this wait is for; and the source that did the writing completes every read from its own
/// record of what it wrote, so asking *it* would answer yes before GitHub had caught up at
/// all.
///
/// A read GitHub answers as unavailable — a `504 Gateway Timeout` from its search, which one
/// run met here — is one more attempt that saw nothing, not the end of the wait: the wait
/// exists to ride out GitHub not having caught up, and a gateway that timed out once has said
/// nothing about the item. A wait that never sees the item and met such an answer still fails
/// the journey, naming the latest of them; any other error ends the wait at once.
///
/// How long it waits is `wait`: the journey passes [`BOARD_WAIT`], and the loopback board in
/// `tests/plugin.rs` passes a shorter bound to drive each of those answers.
pub async fn await_on_board(
    rebuilt: &dyn Fn() -> Box<dyn TaskSource>,
    id: &NativeId,
    kind: ItemKind,
    // Narrowed to this run's own titles, so the listing is this run's five artifacts
    // however much else the nominated board holds.
    prefix: &str,
    wait: BoardWait,
) -> Result<(), String> {
    let ours = || {
        Some(TextQuery {
            terms: prefix.to_owned(),
            fields: TextFields::Title,
        })
    };
    let mut unavailable = None;
    let mut slept = None;
    for _ in 0..wait.attempts {
        let reader = rebuilt();
        let seen = match kind {
            ItemKind::Task => reader
                .query_tasks(
                    &TaskQuery {
                        text: ours(),
                        ..Default::default()
                    },
                    &page(None),
                )
                .await
                .map(|held| held.items.iter().any(|task| task.id == *id)),
            ItemKind::Project => reader
                .query_projects(
                    &ProjectQuery {
                        text: ours(),
                        ..Default::default()
                    },
                    &page(None),
                )
                .await
                .map(|held| held.items.iter().any(|project| project.id == *id)),
        };
        match seen {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(error @ SourceError::Unavailable { .. }) => unavailable = Some(error),
            Err(error) => {
                return Err(format!(
                    "waiting for a created {} to reach the board failed: {error}",
                    kind.marker()
                ));
            }
        }
        let sleep = wait.after(slept);
        tokio::time::sleep(sleep).await;
        slept = Some(sleep);
    }
    Err(match unavailable {
        Some(error) => format!(
            "waiting for a created {} to reach the board failed: {error}",
            kind.marker()
        ),
        None => format!(
            "the board never reported the {} this run created ({})",
            kind.marker(),
            id.0
        ),
    })
}

/// A fixture every part of which one source has now reported, and that source.
pub struct Settled {
    /// The source that answered the converging attempt, for the legs that follow.
    pub source: Box<dyn TaskSource>,
    /// Every task title it reported under the run's prefix.
    pub tasks: Vec<String>,
    /// Every project title it reported under the same prefix.
    pub projects: Vec<String>,
}

/// How long [`settled_fixture`] waits for GitHub's issue search to report a run's fixture, and
/// how often it asks while it does.
///
/// `bound` is a deadline on the monotonic clock, counted from the moment the wait begins: no
/// sleep runs past it, and a search still in flight when it passes is abandoned rather than
/// awaited. Once it has passed, the reads by id that say what became of each missing item get
/// `diagnosis` more, and nothing else — so the whole wait ends within `bound + diagnosis`.
///
/// Between attempts it sleeps `first` while less than `steady_for` has elapsed, and after that
/// twice the sleep before, up to `longest`. The journey waits [`FIXTURE_WAIT`]; a stand-in
/// board waits [`STAND_IN_FIXTURE_WAIT`], the same wait scaled down.
#[derive(Clone, Copy, Debug)]
pub struct FixtureWait {
    pub bound: std::time::Duration,
    pub first: std::time::Duration,
    pub steady_for: std::time::Duration,
    pub longest: std::time::Duration,
    pub diagnosis: std::time::Duration,
}

impl FixtureWait {
    /// This wait with every duration `by` times shorter.
    pub const fn scaled(self, by: u32) -> Self {
        Self {
            bound: self.bound.checked_div(by).expect("a nonzero scale"),
            first: self.first.checked_div(by).expect("a nonzero scale"),
            steady_for: self.steady_for.checked_div(by).expect("a nonzero scale"),
            longest: self.longest.checked_div(by).expect("a nonzero scale"),
            diagnosis: self.diagnosis.checked_div(by).expect("a nonzero scale"),
        }
    }

    /// The sleep after an attempt that ended `elapsed` into the wait, `previous` being the
    /// sleep before it, if there was one — before the deadline caps it.
    pub fn sleep_after(
        self,
        elapsed: std::time::Duration,
        previous: Option<std::time::Duration>,
    ) -> std::time::Duration {
        match previous {
            Some(previous) if elapsed >= self.steady_for => (previous * 2).min(self.longest),
            _ => self.first,
        }
    }

    /// Every sleep of a wait whose every search answers at once, in order: the most attempts
    /// it can make, since time a search takes only leaves less for the rest.
    pub fn sleeps(self) -> Vec<std::time::Duration> {
        let mut sleeps = Vec::new();
        let mut elapsed = std::time::Duration::ZERO;
        while elapsed < self.bound {
            let sleep = self
                .sleep_after(elapsed, sleeps.last().copied())
                .min(self.bound - elapsed);
            sleeps.push(sleep);
            elapsed += sleep;
        }
        sleeps
    }
}

/// The journey's own fixture wait: ten minutes, asking every two seconds for the first
/// thirty and then backing off to every thirty, which is 37 attempts at most — fewer than the
/// sixty a two-minute wait at two-second intervals spent.
///
/// **The bound is a margin chosen above what GitHub was measured to take, not a measurement.**
/// Every converging run prints when the search reported each item, and those have taken
/// seconds. A search can also leave an item it has certainly written out for minutes — the
/// board's own item listing and a delete by its id finding it meanwhile — and how long such
/// a lag lasts is unmeasured, which is why the margin is wide rather than what sizes it.
/// GitHub publishes no bound on the index's lag; a run that outlasts this one fails saying,
/// by a read of each missing item by its own id, whether the index or the write is at fault.
pub const FIXTURE_WAIT: FixtureWait = FixtureWait {
    bound: std::time::Duration::from_secs(600),
    first: std::time::Duration::from_secs(2),
    steady_for: std::time::Duration::from_secs(30),
    longest: std::time::Duration::from_secs(30),
    // At most five reads by id, each one request that GitHub answers in well under a second.
    diagnosis: std::time::Duration::from_secs(30),
};

/// How many times faster a stand-in board's fixture wait runs than [`FIXTURE_WAIT`].
pub const STAND_IN_SCALE: u32 = 200;

/// [`FIXTURE_WAIT`], every duration of its schedule [`STAND_IN_SCALE`] times shorter, for a
/// stand-in board: a search lag of `d` on GitHub is one of `d / STAND_IN_SCALE` there. The
/// reads by id are given what a loopback read takes on a loaded host, which is latency rather
/// than lag and does not scale: a stand-in answering one request at a time reads one only once
/// the search the wait abandoned is answered, and a host running several instrumented suites
/// at once delays that by more than the half second the search itself is held.
pub const STAND_IN_FIXTURE_WAIT: FixtureWait = FixtureWait {
    diagnosis: std::time::Duration::from_secs(2),
    ..FIXTURE_WAIT.scaled(STAND_IN_SCALE)
};

/// Waits until one source reports every item of a run's fixture, and hands that source back.
///
/// GitHub decides when a created issue appears on the board and when its issue search
/// reports one — the search is an index and is documented as eventually consistent — so a
/// run reads its own fixture by waiting for it rather than by racing it.
///
/// **What it waits on is the read the journey asserts next: one title search for the run's
/// prefix, for tasks and for projects.** That is the `search_title` capability itself, and
/// GitHub offers no search that is not its index, so no lag-free path can stand in for it.
/// What GitHub does offer without the lag is a read of an item by its own id, and the wait
/// spends that only once it has given up: each item the search never reported is read by its
/// id, so the failure says whether the index was behind on an item that is certainly there or
/// the item never landed at all. [`FixtureWait`] says how long each half may take.
///
/// It waits for each item by its title, not for a count: a count can be met by another item
/// taking a missing one's place, and is no help to a reader asking which one never came. An
/// item the search reports beyond the fixture does not hold the wait, and the journey's own
/// assertion on the answer names it.
///
/// **Each attempt asks through a source built afresh, and that is the whole of what makes
/// this a wait.** A source reads the board once and answers every later question from that
/// one read for the rest of its life: that is what one invocation of the binary needs — it
/// is what stops a copy of a project re-reading the whole board per item it writes — and it
/// is what a poll must never do. Asking one source twenty times asks GitHub once and
/// compares the same answer twenty times, so an item that landed a second after that read
/// could never be seen however long the loop ran. That is not hypothetical: it is what left
/// a credentialed run reporting that the board "never reported all three tasks".
///
/// What comes back is the source that answered the converging attempt, which serves the
/// callers' two needs at once — it was built the way the next command would build one, so a
/// change nothing here wrote is visible to it, and its view of the board is the one just
/// confirmed complete rather than one taken before the fixture had settled.
pub async fn settled_fixture(
    rebuilt: &dyn Fn() -> Box<dyn TaskSource>,
    // Narrowed to one run's own titles, so what is waited on is that run's fixture however
    // much else the nominated board holds.
    prefix: &str,
    // The tasks and projects the run created: each one's id and title.
    tasks_expected: &[(NativeId, String)],
    projects_expected: &[(NativeId, String)],
    // When the write of each item, by title, was answered: what a converging run measures
    // each item's first report against. An item missing here is reported without that figure.
    written: &BTreeMap<String, tokio::time::Instant>,
    wait: FixtureWait,
) -> Result<Settled, String> {
    let ours = || {
        Some(TextQuery {
            terms: prefix.to_owned(),
            fields: TextFields::Title,
        })
    };
    let missing = |expected: &[(NativeId, String)], reported: &[String]| {
        expected
            .iter()
            .filter(|(_, title)| !reported.contains(title))
            .cloned()
            .collect::<Vec<_>>()
    };
    let started = tokio::time::Instant::now();
    let deadline = started + wait.bound;
    let mut previous = None;
    // The last answer both searches gave whole, and whether one was abandoned at the deadline.
    let mut last = None;
    let mut cut_off = false;
    // When each item was first reported, from the start of the wait, and how many attempts
    // it took: what a passing run prints, so the bound can be checked against what GitHub took.
    let mut first_reported = BTreeMap::new();
    let mut attempts = 0_usize;
    let mut source = rebuilt();
    loop {
        let reader = source.as_ref();
        let read = tokio::time::timeout_at(deadline, async {
            let tasks = task_titles(
                reader,
                &TaskQuery {
                    text: ours(),
                    ..Default::default()
                },
                "fixture settling task read",
            )
            .await?;
            let projects = project_titles(
                reader,
                &ProjectQuery {
                    text: ours(),
                    ..Default::default()
                },
                "fixture settling project read",
            )
            .await?;
            Ok::<_, String>((tasks, projects))
        })
        .await;
        let Ok(read) = read else {
            cut_off = true;
            break;
        };
        let (tasks, projects) = read?;
        attempts += 1;
        let answered_at = started.elapsed();
        for (_, title) in tasks_expected.iter().chain(projects_expected) {
            if tasks.contains(title) || projects.contains(title) {
                first_reported.entry(title.clone()).or_insert(answered_at);
            }
        }
        if missing(tasks_expected, &tasks).is_empty()
            && missing(projects_expected, &projects).is_empty()
        {
            say(&format!(
                "the live fixture converged: GitHub's issue search for titles {prefix}* reported \
                 all {} of its items at attempt {attempts}, {:.1}s after the wait began, at {}; \
                 each was first reported at {}; and this long after its own write was answered: \
                 {}",
                first_reported.len(),
                answered_at.as_secs_f64(),
                chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ"),
                reported_at(&first_reported),
                after_write(started, &first_reported, written)
            ));
            return Ok(Settled {
                source,
                tasks,
                projects,
            });
        }
        last = Some((tasks, projects));
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break;
        }
        let sleep = wait.sleep_after(now - started, previous);
        previous = Some(sleep);
        tokio::time::sleep_until((now + sleep).min(deadline)).await;
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        source = rebuilt();
    }
    let waited = started.elapsed();
    let answered = last.is_some();
    let (tasks, projects) = last.unwrap_or_default();
    let reader = rebuilt();
    let diagnosed_by = tokio::time::Instant::now() + wait.diagnosis;
    let mut unreported = Vec::new();
    for (kind, (id, title)) in missing(tasks_expected, &tasks)
        .into_iter()
        .map(|item| ("task", item))
        .chain(
            missing(projects_expected, &projects)
                .into_iter()
                .map(|item| ("project", item)),
        )
    {
        let held = tokio::time::timeout_at(diagnosed_by, async {
            match kind {
                "task" => reader.get_task(&id).await.map(|held| held.is_some()),
                _ => reader.get_project(&id).await.map(|held| held.is_some()),
            }
        })
        .await;
        unreported.push(by_its_id(kind, &id, &title, held, wait.diagnosis));
    }
    Err(format!(
        "the live fixture never became readable: after waiting {:.1}s against a deadline of \
         {}s, GitHub's issue search for titles {prefix}* never reported {}; {}{}",
        waited.as_secs_f64(),
        wait.bound.as_secs_f64(),
        unreported.join(", nor "),
        if cut_off {
            "a search still unanswered at the deadline was abandoned, and "
        } else {
            ""
        },
        if answered {
            format!(
                "the last search it answered, attempt {attempts}, reported the tasks {tasks:?} \
                 and the projects {projects:?}; each item reported was first reported at {}",
                reported_at(&first_reported)
            )
        } else {
            "no search answered in full before it, so every item is named".to_owned()
        },
    ))
}

/// Each title a fixture wait saw reported, with how long after its own write was answered the
/// search answer that first reported it arrived — an upper bound on the item's lag, coarse by
/// the time between attempts.
fn after_write(
    started: tokio::time::Instant,
    first_reported: &BTreeMap<String, std::time::Duration>,
    written: &BTreeMap<String, tokio::time::Instant>,
) -> String {
    first_reported
        .iter()
        .map(|(title, at)| match written.get(title) {
            Some(written) => format!(
                "{title:?} {:.1}s",
                (started + *at).duration_since(*written).as_secs_f64()
            ),
            None => format!("{title:?} (its write was not recorded)"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Each title a fixture wait saw reported, with how far into the wait it first was.
fn reported_at(first_reported: &BTreeMap<String, std::time::Duration>) -> String {
    first_reported
        .iter()
        .map(|(title, at)| format!("{title:?} {:.1}s", at.as_secs_f64()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// One item a fixture wait gave up on, with what a read of it by its own id — which GitHub
/// answers without the search's lag — said of it.
fn by_its_id(
    kind: &str,
    id: &NativeId,
    title: &str,
    held: Result<Result<bool, SourceError>, tokio::time::error::Elapsed>,
    within: std::time::Duration,
) -> String {
    let read = match held {
        Err(_) => format!(
            "which a read by its own id did not answer within the {}s given it",
            within.as_secs_f64()
        ),
        Ok(Ok(true)) => {
            "which a read by its own id finds on the board, so the index was behind on it"
                .to_owned()
        }
        Ok(Ok(false)) => "which a read by its own id does not find on the board either".to_owned(),
        Ok(Err(error)) => format!("which a read by its own id could not answer: {error}"),
    };
    format!("the {kind} {title:?} ({}), {read}", id.0)
}

/// Drives every field of the source's declared `Capabilities` against the real board.
///
/// The fixture is five items this run creates: two projects, one task filed under each,
/// and one task filed under neither. That shape is what makes an honoured predicate and
/// an ignored one *different answers* rather than the same one — a project filter over a
/// board holding a single project, or a label filter over a board where every item
/// carries the label, passes whether or not the source applies it, and a predicate
/// declared and then not applied is exactly the defect this lane exists to catch.
///
/// Nothing here panics: every failure returns, so the caller's cleanup runs over a board
/// this run is still holding artifacts on.
async fn drive_every_declared_capability(
    run: &LiveRun,
    writer: &dyn TaskSource,
    // A source built the way `writer` was, for the legs that follow the one mutation this
    // journey makes without going through a source at all. See where it is called.
    rebuilt: &dyn Fn() -> Box<dyn TaskSource>,
    admitted: &budget::Admitted,
) -> Result<(), String> {
    let (alpha, beta) = (run.title(0), run.title(1));
    let (first, second, orphan) = (run.title(2), run.title(3), run.title(4));
    let prefix = run.prefix();
    // Letters and digits alone: this goes into a full-text search below, and a hyphen or a
    // separator of any other kind is a term boundary rather than part of one term.
    let body_marker = format!(
        "livebodymarker{}",
        run.own.writer().stamp(run.stamp_micros).replace('-', "x")
    );
    let label_name = run.own.label(run.stamp_micros);
    let open = Status {
        category: StatusCategory::Todo,
        name: run.status_option.clone(),
    };
    // The one category this board reaches without an option of its own: a closed issue
    // carries `done` in its own state, so the fixture separates by status without needing
    // a second column that however this board is set up may not exist.
    let closed = Status {
        category: StatusCategory::Done,
        name: "Done".into(),
    };
    let by_prefix = || TaskQuery {
        text: Some(TextQuery {
            terms: prefix.clone(),
            fields: TextFields::Title,
        }),
        ..Default::default()
    };

    let alpha_id = writer
        .write_project(&ItemWrite {
            target: None,
            item: artifact_project(&alpha, &open),
            depends_on: vec![],
        })
        .await
        .map_err(|error| format!("live project write of {alpha:?} failed: {error}"))?;
    let mut written = BTreeMap::new();
    written.insert(alpha.clone(), tokio::time::Instant::now());
    await_on_board(rebuilt, &alpha_id, ItemKind::Project, &prefix, BOARD_WAIT).await?;
    let beta_id = writer
        .write_project(&ItemWrite {
            target: None,
            item: artifact_project(&beta, &open),
            depends_on: vec![blocks(&alpha_id, ItemKind::Project)],
        })
        .await
        .map_err(|error| format!("live project write of {beta:?} failed: {error}"))?;
    written.insert(beta.clone(), tokio::time::Instant::now());
    let mut round_trip = BTreeMap::new();
    round_trip.insert(
        "live.round_trip".to_owned(),
        json!({"nested":[1,true,null]}),
    );
    let first_id = writer
        .write_task(&ItemWrite {
            target: None,
            item: artifact_task(
                &first,
                format!("temporary credentialed write; {body_marker}"),
                &open,
                Some(alpha_id.clone()),
                round_trip,
            ),
            depends_on: vec![],
        })
        .await
        .map_err(|error| format!("live task write of {first:?} failed: {error}"))?;
    written.insert(first.clone(), tokio::time::Instant::now());
    await_on_board(rebuilt, &first_id, ItemKind::Task, &prefix, BOARD_WAIT).await?;
    let second_id = writer
        .write_task(&ItemWrite {
            target: None,
            item: artifact_task(
                &second,
                "temporary credentialed write; the live lane removes this".into(),
                &open,
                Some(beta_id.clone()),
                BTreeMap::new(),
            ),
            depends_on: vec![blocks(&first_id, ItemKind::Task)],
        })
        .await
        .map_err(|error| format!("live task write of {second:?} failed: {error}"))?;
    written.insert(second.clone(), tokio::time::Instant::now());
    let orphan_id = writer
        .write_task(&ItemWrite {
            target: None,
            item: artifact_task(
                &orphan,
                "temporary credentialed write; the live lane removes this".into(),
                &closed,
                None,
                BTreeMap::new(),
            ),
            depends_on: vec![],
        })
        .await
        .map_err(|error| format!("live task write of {orphan:?} failed: {error}"))?;
    written.insert(orphan.clone(), tokio::time::Instant::now());
    let label_id = create_artifact_label(&run.token, &run.repository, &label_name).await?;
    attach_artifact_label(&run.token, &first_id.0, &label_id).await?;
    // That label went onto the issue through GitHub's own REST API rather than through this
    // source, so the legs below need a source that has not already read the board — which is
    // what waiting for the fixture leaves them. See `settled_fixture`.
    let Settled {
        source,
        tasks: run_tasks,
        projects: run_projects,
    } = settled_fixture(
        rebuilt,
        &prefix,
        &[
            (first_id.clone(), first.clone()),
            (second_id.clone(), second.clone()),
            (orphan_id.clone(), orphan.clone()),
        ],
        &[
            (alpha_id.clone(), alpha.clone()),
            (beta_id.clone(), beta.clone()),
        ],
        &written,
        endpoints().fixture_wait,
    )
    .await?;
    let writer = source.as_ref();
    quota::phase(onetaskgraph_github_live::quota::Phase::Capabilities)?;
    budget::recheck_remaining(
        admitted,
        &SESSION,
        budget::remaining_design_points(onetaskgraph_github_live::quota::Phase::Capabilities),
    )
    .await
    .map_err(|declined| declined.to_string())?;

    // `search_title` and `projects`: one title search over the whole board selects exactly
    // this run's five items, three of which are tasks and two of which are projects.
    ensure!(
        run_tasks == sorted(vec![first.clone(), second.clone(), orphan.clone()]),
        "a title search for this run's own prefix returned {run_tasks:?}"
    );
    ensure!(
        run_projects == sorted(vec![alpha.clone(), beta.clone()]),
        "a title search for this run's own prefix returned the projects {run_projects:?}"
    );
    let read_alpha = writer
        .get_project(&alpha_id)
        .await
        .map_err(|error| format!("live project read-back failed: {error}"))?;
    ensure!(
        read_alpha.as_ref().map(|project| project.title.as_str()) == Some(alpha.as_str()),
        "the written project did not read back by its own id: {read_alpha:?}"
    );

    // `documents`: a board has no document type, so one is an issue this source records
    // a title template on. Written here rather than beside the five above because that
    // is the discrimination worth having — this run's title search has already reported
    // exactly three tasks and two projects, so a document that turned up in either of
    // those listings afterwards would be the failure this leg exists to catch.
    let design = run.title(5);
    let design_id = writer
        .write_document(&ItemWrite {
            target: None,
            item: artifact_document(&design, Some(alpha_id.clone())),
            depends_on: vec![],
        })
        .await
        .map_err(|error| format!("live document write of {design:?} failed: {error}"))?;
    let by_prefix_document = || DocumentQuery {
        text: Some(TextQuery {
            terms: prefix.clone(),
            fields: TextFields::Title,
        }),
        ..Default::default()
    };
    await_document_listed(
        writer,
        rebuilt,
        &by_prefix_document(),
        &design,
        DOCUMENT_WAIT,
    )
    .await?;
    let read_design = writer
        .get_document(&design_id)
        .await
        .map_err(|error| format!("live document read-back failed: {error}"))?;
    ensure!(
        read_design.as_ref().map(|held| held.title.as_str()) == Some(design.as_str()),
        "a document read back under a title other than the one written: {read_design:?}"
    );
    ensure!(
        read_design
            .as_ref()
            .and_then(|held| held.project.clone())
            .as_ref()
            == Some(&alpha_id),
        "the document this run filed under one of its projects came back in {:?}",
        read_design.as_ref().map(|held| held.project.clone())
    );
    ensure!(
        read_design
            .as_ref()
            .and_then(|held| held.location.clone())
            .is_some(),
        "every entity of a hosted board is somewhere a reader can open: {read_design:?}"
    );
    ensure!(
        read_design.as_ref().and_then(|held| held.content.clone())
            == artifact_document(&design, None).content,
        "a document read back carrying something other than the content written: \
         {read_design:?}"
    );
    // And it is a document and nothing else: the same two searches that reported three
    // tasks and two projects above report exactly the same items now.
    let tasks_after = task_titles(writer, &by_prefix(), "task read after the document").await?;
    ensure!(
        tasks_after == run_tasks,
        "a document turned up among this run's tasks: {tasks_after:?}"
    );
    let projects_after = project_titles(
        writer,
        &ProjectQuery {
            text: Some(TextQuery {
                terms: prefix.clone(),
                fields: TextFields::Title,
            }),
            ..Default::default()
        },
        "project read after the document",
    )
    .await?;
    ensure!(
        projects_after == run_projects,
        "a document turned up among this run's projects: {projects_after:?}"
    );

    // `search_content`: the marker is in one body and in no title at all, so a content
    // search finds that one task, a title search finds none, and an either-field search
    // finds it again.
    let searching = |fields| TaskQuery {
        text: Some(TextQuery {
            terms: body_marker.clone(),
            fields,
        }),
        ..Default::default()
    };
    let in_content = task_titles(writer, &searching(TextFields::Content), "content search").await?;
    ensure!(
        in_content == vec![first.clone()],
        "a content search for a marker only one body carries returned {in_content:?}"
    );
    let in_title = task_titles(writer, &searching(TextFields::Title), "title-only search").await?;
    ensure!(
        in_title.is_empty(),
        "a title search read a marker that is in no title at all and returned {in_title:?}"
    );
    let in_either = task_titles(
        writer,
        &searching(TextFields::TitleOrContent),
        "either-field search",
    )
    .await?;
    ensure!(
        in_either == vec![first.clone()],
        "an either-field search for that same marker returned {in_either:?}"
    );

    // `projects`: a listing scoped to one project keeps the tasks filed under it and no
    // other. Unscoped on purpose — the board holds tasks of its own, so a filter declared
    // and then ignored returns them too.
    let under = |project: &NativeId| TaskQuery {
        project: ProjectFilter::Is(project.clone()),
        ..Default::default()
    };
    let under_alpha = task_titles(writer, &under(&alpha_id), "project filter").await?;
    ensure!(
        under_alpha == vec![first.clone()],
        "the tasks of one of this run's two projects came back as {under_alpha:?}"
    );
    let under_beta = task_titles(writer, &under(&beta_id), "project filter").await?;
    ensure!(
        under_beta == vec![second.clone()],
        "the tasks of the other of this run's two projects came back as {under_beta:?}"
    );

    // `orphan_tasks`: the one task filed under neither project, and neither of the two
    // filed under one.
    let orphans = task_titles(
        writer,
        &TaskQuery {
            project: ProjectFilter::Orphans,
            ..by_prefix()
        },
        "orphan selection",
    )
    .await?;
    ensure!(
        orphans == vec![orphan.clone()],
        "this run's tasks belonging to no project came back as {orphans:?}"
    );

    // `filter_by_label`: one of the three carries the label this run created, and the
    // exclusion keeps exactly the other two.
    let carrying = task_titles(
        writer,
        &TaskQuery {
            labels: LabelFilter {
                any_of: vec![label_name.clone()],
                ..Default::default()
            },
            ..by_prefix()
        },
        "label filter",
    )
    .await?;
    ensure!(
        carrying == vec![first.clone()],
        "this run's tasks carrying its own label came back as {carrying:?}"
    );
    let without = task_titles(
        writer,
        &TaskQuery {
            labels: LabelFilter {
                none_of: vec![label_name.clone()],
                ..Default::default()
            },
            ..by_prefix()
        },
        "label exclusion",
    )
    .await?;
    ensure!(
        without == sorted(vec![second.clone(), orphan.clone()]),
        "this run's tasks not carrying its own label came back as {without:?}"
    );
    let mut listed = Vec::new();
    let mut cursor = None;
    loop {
        let step = writer
            .labels(&page(cursor))
            .await
            .map_err(|error| format!("live label listing failed: {error}"))?;
        listed.extend(step.items.into_iter().map(|label| label.name));
        cursor = step.next;
        if cursor.is_none() {
            break;
        }
        ensure!(listed.len() < 10_000, "the label walk must terminate");
    }
    ensure!(
        listed.contains(&label_name),
        "the label this run attached is not in the source's own label listing"
    );

    // `filter_by_status`: two of the three sit in the board's own first column and one is
    // closed, so the normalised categories separate them.
    let todo = task_titles(
        writer,
        &TaskQuery {
            statuses: vec![StatusCategory::Todo],
            ..by_prefix()
        },
        "status filter",
    )
    .await?;
    ensure!(
        todo == sorted(vec![first.clone(), second.clone()]),
        "this run's tasks in the board's first column came back as {todo:?}"
    );
    let done = task_titles(
        writer,
        &TaskQuery {
            statuses: vec![StatusCategory::Done],
            ..by_prefix()
        },
        "status filter",
    )
    .await?;
    ensure!(
        done == vec![orphan.clone()],
        "this run's closed task came back as {done:?}"
    );

    // `task_dependencies` and `project_dependencies`, both directions each. One
    // relationship reads the same from either end: the waiting item is `from` whichever
    // connection GitHub answered from.
    let task_edge = DependencyEdge {
        from: DependencyEndpoint::from_native(second_id.clone(), ItemKind::Task),
        to: DependencyEndpoint::from_native(first_id.clone(), ItemKind::Task),
        kind: DependencyKind::Blocks,
    };
    let project_edge = DependencyEdge {
        from: DependencyEndpoint::from_native(beta_id.clone(), ItemKind::Project),
        to: DependencyEndpoint::from_native(alpha_id.clone(), ItemKind::Project),
        kind: DependencyKind::Blocks,
    };
    for (near, direction, expected, level) in [
        (&second_id, Direction::DependsOn, &task_edge, "task"),
        (&first_id, Direction::DependedOnBy, &task_edge, "task"),
        (&beta_id, Direction::DependsOn, &project_edge, "project"),
        (&alpha_id, Direction::DependedOnBy, &project_edge, "project"),
    ] {
        let read = if level == "task" {
            writer.task_dependencies(near, direction, &page(None)).await
        } else {
            writer
                .project_dependencies(near, direction, &page(None))
                .await
        }
        .map_err(|error| format!("live {level} {direction:?} dependency read failed: {error}"))?;
        ensure!(
            read.items == vec![expected.clone()],
            "the {level} {direction:?} read of {} returned {:?}",
            near.0,
            read.items
        );
    }

    // Paging: a limit smaller than the result set walks to exhaustion, reaching every row
    // exactly once and in the order one whole page reports them.
    let whole = writer
        .query_tasks(&by_prefix(), &page(None))
        .await
        .map_err(|error| format!("live whole-page read failed: {error}"))?
        .items
        .into_iter()
        .map(|task| task.title)
        .collect::<Vec<_>>();
    let mut walked = Vec::new();
    let mut cursor = None;
    loop {
        let step = writer
            .query_tasks(&by_prefix(), &PageRequest { cursor, limit: 1 })
            .await
            .map_err(|error| format!("live paged read failed: {error}"))?;
        ensure!(
            step.items.len() <= 1,
            "a page of one returned {} rows",
            step.items.len()
        );
        walked.extend(step.items.into_iter().map(|task| task.title));
        cursor = step.next;
        if cursor.is_none() {
            break;
        }
        ensure!(
            walked.len() <= 10,
            "the paged walk over this run's own three tasks must terminate"
        );
    }
    ensure!(
        walked == whole,
        "a walk in pages of one reached {walked:?} where one whole page reports {whole:?}"
    );

    // `max_page_size`: a limit above the declared ceiling is clamped rather than sent to
    // GitHub, and the ceiling is GitHub's own connection maximum rather than a guess at
    // one — the board serves a page of exactly that size and refuses one row more.
    let ceiling = onetaskgraph_github_projects::MAX_PAGE_SIZE;
    let clamped = writer
        .query_tasks(
            &by_prefix(),
            &PageRequest {
                cursor: None,
                limit: ceiling + 1,
            },
        )
        .await
        .map_err(|error| {
            format!("a limit above the declared ceiling was refused rather than clamped: {error}")
        })?;
    ensure!(
        sorted(
            clamped
                .items
                .into_iter()
                .map(|task| task.title)
                .collect::<Vec<_>>()
        ) == run_tasks,
        "a limit above the declared ceiling did not return this run's own three tasks"
    );
    board_items_page(&run.token, &run.project_id, ceiling)
        .await
        .map_err(|error| {
            format!(
                "GitHub refused a page of the declared maximum {ceiling}: {}",
                error.into_message()
            )
        })?;
    match board_items_page(&run.token, &run.project_id, ceiling + 1).await {
        Err(Refusal::Answered(_, Some(response))) if valid_graphql_errors(&response) => (),
        Err(refusal) => {
            return Err(format!(
                "GitHub did not establish its page-size ceiling: {}",
                refusal.into_message()
            ));
        }
        Ok(_) => {
            return Err(format!(
                "GitHub served a page of {} board items, so {ceiling} is not its connection maximum and max_page_size no longer describes it",
                ceiling + 1,
            ));
        }
    }

    // The values a copy carries: caller metadata keeps its JSON types, and the column the
    // write chose is the one the read reports.
    let written = writer
        .get_task(&first_id)
        .await
        .map_err(|error| format!("live task read-back failed: {error}"))?
        .ok_or_else(|| "the written task was not readable by its own id".to_owned())?;
    ensure!(
        written.title == first
            && written.metadata.get("live.round_trip") == Some(&json!({"nested":[1,true,null]})),
        "the live write did not round-trip its title and metadata: {written:?}"
    );
    ensure!(
        written.status.category == StatusCategory::Todo,
        "the live write filed under todo read back as {:?}",
        written.status.category
    );
    let closed_back = writer
        .get_task(&orphan_id)
        .await
        .map_err(|error| format!("live closed-task read-back failed: {error}"))?
        .ok_or_else(|| "the closed task was not readable by its own id".to_owned())?;
    ensure!(
        closed_back.status.category == StatusCategory::Done,
        "the live write filed under done read back as {:?}",
        closed_back.status.category
    );
    ensure!(
        terminal_status_parts(&run.token, &run.project_id, &orphan_id).await?
            == (
                "Done".to_owned(),
                "CLOSED".to_owned(),
                "COMPLETED".to_owned()
            ),
        "done did not read back as Status=Done, state=CLOSED, reason=COMPLETED"
    );
    let cancelled = writer
        .set_task_status(&orphan_id, StatusCategory::Cancelled)
        .await
        .map_err(|error| format!("live cancelled write failed: {error}"))?
        .ok_or_else(|| "the done task disappeared before the cancelled write".to_owned())?;
    ensure!(
        cancelled
            == Status {
                category: StatusCategory::Cancelled,
                name: "Cancelled".into()
            },
        "cancelled write answered {cancelled:?}"
    );
    ensure!(
        terminal_status_parts(&run.token, &run.project_id, &orphan_id).await?
            == (
                "Cancelled".to_owned(),
                "CLOSED".to_owned(),
                "NOT_PLANNED".to_owned()
            ),
        "cancelled did not read back as Status=Cancelled, state=CLOSED, reason=NOT_PLANNED"
    );
    quota::phase(onetaskgraph_github_live::quota::Phase::CommentActivity)?;
    budget::recheck_remaining(
        admitted,
        &SESSION,
        budget::remaining_design_points(onetaskgraph_github_live::quota::Phase::CommentActivity),
    )
    .await
    .map_err(|declined| declined.to_string())?;
    an_edited_comment_moves_its_issue_and_is_selected_since(
        writer,
        (&first_id, &first),
        (&second_id, &second),
        &run_tasks,
        &by_prefix,
    )
    .await?;
    // Renamed to another of this run's own titles, so the artifact cleanup still knows it.
    quota::phase(onetaskgraph_github_live::quota::Phase::ChangeToken)?;
    budget::recheck_remaining(
        admitted,
        &SESSION,
        budget::remaining_design_points(onetaskgraph_github_live::quota::Phase::ChangeToken),
    )
    .await
    .map_err(|declined| declined.to_string())?;
    every_change_kind_moves_a_tasks_token(
        run,
        writer,
        rebuilt,
        (&second_id, &first_id, &orphan_id),
        (&beta_id, &alpha_id),
        (&label_id, &run.title(6)),
    )
    .await?;
    every_facet_change_moves_a_projects_and_a_documents_token(
        run,
        writer,
        rebuilt,
        (&alpha_id, &beta_id, &design_id, &orphan_id),
        (&label_id, &label_name),
    )
    .await
}

/// A poll's schedule: it asks once, then sleeps `first`, then twice the sleep before up to
/// `longest`, and stops asking once its sleeps reach `bound` — the last sleep shortened to
/// end exactly there, so the wait's whole length is `bound` whatever the cadence.
///
/// **Why the live lane backs off rather than asking at a fixed second or two:** every ask
/// of a live wait is a read GitHub charges the session's GraphQL points for, and a wait that
/// runs long is a wait GitHub is slow on, which is when a fixed cadence spends most. Asking
/// every second or two, the board copy's settle and the token reads of the change-kind leg
/// took two slow sessions to 337 and 387 points against the 304 `github-live-session-points`
/// allows, every point over it one of those asks, for no answer a slower cadence misses: each
/// wait keeps its bound, and an answer that has arrived is only seen a few seconds later.
#[derive(Clone, Copy, Debug)]
pub struct PollBackoff {
    pub first: std::time::Duration,
    pub longest: std::time::Duration,
    pub bound: std::time::Duration,
}

impl PollBackoff {
    /// Every sleep between two asks, in order: the most asks the wait makes is one more.
    pub fn sleeps(self) -> Vec<std::time::Duration> {
        let mut sleeps: Vec<std::time::Duration> = Vec::new();
        let mut elapsed = std::time::Duration::ZERO;
        while elapsed < self.bound {
            let sleep = sleeps
                .last()
                .map_or(self.first, |previous| (*previous * 2).min(self.longest))
                .min(self.bound - elapsed);
            sleeps.push(sleep);
            elapsed += sleep;
        }
        sleeps
    }
}

/// How the change-kind leg asks for a token the plugin still withholds: GitHub stamps a
/// change's `updatedAt` by its own clock, which neither this machine's clock nor the moment the
/// write returned bound to the second, so a read made just past [`Endpoints::settle`] by this
/// machine's clock can still fall inside the plugin's margin. Thirty seconds, as when it asked
/// every second, in six asks at most rather than thirty.
pub const TOKEN_POLL: PollBackoff = PollBackoff {
    first: std::time::Duration::from_secs(2),
    longest: std::time::Duration::from_secs(8),
    bound: std::time::Duration::from_secs(30),
};

/// How long the change-kind leg asks again for a token that has not moved off the one before
/// the change, and how often: ten seconds, in four settled reads at most rather than ten.
pub const MOVED_POLL: PollBackoff = PollBackoff {
    first: std::time::Duration::from_secs(2),
    longest: std::time::Duration::from_secs(4),
    bound: std::time::Duration::from_secs(10),
};

/// Which kind of item a token is read of: which of the plugin's own reads by id answers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observed {
    /// `get_task`.
    Task,
    /// `get_project`.
    Project,
    /// `get_document`.
    Document,
}

impl std::fmt::Display for Observed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Task => "task",
            Self::Project => "project",
            Self::Document => "document",
        })
    }
}

/// A token as the plugin's own product read gives it: one read by id, of a source built afresh
/// so nothing this run wrote or read before answers it — never a read of this lane's own that
/// spells a token beside the plugin's.
#[derive(Clone, Copy)]
struct TokenReader<'a> {
    rebuilt: &'a dyn Fn() -> Box<dyn TaskSource>,
    kind: Observed,
}

async fn token_now(
    reader: TokenReader<'_>,
    item: &NativeId,
    when: &str,
) -> Result<Option<String>, String> {
    let source = (reader.rebuilt)();
    let kind = reader.kind;
    let failed = |error: onetaskgraph_plugin_api::SourceError| {
        format!("live read of the {kind} {when} failed: {error}")
    };
    let version = match kind {
        Observed::Task => source
            .get_task(item)
            .await
            .map_err(failed)?
            .map(|task| task.version),
        Observed::Project => source
            .get_project(item)
            .await
            .map_err(failed)?
            .map(|project| project.version),
        Observed::Document => source
            .get_document(item)
            .await
            .map_err(failed)?
            .map(|document| document.version),
    };
    version.ok_or_else(|| format!("the {kind} was not there {when}"))
}

/// The settled token of task `task`, read through a source `rebuilt` builds afresh.
pub async fn settled_token(
    rebuilt: &dyn Fn() -> Box<dyn TaskSource>,
    task: &NativeId,
    when: &str,
) -> Result<String, String> {
    settled_token_of(
        TokenReader {
            rebuilt,
            kind: Observed::Task,
        },
        task,
        when,
    )
    .await
}

/// The settled token of the `kind` `item`, read through a source `rebuilt` builds afresh.
pub async fn settled_token_of_kind(
    rebuilt: &dyn Fn() -> Box<dyn TaskSource>,
    kind: Observed,
    item: &NativeId,
    when: &str,
) -> Result<String, String> {
    settled_token_of(TokenReader { rebuilt, kind }, item, when).await
}

async fn settled_token_of(
    reader: TokenReader<'_>,
    item: &NativeId,
    when: &str,
) -> Result<String, String> {
    if let Some(token) = token_now(reader, item, when).await? {
        return Ok(token);
    }
    for (asked, sleep) in (2..).zip(TOKEN_POLL.sleeps()) {
        tokio::time::sleep(sleep).await;
        if let Some(token) = token_now(reader, item, when).await? {
            // Said so a session's log tells withheld reads from the reads it always makes.
            say(&format!(
                "the {} token {when} was withheld until read {asked}",
                reader.kind
            ));
            return Ok(token);
        }
    }
    Err(format!(
        "GitHub gave the {} no change token {when}, though the leg waited {} seconds past the plugin's settling margin; the plugin withholds a token only while the item's last change is within change_token::SETTLED of the read",
        reader.kind,
        TOKEN_POLL.bound.as_secs()
    ))
}

/// Wait for the token to move off `before` after `kind`, and hold it to the property the
/// store's cache rests on — an entry kept at `before` is never served to a reader pinned to the
/// new token, because the plugin's own ordering never puts `before` at or after it — asked again
/// for a bounded while, because a read made the moment a write returns can be answered from
/// before it, and a token is withheld until the change has settled.
///
/// A change the token's times carry orders the new token after `before`; one that moves its
/// facets or its relationship count leaves the two unordered. Either holds the property; only
/// `before` ordered at or after the new token breaks it.
async fn moved(
    reader: TokenReader<'_>,
    item: &NativeId,
    kind: &str,
    before: &str,
) -> Result<String, String> {
    tokio::time::sleep(endpoints().settle).await;
    moved_facet(reader, item, kind, before).await
}

/// A facet edit leaves both item timestamps unchanged, so the held item is already settled.
/// Read its new facet through the same bounded polling and ordering check as a timed edit.
async fn moved_facet(
    reader: TokenReader<'_>,
    item: &NativeId,
    kind: &str,
    before: &str,
) -> Result<String, String> {
    let when = format!("after {kind}");
    let mut after = settled_token_of(reader, item, &when).await?;
    for sleep in MOVED_POLL.sleeps() {
        if after != before {
            break;
        }
        // Said so a session's log tells a token read again from the reads it always makes.
        say(&format!(
            "the {} token had not moved {when}; reading it again",
            reader.kind
        ));
        tokio::time::sleep(sleep).await;
        after = settled_token_of(reader, item, &when).await?;
    }
    ensure!(
        after != before,
        "{kind} left the {}'s change token at {before}, ten seconds after it; the token is \
         what a copy skips by and the cache serves by, so the plugin's statement of what it \
         covers (docs/plugin-protocol.md §4.13d) no longer holds; next: tell the owner of the \
         github-projects plugin that GitHub's behaviour changed, rather than re-running",
        reader.kind
    );
    let held = onetaskgraph_github_projects::change_token::order(before, &after);
    ensure!(
        !matches!(
            held,
            Some(std::cmp::Ordering::Equal | std::cmp::Ordering::Greater)
        ),
        "{kind} moved the {}'s change token from {before} to {after}, and the plugin's own \
         ordering puts the held token {held:?} against the new one, so a cache holding it would \
         be served to a reader pinned to the new one",
        reader.kind
    );
    Ok(after)
}

/// Every change kind `docs/plugin-protocol.md` §4.13d says a GitHub task's change token covers,
/// each made alone to a live task and the token held to moving to a later one after it.
///
/// GitHub reports both of the token's times to the whole second, and the plugin gives a token
/// only once its item's last change is more than `change_token::SETTLED` behind the server's
/// clock, so every read of a token here — the first included, of a task this run just wrote —
/// waits [`Endpoints::settle`] past the change before it. That wait, not the work, is what the
/// leg costs, so its kinds run in three lanes at once, each on a task of its own: within a lane
/// every kind waits a second past the one before, so no two share a second, and is asserted
/// against that task's own token from before it, through the same read by id. A lane's tasks
/// carry nothing another lane changes, so no kind's token can move for another lane's change.
async fn every_change_kind_moves_a_tasks_token(
    run: &LiveRun,
    writer: &dyn TaskSource,
    rebuilt: &dyn Fn() -> Box<dyn TaskSource>,
    (task, first, orphan): (&NativeId, &NativeId, &NativeId),
    (filed_under, other_project): (&NativeId, &NativeId),
    (label_id, renamed): (&str, &str),
) -> Result<(), String> {
    let (token, board) = (run.token.as_str(), run.project_id.as_str());
    let body = |text: &str| {
        CommentBody::new(text).map_err(|error| format!("a live comment body: {error}"))
    };
    let pause = || github_pause(std::time::Duration::from_millis(1_100));
    let reader = TokenReader {
        rebuilt,
        kind: Observed::Task,
    };
    let depends = |on: &[&NativeId]| TaskUpdate {
        depends_on: Some(on.iter().map(|far| blocks(far, ItemKind::Task)).collect()),
        ..TaskUpdate::default()
    };
    // Two tasks of this run's own beside `task`, which keeps the project membership it was
    // written with; the one whose dependencies change starts depending on `first`, as `task`
    // was written, so each dependency kind is the same edit to the same set as before.
    let open = Status {
        category: StatusCategory::Todo,
        name: run.status_option.clone(),
    };
    let mut lane_tasks = Vec::new();
    for (offset, depends_on) in [
        (CHANGE_LANE_OFFSET, vec![]),
        (CHANGE_LANE_OFFSET + 1, vec![blocks(first, ItemKind::Task)]),
    ] {
        let id = writer
            .write_task(&ItemWrite {
                target: None,
                item: artifact_task(
                    &run.title(offset),
                    "temporary credentialed write; the live lane removes this".into(),
                    &open,
                    None,
                    BTreeMap::new(),
                ),
                depends_on,
            })
            .await
            .map_err(|error| format!("live write of a change-kind task failed: {error}"))?;
        await_on_board(rebuilt, &id, ItemKind::Task, &run.prefix(), BOARD_WAIT).await?;
        lane_tasks.push(id);
    }
    let (written, related) = (&lane_tasks[0], &lane_tasks[1]);
    tokio::time::sleep(endpoints().settle).await;

    let text_and_comments = async {
        let mut before = settled_token_of(reader, written, "before any change").await?;
        pause().await;
        let comment = writer
            .add_comment(
                written,
                &NewComment {
                    body: body("temporary credentialed comment; the live lane removes it")?,
                    author: None,
                },
            )
            .await
            .map_err(|error| format!("live comment write failed: {error}"))?
            .ok_or_else(|| "the task to comment on was not there".to_owned())?;
        before = moved(reader, written, "a comment added", &before).await?;

        pause().await;
        writer
            .edit_comment(
                written,
                &comment.id,
                &body("temporary credentialed comment, edited")?,
            )
            .await
            .map_err(|error| format!("live comment edit failed: {error}"))?
            .ok_or_else(|| "the comment to edit was not there".to_owned())?;
        before = moved(reader, written, "a comment edited", &before).await?;

        pause().await;
        writer
            .delete_comment(written, &comment.id)
            .await
            .map_err(|error| format!("live comment deletion failed: {error}"))?
            .ok_or_else(|| "the comment to delete was not there".to_owned())?;
        before = moved(reader, written, "a comment deleted", &before).await?;

        pause().await;
        writer
            .set_task_content(written, "temporary credentialed write, its body edited")
            .await
            .map_err(|error| format!("live content write failed: {error}"))?
            .ok_or_else(|| "the task to edit was not there".to_owned())?;
        before = moved(reader, written, "a body edit", &before).await?;

        pause().await;
        let renamed = TaskUpdate {
            title: Some(renamed.to_owned()),
            ..TaskUpdate::default()
        };
        writer
            .update_task(written, &renamed)
            .await
            .map_err(|error| format!("live title write failed: {error}"))?
            .ok_or_else(|| "the task to rename was not there".to_owned())?;
        moved(reader, written, "a title edit", &before).await?;
        Ok::<(), String>(())
    };

    let labels_metadata_and_dependencies = async {
        let mut before = settled_token_of(reader, related, "before any change").await?;
        pause().await;
        attach_artifact_label(token, &related.0, label_id).await?;
        before = moved(reader, related, "a label change", &before).await?;

        pause().await;
        writer
            .set_task_metadata(
                related,
                &MetadataKey::new("live.change_kind").map_err(|error| format!("a key: {error}"))?,
                &json!("metadata"),
            )
            .await
            .map_err(|error| format!("live metadata write failed: {error}"))?
            .ok_or_else(|| "the task to annotate was not there".to_owned())?;
        before = moved(reader, related, "a metadata change", &before).await?;

        pause().await;
        writer
            .update_task(related, &depends(&[first, orphan]))
            .await
            .map_err(|error| format!("live dependency write failed: {error}"))?
            .ok_or_else(|| "the task to make depend was not there".to_owned())?;
        before = moved(reader, related, "a dependency added", &before).await?;

        pause().await;
        writer
            .update_task(related, &depends(&[first]))
            .await
            .map_err(|error| format!("live dependency removal failed: {error}"))?
            .ok_or_else(|| "the task to unhook was not there".to_owned())?;
        before = moved(reader, related, "a dependency removed", &before).await?;

        // Replaced: one dependency removed and another added in one write, which leaves the
        // count of what the task depends on where it was. GitHub moves neither of the token's
        // times for a dependency, so this is the case only the dependency-event count can tell
        // apart.
        pause().await;
        writer
            .update_task(related, &depends(&[orphan]))
            .await
            .map_err(|error| format!("live dependency replacement failed: {error}"))?
            .ok_or_else(|| "the task to rewire was not there".to_owned())?;
        moved(reader, related, "a dependency replaced", &before).await?;
        Ok::<(), String>(())
    };

    let board_fields_and_membership = async {
        let mut before = settled_token_of(reader, task, "before any change").await?;
        // A board text field — the origin field, the one this lane's board holds — written as
        // a person editing it would, so nothing else of the issue moves with it.
        pause().await;
        rewrite_origin_field(token, board, &task.0, "live:origin-rewritten").await?;
        before = moved(reader, task, "a board text field change", &before).await?;

        // Project membership, which is a parent issue: taken out of its project, then filed
        // under another, each by the one relationship mutation a person's move sends, so
        // nothing else of the issue moves with it.
        pause().await;
        refile(token, graphql::REMOVE_SUB_ISSUE, filed_under, task).await?;
        before = moved(reader, task, "taken out of its project", &before).await?;

        pause().await;
        refile(token, graphql::ADD_SUB_ISSUE, other_project, task).await?;
        before = moved(reader, task, "filed under another project", &before).await?;

        if writer.capabilities().priority.is_native() {
            pause().await;
            writer
                .set_task_priority(task, Priority::Low)
                .await
                .map_err(|error| format!("live priority write failed: {error}"))?
                .ok_or_else(|| "the task to prioritise was not there".to_owned())?;
            before = moved(reader, task, "a priority change", &before).await?;
        }

        // Last, because it closes the issue: the status is a board field, and done is the state
        // the board moves a task to without an option this board may not have.
        pause().await;
        writer
            .set_task_status(task, StatusCategory::Done)
            .await
            .map_err(|error| format!("live status write failed: {error}"))?
            .ok_or_else(|| "the task to finish was not there".to_owned())?;
        moved(reader, task, "a status change", &before).await?;
        Ok::<(), String>(())
    };

    tokio::try_join!(
        text_and_comments,
        labels_metadata_and_dependencies,
        board_fields_and_membership
    )?;
    Ok(())
}

/// The six legs `spike-coverage` drafted for the `gh3` token, each a change a person makes on
/// GitHub that moved no part of a `gh2` token, made to this run's own stamped items and held to
/// moving the token of the item it reaches — every token read through the plugin's own read by id
/// of a source built afresh, never a read of this lane's own that spells a token beside it:
///
/// 1. the run's label **renamed** moves the token of the project `beta` and of the document
///    `design`, which carry it;
/// 2. the same label **recoloured** moves both again;
/// 3. an option of a stamped scratch single-select field **renamed** moves the token of `beta`,
///    whose board item holds it — the board's own `Status` options are never touched;
/// 4. `alpha` **deleted** leaves the new token of `beta`, which depended on it, unordered against
///    the one held;
/// 5. the same deletion leaves the new token of `design`, filed under it, unordered too;
/// 6. the task `orphan` **gaining a sub-issue** moves its own token, so a read pinned to the new
///    one reports the project it became.
///
/// Last of the journey, because two of them delete or reshape items the legs above read.
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] The six legs join this repository's existing credentialed GitHub lane, which it deliberately keeps in the plugin's own test target so only a change to the plugin or what it links selects it; the manager's ruling keeps the legs in that lane, and moving the lane is outside this plan.
async fn every_facet_change_moves_a_projects_and_a_documents_token(
    run: &LiveRun,
    writer: &dyn TaskSource,
    rebuilt: &dyn Fn() -> Box<dyn TaskSource>,
    (alpha, beta, design, orphan): (&NativeId, &NativeId, &NativeId, &NativeId),
    (label_id, label_name): (&str, &str),
) -> Result<(), String> {
    use onetaskgraph_github_projects::change_token::order;
    let project = TokenReader {
        rebuilt,
        kind: Observed::Project,
    };
    let document = TokenReader {
        rebuilt,
        kind: Observed::Document,
    };
    // The sub-issue leg's task carries neither the label nor the scratch field nor a project the
    // deletion reaches, so it runs beside the others rather than after them; each of the others
    // reads the project's and the document's tokens at once after the one change both see.
    let sub_issue = async {
        let task = TokenReader {
            rebuilt,
            kind: Observed::Task,
        };
        // Its last change, a dependency the lanes above made of it, settles first.
        tokio::time::sleep(endpoints().settle).await;
        let before = settled_token_of(task, orphan, "before it gains a sub-issue").await?;
        let open = Status {
            category: StatusCategory::Todo,
            name: run.status_option.clone(),
        };
        let child = writer
            .write_task(&ItemWrite {
                target: None,
                item: artifact_task(
                    &run.title(LAST_TITLE_OFFSET),
                    "temporary credentialed write; the live lane removes this".into(),
                    &open,
                    None,
                    BTreeMap::new(),
                ),
                depends_on: vec![],
            })
            .await
            .map_err(|error| format!("live sub-issue write failed: {error}"))?;
        refile(&run.token, graphql::ADD_SUB_ISSUE, orphan, &child).await?;
        tokio::time::sleep(endpoints().settle).await;
        let became = settled_token_of(
            TokenReader {
                rebuilt,
                kind: Observed::Project,
            },
            orphan,
            "after it gained a sub-issue",
        )
        .await?;
        ensure!(
            !matches!(
                order(&before, &became),
                Some(std::cmp::Ordering::Equal | std::cmp::Ordering::Greater)
            ),
            "a task gaining a sub-issue left its token {became} at or after {before}"
        );
        Ok::<(), String>(())
    };
    let scratch = create_scratch_field(run).await?;
    let labels_fields_and_deletion = async {
        set_scratch_value(run, beta, &scratch).await?;
        attach_artifact_label(&run.token, &beta.0, label_id).await?;
        attach_artifact_label(&run.token, &design.0, label_id).await?;
        tokio::time::sleep(endpoints().settle).await;
        let mut held_project = settled_token_of(project, beta, "before the label legs").await?;
        let mut held_document = settled_token_of(document, design, "before the label legs").await?;

        // Renamed to another of this run's own label names, so its cleanup still finds it.
        let renamed = run.own.label(run.stamp_micros + 1);
        change_artifact_label(run, label_name, json!({"new_name": renamed})).await?;
        (held_project, held_document) = tokio::try_join!(
            moved_facet(project, beta, "its label renamed", &held_project),
            moved_facet(document, design, "its label renamed", &held_document),
        )?;

        change_artifact_label(run, &renamed, json!({"color": "5319e7"})).await?;
        (_, held_document) = tokio::try_join!(
            moved_facet(project, beta, "its label recoloured", &held_project),
            moved_facet(document, design, "its label recoloured", &held_document),
        )?;

        // Its value settled with the label attachments before the first baseline read.
        // Renaming the option is still a separate change, checked against the token just
        // read after recolouring; no second settling window is needed for fixture setup.
        held_project = settled_token_of(project, beta, "with a scratch option set").await?;
        rename_scratch_option(run, &scratch).await?;
        held_project = moved_facet(
            project,
            beta,
            "a scratch field option renamed",
            &held_project,
        )
        .await?;

        writer
            .delete_project(alpha)
            .await
            .map_err(|error| format!("live project deletion failed: {error}"))?;
        let (after_project, after_document) = tokio::try_join!(
            moved(project, beta, "its native far end deleted", &held_project),
            moved(document, design, "its project deleted", &held_document),
        )?;
        ensure!(
            order(&held_project, &after_project).is_none(),
            "deleting beta's far end left its token {after_project} ordered against the one \
             held, {held_project}; a cache would have served it"
        );
        ensure!(
            order(&held_document, &after_document).is_none(),
            "deleting the document's project left its token {after_document} ordered against \
             the one held, {held_document}; a cache would have served it"
        );
        Ok::<(), String>(())
    };
    let changed = tokio::try_join!(sub_issue, labels_fields_and_deletion);
    let removed = delete_scratch_field(run, &scratch).await;
    changed?;
    removed?;
    let as_task = rebuilt()
        .get_task(orphan)
        .await
        .map_err(|error| format!("live read of the task after its flip failed: {error}"))?;
    ensure!(
        as_task.is_none(),
        "the task that gained a sub-issue still reads as a task: {as_task:?}"
    );
    Ok(())
}

/// Change the run's label `name` over GitHub's REST API, as a person editing it would.
async fn change_artifact_label(run: &LiveRun, name: &str, change: Value) -> Result<(), String> {
    let mut parameters = repository_parameters(&run.repository);
    parameters.push(("name", name));
    rest(
        &run.token,
        Method::Patch,
        "/repos/{owner}/{repo}/labels/{name}",
        &parameters,
        "",
        Some(change),
        "live label change",
    )
    .await
    .map(|_| ())
}

/// A stamped single-select field this run created on the board, with its options.
struct ScratchField {
    id: String,
    options: Vec<Value>,
}

/// Create a stamped single-select field of two options on the board.
async fn create_scratch_field(run: &LiveRun) -> Result<ScratchField, String> {
    let answer = graphql_variables(
        &run.token,
        graphql::CREATE_FIELD,
        "live scratch field creation",
        json!({"input": {"projectId": run.project_id, "dataType": "SINGLE_SELECT",
                         "name": run.own.label(run.stamp_micros + 2),
                         "singleSelectOptions": [
                             {"name": "live-a", "color": "GRAY", "description": ""},
                             {"name": "live-b", "color": "BLUE", "description": ""}]}}),
    )
    .await?;
    let created = &answer["data"]["createProjectV2Field"]["projectV2Field"];
    Ok(ScratchField {
        id: created["id"]
            .as_str()
            .ok_or_else(|| format!("the scratch field came back without an id: {answer}"))?
            .to_owned(),
        options: created["options"]
            .as_array()
            .cloned()
            .ok_or_else(|| format!("the scratch field came back without options: {answer}"))?,
    })
}

/// Set `issue`'s value of the scratch field to its first option, as a person would.
async fn set_scratch_value(
    run: &LiveRun,
    issue: &NativeId,
    scratch: &ScratchField,
) -> Result<(), String> {
    let items = graphql_variables(
        &run.token,
        "query LiveBoardItem($id:ID!){node(id:$id){... on Issue{projectItems(first:20){nodes{id project{id}}}}}}",
        "live board item lookup",
        json!({"id": issue.0}),
    )
    .await?;
    let item = items
        .pointer("/data/node/projectItems/nodes")
        .and_then(Value::as_array)
        .and_then(|nodes| {
            nodes.iter().find(|node| {
                node.pointer("/project/id").and_then(Value::as_str) == Some(&run.project_id)
            })
        })
        .and_then(|node| node.get("id").and_then(Value::as_str))
        .ok_or_else(|| format!("issue {} has no item on the live board", issue.0))?
        .to_owned();
    graphql_variables(
        &run.token,
        "mutation($input:UpdateProjectV2ItemFieldValueInput!){updateProjectV2ItemFieldValue(input:$input){projectV2Item{id}}}",
        "live scratch field value",
        json!({"input": {"projectId": run.project_id, "itemId": item, "fieldId": scratch.id,
                         "value": {"singleSelectOptionId": scratch.options[0]["id"]}}}),
    )
    .await
    .map(|_| ())
}

/// Rename the scratch field's first option, keeping every option's id.
async fn rename_scratch_option(run: &LiveRun, scratch: &ScratchField) -> Result<(), String> {
    let options: Vec<Value> = scratch
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            json!({"id": option["id"],
                   "name": if index == 0 { json!("live-a-renamed") } else { option["name"].clone() },
                   "color": option.get("color").cloned().unwrap_or(json!("GRAY")),
                   "description": option.get("description").cloned().unwrap_or(json!(""))})
        })
        .collect();
    graphql_variables(
        &run.token,
        graphql::STATUS_OPTIONS_UPDATE,
        "live scratch option rename",
        json!({"input": {"fieldId": scratch.id, "singleSelectOptions": options}}),
    )
    .await
    .map(|_| ())
}

/// Remove the scratch field from the board.
async fn delete_scratch_field(run: &LiveRun, scratch: &ScratchField) -> Result<(), String> {
    delete_board_field(&run.token, &scratch.id, "live scratch field removal").await
}

/// `filter_by_comment_activity`, and the GitHub fact it rests on, re-taken on every run.
///
/// The plugin narrows a comment-activity read with the board-scoped issue search's `updated:`
/// qualifier, which is exact only while GitHub moves an issue's `updatedAt` when a comment on
/// it is **edited** as well as when one is added. That is GitHub's behaviour rather than this
/// repository's, so this leg asserts it pass-or-fail: a comment on `first` written before the
/// instant, then edited after it, must move `first`'s `updatedAt` past the instant and select
/// `first`; a comment newly added to `second` after the instant must select `second`.
///
/// The instant comes from GitHub's own clock — a second past the later of the `updatedAt` the
/// first comment left on its issue and the stamps GitHub gave that comment itself — and the
/// edit waits two seconds past it, so no skew between this machine and GitHub can put the edit
/// before the instant. The comment's own stamps are in it because the issue's are not enough:
/// GitHub stamps the two separately, and a node read made the moment the comment returns can
/// answer the issue as it stood before it, so a boundary a second past that reading alone can
/// fall at or before the comment written to precede it, and the read then rightly selects
/// `first` before anything was edited.
///
/// Every read is judged over `own`, this journey's own tasks, alone; see
/// [`comment_activity_read_selects`].
///
/// GitHub reports `updatedAt` to the whole second, so the assertion is held to what can only
/// be GitHub's behaviour. The edit GitHub itself stamps — the edited comment's own
/// `updatedAt` — must land at or past the instant, and is made again, a second later, until it
/// does; only then is the issue's `updatedAt` asked for, and it is asked again for a bounded
/// while, because a read made the moment a write returns can be answered from before it. So
/// the assertion fails only when GitHub stamped an edit a whole second after the issue's last
/// change and still left the issue where it was.
async fn an_edited_comment_moves_its_issue_and_is_selected_since(
    writer: &dyn TaskSource,
    (first_id, first): (&NativeId, &str),
    (second_id, second): (&NativeId, &str),
    own: &[String],
    by_prefix: &dyn Fn() -> TaskQuery,
) -> Result<(), String> {
    let body = |text: &str| {
        CommentBody::new(text).map_err(|error| format!("a live comment body: {error}"))
    };
    let written = writer
        .add_comment(
            first_id,
            &NewComment {
                body: body("temporary credentialed comment; the live lane removes it")?,
                author: None,
            },
        )
        .await
        .map_err(|error| format!("live comment write failed: {error}"))?
        .ok_or_else(|| "the task to comment on was not there".to_owned())?;
    let before_edit = issue_updated_at(writer, first_id, "after its comment was written").await?;
    let since = [written.created_at, written.updated_at]
        .into_iter()
        .flatten()
        .fold(before_edit, std::cmp::max)
        + chrono::Duration::seconds(1);
    github_pause(std::time::Duration::from_secs(2)).await;
    let commented_since = || TaskQuery {
        commented_since: Some(since),
        ..by_prefix()
    };
    comment_activity_read_selects(writer, &commented_since(), own, &[])
        .await
        .map_err(|error| format!("before any comment activity after {since}, {error}"))?;

    let mut edited_at = before_edit;
    for attempt in 0..5 {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        let edited = writer
            .edit_comment(
                first_id,
                &written.id,
                &body(&format!(
                    "temporary credentialed comment, edited ({attempt}); the live lane removes it"
                ))?,
            )
            .await
            .map_err(|error| format!("live comment edit failed: {error}"))?
            .ok_or_else(|| "the comment to edit was not there".to_owned())?;
        edited_at = edited
            .updated_at
            .ok_or_else(|| "GitHub reported no updatedAt for the edited comment".to_owned())?;
        if edited_at >= since {
            break;
        }
    }
    ensure!(
        edited_at >= since,
        "GitHub stamped every edit of the comment before {since}, the second after the issue's \
         updatedAt of {before_edit}, the last at {edited_at}, so no edit could be told from the \
         issue's previous change; next: re-run, since this is GitHub's clock rather than its \
         behaviour"
    );
    let mut after_edit = before_edit;
    for read in 0..10 {
        if read > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        after_edit = issue_updated_at(writer, first_id, "after its comment was edited").await?;
        if after_edit >= since {
            break;
        }
    }
    ensure!(
        after_edit >= since,
        "GitHub did not move the issue's updatedAt when one of its comments was edited: it \
         read {before_edit} before the edit, GitHub stamped the edit {edited_at}, a whole \
         second later, and the issue still read {after_edit} ten seconds after it. \
         filter_by_comment_activity's board-scoped `updated:` search is exact only while it \
         does; next: tell the owner of the github-projects plugin that GitHub's behaviour \
         changed, rather than re-running"
    );
    writer
        .add_comment(
            second_id,
            &NewComment {
                body: body("temporary credentialed comment; the live lane removes it")?,
                author: None,
            },
        )
        .await
        .map_err(|error| format!("live comment write failed: {error}"))?
        .ok_or_else(|| "the second task to comment on was not there".to_owned())?;

    // Both issues were commented on by this very source, so the read finds them whether or
    // not GitHub's search index has caught up with either write. It is still asked
    // repeatedly, as it always was, and what it waits for is exactly the two issues, never a
    // superset.
    let expected = [first.to_owned(), second.to_owned()];
    let mut last = String::new();
    for _ in 0..30 {
        match comment_activity_read_selects(writer, &commented_since(), own, &expected).await {
            Ok(()) => return Ok(()),
            Err(error) => last = error,
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    Err(format!(
        "a comment-activity read since {since} never selected exactly the issue whose comment \
         was edited and the issue newly commented on ({expected:?}) of this journey's own \
         tasks; at the last read, {last}"
    ))
}

/// Whether a comment-activity read selected, of `own` — the tasks this journey wrote — exactly
/// `commented`: the ones it gave a comment created or edited at or after the read's instant.
///
/// Each of `own` is judged both ways: selected without that activity is a predicate applied
/// too wide, and left out with it is one applied too narrow. A selected task outside `own` is
/// set aside rather than judged, because whether it has comment activity is not this journey's
/// to know: the board is shared, and the title prefix the read is narrowed by is shared too,
/// with every other process of the same CI attempt, so another lane's setup, cleanup or
/// journey can comment on an item that matches it at any moment. Asserting the read selects
/// none of those would be asserting that nobody else commented meanwhile.
///
/// # Errors
///
/// The read failing, or selecting other than `commented` of `own`, naming both halves.
pub async fn comment_activity_read_selects(
    source: &dyn TaskSource,
    query: &TaskQuery,
    own: &[String],
    commented: &[String],
) -> Result<(), String> {
    let selected = task_titles(source, query, "comment-activity read").await?;
    let unexpected = selected
        .iter()
        .filter(|title| own.contains(title) && !commented.contains(title))
        .collect::<Vec<_>>();
    let missing = sorted(
        commented
            .iter()
            .filter(|title| !selected.contains(title))
            .cloned()
            .collect(),
    );
    ensure!(
        unexpected.is_empty() && missing.is_empty(),
        "a comment-activity read selected {unexpected:?} of this journey's own tasks, which \
         had no comment activity after its instant, and left out {missing:?}, which did; it \
         selected {selected:?} in all"
    );
    Ok(())
}

/// Everything one run of this journey may reach, and the names it may write under.
///
/// A struct rather than four arguments because both drives fill all of it: the credentialed
/// lane from the environment its board was nominated in, and the fixture drive from the
/// loopback board it just started. Which API those names are resolved against is
/// [`Endpoints`], set once by whichever target is driving.
pub struct Nomination {
    pub token: String,
    pub owner: String,
    pub project_number: u32,
    pub repository: String,
    /// Which form of stamp the run's artifacts carry — decided by [`admit`] for the
    /// credentialed lane, and named by each fixture drive.
    pub writer: Writer,
}

/// The first of the change-kind leg's own two tasks' title offsets.
const CHANGE_LANE_OFFSET: u64 = 7;

/// The highest offset [`LiveRun::title`] is asked for, so a run checks before it writes
/// anything that every stamp it will write can be spelled.
const LAST_TITLE_OFFSET: u64 = 9;

/// The credentialed lane's whole entry: admit it, open its one session, and run it.
///
/// `read` answers every variable the lane reads, by name, and `open` opens the session —
/// `tests/live.rs` passes the process environment and `Session::open`, and
/// `tests/lane_entry.rs` passes a table and the same call against a loopback stand-in. A
/// skip prints why and returns `Ok`; a misconfiguration is `Err`, returned before the session
/// is opened and before anything is sent.
///
/// # Errors
///
/// A misconfiguration of the lane, as [`admit`] reports one.
pub async fn enter(
    read: &dyn Fn(&str) -> Option<String>,
    open: impl FnOnce(Credential) -> Session,
) -> Result<(), String> {
    // llmlint: ignore-block[live_tier_compiles_and_requires_credential,tests_assert_real_behavior] An absent credential
    // skips only where none was expected — a contributor with no keys, and a fork pull
    // request, which the host gives no secrets. `ONETASKGRAPH_LIVE_REQUIRED=1`, which
    // .github/workflows/ci.yml sets on the one lane the credentials reach, turns every skip
    // below into the failure this rule asks for. The skip branch asserting nothing about
    // GitHub is the point rather than a gap: there was no run to assert about, and a
    // stand-in asserted against instead would be a green result for a journey that never
    // reached the API. What that branch owes is a printed reason, and it prints one.
    let (token, owner, project_number, repository, writer) = match admit(read)? {
        Admission::Run {
            token,
            owner,
            project_number,
            repository,
            writer,
        } => (token, owner, project_number, repository, writer),
        Admission::Skip(reason) => {
            // Straight to the process's stderr, the way the session report is: the test
            // harness captures `eprintln!` and discards it for every test that passed, and
            // a skip is a pass. So a reader of this target's ordinary output can see that
            // the live session did not run, and why, without knowing to go looking.
            say(&format!("skipped live GitHub Projects journey: {reason}"));
            return Ok(());
        }
    };
    // llmlint: ignore-end[live_tier_compiles_and_requires_credential,tests_assert_real_behavior]
    // The one gate: nothing below may reach GitHub until the session is open, because the
    // token below is the one this returns rather than the one the lane read.
    let session = open(token);
    run(Nomination {
        token: session.credential().expose().to_owned(),
        owner,
        project_number,
        repository,
        writer,
    })
    .await;
    Ok(())
}

/// The operator's template setup in place of the journey (`just github-live-template`): the
/// lane's own admission and credential gate, then [`run_board::setup_template`], printed.
pub async fn enter_template(
    read: &dyn Fn(&str) -> Option<String>,
    setup: run_board::TemplateSetup,
) -> Result<(), String> {
    let (token, owner, project_number) = match admit(read)? {
        Admission::Run {
            token,
            owner,
            project_number,
            ..
        } => (token, owner, project_number),
        Admission::Skip(reason) => {
            return Err(format!("the template setup cannot run: {reason}"));
        }
    };
    let session = onetaskgraph_live::Session::open(
        crate::lane::SESSION_NAME,
        token,
        onetaskgraph_live::Exclusivity::Shared,
    )
    .unwrap_or_else(|declined| declined.refuse());
    let token = session.credential().expose().to_owned();
    for line in run_board::setup_template(
        &run_board::main_sender(&token),
        &owner,
        project_number,
        setup,
    )
    .await?
    {
        say(&line);
    }
    Ok(())
}

/// Drives the whole session — schema verification, board and field lookups, every declared
/// capability, this run's own cleanup and the orphan sweep — against whatever [`Endpoints`]
/// names.
///
/// Every failure panics, exactly as it did when this was one test function: the journey is
/// the assertion, and a caller that could go on after one had nothing left to assert. What
/// survives a panic is [`ReportWhateverHappens`], which prints the session report from a
/// `Drop` so the run whose cost is most worth reading is not the run that skips it.
pub async fn run(nomination: Nomination) {
    let Nomination {
        token,
        owner,
        project_number,
        repository,
        writer,
    } = nomination;
    let _report = ReportWhateverHappens;
    // Every stamp this run will write is checked before it writes anything, so naming an
    // artifact half-way through the journey can never be what stops it short of its cleanup.
    let stamp_micros = now_micros();
    writer
        .check_clock(stamp_micros, LAST_TITLE_OFFSET)
        .unwrap_or_else(|error| panic!("the GitHub Projects live lane cannot stamp: {error}"));
    // The session's first request, and its only one before this decides: whether the
    // account can pay for this session and still keep the share it may never touch. A
    // session that cannot is DECLINED — it did not run, so it is neither a pass nor a
    // failing assertion — and nothing below has reached GitHub by the time it is.
    let admitted = budget::precondition_session(
        &token,
        &endpoints().rest_host,
        &SESSION,
        onetaskgraph_github_live::quota::EntryPoint::Main,
    )
    .await
    .unwrap_or_else(|declined| declined.refuse());
    // Decided again on the session's own first real call, whose headers are the account's
    // word about this very request where the endpoint above was a claim about it. The two
    // have been observed to disagree, and a session the headers cannot afford is DECLINED
    // on them here — after that one call, before anything is written — rather than left to
    // fail on its next one.
    quota::phase(onetaskgraph_github_live::quota::Phase::Schema).unwrap();
    verify_contract_schema(&token, || async {
        budget::recheck_first_session(&admitted, &SESSION)
            .await
            .unwrap_or_else(|declined| declined.refuse());
    })
    .await
    .unwrap_or_else(|error| panic!("GitHub contract schema drifted: {error}"));
    // GitHub, not this workspace, is the authority on both what a document may return and
    // what it costs. It runs here rather than
    // in the offline gate because it needs the credential this lane already has, and it runs
    // unconditionally once that credential is present: behind no flag, and not skipped
    // because the setup above went well.
    quota::phase(onetaskgraph_github_live::quota::Phase::Reconciliation).unwrap();
    budget::recheck_remaining(
        &admitted,
        &SESSION,
        budget::remaining_design_points(onetaskgraph_github_live::quota::Phase::Reconciliation),
    )
    .await
    .unwrap_or_else(|declined| declined.refuse());
    reconcile_node_counts_and_point_costs(&token)
        .await
        .unwrap_or_else(|error| {
            panic!("GitHub's own node count or price disagrees with this workspace's: {error}")
        });
    // The production boundary validates the board this lane was pointed at — GitHub's owner
    // grammar and the project number's range — before either reaches GitHub. It is built
    // recording into this run's own accounting, so the session total covers the source's
    // requests and this lane's alike rather than either one on its own.
    quota::phase(onetaskgraph_github_live::quota::Phase::Setup).unwrap();
    budget::recheck_remaining(
        &admitted,
        &SESSION,
        budget::remaining_design_points(onetaskgraph_github_live::quota::Phase::Setup),
    )
    .await
    .unwrap_or_else(|declined| declined.refuse());
    // The nominated board is the template; this session works on a copy of its own, which
    // every request below is held to and which is deleted however the session ends.
    let template = project_number;
    let board = run_board::copy(
        &run_board::main_sender(&token),
        &owner,
        template,
        &writer.stamp(stamp_micros),
    )
    .await
    .unwrap_or_else(|error| panic!("the GitHub Projects live lane cannot copy its board: {error}"));
    let board_guard = run_board::Guard::new(&token, &board);
    let project_number = board.number;
    let source = onetaskgraph_github_projects::Plugin
        .build_recording_into(
            &SourceName::new("github-live").unwrap(),
            &source_config(
                json!({"owner":owner,"project_number":project_number,"repository":repository}),
            ),
            &LiveSecret(token.clone().into()),
            Arc::clone(&SESSION),
        )
        .unwrap_or_else(|error| {
            panic!("the GitHub Projects live lane cannot use this board: {error}")
        });
    let project_id = preflight_board(&token, &owner, project_number, &repository)
        .await
        .unwrap_or_else(|error| panic!("GitHub Projects live board lookup failed: {error}"));
    assert!(source.health().await.unwrap().reachable);
    // Every field of the contract's `Capabilities`, spelled out: the struct has no
    // `Default`, so a field added to the contract fails to compile here rather than going
    // unasserted, and the journey below drives each of these against the real board.
    assert_eq!(
        source.capabilities(),
        Capabilities {
            projects: Support::Native,
            documents: Support::Native,
            comments: Support::Native,
            assets: Support::Native,
            priority: Support::Unsupported,
            filter_by_priority: Support::Native,
            filter_by_comment_activity: Support::Native,
            filter_by_metadata: Support::Native,
            filter_by_origin: Support::Native,
            reconcile_status: Support::Native,
            complete_by_issue: Support::Native,
            orphan_tasks: Support::Native,
            filter_by_label: Support::Native,
            filter_by_status: Support::Native,
            search_title: Support::Native,
            search_content: Support::Native,
            task_dependencies: DependencySupport::BothDirections,
            project_dependencies: DependencySupport::BothDirections,
            max_page_size: onetaskgraph_github_projects::MAX_PAGE_SIZE,
            assignees: Support::Unsupported,
        }
    );
    // A board is a container of projects now, so how many it holds is the board's business.
    let mut projects = Vec::new();
    let mut cursor = None;
    loop {
        let read = source
            .query_projects(&ProjectQuery::default(), &page(cursor))
            .await
            .unwrap();
        projects.extend(read.items);
        cursor = read.next;
        if cursor.is_none() {
            break;
        }
        assert!(projects.len() < 10_000, "the project walk must terminate");
    }
    if let Some(project) = projects.first() {
        assert_eq!(
            source.get_project(&project.id).await.unwrap().as_ref(),
            Some(project)
        );
    }
    assert!(
        source
            .get_project(&NativeId("not-a-real-project".into()))
            .await
            .unwrap()
            .is_none()
    );

    let mut tasks = Vec::new();
    let mut cursor = None;
    loop {
        let result = source
            .query_tasks(&TaskQuery::default(), &page(cursor))
            .await
            .unwrap();
        tasks.extend(result.items);
        cursor = result.next;
        if cursor.is_none() {
            break;
        }
        assert!(tasks.len() < 10_000, "cursor walk must terminate");
    }
    let mut ids = tasks.iter().map(|task| &task.id.0).collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), tasks.len(), "cursor walk must not repeat tasks");
    assert!(tasks.iter().all(|task| matches!(
        task.status.category,
        StatusCategory::Backlog
            | StatusCategory::Todo
            | StatusCategory::InProgress
            | StatusCategory::Done
            | StatusCategory::Cancelled
            | StatusCategory::Unknown
    )));
    if let Some(task) = tasks.first() {
        assert_eq!(
            source.get_task(&task.id).await.unwrap().as_ref(),
            Some(task)
        );
    }

    let labels = source.labels(&page(None)).await.unwrap();
    let mut label_ids = labels
        .items
        .iter()
        .map(|label| &label.id.0)
        .collect::<Vec<_>>();
    label_ids.sort_unstable();
    label_ids.dedup();
    assert_eq!(label_ids.len(), labels.items.len());

    // One walk of the board's field connection, read by both of the two setup steps below.
    let fields = writable_fields(&token, &project_id)
        .await
        .unwrap_or_else(|error| panic!("GitHub live field discovery failed: {error}"));
    let origin_field_created = match ensure_origin_field(&token, &project_id, &fields).await {
        Ok(created) => created,
        Err(error) => {
            let cleanup = remove_live_origin_field(&token, &project_id).await;
            panic!("GitHub live origin field setup failed: {error}; cleanup result: {cleanup:?}");
        }
    };
    let status_name = match live_write_status(&fields) {
        Ok(status) => status,
        Err(error) => {
            let cleanup = if origin_field_created {
                remove_live_origin_field(&token, &project_id).await
            } else {
                Ok(())
            };
            panic!(
                "GitHub live project cannot exercise writes: {error}; cleanup result: {cleanup:?}"
            );
        }
    };
    let run = LiveRun {
        token: token.clone(),
        repository: repository.clone(),
        project_id: project_id.clone(),
        own: Own::new(writer),
        stamp_micros,
        status_option: status_name.clone(),
    };
    let rebuild = || {
        onetaskgraph_github_projects::Plugin
            .build_recording_into(
                &SourceName::new("github-live").unwrap(),
                &source_config(live_write_config(
                    &owner,
                    project_number,
                    &repository,
                    &status_name,
                )),
                &LiveSecret(token.clone().into()),
                Arc::clone(&SESSION),
            )
            .unwrap_or_else(|error| panic!("the live write configuration was refused: {error}"))
    };
    let writer = rebuild();
    run_then_cleanup(
        || async {
            drive_every_declared_capability(&run, writer.as_ref(), &rebuild, &admitted).await
        },
        || async {
            // This run's own, first: everything it wrote goes whether the journey passed or
            // failed. Then what an interrupted EARLIER run left, which is a different
            // decision on different evidence — and which is deliberately here, at the end,
            // rather than at the start where it used to be. A sweep before the journey
            // deleted the in-flight items of any session that happened to be running
            // beside this one; a sweep after it recovers exactly the same orphans and can
            // reach nothing a live run owns.
            let cleanup_telemetry = quota::phase(onetaskgraph_github_live::quota::Phase::Cleanup);
            let cleanup_budget = budget::recheck_remaining(
                &admitted,
                &SESSION,
                budget::remaining_design_points(onetaskgraph_github_live::quota::Phase::Cleanup),
            )
            .await
            .map_err(|declined| declined.to_string());
            // The board's own items and fields go with the board; its issues and labels live
            // in the scratch repository and go by this run's stamp.
            let _ = origin_field_created;
            let mine = remove_live_state(&token, &project_id, &repository, &run.own, false).await;
            // Made as this process's machine run whichever stamp it wrote: what it can
            // recover is a machine-stamped orphan of THIS machine, and on a fresh hosted
            // runner that is none.
            let orphan_telemetry =
                quota::phase(onetaskgraph_github_live::quota::Phase::OrphanRecovery);
            let orphan_budget = budget::recheck_remaining(
                &admitted,
                &SESSION,
                budget::remaining_design_points(
                    onetaskgraph_github_live::quota::Phase::OrphanRecovery,
                ),
            )
            .await
            .map_err(|declined| declined.to_string());
            let orphans = sweep_orphans(
                &token,
                &project_id,
                &repository,
                &Sweep::of(Run::current(), now_micros()),
            )
            .await;
            let deleted = run_board::delete(&run_board::main_sender(&token), &board).await;
            board_guard.disarm();
            let mine = mine
                .and(deleted)
                .and(cleanup_telemetry)
                .and(orphan_telemetry)
                .and(cleanup_budget)
                .and(orphan_budget);
            match (mine, orphans) {
                (Ok(()), Ok(())) => Ok(()),
                (Err(mine), Ok(())) => Err(mine),
                (Ok(()), Err(orphans)) => Err(format!(
                    "residue left by an earlier interrupted run could not be cleared: {orphans}"
                )),
                (Err(mine), Err(orphans)) => Err(format!(
                    "{mine}; additionally, residue left by an earlier interrupted run could \
                     not be cleared: {orphans}"
                )),
            }
        },
    )
    .await
    .unwrap_or_else(|error| panic!("GitHub live capability journey failed: {error}"));
}

/// Invalid required-flag input on every platform; Unix also exercises non-Unicode input.
pub fn malformed_required_flag() -> std::ffi::OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(vec![0xff])
    }
    #[cfg(not(unix))]
    {
        "invalid".into()
    }
}
