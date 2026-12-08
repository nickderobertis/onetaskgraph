//! A request sent after an idle pause is answered, on a connection opened after the pause —
//! and a request whose connection closes unanswered says what it was doing, and is sent once.
//!
//! GitHub closes an idle connection well inside the ninety seconds a default client keeps one,
//! and a caller that pauses without driving its runtime — the engine's `plan review`, while its
//! judge runs — never reads that close: its next request was written onto the closed connection
//! and failed. The source holds both its clients' idle connections to
//! [`IDLE_CONNECTION_BOUND`] by the clock, and these cases drive the real source, built through
//! `SourcePlugin::build`, over a real loopback socket against a server that does to an idle
//! connection what GitHub does, sooner.
//!
//! The pause is real time, parked, on a current-thread runtime nothing drives: that is the
//! failure. So there is one pause, shared by the three sources it is proven over, and what is
//! asserted is events — which connection a request arrived on, and how many times — never a
//! duration.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use onetaskgraph_github_projects::{IDLE_CONNECTION_BOUND, Plugin};
use onetaskgraph_plugin_api::{
    AssetName, CommentBody, NativeId, NewComment, SecretResolver, SourceError, SourceName,
    SourcePlugin, TaskSource,
};
use secrecy::SecretString;
use serde_json::{Value, json};

/// How long the server leaves a connection idle before it closes it: well inside the bound.
const SERVER_IDLE: Duration = Duration::from_secs(2);

struct Secrets;
impl SecretResolver for Secrets {
    fn get(&self, var: &str) -> Option<SecretString> {
        (var == "GH_PROJECTS_TOKEN").then(|| "test-token".into())
    }
}

/// One request the server received: the connection it arrived on, numbered in the order the
/// server accepted them, its request line and its body.
#[derive(Debug, Clone)]
struct Received {
    connection: usize,
    line: String,
    body: String,
}

impl Received {
    fn is_mutation(&self) -> bool {
        serde_json::from_str::<Value>(&self.body)
            .ok()
            .and_then(|body| body["query"].as_str().map(str::to_owned))
            .is_some_and(|query| query.trim_start().starts_with("mutation"))
    }
}

/// What the server does with one request.
enum Reply {
    Json(Value),
    Bytes(&'static [u8]),
    /// Close the connection having answered nothing.
    Close,
}

#[derive(Default)]
struct Log {
    received: Vec<Received>,
    /// Every connection the server closed for sitting idle past [`SERVER_IDLE`].
    closed_idle: Vec<usize>,
}

struct Server {
    origin: String,
    log: Arc<Mutex<Log>>,
}

impl Server {
    /// A server answering each request with `answer`, closing every connection that sits idle
    /// past [`SERVER_IDLE`] — as GitHub closes one, without a word to the client.
    fn start(answer: impl Fn(&Received, &str) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let origin = format!("http://{}", listener.local_addr().expect("an address"));
        let log = Arc::new(Mutex::new(Log::default()));
        let (answer, held, served_at) = (Arc::new(answer), Arc::clone(&log), origin.clone());
        std::thread::spawn(move || {
            for (connection, stream) in listener.incoming().enumerate() {
                let Ok(stream) = stream else { return };
                let (answer, log, origin) =
                    (Arc::clone(&answer), Arc::clone(&held), served_at.clone());
                std::thread::spawn(move || serve(connection, stream, &log, &origin, &*answer));
            }
        });
        Self { origin, log }
    }

    fn endpoint(&self) -> String {
        format!("{}/graphql", self.origin)
    }

    fn received(&self) -> Vec<Received> {
        self.log.lock().unwrap().received.clone()
    }

    fn closed_idle(&self) -> Vec<usize> {
        self.log.lock().unwrap().closed_idle.clone()
    }

    fn source(&self) -> Box<dyn TaskSource> {
        Plugin
            .build(
                &SourceName::new("work").unwrap(),
                &json!({"owner":"octo-org","project_number":7,"endpoint":self.endpoint(),
                        "repository":"acme/work",
                        "pacing":{"min_mutation_interval_ms":0,"retry_budget_ms":0}}),
                &Secrets,
            )
            .expect("a usable configuration")
    }
}

/// Serve one connection: each request answered as `answer` says, until the client closes it,
/// a reply closes it, or it sits idle past [`SERVER_IDLE`].
fn serve(
    connection: usize,
    stream: TcpStream,
    log: &Mutex<Log>,
    origin: &str,
    answer: &(dyn Fn(&Received, &str) -> Reply + Send + Sync),
) {
    stream
        .set_read_timeout(Some(SERVER_IDLE))
        .expect("a read timeout");
    let mut writer = stream.try_clone().expect("the connection's write half");
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            // The client closed it.
            Ok(0) => return,
            Ok(_) => {}
            // Nothing arrived inside the interval: closed, unannounced.
            Err(_) => {
                log.lock().unwrap().closed_idle.push(connection);
                return;
            }
        }
        let mut length = 0;
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).expect("a request header");
            if header.trim_end().is_empty() {
                break;
            }
            if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().expect("a content length");
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).expect("the request's body");
        let received = Received {
            connection,
            line: line.trim_end().to_owned(),
            body: String::from_utf8(body).expect("a text body"),
        };
        log.lock().unwrap().received.push(received.clone());
        let (content_type, body) = match answer(&received, origin) {
            Reply::Json(value) => ("application/json", value.to_string().into_bytes()),
            Reply::Bytes(bytes) => ("image/png", bytes.to_vec()),
            Reply::Close => return,
        };
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        if writer
            .write_all(head.as_bytes())
            .and_then(|()| writer.write_all(&body))
            .is_err()
        {
            return;
        }
    }
}

const ASSET: &str = "diagram.png";
const ASSET_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nnot really a picture";

/// Issue `I_1` on the configured board, as one read of it by id answers — holding one
/// attachment, served at this server's own origin.
fn issue(origin: &str) -> Value {
    let assets = json!({"onetaskgraph.assets": {ASSET: {
        "sha256": "0".repeat(64),
        "url": format!("{origin}/user-attachments/assets/held"),
    }}});
    json!({"data":{"node":{"__typename":"Issue","id":"I_1","number":1043,"title":"a step",
        "body":format!("as filed\n\n<!-- onetaskgraph.metadata\n{assets}\n-->"),
        "url":"https://github.com/acme/work/issues/1043",
        "createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z",
        "state":"OPEN","stateReason":null,"repository":{"nameWithOwner":"acme/work"},
        "parent":null,"subIssuesSummary":{"total":0},
        "labels":{"nodes":[],"pageInfo":{"hasNextPage":false}},
        "projectItems":{"nodes":[{"id":"PVTI_1","project":{"id":"PVT_board","number":7},
            "fieldValues":{"nodes":[],"pageInfo":{"hasNextPage":false,"endCursor":null}}}],
            "pageInfo":{"hasNextPage":false,"endCursor":null}}}}})
}

fn comment_added() -> Value {
    json!({"data":{"addComment":{"subject":{"id":"I_1"},"commentEdge":{"node":{
        "id":"IC_1","author":{"__typename":"User","login":"ada"},
        "createdAt":"2026-01-02T00:00:00Z","updatedAt":"2026-01-02T00:00:00Z",
        "body":"noted","url":"https://github.com/acme/work/issues/1043#issuecomment-1"}}}}})
}

/// The board as GitHub answers these sources: the issue by id, a comment added, the attachment.
fn board(received: &Received, origin: &str) -> Reply {
    if received.line.starts_with("GET /user-attachments/assets/") {
        Reply::Bytes(ASSET_BYTES)
    } else if received.is_mutation() {
        Reply::Json(comment_added())
    } else {
        Reply::Json(issue(origin))
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
}

fn task() -> NativeId {
    NativeId("I_1".to_owned())
}

fn noted() -> NewComment {
    NewComment {
        author: None,
        body: CommentBody::new("noted").expect("a body"),
    }
}

fn said(error: SourceError) -> String {
    error.to_string()
}

#[test]
fn after_a_parked_pause_past_the_bound_each_request_is_answered_on_a_new_connection() {
    assert!(
        SERVER_IDLE < IDLE_CONNECTION_BOUND,
        "the server closes an idle connection before the source would give it up"
    );
    let runtime = runtime();
    // Three sources, each with a board of its own, so each case's connections are its own.
    let (reads, writes, attachments) = (
        Server::start(board),
        Server::start(board),
        Server::start(board),
    );
    let (reader, writer, attacher) = (reads.source(), writes.source(), attachments.source());
    let asset = AssetName::new(ASSET).expect("an asset name");

    // Before the pause, each source is answered, which leaves it holding open connections:
    // its API client's, and for the third its attachment client's too.
    runtime
        .block_on(reader.get_task(&task()))
        .expect("the read is answered")
        .expect("the task");
    runtime
        .block_on(writer.get_task(&task()))
        .expect("the read is answered")
        .expect("the task");
    assert_eq!(
        runtime
            .block_on(attacher.task_asset(&task(), &asset))
            .expect("the attachment is read")
            .as_deref(),
        Some(ASSET_BYTES)
    );
    let before = [&reads, &writes, &attachments].map(|server| server.received());
    assert!(
        before[2]
            .iter()
            .any(|request| request.line.starts_with("GET /user-attachments/")),
        "the attachment client holds a connection: {:?}",
        before[2]
    );

    // The pause: longer than the bound, the calling thread parked, the runtime not driven.
    std::thread::sleep(IDLE_CONNECTION_BOUND + Duration::from_secs(1));

    runtime
        .block_on(reader.get_task(&task()))
        .expect("a read after the pause is answered")
        .expect("the task");
    runtime
        .block_on(writer.add_comment(&task(), &noted()))
        .expect("a mutation after the pause is answered")
        .expect("the comment");
    assert_eq!(
        runtime
            .block_on(attacher.task_asset(&task(), &asset))
            .expect("an attachment read after the pause is answered")
            .as_deref(),
        Some(ASSET_BYTES)
    );

    for ((what, server), before) in [
        ("the read", &reads),
        ("the mutation", &writes),
        ("the attachment read", &attachments),
    ]
    .into_iter()
    .zip(&before)
    {
        let received = server.received();
        let earlier: Vec<usize> = before.iter().map(|request| request.connection).collect();
        let after = &received[before.len()..];
        assert!(!after.is_empty(), "{what} reached the server");
        // The server had closed every connection the source held when the pause began …
        let closed = server.closed_idle();
        for connection in &earlier {
            assert!(
                closed.contains(connection),
                "{what}: the server closed connection {connection} while it sat idle: {closed:?}"
            );
        }
        // … and each request after it arrived on one opened since.
        for request in after {
            assert!(
                !earlier.contains(&request.connection),
                "{what}: {} arrived on connection {}, which was open before the pause",
                request.line,
                request.connection
            );
        }
    }
    let attachment_reads = attachments
        .received()
        .iter()
        .filter(|request| request.line.starts_with("GET /user-attachments/"))
        .count();
    assert_eq!(attachment_reads, 2, "one before the pause and one after");
    let mutations = writes
        .received()
        .iter()
        .filter(|request| request.is_mutation())
        .count();
    assert_eq!(
        mutations, 1,
        "the server received the mutation exactly once"
    );
}

#[test]
fn a_mutation_whose_connection_closes_unanswered_says_what_it_was_and_is_sent_once() {
    let server = Server::start(|received, origin| {
        if received.is_mutation() {
            Reply::Close
        } else {
            board(received, origin)
        }
    });
    let source = server.source();
    let runtime = runtime();
    runtime
        .block_on(source.get_task(&task()))
        .expect("the read is answered")
        .expect("the task");
    let failure = said(
        runtime
            .block_on(source.add_comment(&task(), &noted()))
            .expect_err("the mutation's connection closed with nothing answered"),
    );
    let message = failure
        .split_once("GitHub GraphQL request failed")
        .map(|(_, rest)| rest)
        .unwrap_or_else(|| panic!("the leading words are kept: {failure}"));
    assert!(
        message.starts_with(" while adding a comment"),
        "it names the operation: {failure}"
    );
    assert!(
        message.contains("(a write: it may or may not have taken effect)"),
        "it says the write's outcome is unknown: {failure}"
    );
    // How long the source had been idle since the read before it, as seconds.
    let idle = message
        .split_once("s after this source's previous response: ")
        .and_then(|(before, _)| before.rsplit_once(", "))
        .map(|(_, seconds)| seconds)
        .unwrap_or_else(|| panic!("it states the idle time: {failure}"));
    assert!(idle.parse::<f64>().is_ok(), "{idle:?} in {failure}");
    let mutations = server
        .received()
        .iter()
        .filter(|request| request.is_mutation())
        .count();
    assert_eq!(
        mutations, 1,
        "a mutation whose send failed is never sent again"
    );
}
