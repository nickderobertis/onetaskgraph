//! The precondition a live session passes before it spends any of the account's allowance.
//!
//! A live run must never be the thing that exhausts a budget the work outside this
//! repository depends on. So before this journey does any of the work it exists to do, it
//! asks GitHub what the account has left and refuses to start unless every budget it will
//! draw on can pay for the session **and** still keep the share
//! [`onetaskgraph_live::RETAINED_BUFFER`] holds back. The arithmetic and that share live in
//! the gate crate, once for every lane; what is here is what only this lane knows — which
//! read learns an allowance, and what this session is estimated to cost.
//!
//! # The read, and why it does not spend what it is protecting
//!
//! One request: `GET /rate_limit`. GitHub's own documentation of that endpoint says, in a
//! note directly under its title, *"Accessing this endpoint does not count against your
//! REST API rate limit"*, and the same page documents its answer as carrying one object per
//! budget — `resources.core` for *"all non-search-related resources in the REST API"* and
//! `resources.graphql` for *"your rate limit status for the GraphQL API"*, each with
//! `limit`, `used`, `remaining` and `reset`. So **one free call answers both budgets this
//! session draws on**, and it cannot spend GraphQL points at all, because it is not a
//! GraphQL call.
//!
//! GitHub's other reading — the `rateLimit` object in the GraphQL schema — is read beside it
//! now, as [`RATE_LIMIT_OBJECT`], and is the one read here that may cost a point: it carries no
//! published statement that it is unmetered, and GitHub's own guidance on that page is *"When
//! possible, you should use the rate limit response headers instead of querying the API to
//! check your rate limit."* It is read anyway because neither free reading proved enough on
//! its own — see *The 40% rule* below — and it is recorded like every other request, so what it
//! costs is in every session report.
//!
//! **Freeness is not established here by reading twice and comparing.** This account is
//! shared, so another consumer moving the allowance between two reads would condemn a sound
//! gate, and two equal readings would not show either read was uncharged either. What is
//! done instead is what the criterion above asks: the published statement is cited, and the
//! gate's own read is recorded in the accounting like every other request — so what the
//! gate itself cost appears in every session report, and a read that began costing would
//! show there. Beside the statement, [`observation`] prints what this very read reported
//! about the account when it ran — both budgets out of its body, and the same response's
//! own `x-ratelimit-*` headers — so a reader of a credentialed run can hold GitHub's
//! sentence up against GitHub's own figures. It is one read rather than two compared, and
//! it draws no conclusion: what a run prints is what that run saw.
//!
//! # The second reading, and why the first is not decided on alone
//!
//! That endpoint and the `x-ratelimit-*` headers have been observed to **disagree about the
//! same credential in the same seconds**: `GET /rate_limit` reported the whole GraphQL
//! allowance remaining while the headers on a real GraphQL call, moments later, reported
//! none remaining and more used than the allowance — and earlier the same day the other
//! way round. GitHub's own guidance already says which to prefer: *"When possible, you
//! should use the rate limit response headers instead of querying the API to check your
//! rate limit."* A gate deciding on the endpoint alone started, twice, a session that could
//! not afford itself, which then failed inside the journey with the allowance already
//! exceeded — reported as a defect in this repository rather than as a budget it did not
//! have.
//!
//! So the free read stays the first, and the headers the session's own first real call
//! carries are the second: [`recheck`] reads them out of the accounting, which records
//! them for every request anyway, and puts them to [`still_affordable`] — the same
//! estimate, the same buffer, the same arithmetic. Where that reading refuses, the session
//! is **declined** on it, after that one call and before anything is written, naming both
//! readings; a decline is the gate working, where a failure on the next call reads as this
//! repository being broken. It is still one free read and no extra call: the second reading
//! is taken off a request the session was making regardless.
//!
//! # The 40% rule, on the least of three readings
//!
//! A budget is no longer read from one source. The timing spike
//! (`board-copy-speed-2026-10-18-spike-copy-timing-report`) watched `GET /rate_limit`, and at
//! times GraphQL's own `rateLimit`, report a GraphQL budget thousands of points fuller than the
//! headers of real answers in the same minutes, and seven runs started under 40% of it by
//! GitHub's own headers. So every decision this lane makes — admission in [`precondition`] and
//! each recheck after it — goes through [`GitHubGauge`]: `GET /rate_limit`, the
//! [`RATE_LIMIT_OBJECT`], that object's answer's own headers and the headers of the session's
//! last real answer, and decides on the least of them by `onetaskgraph_live::pace`. A budget
//! under 40% of its limit is a reason to **pause** until its reset, not to decline — unless
//! the burn rate since its window began says it resets before this session would exhaust it —
//! and it is read again after the wait. Only then is the retained buffer applied, and a session
//! that still cannot afford itself is declined as before. Every pause is printed and kept on
//! [`Admitted`]. The clock it waits on is the system's, or the virtual one a stand-in installs
//! with [`wait_on`].
//!
//! # The cost model, and the rule it rests on
//!
//! GitHub publishes, on *Rate limits and query limits for the GraphQL API*:
//!
//! 1. *"Add up the number of requests needed to fulfill each unique connection in the call.
//!    Assume every request will reach the first or last argument limits."*
//! 2. *"Divide the number by 100 and round the result to the nearest whole number to get
//!    the final aggregate point value."*
//!
//! with the note that *"The minimum point value of a call to the GraphQL API is 1"*. Call
//! that aggregate `A`; a call costs `max(1, round(A / 100))` points. The REST API is
//! metered in requests instead, so a REST call is its own measure.
//!
//! **`A` is not the node count, and the node count cannot stand in for it.** A connection
//! resolved `R` times with a page size of `P` needs `R` requests and returns `R × P` nodes,
//! so the two differ by the page size — GitHub's own worked example returns 305,100 nodes
//! and costs 51 points, where the node count divided by 100 would have said 3,051. What is
//! true is the bound that follows from the same identity: summed over a call's connections,
//! `A = Σ nodes / first ≤ nodes / min(first)`, the minimum over that call's own connections.
//! Every `first:` this source binds is one of the page sizes [`largest_page_sizes`] names, read
//! out of that function rather than copied, and a call's document says which of them it binds,
//! so each row is divided by the smallest page size its own document binds — and a row naming
//! no document this source declares by the smallest of them all:
//!
//! ```text
//! points(one call) ≤ 1 + ceil(nodes / (smallest page size the call binds × 100))
//! ```
//!
//! **Where it is unsure, it estimates high.** `ceil` rather than GitHub's "round to the
//! nearest"; the leading `1` over a formula that has no such term, which also absorbs the
//! one place the bound is not airtight — a caller asking for a page *smaller* than the
//! smallest size this source's own constants bind, where one connection can exceed
//! `nodes / smallest` by under one request, and no document here has more than six
//! connections. And the bound itself is reached only by a call whose every connection sits
//! at the smallest page size, which none of this source's do: `reading the board` really
//! aggregates about 200 requests where this bound allows 1,015.
//!
//! **How a reader checks it against GitHub.** Two ways, both already here. Offline: take
//! any document from `graphql::DOCUMENTS`, count the requests each of its connections needs
//! under [`largest_page_sizes`] by GitHub's step 1, and compare `max(1, round(A / 100))`
//! with what [`points`] gives for that call's node count. Against GitHub itself: the
//! credentialed lane records GitHub's own reported `cost` for every call it makes, and
//! [`accounting::Session::report`] now prints this estimate beside what the session was
//! attributed — so a run says how far the model was from GitHub's figures rather than
//! asking anyone to trust it.
//!
//! # Where the estimate comes from
//!
//! `tests/fixtures/session-cost.txt`, the branch's own per-call record of the reduced
//! session, read at compile time. Nothing here calls GitHub to size the session and nothing
//! needs a credential: the estimate is arithmetic over that record. It also follows the
//! session without an edit — the record is a golden that the session-cost test rewrites when
//! what a session sends changes, and the estimate is recomputed from it.

use std::collections::BTreeMap;

use onetaskgraph_github_projects::accounting::{
    Accounting, Budget, Call, Endpoint, Method, Outcome, RateLimit, Request,
};
use onetaskgraph_github_projects::largest_page_sizes;
use onetaskgraph_live::pace::Admission;
use onetaskgraph_live::{
    Allowance, Declined, Demand, Gauge, Metered, Reading, Unaffordable, still_affordable,
};
use onetaskgraph_plugin_api::{SharedClock, system_clock};
use serde_json::{Value, json};

use crate::lane::SESSION_NAME;

/// The one endpoint this precondition calls, as GitHub's documentation spells it.
///
/// This and the four names below are **restatements of GitHub's contract**, not decisions of
/// this repository, so they are pinned in `tests/fixtures/rate-limits.json` with the date
/// and page they were read from, and `the_allowance_read_matches_its_pinned_artifact` in
/// `tests/budget_gate.rs` reconciles the two both ways. The stand-ins the precondition is
/// proven against build their answers from these same names rather than restating them a
/// third time, so what a test proves is the parser against the pin instead of the parser
/// against a copy of itself.
pub const ALLOWANCE_ENDPOINT: &str = "/rate_limit";

/// The method that endpoint is addressed with.
pub const ALLOWANCE_METHOD: Method = Method::Get;

/// How that call is named in the reason a budget went unread.
///
/// It names the endpoint, because what a declined run owes a reader is *which read failed*
/// — and the session report already names the call by its own endpoint template, so this is
/// the one place the two would otherwise disagree.
///
/// Composed from [`ALLOWANCE_METHOD`] and [`ALLOWANCE_ENDPOINT`] rather than spelled a
/// second time. Those two are what `the_allowance_read_matches_its_pinned_artifact`
/// reconciles against the pinned artifact, and a third spelling of the same call would be
/// the one the pin does not reach: a run declining over `GET /rate_limit` while the read it
/// actually made went somewhere else is a message that misdirects the reader it exists for.
#[must_use]
pub fn allowance_read() -> String {
    format!(
        "the allowance read {} {ALLOWANCE_ENDPOINT}",
        ALLOWANCE_METHOD.name()
    )
}

/// The variable that asks a test asserting a journey's decline to follow it through to its
/// conclusion instead of only asserting it.
///
/// Unset — which is every ordinary run — such a test asserts the outcome and passes. Set, it
/// re-raises the very panic the decline made, so the target fails and `cargo test` exits
/// non-zero. That is the second half of what a decline owes: a run that declined for want
/// of budget must leave the required check concluding something branch protection accepts
/// neither as success nor in place of it. `scripts/check-budget-decline.sh` is what sets it
/// and reads the conclusion, for the decline on the first reading in `tests/budget_gate.rs`
/// and for the decline on the second in `tests/recheck_gate.rs` alike — one spelling here,
/// so the two targets and the script cannot come to disagree about which variable it is.
pub const FOLLOW_THROUGH: &str = "ONETASKGRAPH_BUDGET_DECLINE_FOLLOW_THROUGH";

/// The branch's own per-call record of the reduced session.
///
/// Read at compile time so deriving the estimate needs no credential, no call to GitHub and
/// no file at run time — and so that a session which stops costing what this record says
/// fails the session-cost test rather than quietly moving the gate.
const SESSION_RECORD: &str = include_str!("../fixtures/session-cost.txt");

/// The line the per-call rows of that record begin after.
const PER_CALL: &str = "requests per call";

/// The budget GitHub's `/rate_limit` answer reports a session's REST calls under.
///
/// `core` is what that endpoint calls *"all non-search-related resources in the REST API"*,
/// which is what every REST call this lane makes is one of. It is spelled here rather than
/// taken from [`Budget::name`] because the two names are GitHub's own and are different:
/// the `x-ratelimit-resource` header the accounting reads and this endpoint's object key
/// do not have to agree, and pretending they do would read the wrong budget's figures.
pub const REST_RESOURCE: &str = "core";

/// The budget that answer reports GraphQL points under.
pub const GRAPHQL_RESOURCE: &str = "graphql";

/// The field of a budget's object that carries its whole allowance.
pub const LIMIT_FIELD: &str = "limit";
/// The field that carries what is left of it.
pub const REMAINING_FIELD: &str = "remaining";
/// The field that carries the UTC epoch second the window resets.
pub const RESET_FIELD: &str = "reset";

/// Every field of a budget's object this precondition reads, and no other.
///
/// A field this reads that the pin does not record, or one the pin records that this no
/// longer reads, fails the drift gate naming it: an allowance parsed out of a key GitHub
/// stopped sending would be an allowance nobody read.
pub const ALLOWANCE_FIELDS: [&str; 3] = [LIMIT_FIELD, REMAINING_FIELD, RESET_FIELD];

/// A budget as the gate crate takes it: its name paired with what GitHub meters it in.
///
/// Built here rather than on [`Budget`] itself because [`Metered`] is the gate crate's type
/// and this crate depends on that crate as a dev-dependency alone — a plugin build must not
/// carry the live gate. The pair still comes from [`Budget`]'s own two accessors, so the
/// name and the unit a refusal reports are the accounting's rather than a second spelling.
#[must_use]
pub const fn metered(budget: Budget) -> Metered {
    Metered::new(budget.name(), budget.unit())
}

/// Which of GitHub's `resources` objects reports each budget this session draws on.
#[must_use]
pub const fn resource_of(budget: Budget) -> &'static str {
    match budget {
        Budget::Graphql => GRAPHQL_RESOURCE,
        Budget::Rest => REST_RESOURCE,
    }
}

/// One row of the record: how many calls, and their worst-case nodes between them.
struct Row {
    requests: u64,
    nodes: u64,
    budget: Budget,
    /// The smallest page size any `first:` of the row's own document binds — or of every
    /// document, for a row naming none this source declares — which the row's points divide by.
    smallest_page: u64,
}

/// The smallest page size any `first:` in this source's documents is bound to.
///
/// Read out of [`largest_page_sizes`] rather than copied, so a page-size constant that
/// changes moves this bound with it instead of leaving a stale divisor behind.
fn smallest_page_size() -> u64 {
    largest_page_sizes()
        .values()
        .copied()
        .min()
        .map(u64::from)
        .expect("this source binds at least one page size")
}

/// The smallest page size the document the record's row `name` names binds, read off the
/// variables its own `first:` arguments name — under the reconciliation's own bindings for a
/// reconciliation row — the bound the module documentation derives is
/// per call, so the call's own connections are what it divides by — or [`smallest_page_size`]
/// for a row naming no document this source declares, or one naming no page-size variable.
pub fn smallest_page_size_named(name: &str) -> u64 {
    let reconciling = name.strip_prefix("node-count and point-cost reconciliation while ");
    let described = reconciling.unwrap_or(name);
    let Some((document, _)) = onetaskgraph_github_projects::graphql::DOCUMENTS
        .iter()
        .find(|(_, description)| *description == described)
    else {
        return smallest_page_size();
    };
    // A reconciliation binds the page sizes it prices the document under, which are not every
    // page at its largest for the batched search.
    let sizes = if reconciling.is_some() {
        super::reconciliation_page_sizes()
    } else {
        largest_page_sizes()
    };
    document
        .match_indices("first:$")
        .filter_map(|(at, pattern)| {
            let rest = &document[at + pattern.len()..];
            let variable: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            sizes.get(&variable).copied().map(u64::from)
        })
        .min()
        .unwrap_or_else(smallest_page_size)
}

/// What one row of the record costs against the GraphQL budget, in points.
///
/// `1 + ceil(nodes / (smallest page size × 100))` per call — the smallest its own document
/// binds — which the module documentation derives from GitHub's published formula, summed over the row's calls. The record gives
/// one node total for the whole row rather than one per call, and
/// `Σ (1 + ceil(nᵢ/D)) ≤ k + Σ (nᵢ/D + 1) = 2k + N/D ≤ 2k + ceil(N/D)`, so the row is
/// charged `2 × requests + ceil(nodes / D)` — an upper bound on the per-call sum however
/// the row's nodes were distributed between its calls.
fn points(requests: u64, nodes: u64, smallest_page: u64) -> u64 {
    let divisor = smallest_page.saturating_mul(100);
    2_u64
        .saturating_mul(requests)
        .saturating_add(nodes.div_ceil(divisor))
}

/// Which budget a recorded call drew on, from the name the record carries it under.
///
/// A REST call is named by its endpoint — `GET /repos/{owner}/{repo}/labels` — so a name
/// that is a method and a path template is one, and everything else is a GraphQL document's
/// own description. Both halves are decided by the accounting's own parsers rather than by a
/// second reading of the same spelling.
fn budget_of(name: &str) -> Budget {
    let endpoint = name.split_once(' ').and_then(|(method, path)| {
        Method::parse(method).and_then(|method| Endpoint::parse(method, path))
    });
    if endpoint.is_some() {
        Budget::Rest
    } else {
        Budget::Graphql
    }
}

/// The per-call rows of the record.
fn rows(record: &str) -> Vec<Row> {
    record
        .lines()
        .skip_while(|line| line.trim() != PER_CALL)
        .skip(1)
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut fields = line.split_whitespace();
            let requests = fields
                .next()
                .and_then(|count| count.parse().ok())
                .unwrap_or_else(|| panic!("the record's row {line:?} begins with a call count"));
            let nodes = fields
                .next()
                .and_then(|nodes| nodes.parse().ok())
                .unwrap_or_else(|| panic!("the record's row {line:?} carries a node count"));
            let name = fields.collect::<Vec<_>>().join(" ");
            assert!(!name.is_empty(), "the record's row {line:?} names its call");
            Row {
                requests,
                nodes,
                budget: budget_of(&name),
                smallest_page: smallest_page_size_named(&name),
            }
        })
        .collect()
}

/// What this session is estimated to spend against each budget it draws on.
///
/// Points for GraphQL, requests for REST, which is what GitHub meters each in. Derived from
/// the record alone: no credential, no call to GitHub, and no figure taken from anywhere but
/// the branch's own measurement of the session that will run.
#[must_use]
pub fn estimate() -> BTreeMap<Budget, u64> {
    let mut estimated = BTreeMap::from([(Budget::Graphql, 0), (Budget::Rest, 0)]);
    for row in rows(SESSION_RECORD) {
        let cost = match row.budget {
            // Metered in requests, so a call is its own measure and the row is its count.
            Budget::Rest => row.requests,
            Budget::Graphql => points(row.requests, row.nodes, row.smallest_page),
        };
        *estimated.entry(row.budget).or_default() += cost;
    }
    estimated
}

/// What GitHub's rate-limit endpoint answers, in the shape its documentation records.
///
/// Built from the pinned names above rather than spelled out again, so the stand-ins that
/// prove the precondition and the parser that reads a real answer move together — and the
/// drift gate holds those names to `tests/fixtures/rate-limits.json`, which is where the
/// shape came from. A fixture that restated the shape independently would prove the parser
/// against a second guess at GitHub's contract rather than against GitHub's.
#[must_use]
pub fn documented_answer(
    limit: u64,
    graphql_remaining: u64,
    rest_remaining: u64,
    reset: u64,
) -> Value {
    let resource = |remaining: u64| {
        json!({LIMIT_FIELD: limit, REMAINING_FIELD: remaining, RESET_FIELD: reset,
               "used": limit.saturating_sub(remaining)})
    };
    json!({"resources": {
        REST_RESOURCE: resource(rest_remaining),
        GRAPHQL_RESOURCE: resource(graphql_remaining),
        // One resource beyond the two this session draws on, because GitHub's own answer
        // carries several and a parser that only worked against exactly two would be
        // proven by a fixture narrower than the world.
        "search": json!({LIMIT_FIELD: 30, REMAINING_FIELD: 30, RESET_FIELD: reset}),
    }})
}

/// The account's allowance for every budget, from GitHub's own rate-limit endpoint.
///
/// Recorded into `into` like any other request, which is what makes the gate's own cost
/// visible in the session report rather than assumed.
async fn read_allowance(token: &str, rest_host: &str, into: &Accounting) -> Result<Value, String> {
    let endpoint = Endpoint::parse(ALLOWANCE_METHOD, ALLOWANCE_ENDPOINT)
        .expect("GitHub's rate-limit endpoint is spelled like an endpoint template");
    let sent = reqwest::Client::new()
        .get(format!("{rest_host}{ALLOWANCE_ENDPOINT}"))
        .header("user-agent", "onetaskgraph-live-test")
        .header("accept", "application/vnd.github+json")
        .bearer_auth(token)
        .send()
        .await;
    super::record_rest_response(into, &endpoint, sent, &allowance_read()).await
}

/// One budget's allowance out of that answer, or why it is not there to read.
fn allowance_of(answered: &Result<Value, String>, resource: &str) -> Result<Allowance, String> {
    let answer = answered.as_ref().map_err(Clone::clone)?;
    let reported = answer
        .pointer(&format!("/resources/{resource}"))
        .ok_or_else(|| {
            format!(
                "GET {ALLOWANCE_ENDPOINT} answered without a resources.{resource} object, so this \
                 budget's allowance is unknown"
            )
        })?;
    let field = |name: &str| {
        reported
            .get(name)
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("GET {ALLOWANCE_ENDPOINT} reported no {resource} {name}"))
    };
    let (limit, remaining) = (field(LIMIT_FIELD)?, field(REMAINING_FIELD)?);
    // An allowance reporting more left than the whole of itself is one no API could
    // truthfully report, so it is a budget this session did not read rather than one it
    // decides on. `Allowance::read` is where that is refused; this names it.
    Allowance::read(limit, remaining, field(RESET_FIELD)?).ok_or_else(|| {
        format!(
            "GET {ALLOWANCE_ENDPOINT} reported {remaining} {resource} remaining of a whole \
             allowance of {limit}, which cannot both be true"
        )
    })
}

/// What the allowance read reported about the account, for the run's own output.
///
/// **An observation rather than a verdict**, and the credentialed half of the freeness
/// question the module documentation above cites GitHub's statement for. It reads one
/// response: the two budgets out of that answer's body, and the `x-ratelimit-*` headers the
/// same response carried. Not two reads compared — this account is shared, so another
/// consumer moving the allowance between two reads would say nothing either way — and no
/// conclusion is drawn here. A reader compares these figures with GitHub's sentence.
#[must_use]
pub fn observation(answered: &Result<Value, String>, carried: &RateLimit) -> String {
    let reported = |budget: Budget| {
        let resource = resource_of(budget);
        match allowance_of(answered, resource) {
            Ok(allowance) => format!(
                "resources.{resource} {} of {} remaining",
                allowance.remaining(),
                allowance.limit()
            ),
            Err(why) => format!("no resources.{resource} allowance ({why})"),
        }
    };
    let headers = match (carried.resource(), carried.remaining(), carried.limit()) {
        (Some(resource), Some(remaining), Some(limit)) => {
            format!("{remaining} of {limit} on the {resource} budget")
        }
        _ => "none of the rate-limit headers this accounting reads".to_owned(),
    };
    let read = allowance_read();
    format!(
        "{read} reported {}, {}; the same response's \
         own headers carried {headers}. GitHub's documentation of that endpoint says \
         \"Accessing this endpoint does not count against your REST API rate limit\"; \
         this is what the read reported when it ran, and not a verdict on that.",
        reported(Budget::Graphql),
        reported(Budget::Rest),
    )
}

/// What the pre-check admitted the session on, held for the second reading.
///
/// Only [`precondition`] makes one, so holding an `Admitted` means the free read was made
/// and every budget passed on it; [`recheck`] is what it is for.
#[derive(Debug)]
pub struct Admitted {
    /// What the session was admitted on under the 40% rule — one demand per budget, on the
    /// least reading of it — and every pause it has taken since, at admission and at every
    /// recheck. Behind a lock so a recheck can add its pauses through the shared reference
    /// every phase of the journey holds.
    admission: std::sync::Mutex<Admission>,
    /// The credential and the host the admission read with, which every recheck reads with
    /// again.
    token: String,
    rest_host: String,
    /// How many requests the accounting held once the allowance read was recorded, so the
    /// request recorded next is the session's first real call — whichever runs of this
    /// journey the same accounting has seen before, which a stand-in driving it several
    /// times in one test binary makes real.
    before: usize,
}

/// Ask GitHub what the account has left, and decide whether this session may start.
///
/// **These are a session's first requests, and its only ones before the decision**: the
/// three readings [`GitHubGauge`] makes — `GET /rate_limit`, the [`RATE_LIMIT_OBJECT`] and that
/// object's answer's headers — again after every pause the 40% rule takes. One [`Demand`] per
/// budget, with the estimate above and the least reading of that budget, is then held to
/// `affordable`, which is where the [`onetaskgraph_live::RETAINED_BUFFER`] arithmetic lives.
///
/// The estimates are recorded into `into` before the reads, so the report of a session that
/// does start carries them beside what it really spent.
///
/// What it returns is what it admitted the session on, for [`recheck`] to hold the session's
/// own first real call against: a session admitted here is not yet a session decided.
///
/// # Errors
///
/// When any budget's allowance could not be read, or when starting would dip into that
/// budget's retained buffer. Both are a [`Declined`]: a run that did not happen, which is
/// neither a pass nor a failing assertion. Nothing here retries or polls; what waits is the
/// 40% rule, for a reset still ahead.
pub async fn precondition(
    token: &str,
    rest_host: &str,
    into: &Accounting,
) -> Result<Admitted, Declined> {
    precondition_estimated(token, rest_host, into, estimate()).await
}

/// Approved allocations are design estimates, not observed savings or phase ceilings.
struct Design {
    admission: u64,
    schema: u64,
    reconciliation: u64,
    setup: u64,
    capabilities: u64,
    comments: u64,
    tokens: u64,
    /// The six `gh3` legs after the task-token leg, in the same phase. Like every allocation
    /// here, a reservation against the shared allowance rather than the measured ceiling
    /// `github-live-session-points` holds a session to; `tests/fixtures/session-cost.md` states
    /// what the legs measure and why this reserves more.
    facets: u64,
    cleanup: u64,
    orphans: u64,
    assets: u64,
    observations: u64,
}
const DESIGN: Design = Design {
    admission: 3,
    // Ten introspection documents, and two more for the board-copy surface they hold GitHub to.
    schema: 12,
    reconciliation: 20,
    // 14 for the fixture, plus 8 for the session's own board: the template lookup, the copy,
    // and up to six item-count reads while GitHub copies the template's draft items.
    setup: 22,
    capabilities: 42,
    comments: 12,
    tokens: 60,
    facets: 46,
    cleanup: 15,
    orphans: 2,
    // 85 for the copies, plus 6 for the asset session's own board: the template lookup, the
    // copy, up to three item-count reads and the deletion.
    assets: 91,
    observations: 18,
};

/// Remaining asset envelope after the combined admission, including owned cleanup.
pub const fn assets_remaining_design_points() -> u64 {
    DESIGN.assets + DESIGN.observations
}

/// The initial whole-job demand or the remainder after a successful main contribution.
pub const fn session_design_points(invocation: onetaskgraph_github_live::quota::EntryPoint) -> u64 {
    use onetaskgraph_github_live::quota::EntryPoint;
    let assets = DESIGN.admission + DESIGN.assets + DESIGN.observations;
    match invocation {
        EntryPoint::Assets => assets,
        EntryPoint::Main => {
            assets
                + DESIGN.schema
                + DESIGN.reconciliation
                + DESIGN.setup
                + DESIGN.capabilities
                + DESIGN.comments
                + DESIGN.tokens
                + DESIGN.facets
                + DESIGN.cleanup
                + DESIGN.orphans
        }
    }
}

/// Whole-lane design admission, independent of the node-count projection and actual bill.
/// The asset invocation retains the demand left after the successful main contribution.
pub async fn precondition_session(
    token: &str,
    rest_host: &str,
    into: &Accounting,
    invocation: onetaskgraph_github_live::quota::EntryPoint,
) -> Result<Admitted, Declined> {
    let points = session_design_points(invocation);
    precondition_estimated(
        token,
        rest_host,
        into,
        BTreeMap::from([(Budget::Graphql, points), (Budget::Rest, 26)]),
    )
    .await
}

/// The GraphQL points the credentialed `task status reconcile --dry-run` journey is designed to
/// spend: reading the board's fields, creating and filing two tasks with their fields, one
/// card write and one close each way, the closed-items reads the reconcile and its own check
/// make, and taking both tasks back — rounded up generously, because it is what refuses a run
/// rather than what a run spends. Forty-five of them are the wait for the board's `is:closed`
/// index to answer the two closed tasks: one one-point read a minute for at most forty-five
/// minutes.
pub const RECONCILE_DESIGN_POINTS: u64 = 85;

/// [`precondition_session`] for the reconcile journey, which records into no entry point's
/// session: the same one allowance read, deciding on [`RECONCILE_DESIGN_POINTS`].
///
/// # Errors
///
/// As [`precondition_session`].
pub async fn precondition_reconcile(
    token: &str,
    rest_host: &str,
    into: &Accounting,
) -> Result<Admitted, Declined> {
    precondition_estimated(
        token,
        rest_host,
        into,
        BTreeMap::from([
            (Budget::Graphql, RECONCILE_DESIGN_POINTS),
            (Budget::Rest, 1),
        ]),
    )
    .await
}

async fn precondition_estimated(
    token: &str,
    rest_host: &str,
    into: &Accounting,
    estimated: BTreeMap<Budget, u64>,
) -> Result<Admitted, Declined> {
    for (budget, cost) in &estimated {
        into.estimate(*budget, *cost);
    }
    let cost = |budget: Budget| estimated.get(&budget).copied().unwrap_or_default();
    let demands = [
        (metered(Budget::Graphql), cost(Budget::Graphql)),
        (metered(Budget::Rest), cost(Budget::Rest)),
    ];
    let mut gauge = GitHubGauge::new(token, rest_host, into);
    let admitted = Admission::admit(&mut gauge, &demands).await;
    // Printed whichever way the decision goes, because a run that declined is the run whose
    // allowance a reader most wants to see.
    if let Some((answered, carried)) = &gauge.observed {
        super::say(&observation(answered, carried));
    }
    let admission =
        admitted.map_err(|cause: Unaffordable| Declined::unaffordable(SESSION_NAME, cause))?;
    super::say(&admission.report(SESSION_NAME));
    Ok(Admitted {
        admission: std::sync::Mutex::new(admission),
        token: token.to_owned(),
        rest_host: rest_host.to_owned(),
        before: into.snapshot().total_requests(),
    })
}

/// GraphQL's own rate-limit object: the second of the three readings a budget is decided on.
///
/// GitHub's answer carries the GraphQL budget's `limit`, `remaining` and `resetAt` under
/// `data.rateLimit`. It is read beside `GET /rate_limit` rather than instead of it because the
/// two have been observed disagreeing about one credential by thousands of points in the same
/// minutes — `board-copy-speed-2026-10-18-spike-copy-timing-report` records the incident — so
/// neither is decided on alone: the least of them and of the last real answer's headers is.
/// It is a query and may cost a point, and it is recorded like every other request, so what
/// the gate costs is in every session report.
pub const RATE_LIMIT_OBJECT: &str = "query{rateLimit{cost limit remaining resetAt}}";

/// How that read is named, in the accounting and in every reason it is part of.
pub const RATE_LIMIT_OBJECT_READ: &str = "the GraphQL rateLimit object";

/// How long one window of either budget lasts: GitHub's primary limits are hourly.
pub const WINDOW_SECONDS: u64 = 3_600;

/// The clock a session's pauses are waited out on, and the UTC epoch second its origin stands
/// at — the system clock unless a stand-in has put the journey on a virtual one.
struct Waiting {
    clock: SharedClock,
    epoch_at_origin: u64,
}

static WAITING: std::sync::OnceLock<Waiting> = std::sync::OnceLock::new();

/// Put every pause this test binary's sessions take on `clock`, whose `now` is the UTC epoch
/// second `epoch_now` at the moment of this call — once per binary, before any session.
///
/// What a stand-in drives the 40% rule with: a virtual clock lets a pause of an hour cost no
/// real time, and its own `now` says how long the session waited.
pub fn wait_on(clock: SharedClock, epoch_now: u64) {
    let epoch_at_origin = epoch_now.saturating_sub(clock.now().as_secs());
    assert!(
        WAITING
            .set(Waiting {
                clock,
                epoch_at_origin,
            })
            .is_ok(),
        "a test binary's sessions wait on one clock"
    );
}

fn waiting() -> &'static Waiting {
    WAITING.get_or_init(|| {
        let clock = system_clock();
        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        Waiting {
            epoch_at_origin: epoch.saturating_sub(clock.now().as_secs()),
            clock,
        }
    })
}

/// The UTC epoch second it is on the clock this binary's sessions wait on.
#[must_use]
pub fn epoch_now() -> u64 {
    let waiting = waiting();
    waiting.epoch_at_origin + waiting.clock.now().as_secs()
}

/// How this lane reads its budgets for the 40% rule: `GET /rate_limit`, GraphQL's own
/// [`RATE_LIMIT_OBJECT`] and its answer's headers, and the headers of the last real answer
/// of the session a recheck names — every one recorded into the session's accounting.
pub struct GitHubGauge<'a> {
    token: String,
    rest_host: String,
    into: &'a Accounting,
    /// The headers of the last real answer of each budget, read by the recheck that made
    /// this gauge: what the session's own calls said, beside what the two reads say.
    latest: Vec<Reading>,
    /// What the last allowance read answered, and the headers its response carried.
    observed: Option<(Result<Value, String>, RateLimit)>,
}

impl<'a> GitHubGauge<'a> {
    /// A gauge reading with `token` against `rest_host`, recording into `into`.
    #[must_use]
    pub fn new(token: &str, rest_host: &str, into: &'a Accounting) -> Self {
        Self {
            token: token.to_owned(),
            rest_host: rest_host.to_owned(),
            into,
            latest: Vec::new(),
            observed: None,
        }
    }

    /// This gauge, also counting `reading` — the headers of a real answer the session made.
    #[must_use]
    pub fn with_answer(mut self, reading: Reading) -> Self {
        self.latest.push(reading);
        self
    }
}

impl Gauge for GitHubGauge<'_> {
    fn read(
        &mut self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<Reading>> + Send + '_>> {
        Box::pin(async move {
            let answered = read_allowance(&self.token, &self.rest_host, self.into).await;
            let carried = self
                .into
                .snapshot()
                .requests()
                .last()
                .map_or_else(RateLimit::default, |read| read.rate_limit().clone());
            let object = read_rate_limit_object(&self.token, &self.rest_host, self.into).await;
            // Its answer's headers are a real answer's word about the GraphQL budget — when
            // they say they are about that budget.
            let object_headers = self.into.snapshot().requests().last().and_then(|read| {
                let headers = read.rate_limit();
                if headers.resource() != Some(GRAPHQL_RESOURCE) {
                    return None;
                }
                Some(Allowance::read(
                    headers.limit()?,
                    headers.remaining()?,
                    headers.reset()?,
                ))
            });
            let graphql = metered(Budget::Graphql);
            let mut readings = vec![
                Reading::new(
                    graphql,
                    allowance_read(),
                    allowance_of(&answered, GRAPHQL_RESOURCE),
                ),
                Reading::new(graphql, RATE_LIMIT_OBJECT_READ, object_allowance(&object)),
                Reading::new(
                    metered(Budget::Rest),
                    allowance_read(),
                    allowance_of(&answered, REST_RESOURCE),
                ),
            ];
            if let Some(headers) = object_headers {
                readings.push(Reading::new(
                    graphql,
                    format!("the headers of {RATE_LIMIT_OBJECT_READ}"),
                    headers.ok_or_else(|| {
                        "its headers reported more remaining than the whole allowance".to_owned()
                    }),
                ));
            }
            readings.extend(self.latest.iter().cloned());
            self.observed = Some((answered, carried));
            readings
        })
    }

    fn now(&self) -> u64 {
        epoch_now()
    }

    fn wait_until(
        &mut self,
        until: u64,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        let wait = until.saturating_sub(epoch_now());
        // The session's own answers were read before the window this wait is for came back,
        // so after it they say nothing about the budget: only what is read again does.
        self.latest.clear();
        super::quota::paused(wait)
            .unwrap_or_else(|error| panic!("live-session quota pause cannot be recorded: {error}"));
        super::say(&format!(
            "the {SESSION_NAME} live session is pausing {wait} s, until {until} (UTC epoch \
             seconds), under the 40% rule"
        ));
        waiting().clock.sleep(std::time::Duration::from_secs(wait))
    }

    fn window(&self, _: Metered) -> u64 {
        WINDOW_SECONDS
    }
}

/// GraphQL's own rate-limit object, read and recorded into `into` like any other request.
async fn read_rate_limit_object(
    token: &str,
    rest_host: &str,
    into: &Accounting,
) -> Result<Value, String> {
    let sending = |reported_cost| {
        Request::graphql(
            RATE_LIMIT_OBJECT,
            &json!({}),
            Some(RATE_LIMIT_OBJECT_READ),
            reported_cost,
        )
    };
    let unanswered = || onetaskgraph_github_projects::accounting::ResponseOutcome::TransportError;
    // The GraphQL endpoint of the API the journey is pointed at when that is the API whose
    // REST host this reads, and the one beside the REST host otherwise — which is GitHub's
    // own arrangement, and a stand-in's that answers both on one host.
    let endpoint = super::ENDPOINTS
        .get()
        .filter(|set| set.rest_host == rest_host)
        .map_or_else(|| format!("{rest_host}/graphql"), |set| set.graphql.clone());
    let sent = reqwest::Client::new()
        .post(endpoint)
        .header("user-agent", "onetaskgraph-live-test")
        .bearer_auth(token)
        .json(&json!({"query": RATE_LIMIT_OBJECT, "variables": {}}))
        .send()
        .await;
    let response = match sent {
        Ok(response) => response,
        Err(error) => {
            into.record(
                sending(None)
                    .finished(Outcome::Refused, RateLimit::default())
                    .with_execution(Some(RATE_LIMIT_OBJECT.to_owned()), unanswered(), 1),
            );
            return Err(format!(
                "{RATE_LIMIT_OBJECT_READ} could not reach GitHub: {error}"
            ));
        }
    };
    let status = response.status();
    let limits = super::rate_limit_headers(&response);
    let exhausted = super::budget_exhausted(&response);
    let body = match response.text().await {
        Ok(body) => body,
        Err(error) => {
            into.record(
                sending(None)
                    .finished(Outcome::Refused, limits)
                    .with_execution(Some(RATE_LIMIT_OBJECT.to_owned()), unanswered(), 1),
            );
            return Err(format!(
                "{RATE_LIMIT_OBJECT_READ} returned no readable body: {error}"
            ));
        }
    };
    let parsed = serde_json::from_str::<Value>(&body);
    let refused = parsed
        .as_ref()
        .ok()
        .and_then(|answer| answer.get("errors"))
        .is_some_and(|errors| !errors.is_null());
    let outcome = if refused {
        Outcome::Refused
    } else {
        Outcome::of_response(status, exhausted, &body)
    };
    // Recorded as the journey records its own GraphQL calls: with the protocol's own outcome
    // and the price GitHub reported for it.
    let protocol = onetaskgraph_github_projects::accounting::ResponseOutcome::of_graphql_reply(
        status,
        parsed.as_ref().ok(),
    );
    let reported_cost = parsed
        .as_ref()
        .ok()
        .and_then(|answer| answer.pointer("/data/rateLimit/cost"))
        .and_then(Value::as_u64);
    into.record(
        sending(reported_cost)
            .finished(outcome, limits)
            .with_execution(Some(RATE_LIMIT_OBJECT.to_owned()), protocol, 1),
    );
    if !status.is_success() {
        return Err(format!(
            "{RATE_LIMIT_OBJECT_READ} failed with HTTP {status}: {body}"
        ));
    }
    parsed.map_err(|error| format!("{RATE_LIMIT_OBJECT_READ} returned invalid JSON: {error}"))
}

/// The GraphQL budget's allowance out of that object, or why it is not there to read.
fn object_allowance(answered: &Result<Value, String>) -> Result<Allowance, String> {
    let answer = answered.as_ref().map_err(Clone::clone)?;
    let object = answer
        .pointer("/data/rateLimit")
        .ok_or_else(|| format!("{RATE_LIMIT_OBJECT_READ} answered without data.rateLimit"))?;
    let field = |name: &str| {
        object
            .get(name)
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("{RATE_LIMIT_OBJECT_READ} reported no {name}"))
    };
    let reset = object
        .get("resetAt")
        .and_then(Value::as_str)
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .and_then(|at| u64::try_from(at.timestamp()).ok())
        .ok_or_else(|| format!("{RATE_LIMIT_OBJECT_READ} reported no readable resetAt"))?;
    let (limit, remaining) = (field("limit")?, field("remaining")?);
    Allowance::read(limit, remaining, reset).ok_or_else(|| {
        format!(
            "{RATE_LIMIT_OBJECT_READ} reported {remaining} remaining of a whole allowance of \
             {limit}, which cannot both be true"
        )
    })
}

/// How the session's first real call is named as a reading, beside [`allowance_read`].
#[must_use]
pub fn first_call_headers(call: &str) -> String {
    format!("the headers of the session's first real call, {call}")
}

/// What the session's first real call said about the budget it drew on.
enum Carried {
    /// Figures this session may decide on.
    Allowance(Allowance),
    /// A reading that declines the session outright, and why: a rate-limited refusal,
    /// whatever figures it carried, or an answer without an allowance this session could
    /// read. Nothing is decided on it because there is nothing to decide — it affords
    /// nothing.
    Declining(String),
    /// Nothing about the budget at all: the call was refused for something other than a
    /// rate limit and carried no figures — it never reached the host, or the host answered
    /// without them — which is a failure of that call's own and no evidence that the
    /// allowance is other than the endpoint claimed.
    NothingAboutTheBudget(String),
}

/// What one call's own headers say the budget it drew on holds, or why they do not decide.
///
/// Three things afford nothing here, and each is named in the reason rather than folded
/// into one. A call **refused for a rate limit** — whatever its headers carried, because a
/// refusal naming a limit while the headers still show room is the secondary limiter, which
/// nothing reports and every further attempt extends. A call **answered** with headers that
/// carried none of the figures, or figures the accounting refused to record because they
/// cannot all be true: an allowance this session could not read is not one it may assume,
/// exactly as the endpoint's own read is held to, and GitHub attaches these headers to every
/// answer it gives — so an answer without them is the observed shape, more used than the
/// whole allowance beside nothing remaining, or something between here and GitHub stripping
/// them, and the session cannot say it can afford itself on either. And, on the readable
/// figures, a remainder under the buffer — which is [`still_affordable`]'s to decide, not
/// this one's.
///
/// One thing is deliberately **not** a reason to decline: a call refused for something
/// other than a rate limit that carried no figures at all. That is a connection that never
/// reached the host, an outage answering without headers, a mis-pointed journey — and
/// each of those is a failure that has to read as one, where a decline says on its face
/// that the code under test is not at fault. Such a call says nothing about the budget, so
/// the session goes on with the reading it was admitted on and the refusal surfaces as
/// itself.
///
/// `reset` is taken from the call's own headers where they carried it and from the
/// reading the session was admitted on where they did not: it is the same window either
/// way, and a stand-in that reports a budget without saying when it comes back is not a
/// budget this session could not read.
fn carried_allowance(first: &Request, claimed: Allowance) -> Carried {
    let headers = first.rate_limit();
    let figures = match (headers.limit(), headers.remaining()) {
        (Some(limit), Some(remaining)) => {
            Allowance::read(limit, remaining, headers.reset().unwrap_or(claimed.reset()))
        }
        _ => None,
    };
    match (first.outcome(), figures) {
        (Outcome::RateLimited, Some(figures)) => Carried::Declining(format!(
            "it was refused for a rate limit, its headers reporting {} of {} remaining",
            figures.remaining(),
            figures.limit()
        )),
        (Outcome::RateLimited, None) => Carried::Declining(
            "it was refused for a rate limit, and its headers carried no allowance this \
             session could read"
                .to_owned(),
        ),
        (Outcome::Answered, None) => Carried::Declining(
            "it was answered and its headers carried no allowance this session could read"
                .to_owned(),
        ),
        (Outcome::Refused, None) => Carried::NothingAboutTheBudget(
            "it was refused for something other than a rate limit and carried no figures, \
             which says nothing about the budget"
                .to_owned(),
        ),
        (_, Some(figures)) => Carried::Allowance(figures),
    }
}

/// Decide the session again, on the headers its own first real call carried.
///
/// The first real call is the request `into` recorded right after the allowance read —
/// the journey's own accounting reads every response's `x-ratelimit-*` headers and records
/// them, so nothing here reads a response; it reads the record. The budget decided on is
/// the one that call drew on, which is the GraphQL budget for every call this journey makes
/// first, and what was admitted for that budget is held against what the call carried by
/// [`still_affordable`]: the same estimate, the same retained buffer, the same arithmetic.
///
/// Printed either way, as the first reading is, so a run says what its own request carried
/// beside what the endpoint claimed.
///
/// # Errors
///
/// When the second reading does not afford the session the first admitted — a
/// [`Declined`] naming both readings, which is a run that did not happen. Nothing is
/// written before this decides, so a session declined here leaves nothing behind. A call
/// that said nothing about the budget is not an error here: see [`carried_allowance`] for
/// which call that is and why it goes on.
///
/// # Panics
///
/// When no request was recorded after the allowance read: the re-check follows the
/// session's first real call, and asking before it is a defect in the journey rather than
/// a budget.
pub async fn recheck(admitted: &Admitted, into: &Accounting) -> Result<(), Declined> {
    let recorded = into.snapshot();
    let first = recorded
        .requests()
        .get(admitted.before)
        .expect("the re-check follows the session's first real call, and one was recorded");
    let demand = admitted
        .demands()
        .into_iter()
        .find(|demand| demand.metered() == metered(first.budget()))
        .expect("the pre-check admitted every budget this session draws on");
    let claimed = demand
        .allowance()
        .expect("the pre-check admitted this budget on an allowance it read");
    let carried_by = first_call_headers(first.name());
    let carried = match carried_allowance(first, claimed) {
        Carried::Allowance(allowance) => Ok(allowance),
        Carried::Declining(why) => Err(why),
        Carried::NothingAboutTheBudget(why) => {
            super::say(&format!(
                "{carried_by} {why}; the session goes on with what {} claimed, {} of {} {} \
                 remaining, and that call's refusal is reported as itself",
                allowance_read(),
                claimed.remaining(),
                claimed.limit(),
                demand.unit(),
            ));
            return Ok(());
        }
    };
    super::say(&format!(
        "{carried_by} {}; {} claimed {} of {} {} remaining",
        match &carried {
            Ok(carried) => format!(
                "reported {} of {} remaining",
                carried.remaining(),
                carried.limit()
            ),
            Err(why) => format!("carried no allowance to decide on: {why}"),
        },
        allowance_read(),
        claimed.remaining(),
        claimed.limit(),
        demand.unit(),
    ));
    let carried = match carried {
        // A call refused for a rate limit, or answered without figures, affords nothing:
        // declined on it, before any further read.
        Err(why) => {
            return still_affordable(&demand, &allowance_read(), Err(why), &carried_by)
                .map_err(|cause| Declined::unaffordable(SESSION_NAME, cause));
        }
        Ok(carried) => carried,
    };
    admitted
        .rechecked(
            into,
            vec![Reading::new(demand.metered(), carried_by, Ok(carried))],
            &[(demand.metered(), demand.estimated_cost())],
        )
        .await
}

impl Admitted {
    /// One demand per budget, on the reading the session was admitted on.
    #[must_use]
    pub fn demands(&self) -> Vec<Demand> {
        self.admission
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .demands()
    }

    /// Every pause the 40% rule has taken for this session, at admission and since.
    #[must_use]
    pub fn pauses(&self) -> Vec<onetaskgraph_live::Pause> {
        self.admission
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pauses()
            .to_vec()
    }

    /// The session's own report of its pauses, as [`Admission::report`] spells it.
    #[must_use]
    pub fn report(&self) -> String {
        self.admission
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .report(SESSION_NAME)
    }

    /// Decide the session again under the 40% rule — [`Admission::recheck`] through a
    /// [`GitHubGauge`] that also counts `answers`, the headers of the session's own last real
    /// answers — for `remaining`, each budget and what is still estimated of it, and print
    /// every pause it took.
    async fn rechecked(
        &self,
        into: &Accounting,
        answers: Vec<Reading>,
        remaining: &[(Metered, u64)],
    ) -> Result<(), Declined> {
        let mut admission = self
            .admission
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        // The least of every reading is at most what the session's own answers say, so where
        // one of them already declines it — and the 40% rule would not wait on it — reading
        // the budget again could only decline it too: it is declined on that answer, with no
        // further request.
        let now = epoch_now();
        for answer in &answers {
            let Ok(carried) = answer.allowance() else {
                continue;
            };
            let Some(cost) = remaining
                .iter()
                .find(|(metered, _)| *metered == answer.metered())
                .map(|(_, cost)| *cost)
            else {
                continue;
            };
            let Some(admitted) = admission
                .demands()
                .into_iter()
                .find(|demand| demand.metered() == answer.metered())
            else {
                continue;
            };
            let (Ok(claimed), onetaskgraph_live::pace::Pace::Go) = (
                admitted.allowance(),
                onetaskgraph_live::pace::pace(carried, cost, now, WINDOW_SECONDS),
            ) else {
                continue;
            };
            let owed = Demand::read(admitted.metered(), cost, claimed);
            let claimed_by = admission
                .admitted_by(admitted.metered())
                .unwrap_or_default()
                .to_owned();
            still_affordable(&owed, &claimed_by, Ok(carried), answer.by())
                .map_err(|cause| Declined::unaffordable(SESSION_NAME, cause))?;
        }
        let paused = admission.pauses().len();
        let mut gauge = answers.into_iter().fold(
            GitHubGauge::new(&self.token, &self.rest_host, into),
            GitHubGauge::with_answer,
        );
        let decided = admission.recheck(&mut gauge, remaining).await;
        for pause in &admission.pauses()[paused..] {
            super::say(&format!("the {SESSION_NAME} live session {pause}"));
        }
        *self
            .admission
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = admission;
        decided.map_err(|cause| Declined::unaffordable(SESSION_NAME, cause))
    }
}

/// Retire completed design allocations; these are estimates, never phase cost gates.
/// Admission (3), assets (85), and observations/retries (18) remain after main completion.
pub fn remaining_design_points(phase: onetaskgraph_github_live::quota::Phase) -> u64 {
    use onetaskgraph_github_live::quota::{EntryPoint, Phase};
    let total = session_design_points(EntryPoint::Main);
    let retired = match phase {
        Phase::Admission | Phase::Schema | Phase::Observation => 0,
        Phase::Reconciliation => DESIGN.schema,
        Phase::Setup => DESIGN.schema + DESIGN.reconciliation,
        Phase::Capabilities => DESIGN.schema + DESIGN.reconciliation + DESIGN.setup,
        Phase::CommentActivity => {
            DESIGN.schema + DESIGN.reconciliation + DESIGN.setup + DESIGN.capabilities
        }
        Phase::ChangeToken => {
            DESIGN.schema
                + DESIGN.reconciliation
                + DESIGN.setup
                + DESIGN.capabilities
                + DESIGN.comments
        }
        Phase::Cleanup => {
            DESIGN.schema
                + DESIGN.reconciliation
                + DESIGN.setup
                + DESIGN.capabilities
                + DESIGN.comments
                + DESIGN.tokens
                + DESIGN.facets
        }
        Phase::OrphanRecovery => {
            DESIGN.schema
                + DESIGN.reconciliation
                + DESIGN.setup
                + DESIGN.capabilities
                + DESIGN.comments
                + DESIGN.tokens
                + DESIGN.facets
                + DESIGN.cleanup
        }
        Phase::AssetSetup | Phase::AssetTask | Phase::AssetDocument => {
            return assets_remaining_design_points();
        }
    };
    total - retired
}

/// Attachment hosts are outside api.github.com's Core REST allowance. Their calls
/// remain metered as HTTP detail; any declared rate resource still governs its own budget.
fn recheck_budget(request: &Request) -> Result<Option<Budget>, String> {
    match request.call() {
        Call::Endpoint { endpoint }
            if matches!(
                endpoint.path(),
                "/user-attachments/assets" | "/user-attachments/assets/{asset}"
            ) =>
        {
            match request.rate_limit().resource() {
                None => Ok(None),
                Some("core") => Ok(Some(Budget::Rest)),
                Some("graphql") => Ok(Some(Budget::Graphql)),
                Some(resource) => Err(format!(
                    "attachment response declared an unknown allowance resource {resource:?}"
                )),
            }
        }
        _ => Ok(Some(request.budget())),
    }
}

/// Check the remaining job demand against already-received headers, with the shared 20% buffer.
/// Owned cleanup is always attempted by the caller even if this recheck refuses.
pub async fn recheck_remaining(
    admitted: &Admitted,
    into: &Accounting,
    remaining_points: u64,
) -> Result<(), Declined> {
    let recorded = into.snapshot();
    let mut answers = Vec::new();
    let mut remaining = Vec::new();
    for original in admitted.demands() {
        let budget = if original.metered() == metered(Budget::Graphql) {
            Budget::Graphql
        } else {
            Budget::Rest
        };
        let mut latest = None;
        for request in recorded.requests()[admitted.before..].iter().rev() {
            let carried_budget = recheck_budget(request).map_err(|why| {
                Declined::unaffordable(
                    SESSION_NAME,
                    Unaffordable::Unread {
                        metered: original.metered(),
                        why,
                    },
                )
            })?;
            if carried_budget == Some(budget) {
                latest = Some(request);
                break;
            }
        }
        let Some(request) = latest else {
            continue;
        };
        let claimed = original
            .allowance()
            .expect("admitted allowance was readable");
        let still = if budget == Budget::Graphql {
            remaining_points
        } else {
            original.estimated_cost()
        };
        let demand = Demand::read(original.metered(), still, claimed);
        let carried_by = format!(
            "headers of {} while retaining {still} {} of remaining design demand",
            request.name(),
            demand.unit()
        );
        match carried_allowance(request, claimed) {
            Carried::Allowance(allowance) => {
                answers.push(Reading::new(original.metered(), carried_by, Ok(allowance)));
            }
            Carried::Declining(why) => {
                return still_affordable(&demand, &allowance_read(), Err(why), &carried_by)
                    .map_err(|cause| Declined::unaffordable(SESSION_NAME, cause));
            }
            Carried::NothingAboutTheBudget(_) => continue,
        }
        remaining.push((original.metered(), still));
    }
    if remaining.is_empty() {
        return Ok(());
    }
    admitted.rechecked(into, answers, &remaining).await
}

/// The first executed schema request is already paid, so it no longer reserves demand.
pub async fn recheck_first_session(admitted: &Admitted, into: &Accounting) -> Result<(), Declined> {
    let snapshot = into.snapshot();
    let paid = snapshot
        .requests()
        .get(admitted.before)
        .and_then(onetaskgraph_github_projects::accounting::Request::reported_query_cost)
        .unwrap_or(0);
    recheck_remaining(
        admitted,
        into,
        session_design_points(onetaskgraph_github_live::quota::EntryPoint::Main)
            .saturating_sub(paid),
    )
    .await
}
