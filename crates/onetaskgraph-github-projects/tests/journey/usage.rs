//! Every HTTP request this source sends is one record in the usage store, and recording sends
//! none.
//!
//! The source runs in a process of its own for each operation, because what it records and
//! where is the environment's to say. Every request it sends reaches [`StandIn`], which stands
//! in front of this file's board: it keeps what it received and what it answered, gives each
//! answer rate-limit figures of its own, and does to a request what the board cannot — refuse
//! it, redirect it or close its connection.
//!
//! **[`OPERATIONS`] is the proof, and it is literal.** What each operation sends is written
//! there as it was before this source recorded anything, so a request recording sent would be
//! one too many even if it were recorded; and what each request is recorded as is written
//! beside it, so neither an empty store nor a send site that records nothing can pass.

use super::*;

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use onetaskgraph_plugin_api::{AssetName, AssetPayload, AssetWrite};
use onevcs_usage::{Kind, RateLimitSource, Record};
use sha2::{Digest, Sha256};

/// The token the source is configured with, and another its environment holds: every record is
/// of the first.
const CONFIGURED: &str = "github_pat_configured-fixture";
const AMBIENT: &str = "ghp_ambient-fixture";

/// Names the operation the process of [`one_operation`] performs, and where its board is.
const OPERATION: &str = "USAGE_JOURNEY_OPERATION";
const ENDPOINT: &str = "USAGE_JOURNEY_ENDPOINT";

/// What the stand-in does with the next request it would otherwise answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    /// Refuse the first attachment upload for an exhausted window.
    RefuseUpload,
    /// Redirect the first read of an attachment to another path of this origin.
    RedirectAttachment,
    /// Redirect every one.
    RedirectAttachmentForever,
    /// Redirect it to another origin.
    RedirectAttachmentAway,
    /// Redirect the first GraphQL request to another path of this origin, keeping its body.
    RedirectGraphql,
    /// Redirect it to another origin.
    RedirectGraphqlAway,
    /// Redirect it to an address that is not HTTP's.
    RedirectGraphqlOffHttp,
    /// Redirect it as GitHub's older statuses do, which turns a POST into a GET.
    RedirectGraphqlAsGet,
    /// Redirect every one.
    RedirectGraphqlForever,
    /// Close the connection of the first request having answered nothing.
    Close,
    /// Answer it, and close the connection before the whole of the body.
    Truncate,
    /// Answer it with this status line, these headers and this body.
    Answer(&'static str, &'static str, &'static str),
    /// Never answer it, and never close it.
    Hold,
    /// Answer the first request HTTP 200 refusing it for a rate limit, as the message says.
    Limited(&'static str),
}

struct Operation {
    name: &'static str,
    /// The library operation each record names.
    verb: &'static str,
    fault: Fault,
    /// Each request, as the stand-in receives it, and what its record says of it: its route,
    /// status, outcome, cost and the repository it names.
    sends: &'static [(&'static str, &'static str)],
}

impl Operation {
    /// Put `items`, which arrived as they came, in the order [`Self::sends`] writes them where
    /// this operation sends its requests together: a visibility check's two reads race, so
    /// neither arrives or is answered first by rule. One that is written nowhere goes last and
    /// stays to be refused; every other operation's order is left as it was.
    fn in_order<T>(
        &self,
        mut items: Vec<T>,
        is: impl Fn(&T, &(&'static str, &'static str)) -> bool,
    ) -> Vec<T> {
        if self.verb == "visibility" {
            items.sort_by_key(|item| {
                let written = self.sends.iter().position(|sent| is(item, sent));
                written.unwrap_or(self.sends.len())
            });
        }
        items
    }
}

const SECONDARY: &str =
    "You have exceeded a secondary rate limit. Please wait a few minutes before you try again.";
const PRIMARY: &str = "API rate limit exceeded for user ID 1.";

const OPERATIONS: [Operation; 10] = [
    Operation {
        name: "board read",
        verb: "query_tasks",
        fault: Fault::None,
        sends: &[
            (
                "POST /graphql reading the board",
                "/graphql 200 answered - 3 points reported -",
            ),
            (
                "POST /graphql searching this board's issues",
                "/graphql 200 answered - 3 points reported -",
            ),
        ],
    },
    Operation {
        name: "board write",
        verb: "set_task_status",
        fault: Fault::None,
        sends: &[
            (
                "POST /graphql reading one issue",
                "/graphql 200 answered - 3 points reported -",
            ),
            (
                "POST /graphql writing a board field",
                "/graphql 200 answered - 1 points lower-bound -",
            ),
        ],
    },
    Operation {
        name: "asset upload",
        verb: "upload_task_assets",
        fault: Fault::RefuseUpload,
        sends: &[
            (
                "POST /graphql reading the board's fields and the destination repository",
                "/graphql 200 answered - 3 points reported -",
            ),
            (
                "GET /repos/acme/work",
                "/repos/{owner}/{repo} 200 answered - 1 requests counted acme/work",
            ),
            (
                "POST /user-attachments/assets?name=diagram.png&content_type=image%2Fpng&repository_id=42",
                "/user-attachments/assets?content_type&name&repository_id 429 rate-limited primary 0 requests not-run -",
            ),
            (
                "POST /user-attachments/assets?name=diagram.png&content_type=image%2Fpng&repository_id=42",
                "/user-attachments/assets?content_type&name&repository_id 201 answered - 1 requests counted -",
            ),
            (
                "GET /user-attachments/assets/1",
                "/user-attachments/assets/{n} 200 answered - 1 requests counted -",
            ),
        ],
    },
    Operation {
        name: "attachment redirected",
        verb: "task_asset",
        fault: Fault::RedirectAttachment,
        sends: &[
            (
                "POST /graphql reading one issue",
                "/graphql 200 answered - 3 points reported -",
            ),
            (
                "GET /user-attachments/assets/held",
                "/user-attachments/assets/held 302 answered - 1 requests counted -",
            ),
            (
                "GET /moved/attachment",
                "/moved/attachment 200 answered - 1 requests counted -",
            ),
        ],
    },
    Operation {
        name: "API request redirected",
        verb: "get_task",
        fault: Fault::RedirectGraphql,
        sends: &[
            (
                "POST /graphql reading one issue",
                "/graphql 307 answered - 1 points lower-bound -",
            ),
            (
                "POST /moved/graphql reading one issue",
                "/graphql 200 answered - 3 points reported -",
            ),
        ],
    },
    Operation {
        name: "request left unanswered",
        verb: "get_task",
        fault: Fault::Close,
        sends: &[(
            "POST /graphql reading one issue",
            "/graphql - unanswered - 1 points lower-bound -",
        )],
    },
    Operation {
        name: "visibility check",
        verb: "visibility",
        fault: Fault::None,
        sends: &[
            (
                "POST /graphql reading whether the board's project is public",
                "/graphql 200 answered - 1 points reported -",
            ),
            (
                "GET /repos/acme/work",
                "/repos/{owner}/{repo} 200 answered - 1 requests counted acme/work",
            ),
        ],
    },
    Operation {
        name: "quota read",
        verb: "quota",
        fault: Fault::None,
        sends: &[(
            "GET /rate_limit",
            "/rate_limit 200 answered - 0 requests uncharged -",
        )],
    },
    Operation {
        name: "secondary rate limit",
        verb: "get_task",
        fault: Fault::Limited(SECONDARY),
        sends: &[(
            "POST /graphql reading one issue",
            "/graphql 200 rate-limited secondary 0 points not-run -",
        )],
    },
    Operation {
        name: "primary rate limit",
        verb: "get_task",
        fault: Fault::Limited(PRIMARY),
        sends: &[(
            "POST /graphql reading one issue",
            "/graphql 200 rate-limited primary 0 points not-run -",
        )],
    },
];

/// Refused where it arrives, so it is no part of the ten operations' workload.
const UNTRUSTED: Operation = Operation {
    name: "attachment redirected away",
    verb: "task_asset",
    fault: Fault::RedirectAttachmentAway,
    sends: &[
        (
            "POST /graphql reading one issue",
            "/graphql 200 answered - 3 points reported -",
        ),
        (
            "GET /user-attachments/assets/held",
            "/user-attachments/assets/held 302 answered - 1 requests counted -",
        ),
    ],
};

const FORWARDED_AWAY: Operation = Operation {
    name: "API request redirected away",
    verb: "get_task",
    fault: Fault::RedirectGraphqlAway,
    sends: &[("POST /graphql reading one issue", REDIRECTED)],
};

/// Without its document the request asks GraphQL nothing, so it is recorded as the read it is.
const TURNED_INTO_A_READ: Operation = Operation {
    name: "API request redirected as a read",
    verb: "get_task",
    fault: Fault::RedirectGraphqlAsGet,
    sends: &[
        (
            "POST /graphql reading one issue",
            "/graphql 302 answered - 1 points lower-bound -",
        ),
        (
            "GET /moved/graphql",
            "/moved/graphql 200 answered - 1 requests counted -",
        ),
    ],
};

/// The first request and the ten redirects of it the API client follows.
const REDIRECTED_FOREVER: Operation = Operation {
    name: "API request redirected forever",
    verb: "get_task",
    fault: Fault::RedirectGraphqlForever,
    sends: &[
        ("POST /graphql reading one issue", REDIRECTED),
        ("POST /moved/graphql reading one issue", REDIRECTED),
        ("POST /moved/graphql reading one issue", REDIRECTED),
        ("POST /moved/graphql reading one issue", REDIRECTED),
        ("POST /moved/graphql reading one issue", REDIRECTED),
        ("POST /moved/graphql reading one issue", REDIRECTED),
        ("POST /moved/graphql reading one issue", REDIRECTED),
        ("POST /moved/graphql reading one issue", REDIRECTED),
        ("POST /moved/graphql reading one issue", REDIRECTED),
        ("POST /moved/graphql reading one issue", REDIRECTED),
        ("POST /moved/graphql reading one issue", REDIRECTED),
    ],
};
const REDIRECTED: &str = "/graphql 307 answered - 1 points lower-bound -";

/// One request the stand-in received, and the figures it answered it with.
#[derive(Debug, Clone)]
struct Received {
    /// Its method and path, and for GraphQL the name of its document.
    line: String,
    /// Its request line and headers as they arrived.
    head: String,
    /// What was left of the window when it was answered, and which window; none where it was
    /// not answered.
    remaining: Option<(u32, &'static str)>,
}

#[derive(Default)]
struct Exchanges {
    fault: Option<Fault>,
    received: Vec<Received>,
}

/// The whole allowance each answer names; what is left falls by one with every answer, so no
/// two answers say the same.
const ALLOWANCE: u32 = 5_000;
const RESETS_AT: u32 = 1_775_000_000;
const ASSET: &str = "diagram.png";
const ASSET_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nnot really a picture";

/// GitHub, as the source reaches it: this file's board behind a server that keeps every
/// exchange and answers the REST and attachment requests the board has none of.
struct StandIn {
    origin: String,
    exchanges: Arc<Mutex<Exchanges>>,
    /// Another origin, and whether anything ever connected to it.
    foreign: TcpListener,
}

impl StandIn {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let foreign = TcpListener::bind("127.0.0.1:0").expect("a second loopback port");
        foreign.set_nonblocking(true).unwrap();
        let elsewhere = format!("http://{}/elsewhere.png", foreign.local_addr().unwrap());
        let held = json!({"onetaskgraph.assets": {ASSET: {
            "sha256": "0".repeat(64),
            "url": format!("{origin}/user-attachments/assets/held"),
        }}});
        let board = board(vec![Item::issue("I_task", "a step").status("Todo").body(
            &format!("as filed\n\n<!-- onetaskgraph.metadata\n{held}\n-->"),
        )]);
        board.state.lock().unwrap().limits.reported_query_cost = Some(3);
        let exchanges = Arc::new(Mutex::new(Exchanges::default()));
        let (kept, own) = (Arc::clone(&exchanges), origin.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                serve(&mut stream.unwrap(), &board, &kept, &own, &elsewhere);
            }
        });
        Self {
            origin,
            exchanges,
            foreign,
        }
    }

    /// What the stand-in receives while `operation` runs in a process of its own, under
    /// `environment` beside what every such process is given.
    fn run(&self, operation: &Operation, environment: &[(&str, &OsStr)]) -> Vec<Received> {
        self.run_at(&format!("{}/graphql", self.origin), operation, environment)
    }

    /// [`Self::run`], with the source configured to ask `endpoint`.
    fn run_at(
        &self,
        endpoint: &str,
        operation: &Operation,
        environment: &[(&str, &OsStr)],
    ) -> Vec<Received> {
        *self.exchanges.lock().unwrap() = Exchanges {
            fault: Some(operation.fault),
            received: Vec::new(),
        };
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["usage::one_operation", "--exact", "--nocapture"])
            .env_remove("ONEVCS_USAGE_DISABLE")
            .env_remove("GITHUB_ACTIONS")
            .env(OPERATION, operation.name)
            .env(ENDPOINT, endpoint)
            .env("GH_TOKEN", AMBIENT)
            .env("GITHUB_TOKEN", AMBIENT)
            .env(
                "ONEVCS_USAGE_LABELS",
                r#"{"orchestrator.node":"fixture-node","onetaskgraph.verb":"outer"}"#,
            )
            .envs(environment.iter().copied());
        let output = command.output().expect("the operation's process runs");
        assert!(
            output.status.success(),
            "{}: {}{}",
            operation.name,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let received = self.exchanges.lock().unwrap().received.clone();
        operation.in_order(received, |one, (line, _)| one.line == *line)
    }
}

/// Answer the one request `stream` carries.
fn serve(
    stream: &mut std::net::TcpStream,
    board: &Fixture,
    exchanges: &Mutex<Exchanges>,
    origin: &str,
    elsewhere: &str,
) {
    let Some((head, body)) = request(stream) else {
        return;
    };
    let mut words = head.split_whitespace();
    let (method, target) = (words.next().unwrap(), words.next().unwrap());
    assert!(
        head.contains(&format!("authorization: Bearer {CONFIGURED}")),
        "{method} {target} was not sent under the configured token"
    );
    let path = target.split('?').next().unwrap();
    let document = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|body| body["query"].as_str().map(str::to_owned));
    let line = match &document {
        Some(document) => format!("{method} {target} {}", inventory_name(document)),
        None => format!("{method} {target}"),
    };
    let mut exchanges = exchanges.lock().unwrap();
    let fault = exchanges.fault.unwrap_or(Fault::None);
    let applies = match fault {
        Fault::None => false,
        Fault::RefuseUpload => method == "POST" && document.is_none(),
        Fault::RedirectAttachment
        | Fault::RedirectAttachmentForever
        | Fault::RedirectAttachmentAway => document.is_none(),
        Fault::RedirectGraphql
        | Fault::RedirectGraphqlAway
        | Fault::RedirectGraphqlAsGet
        | Fault::RedirectGraphqlOffHttp
        | Fault::RedirectGraphqlForever
        | Fault::Close
        | Fault::Truncate
        | Fault::Answer(..)
        | Fault::Hold
        | Fault::Limited(_) => document.is_some(),
    };
    let fault = if applies { fault } else { Fault::None };
    let repeats = matches!(
        fault,
        Fault::RedirectGraphqlForever | Fault::RedirectAttachmentForever
    );
    if applies && !repeats {
        exchanges.fault = None;
    }
    let resource = if document.is_some() {
        "graphql"
    } else {
        "core"
    };
    let answered = u32::try_from(exchanges.received.len()).unwrap() + 1;
    let remaining = match fault {
        Fault::RefuseUpload => 0,
        _ => ALLOWANCE - answered,
    };
    exchanges.received.push(Received {
        line,
        head: head.clone(),
        remaining: (!matches!(fault, Fault::Close | Fault::Hold)).then_some((remaining, resource)),
    });
    drop(exchanges);
    let redirect = |status, to: &str| (status, format!("location: {to}\r\n"), Vec::new());
    let (status, headers, answer) = match fault {
        Fault::Close => return,
        Fault::Hold => {
            // Ends when the source, having given the request up, closes it.
            let _ = stream.read(&mut [0_u8; 1]);
            return;
        }
        Fault::Truncate => ("200 OK", String::new(), b"{\"data\":".to_vec()),
        Fault::Answer(status, headers, body) => {
            (status, headers.to_owned(), body.as_bytes().to_vec())
        }
        Fault::RefuseUpload => (
            "429 Too Many Requests",
            "retry-after: 1\r\n".to_owned(),
            b"{}".to_vec(),
        ),
        Fault::RedirectGraphqlOffHttp => {
            redirect("307 Temporary Redirect", "ftp://127.0.0.1/graphql")
        }
        Fault::RedirectAttachment | Fault::RedirectAttachmentForever => {
            redirect("302 Found", "/moved/attachment")
        }
        Fault::RedirectAttachmentAway => redirect("302 Found", elsewhere),
        Fault::RedirectGraphqlAsGet => redirect("302 Found", "/moved/graphql"),
        Fault::RedirectGraphqlAway => redirect("307 Temporary Redirect", elsewhere),
        Fault::RedirectGraphql | Fault::RedirectGraphqlForever => {
            redirect("307 Temporary Redirect", "/moved/graphql")
        }
        Fault::Limited(message) => (
            "200 OK",
            String::new(),
            json!({"errors":[{"type":"RATE_LIMITED","message":message}]})
                .to_string()
                .into_bytes(),
        ),
        Fault::None => {
            let (status, answer) = answer(method, path, document.as_deref(), &body, board, origin);
            (status, String::new(), answer)
        }
    };
    let head = format!(
        "HTTP/1.1 {status}\r\n{headers}x-ratelimit-limit: {ALLOWANCE}\r\n\
         x-ratelimit-remaining: {remaining}\r\nx-ratelimit-used: {}\r\n\
         x-ratelimit-reset: {RESETS_AT}\r\nx-ratelimit-resource: {resource}\r\n\
         content-length: {}\r\nconnection: close\r\n\r\n",
        ALLOWANCE - remaining,
        answer.len() + usize::from(fault == Fault::Truncate)
    );
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(&answer).unwrap();
}

/// One request's head and body, or none for a connection that carried nothing.
fn request(stream: &mut std::net::TcpStream) -> Option<(String, Vec<u8>)> {
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 4096];
    let mut whole = None;
    while whole.is_none_or(|whole| bytes.len() < whole) {
        let count = stream.read(&mut chunk).expect("the request arrives");
        if count == 0 && bytes.is_empty() {
            return None;
        }
        assert!(count > 0, "the request ended early");
        bytes.extend_from_slice(&chunk[..count]);
        if whole.is_none()
            && let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n")
        {
            let length = String::from_utf8_lossy(&bytes[..end])
                .lines()
                .find_map(|line| {
                    line.strip_prefix("content-length: ")
                        .map(|length| length.parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            whole = Some(end + 4 + length);
        }
    }
    let end = bytes.windows(4).position(|window| window == b"\r\n\r\n")?;
    Some((
        String::from_utf8(bytes[..end].to_vec()).unwrap(),
        bytes[end + 4..].to_vec(),
    ))
}

/// What GitHub answers a request nothing is done to: the board every GraphQL document it
/// holds an answer for, and the few REST addresses this journey reaches here.
fn answer(
    method: &str,
    path: &str,
    document: Option<&str>,
    body: &[u8],
    board: &Fixture,
    origin: &str,
) -> (&'static str, Vec<u8>) {
    let json = |value: Value| value.to_string().into_bytes();
    match (method, path, document) {
        (_, _, Some(document)) if document.contains("visibility:repositoryOwner") => (
            "200 OK",
            json(json!({"data":{"actualCost":{"cost":1},
                                "visibility":{"projectV2":{"public":false}}}})),
        ),
        (_, _, Some(_)) => ("200 OK", forwarded(board, body)),
        ("GET", "/repos/acme/work", None) => {
            ("200 OK", json(json!({"id":42,"visibility":"private"})))
        }
        ("GET", "/moved/graphql", None) => ("200 OK", json(json!({"data":{"node":null}}))),
        ("GET", "/rate_limit", None) => (
            "200 OK",
            json(json!({"resources":{"core":{"limit":ALLOWANCE,"used":1,
                        "remaining":ALLOWANCE - 1,"reset":RESETS_AT}}})),
        ),
        ("POST", "/user-attachments/assets", None) => (
            "201 Created",
            json(json!({"url":format!("{origin}/user-attachments/assets/1")})),
        ),
        ("GET", "/user-attachments/assets/1" | "/moved/attachment", None) => {
            ("200 OK", ASSET_BYTES.to_vec())
        }
        _ => panic!("nothing here answers {method} {path}"),
    }
}

/// What this file's board answers `body`, which it is asked under the token it knows.
fn forwarded(board: &Fixture, body: &[u8]) -> Vec<u8> {
    let address = board
        .endpoint
        .trim_start_matches("http://")
        .trim_end_matches("/graphql");
    let mut upstream = std::net::TcpStream::connect(address).expect("the board accepts");
    write!(
        upstream,
        "POST /graphql HTTP/1.1\r\nhost: {address}\r\nauthorization: Bearer test-token\r\n\
         content-length: {}\r\n\r\n",
        body.len()
    )
    .unwrap();
    upstream.write_all(body).unwrap();
    let mut answer = Vec::new();
    upstream.read_to_end(&mut answer).unwrap();
    let end = answer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("an HTTP answer");
    answer.split_off(end + 4)
}

/// The name this source's own inventory gives the document it sent.
fn inventory_name(sent: &str) -> &'static str {
    let plain = graphql::without_reported_cost(sent).unwrap_or_else(|| sent.to_owned());
    graphql::DOCUMENTS
        .iter()
        .find(|(document, _)| *document == graphql::inventoried(&plain))
        .map(|(_, name)| *name)
        .expect("every document this source sends is in its inventory")
}

struct Configured;
impl SecretResolver for Configured {
    fn get(&self, _: &str) -> Option<SecretString> {
        Some(CONFIGURED.into())
    }
}

/// The process each operation runs in: the real source, built as a program linking it builds
/// it, against the stand-in its environment names. Run as a test of its own it has nothing to
/// do.
#[tokio::test]
async fn one_operation() {
    let Ok(operation) = std::env::var(OPERATION) else {
        return;
    };
    let endpoint = std::env::var(ENDPOINT).expect("the stand-in's address");
    // Only the upload is waited out and sent again.
    let pacing = json!({"min_mutation_interval_ms": 0,
        "retry_budget_ms": if operation == "asset upload" { 5_000 } else { 0 }});
    let source = Plugin
        .build(
            &SourceName::new("plans").unwrap(),
            &fixture_config(&endpoint, &json!({ "pacing": pacing })),
            &Configured,
        )
        .expect("a usable configuration");
    let held = NativeId("I_task".into());
    let name = AssetName::new(ASSET).unwrap();
    match operation.as_str() {
        "board read" => {
            let tasks = source
                .query_tasks(&TaskQuery::default(), &page(10))
                .await
                .unwrap();
            assert_eq!(tasks.items.len(), 1);
        }
        "board write" => {
            source
                .set_task_status(&held, StatusCategory::InProgress)
                .await
                .unwrap()
                .expect("the board holds the task");
        }
        "asset upload" => {
            let write = ItemWrite {
                target: None,
                item: Task {
                    content: Some(format!("![the plan](./{ASSET})")),
                    ..task("ignored", "a step", status(StatusCategory::Todo, "Todo"))
                },
                depends_on: vec![],
            };
            let assets = AssetWrite {
                assets: vec![AssetPayload::of(name.clone(), ASSET_BYTES.to_vec())],
                recorded_assets: None,
            };
            let uploaded = source
                .upload_task_assets(&write, &assets)
                .await
                .unwrap()
                .expect("a new task's assets are uploaded before it is written");
            assert!(uploaded.0.contains_key(&name));
        }
        "attachment redirected" => {
            let bytes = source.task_asset(&held, &name).await.unwrap();
            assert_eq!(bytes.as_deref(), Some(ASSET_BYTES));
        }
        "attachment redirected away" => {
            let error = source.task_asset(&held, &name).await.unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("attachment redirect destination is not trusted"),
                "{error}"
            );
        }
        "API request redirected" | "API request redirected for good" => {
            assert!(source.get_task(&held).await.unwrap().is_some());
        }
        "request left unanswered" => {
            let error = source.get_task(&held).await.unwrap_err();
            assert!(matches!(error, SourceError::Unavailable { .. }), "{error}");
        }
        "visibility check" => {
            let target = WriteTarget::New {
                repositories: &[],
                project: None,
            };
            assert_eq!(
                source.visibility(&target).await.unwrap(),
                onetaskgraph_plugin_api::Visibility::Private
            );
        }
        "API request redirected away" | "API request redirected as a read" => {
            // A GET the document was left behind by reads no task.
            assert_eq!(source.get_task(&held).await.unwrap(), None);
        }
        "API request redirected forever" => {
            let error = source.get_task(&held).await.unwrap_err();
            assert!(error.to_string().contains("too many redirects"), "{error}");
        }
        "API request redirected off HTTP" => {
            let error = source.get_task(&held).await.unwrap_err();
            assert!(
                error.to_string().contains("URL scheme is not allowed"),
                "{error}"
            );
        }
        "attachment redirected forever" => {
            let error = source.task_asset(&held, &name).await.unwrap_err();
            assert!(
                error.to_string().contains("too many attachment redirects"),
                "{error}"
            );
        }
        "request given up" => {
            let asking = source.get_task(&held);
            let given_up = tokio::time::timeout(Duration::from_secs(1), asking).await;
            assert!(given_up.is_err(), "the stand-in answered");
        }
        "no connection" | "answer cut short" | "refused request" | "redirected nowhere" => {
            let error = source.get_task(&held).await.unwrap_err();
            assert!(matches!(error, SourceError::Unavailable { .. }), "{error}");
        }
        "quota read" => assert_eq!(source.quota().await.unwrap().len(), 1),
        "secondary rate limit" | "primary rate limit" => {
            let error = source.get_task(&held).await.unwrap_err();
            assert!(matches!(error, SourceError::RateLimited { .. }), "{error}");
        }
        other => panic!("{other} is no operation of this journey"),
    }
}

/// Every record of the store at `root`, in the order written.
fn records(root: &Path) -> Vec<Record> {
    let now = time::OffsetDateTime::now_utc();
    onevcs_usage::read(
        root,
        now - time::Duration::days(1),
        now + time::Duration::days(1),
    )
    .collect::<Result<_, _>>()
    .expect("every line of the store is a record")
}

/// `value` as the record's JSON spells it.
fn spelled(value: &impl serde::Serialize) -> String {
    match serde_json::to_value(value).unwrap() {
        Value::String(text) => text,
        Value::Null => "-".to_owned(),
        other => other.to_string(),
    }
}

/// What `record` says of its request, as [`Operation::sends`] writes it.
fn said(record: &Record) -> String {
    format!(
        "{} {} {} {} {} {} {} {}",
        record.route,
        spelled(&record.status),
        spelled(&record.outcome),
        spelled(&record.rate_limit_kind),
        record.cost.amount,
        spelled(&record.cost.unit),
        spelled(&record.cost.basis),
        spelled(&record.repository),
    )
}

/// Hold the store at `root` to one record for each request `operation` sent, each saying what
/// is written beside it, carrying the figures its own answer gave, and revealing no token.
fn assert_recorded(operation: &Operation, received: &[Received], root: &Path) {
    let records = operation.in_order(records(root), |one, (_, record)| said(one) == *record);
    let name = operation.name;
    let expected: Vec<&str> = operation.sends.iter().map(|(_, record)| *record).collect();
    assert_eq!(
        records.iter().map(said).collect::<Vec<_>>(),
        expected,
        "{name}"
    );
    let fingerprint: String = Sha256::digest(CONFIGURED)
        .iter()
        .take(4)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    for (record, received) in records.iter().zip(received) {
        let mut asked = received.line.splitn(3, ' ');
        assert_eq!(asked.next(), Some(record.method.as_str()), "{name}");
        let document = asked.nth(1);
        assert_eq!(record.kind == Kind::Graphql, document.is_some(), "{name}");
        // The longest names are cut to the record's own bound.
        let operation_named = record.operation.as_deref();
        match (operation_named, document) {
            (Some(named), Some(document)) => assert!(
                named == document
                    || (record.fields_truncated
                        && document.starts_with(named.trim_end_matches('…'))),
                "{name}: {named}"
            ),
            (named, document) => assert_eq!(named, document, "{name}"),
        }
        let read = record.rate_limit.as_ref().map(|read| {
            assert_eq!((read.limit, read.reset), (ALLOWANCE, RESETS_AT), "{name}");
            assert_eq!(read.used, ALLOWANCE - read.remaining, "{name}");
            let endpoint = record.route == "/rate_limit";
            let source = if endpoint {
                RateLimitSource::RateLimitEndpoint
            } else {
                RateLimitSource::Charged
            };
            assert_eq!(read.source, source, "{name}");
            (read.remaining, read.resource.as_str())
        });
        assert_eq!(read, received.remaining, "{name}");
        let credential = record
            .credential
            .as_ref()
            .expect("the token it was sent under");
        assert_eq!(credential.fingerprint.as_str(), fingerprint, "{name}");
        assert_eq!(credential.token_type, "fine-grained-pat", "{name}");
        assert_eq!(record.tool, "onetaskgraph", "{name}");
        assert_eq!(record.tool_version, env!("CARGO_PKG_VERSION"), "{name}");
        assert!(record.caller.starts_with("plugin"), "{}", record.caller);
        assert!(record.duration_ms.is_some(), "{name}");
        assert_eq!(record.ci, None, "{name}");
        assert_eq!(
            record.labels,
            BTreeMap::from([
                ("onetaskgraph.source".to_owned(), "plans".to_owned()),
                ("onetaskgraph.verb".to_owned(), operation.verb.to_owned()),
                ("orchestrator.node".to_owned(), "fixture-node".to_owned()),
            ]),
            "{name}"
        );
        let line = serde_json::to_string(record).unwrap();
        assert!(
            !line.contains(CONFIGURED) && !line.contains(AMBIENT),
            "{name} recorded a token: {line}"
        );
    }
}

fn lines(received: &[Received]) -> Vec<&str> {
    received.iter().map(|one| one.line.as_str()).collect()
}

/// Keep what each operation sent and what it needs, which `board-recording-added-requests`
/// reads.
fn save(operations: &[Value]) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../target/debug/telemetry/onetaskgraph-github-projects/board-recording-added-requests.json",
    );
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let saved = json!({"schema_version": 1, "operations": operations});
    std::fs::write(&path, format!("{saved:#}\n")).unwrap();
}

#[test]
fn every_request_the_source_sends_is_one_record_and_recording_sends_none() {
    let github = StandIn::start();
    let mut saved = Vec::new();
    let mut recorded = Vec::new();
    for operation in &OPERATIONS {
        let store = tempfile::tempdir().unwrap();
        let received = github.run(operation, &[("ONEVCS_USAGE_DIR", store.path().as_os_str())]);
        let expected: Vec<&str> = operation.sends.iter().map(|(sent, _)| *sent).collect();
        saved.push(
            json!({"operation": operation.name, "received": lines(&received),
                          "expected": expected}),
        );
        recorded.push((operation, expected, received, store));
    }
    save(&saved);
    for (operation, expected, received, store) in &recorded {
        assert_eq!(&lines(received), expected, "{}", operation.name);
        assert_recorded(operation, received, store.path());
    }
}

#[test]
fn a_source_told_to_record_nothing_sends_the_same_and_writes_nothing() {
    let github = StandIn::start();
    let store = tempfile::tempdir().unwrap();
    for operation in &OPERATIONS {
        let received = github.run(
            operation,
            &[
                ("ONEVCS_USAGE_DIR", store.path().as_os_str()),
                ("ONEVCS_USAGE_DISABLE", OsStr::new("1")),
            ],
        );
        let expected: Vec<&str> = operation.sends.iter().map(|(sent, _)| *sent).collect();
        assert_eq!(lines(&received), expected, "{}", operation.name);
    }
    assert_eq!(std::fs::read_dir(store.path()).unwrap().count(), 0);
}

#[test]
fn an_attachment_redirected_to_an_untrusted_destination_is_recorded_and_never_followed() {
    let github = StandIn::start();
    let store = tempfile::tempdir().unwrap();
    let received = github.run(
        &UNTRUSTED,
        &[("ONEVCS_USAGE_DIR", store.path().as_os_str())],
    );
    let expected: Vec<&str> = UNTRUSTED.sends.iter().map(|(sent, _)| *sent).collect();
    assert_eq!(lines(&received), expected);
    assert_recorded(&UNTRUSTED, &received, store.path());
    let contacted = github.foreign.accept();
    assert!(
        contacted.is_err_and(|error| error.kind() == std::io::ErrorKind::WouldBlock),
        "the untrusted destination was contacted"
    );
}

#[test]
fn an_api_request_is_followed_ten_times_and_no_further_each_hop_its_own_record() {
    let github = StandIn::start();
    let store = tempfile::tempdir().unwrap();
    let received = github.run(
        &REDIRECTED_FOREVER,
        &[("ONEVCS_USAGE_DIR", store.path().as_os_str())],
    );
    let expected: Vec<&str> = REDIRECTED_FOREVER
        .sends
        .iter()
        .map(|(sent, _)| *sent)
        .collect();
    assert_eq!(lines(&received), expected);
    assert_recorded(&REDIRECTED_FOREVER, &received, store.path());
}

/// The credential stays behind where a redirect leaves the origin it was sent to, and the
/// record of the request that went without it names none.
#[test]
fn an_api_request_redirected_to_another_origin_goes_and_is_recorded_without_the_token() {
    let github = StandIn::start();
    let store = tempfile::tempdir().unwrap();
    let foreign = github.foreign.try_clone().unwrap();
    let origin = github.foreign.local_addr().unwrap();
    let elsewhere = thread::spawn(move || {
        foreign.set_nonblocking(false).unwrap();
        let (mut stream, _) = foreign.accept().unwrap();
        let asked = request(&mut stream);
        let answer = r#"{"data":{"node":null}}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
            answer.len()
        )
        .unwrap();
        asked
    });
    let received = github.run(
        &FORWARDED_AWAY,
        &[("ONEVCS_USAGE_DIR", store.path().as_os_str())],
    );
    // Reached by now, so this only ends the wait of a run that never was.
    drop(std::net::TcpStream::connect(origin));
    let (head, body) = elsewhere.join().unwrap().expect("the redirect is followed");
    assert!(head.starts_with("POST /elsewhere.png "), "{head}");
    assert!(
        !head.to_ascii_lowercase().contains("authorization"),
        "{head}"
    );
    assert!(!body.is_empty(), "the document was not sent on");
    assert_eq!(received.len(), 1);
    let recorded = records(store.path());
    let credentials: Vec<bool> = recorded
        .iter()
        .map(|one| one.credential.is_some())
        .collect();
    assert_eq!(credentials, [true, false]);
    assert_eq!(
        recorded.iter().map(said).collect::<Vec<_>>(),
        [
            FORWARDED_AWAY.sends[0].1,
            "/graphql 200 answered - 1 points lower-bound -"
        ]
    );
}

#[test]
fn a_request_no_connection_could_be_made_for_was_never_sent_and_is_not_recorded() {
    let github = StandIn::start();
    let store = tempfile::tempdir().unwrap();
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap()
    };
    let unreachable = Operation {
        name: "no connection",
        verb: "get_task",
        fault: Fault::None,
        sends: &[],
    };
    github.run_at(
        &format!("http://{closed}/graphql"),
        &unreachable,
        &[("ONEVCS_USAGE_DIR", store.path().as_os_str())],
    );
    assert_eq!(records(store.path()), []);
}

#[test]
fn a_redirect_that_turns_a_post_into_a_get_leaves_the_document_behind() {
    let github = StandIn::start();
    let store = tempfile::tempdir().unwrap();
    let received = github.run(
        &TURNED_INTO_A_READ,
        &[("ONEVCS_USAGE_DIR", store.path().as_os_str())],
    );
    let expected: Vec<&str> = TURNED_INTO_A_READ
        .sends
        .iter()
        .map(|(sent, _)| *sent)
        .collect();
    assert_eq!(lines(&received), expected);
    assert_recorded(&TURNED_INTO_A_READ, &received, store.path());
    let read = received[1].head.to_ascii_lowercase();
    assert!(!read.contains("\ncontent-type:"), "{read}");
    assert!(!read.contains("\ncontent-length:"), "{read}");
    let referer = format!("\nreferer: {}/graphql", github.origin);
    assert!(read.contains(&referer), "{read}");
}

/// What the budget's own command makes of `recording`: its exit, what it reported and what it
/// said.
fn reported(recording: Option<&Value>) -> (bool, Option<Value>, String) {
    let directory = tempfile::tempdir().unwrap();
    let (saved, result) = (
        directory.path().join("recording.json"),
        directory.path().join("result.json"),
    );
    if let Some(recording) = recording {
        std::fs::write(&saved, recording.to_string()).unwrap();
    }
    let output = Command::new("node")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .arg("usage-requests-budget.mjs")
        .arg(&saved)
        .env("ONEBUDGETSPEC_RESULT", &result)
        .output()
        .expect("node runs");
    let report = std::fs::read(&result)
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok());
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    (output.status.success(), report, said)
}

#[test]
fn the_budget_reports_every_extra_request_and_nothing_for_a_recording_it_cannot_read() {
    let recording = json!({"schema_version": 1, "operations": [
        {"operation": "one more", "received": ["GET /a", "GET /a", "GET /b"],
         "expected": ["GET /a", "GET /b"]},
        // One short, which accounts for no request of the other's.
        {"operation": "one short", "received": ["GET /a"], "expected": ["GET /a", "GET /b"]},
    ]});
    let (succeeded, report, said) = reported(Some(&recording));
    assert!(succeeded, "{said}");
    let report = report.expect("a report");
    assert_eq!(report["value"], 1, "{report}");
    assert!(
        report["detail"]
            .as_str()
            .unwrap()
            .contains("one more: received 3, expected 2 (extra: GET /a)"),
        "{report}"
    );
    for (unreadable, why) in [
        (None, "cannot read the usage journey's recording"),
        (
            Some(json!({"schema_version": 1, "operations": []})),
            "is not a recording the usage journey wrote",
        ),
        (
            Some(json!({"schema_version": 2, "operations": recording["operations"]})),
            "is not a recording the usage journey wrote",
        ),
    ] {
        let (succeeded, report, said) = reported(unreadable.as_ref());
        assert!(!succeeded && report.is_none(), "{said}");
        assert!(said.contains(why), "{said}");
    }
}

/// Every status that redirects is followed as its own meaning has it, and one that says nowhere
/// to go is the answer.
#[test]
fn each_redirecting_status_is_followed_with_or_without_the_document_and_only_somewhere() {
    const SENT: &str = "POST /graphql reading one issue";
    const TO: &str = "location: /moved/graphql\r\n";
    const READ: (&str, &str) = (
        "GET /moved/graphql",
        "/moved/graphql 200 answered - 1 requests counted -",
    );
    const KEPT: (&str, &str) = (
        "POST /moved/graphql reading one issue",
        "/graphql 200 answered - 3 points reported -",
    );
    let redirected = |name, status, headers, sends| Operation {
        name,
        verb: "get_task",
        fault: Fault::Answer(status, headers, ""),
        sends,
    };
    let github = StandIn::start();
    for operation in [
        redirected(
            "API request redirected as a read",
            "301 Moved Permanently",
            TO,
            &[
                (SENT, "/graphql 301 answered - 1 points lower-bound -"),
                READ,
            ],
        ),
        redirected(
            "API request redirected as a read",
            "303 See Other",
            TO,
            &[
                (SENT, "/graphql 303 answered - 1 points lower-bound -"),
                READ,
            ],
        ),
        redirected(
            "API request redirected for good",
            "308 Permanent Redirect",
            TO,
            &[
                (SENT, "/graphql 308 answered - 1 points lower-bound -"),
                KEPT,
            ],
        ),
        redirected(
            "redirected nowhere",
            "307 Temporary Redirect",
            "",
            &[(SENT, REDIRECTED)],
        ),
        redirected(
            "redirected nowhere",
            "307 Temporary Redirect",
            "location: http://[\r\n",
            &[(SENT, REDIRECTED)],
        ),
    ] {
        let store = tempfile::tempdir().unwrap();
        let received = github.run(
            &operation,
            &[("ONEVCS_USAGE_DIR", store.path().as_os_str())],
        );
        let expected: Vec<&str> = operation.sends.iter().map(|(sent, _)| *sent).collect();
        assert_eq!(lines(&received), expected, "{:?}", operation.fault);
        assert_recorded(&operation, &received, store.path());
    }
}

#[test]
fn a_request_that_comes_to_no_whole_answer_is_recorded_with_what_was_heard_of_it() {
    const SENT: &str = "POST /graphql reading one issue";
    let github = StandIn::start();
    for operation in [
        Operation {
            name: "answer cut short",
            verb: "get_task",
            fault: Fault::Truncate,
            sends: &[(SENT, "/graphql 200 answered - 1 points lower-bound -")],
        },
        Operation {
            name: "refused request",
            verb: "get_task",
            fault: Fault::Answer("502 Bad Gateway", "", "{}"),
            sends: &[(SENT, "/graphql 502 refused - 1 points lower-bound -")],
        },
        // GitHub's own type says it was a limit; nothing says which.
        Operation {
            name: "refused request",
            verb: "get_task",
            fault: Fault::Answer(
                "400 Bad Request",
                "",
                r#"{"errors":[{"type":"RATE_LIMITED","message":"Slow down."}]}"#,
            ),
            sends: &[(SENT, "/graphql 400 rate-limited - 0 points not-run -")],
        },
        Operation {
            name: "request given up",
            verb: "get_task",
            fault: Fault::Hold,
            sends: &[(SENT, "/graphql - unanswered - 1 points lower-bound -")],
        },
    ] {
        let store = tempfile::tempdir().unwrap();
        let received = github.run(
            &operation,
            &[("ONEVCS_USAGE_DIR", store.path().as_os_str())],
        );
        assert_eq!(lines(&received), [SENT], "{}", operation.name);
        assert_recorded(&operation, &received, store.path());
    }
}

/// An attachment is asked for at ten addresses and no more, and nothing but HTTP is followed.
#[test]
fn a_redirect_past_the_attachment_limit_or_off_http_is_recorded_and_never_followed() {
    const MOVED: &str = "/moved/attachment 302 answered - 1 requests counted -";
    let github = StandIn::start();
    for operation in [
        Operation {
            name: "attachment redirected forever",
            verb: "task_asset",
            fault: Fault::RedirectAttachmentForever,
            sends: &[
                (
                    "POST /graphql reading one issue",
                    "/graphql 200 answered - 3 points reported -",
                ),
                (
                    "GET /user-attachments/assets/held",
                    "/user-attachments/assets/held 302 answered - 1 requests counted -",
                ),
                ("GET /moved/attachment", MOVED),
                ("GET /moved/attachment", MOVED),
                ("GET /moved/attachment", MOVED),
                ("GET /moved/attachment", MOVED),
                ("GET /moved/attachment", MOVED),
                ("GET /moved/attachment", MOVED),
                ("GET /moved/attachment", MOVED),
                ("GET /moved/attachment", MOVED),
                ("GET /moved/attachment", MOVED),
            ],
        },
        Operation {
            name: "API request redirected off HTTP",
            verb: "get_task",
            fault: Fault::RedirectGraphqlOffHttp,
            sends: &[("POST /graphql reading one issue", REDIRECTED)],
        },
    ] {
        let store = tempfile::tempdir().unwrap();
        let received = github.run(
            &operation,
            &[("ONEVCS_USAGE_DIR", store.path().as_os_str())],
        );
        let expected: Vec<&str> = operation.sends.iter().map(|(sent, _)| *sent).collect();
        assert_eq!(lines(&received), expected, "{}", operation.name);
        assert_recorded(&operation, &received, store.path());
    }
}
