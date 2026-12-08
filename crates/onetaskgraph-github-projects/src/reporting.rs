//! What became of each HTTP request this source sent: the report the program embedding the store
//! is handed, and the words a transport failure says for itself.
//!
//! Every request leaves through one of four places — [`GitHubProjectsSource::attempted`] for
//! GraphQL, the attachment requests, the quota read and the repository-visibility read — and
//! each starts a [`Sending`] as it sends and ends it however the request ended. The
//! [`RequestReport`] that makes is delivered to the caller's
//! [`RequestGate`](onetaskgraph_plugin_api::RequestGate) by the admission the request was sent
//! under; the same [`Sending`] is what a transport failure's message reads its circumstances
//! from, so a `onetaskgraph` used on its own, with no gate, is told the same three things.
//!
//! [`IDLE_CONNECTION_BOUND`] is here too, because the failure those circumstances most often
//! explain is the one it prevents.

use std::time::Duration;

use chrono::Utc;
use onetaskgraph_plugin_api::{RequestOutcome, RequestReport};
use secrecy::ExposeSecret;

use crate::GitHubProjectsSource;
use crate::accounting::Mode;

/// The longest a connection may sit idle in either of this source's clients and still be sent
/// on: past it the pool discards the connection at checkout and the request opens a new one.
///
/// **GitHub closes an idle connection long before reqwest's default of 90 seconds would give
/// it up.** Measured against `api.github.com` with reqwest 0.12.28 on a current-thread runtime
/// whose thread was parked for the whole pause: a connection was usable after 20 seconds idle
/// and closed by 30, and at 30, 50, 65 and 80 seconds the next request failed `connection
/// closed before message completed` — written onto a connection whose close nothing had read,
/// because nothing was driving the runtime. The 30-second failure was observed again on
/// 2026-12-08, on a request carrying no credential; one carrying a credential GitHub rejects is
/// answered `401` with `Connection: close`, so it leaves no connection to go idle and shows
/// nothing either way. Ten seconds is half the longest pause measured safe.
///
/// **It holds by the clock, not by noticing the close.** The pool compares an idle
/// connection's age with this bound when a request checks one out, so it holds when the
/// caller's runtime did not run at all during the pause — which is the case that fails, and
/// the one a connection task reading the close could never cover. `tests/idle_connection.rs`
/// drives exactly that.
pub const IDLE_CONNECTION_BOUND: Duration = Duration::from_secs(10);

/// The kinds of request this source reports, in [`RequestReport::kind`]'s open vocabulary.
pub(crate) mod kind {
    pub(crate) const QUERY: &str = "query";
    pub(crate) const MUTATION: &str = "mutation";
    pub(crate) const REST: &str = "rest";
    pub(crate) const ASSET: &str = "asset";
}

/// One request on its way out: what its report says so far, and when it left on this source's
/// clock.
pub(crate) struct Sending {
    report: RequestReport,
    started: Duration,
    /// Whether it reads or writes: a write's outcome is unknown when nobody read its answer.
    mode: Mode,
}

/// How a request ended, as [`GitHubProjectsSource::ended`] is told it.
pub(crate) enum End<'a> {
    /// A whole response was read: its status, the size of its body, and what it amounted to.
    Read {
        status: u16,
        bytes: usize,
        outcome: RequestOutcome,
    },
    /// No whole response was read: the status of the one whose headers arrived, if any did,
    /// and the transport error's text.
    Failed { status: Option<u16>, error: &'a str },
}

impl Sending {
    /// The circumstances a transport failure of this request states after what failed: that
    /// it was a write of unknown outcome, when it was one, and how long this source had been
    /// idle. Leads with whatever separates it from the words before it.
    pub(crate) fn circumstances(&self) -> String {
        let write = match self.mode {
            Mode::Write => " (a write: it may or may not have taken effect)",
            Mode::Read => "",
        };
        match self.report.idle_ms {
            Some(idle) => format!(
                "{write}, {} after this source's previous response",
                idle_time(Duration::from_millis(idle))
            ),
            None => format!("{write}, on this source's first request"),
        }
    }
}

/// An idle time as a person reads it: whole seconds once it is ten of them, tenths below.
fn idle_time(idle: Duration) -> String {
    if idle >= Duration::from_secs(10) {
        format!("{}s", idle.as_secs())
    } else {
        format!("{:.1}s", idle.as_secs_f64())
    }
}

fn milliseconds(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

impl GitHubProjectsSource {
    /// Start the report of a request being sent now: `operation` is its name in this source's
    /// own vocabulary, never a URL, and `request_bytes` the size of the body it carries.
    pub(crate) fn sending(
        &self,
        operation: &str,
        kind: &'static str,
        attempt: u32,
        request_bytes: usize,
        mode: Mode,
    ) -> Sending {
        let started = self.clock.now();
        let previous = *self
            .last_response
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut report =
            RequestReport::sent(self.name.as_str(), Utc::now(), operation, kind, attempt);
        report.request_bytes = u64::try_from(request_bytes).unwrap_or(u64::MAX);
        report.idle_ms = previous.map(|previous| milliseconds(started.saturating_sub(previous)));
        Sending {
            report,
            started,
            mode,
        }
    }

    /// The report of `sending`, ended as `end` says — and, when a whole response was read, the
    /// instant the next request's idle time is counted from.
    pub(crate) fn ended(&self, sending: Sending, end: End<'_>) -> RequestReport {
        let now = self.clock.now();
        let mut report = sending.report;
        report.elapsed_ms = milliseconds(now.saturating_sub(sending.started));
        match end {
            End::Read {
                status,
                bytes,
                outcome,
            } => {
                report.http_status = Some(status);
                report.response_bytes = Some(u64::try_from(bytes).unwrap_or(u64::MAX));
                report.outcome = outcome;
                *self
                    .last_response
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(now);
            }
            End::Failed { status, error } => {
                report.http_status = status;
                report.outcome = RequestOutcome::TransportError;
                report.error = Some(without_credential(error, self.token.expose_secret()));
            }
        }
        report
    }
}

/// `text` with the credential `token` taken out, wherever a transport error spelled it.
fn without_credential(text: &str, token: &str) -> String {
    if token.is_empty() {
        text.to_owned()
    } else {
        text.replace(token, "[credential]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_idle_time_reads_in_whole_seconds_from_ten_and_tenths_below() {
        assert_eq!(idle_time(Duration::from_millis(47_600)), "47s");
        assert_eq!(idle_time(Duration::from_millis(3_240)), "3.2s");
        assert_eq!(idle_time(Duration::ZERO), "0.0s");
    }

    #[test]
    fn a_transport_error_spelling_the_credential_is_reported_without_it() {
        assert_eq!(
            without_credential(
                "header Bearer ghp_secret was refused: ghp_secret",
                "ghp_secret"
            ),
            "header Bearer [credential] was refused: [credential]"
        );
        // No credential to take out leaves the text as it was, rather than marking every gap.
        assert_eq!(
            without_credential("connection closed", ""),
            "connection closed"
        );
    }
}
