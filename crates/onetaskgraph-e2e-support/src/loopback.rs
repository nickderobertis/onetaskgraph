//! Persistent HTTP/1.1 connections for a loopback server a journey's binary talks to — why
//! they are persistent is in AGENTS.md. A binary's requests share the one connection its
//! client keeps alive, and the server closes a connection only once its client has, or asked
//! it to, so a client is never handed back a connection the server already closed.

use std::io::{self, BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

/// One request read off a connection, and no byte of the one after it. Only [`read_request`]
/// makes one, so its body is always exactly what its head declares.
pub struct Request {
    head: String,
    body: Vec<u8>,
}

impl Request {
    /// The request line and every header, through the blank line that ends them.
    #[must_use]
    pub fn head(&self) -> &str {
        &self.head
    }

    /// Exactly the `Content-Length` bytes the head declares, or none when it declares none.
    #[must_use]
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// The request whole, as the client sent it.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        [self.head.as_bytes(), &self.body].concat()
    }

    /// The request line, `POST /graphql HTTP/1.1`.
    #[must_use]
    pub fn line(&self) -> &str {
        self.head.lines().next().unwrap_or_default()
    }

    /// The value of the header `name`, matched without regard to case.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim()
                .eq_ignore_ascii_case(name)
                .then_some(value.trim())
        })
    }

    /// Whether the client asked for its connection to end with this answer.
    fn closes(&self) -> bool {
        self.header("connection")
            .is_some_and(|value| value.eq_ignore_ascii_case("close"))
    }
}

/// The next request on `reader`, or `None` when the connection ended — or failed — before one
/// was whole, which is a client going away rather than a request, or when its `Content-Length`
/// is not a length, after which nothing on the connection can be framed. A response is read
/// the same way, its status line standing where a request's line does.
pub fn read_request(reader: &mut impl BufRead) -> Option<Request> {
    next_request(reader).ok().flatten()
}

/// [`read_request`], telling the connection ending where a request would begin — `Ok(None)`,
/// a client done with it — from a read that failed: the socket's own error, a connection that
/// ended part way through a request as `UnexpectedEof`, or as `InvalidData` a head that is not
/// HTTP/1.1 — a first line naming no `HTTP/` version, a header line with no colon — a
/// `Content-Length` that is not a length, or a `Transfer-Encoding`, whose framing nothing here
/// reads, so that its body is never taken for the next request.
///
/// # Errors
///
/// Whatever stopped a request being read whole.
pub fn next_request(reader: &mut impl BufRead) -> io::Result<Option<Request>> {
    let mut head = String::new();
    loop {
        let before = head.len();
        if reader.read_line(&mut head)? == 0 {
            if head.is_empty() {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the connection ended inside a request's head",
            ));
        }
        if matches!(&head[before..], "\r\n" | "\n") {
            break;
        }
    }
    let invalid = |what: String| io::Error::new(io::ErrorKind::InvalidData, what);
    let mut lines = head.lines();
    let first = lines.next().unwrap_or_default();
    if !(is_request_line(first) || is_status_line(first)) {
        return Err(invalid(format!(
            "{first:?} is neither an HTTP/1.x request line nor a status line"
        )));
    }
    for line in lines.filter(|line| !line.is_empty()) {
        let named = line.split_once(':').is_some_and(|(name, _)| {
            !name.is_empty()
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
        });
        if !named {
            return Err(invalid(format!(
                "the header line {line:?} does not begin with a header name and a colon"
            )));
        }
    }
    let mut request = Request {
        head,
        body: Vec::new(),
    };
    let lengths = request
        .head
        .lines()
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .map(|(_, value)| value.trim())
        .collect::<std::collections::BTreeSet<_>>();
    if lengths.len() > 1 {
        return Err(invalid(format!(
            "the Content-Length headers disagree: {lengths:?}"
        )));
    }
    if let Some(encoding) = request.header("transfer-encoding") {
        return Err(invalid(format!(
            "a Transfer-Encoding of {encoding:?} is framing this server does not read"
        )));
    }
    if let Some(length) = request.header("content-length") {
        let length = length.parse::<usize>().map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("a Content-Length of {length:?} is not a length"),
            )
        })?;
        request.body.resize(length, 0);
        reader.read_exact(&mut request.body)?;
    }
    Ok(Some(request))
}

/// `POST /graphql HTTP/1.1`: a method, a target and an HTTP/1.x version, one space apart.
fn is_request_line(line: &str) -> bool {
    let parts = line.split(' ').collect::<Vec<_>>();
    matches!(parts.as_slice(), [method, target, version]
        if !method.is_empty()
            && method.bytes().all(|byte| byte.is_ascii_uppercase())
            && !target.is_empty()
            && matches!(*version, "HTTP/1.0" | "HTTP/1.1"))
}

/// `HTTP/1.1 200 OK`: an HTTP/1.x version and a three-digit status, then any reason phrase.
fn is_status_line(line: &str) -> bool {
    let mut parts = line.splitn(3, ' ');
    matches!(parts.next(), Some("HTTP/1.0" | "HTTP/1.1"))
        && parts.next().is_some_and(|status| {
            status.len() == 3 && status.bytes().all(|byte| byte.is_ascii_digit())
        })
}

/// Serve `listener` on a thread of its own, each connection on another, answering each of its
/// requests in turn with what `answer` returns — a whole HTTP/1.1 response, as text or as bytes,
/// sent without a
/// `Connection: close` so the client keeps the connection — or, for `None`, closing that
/// connection with the request unanswered.
///
/// Counts each connection accepted on `accepted`, which the caller may already have handed out.
pub(crate) fn serve<A, R>(listener: TcpListener, accepted: Arc<AtomicUsize>, mut answer: A)
where
    A: FnMut(&Request) -> Option<R> + Send + 'static,
    R: Into<Vec<u8>>,
{
    serve_counting(
        listener,
        Arc::default(),
        accepted,
        move |request, stream| {
            let Some(reply) = answer(request) else {
                return After::Close;
            };
            let mut reply: Vec<u8> = reply.into();
            if request.closes() {
                // Said, so the client knows not to send another request on it.
                let after_status = reply
                    .windows(2)
                    .position(|pair| pair == b"\r\n")
                    .map_or(reply.len(), |at| at + 2);
                reply.splice(after_status..after_status, *b"Connection: close\r\n");
            }
            match stream.write_all(&reply) {
                Ok(()) => After::KeepOpen,
                // llmlint: ignore[changed_behavior_has_e2e] A write to a loopback peer fails only once the peer's reset has arrived, which no test can order against the write; the read side of the same reporting is held by tests/loopback_reads.rs.
                Err(error) => {
                    unheard("an answer could not be written", stream, &error);
                    After::Close
                }
            }
        },
    );
}

/// What a connection does once [`serve_with`]'s handler has answered one of its requests.
pub enum After {
    /// Waits for the client's next request.
    KeepOpen,
    /// Closes, the client having been answered — or deliberately not.
    Close,
}

/// [`serve`], for a handler that writes its own answer to the connection — bytes rather than
/// text, a body cut short, or a hold it must keep until the answer is written — and says
/// whether the connection stays open. One the client asked to close is closed either way.
///
/// `answer` runs for one request at a time across every connection, in the order the requests
/// arrive, so a server written for one connection at a time sees exactly what it saw before.
/// Returns the count of connections accepted.
pub fn serve_with<A>(listener: TcpListener, answer: A) -> Arc<AtomicUsize>
where
    A: FnMut(&Request, &mut TcpStream) -> After + Send + 'static,
{
    serve_until(listener, Arc::default(), answer)
}

/// [`serve_with`], until `stop` is set: the next connection accepted after it is, the one a
/// server's owner opens to wake it, ends the listening, and the listener with it.
pub fn serve_until<A>(listener: TcpListener, stop: Arc<AtomicBool>, answer: A) -> Arc<AtomicUsize>
where
    A: FnMut(&Request, &mut TcpStream) -> After + Send + 'static,
{
    let accepted = Arc::default();
    serve_counting(listener, stop, Arc::clone(&accepted), answer);
    accepted
}

/// [`serve_until`], counting each connection accepted on `counted`.
fn serve_counting<A>(
    listener: TcpListener,
    stop: Arc<AtomicBool>,
    counted: Arc<AtomicUsize>,
    answer: A,
) where
    A: FnMut(&Request, &mut TcpStream) -> After + Send + 'static,
{
    let answer = Arc::new(Mutex::new(answer));
    serve_connections(listener, stop, counted, move || {
        let answer = Arc::clone(&answer);
        // A poisoned lock is an answer that panicked, and the panic already says why; every
        // later request goes on being answered rather than repeating it.
        move |request: &Request, stream: &mut TcpStream| {
            (answer.lock().unwrap_or_else(PoisonError::into_inner))(request, stream)
        }
    });
}

/// [`serve_with`], for a server whose connections are answered side by side: each connection
/// accepted gets a handler of its own from `connected`, which answers that connection's
/// requests in turn while other connections' handlers answer theirs — for a proxy holding one
/// request until another arrives on a second connection. Returns the count of connections
/// accepted.
pub fn serve_each<C, A>(listener: TcpListener, connected: C) -> Arc<AtomicUsize>
where
    C: Fn() -> A + Send + 'static,
    A: FnMut(&Request, &mut TcpStream) -> After + Send + 'static,
{
    let accepted = Arc::default();
    serve_connections(listener, Arc::default(), Arc::clone(&accepted), connected);
    accepted
}

/// Accept on `listener` until `stop` is set, counting each connection on `counted` and serving
/// it on a thread of its own with the handler `connected` makes for it.
fn serve_connections<C, A>(
    listener: TcpListener,
    stop: Arc<AtomicBool>,
    counted: Arc<AtomicUsize>,
    connected: C,
) where
    C: Fn() -> A + Send + 'static,
    A: FnMut(&Request, &mut TcpStream) -> After + Send + 'static,
{
    thread::spawn(move || {
        // An accept that fails is a client that gave up before it was accepted, not a reason to
        // stop listening for every client after it — but it is said, since it is also what a
        // host short of sockets looks like from here.
        for stream in listener.incoming() {
            let stream = match stream {
                Ok(stream) => stream,
                // llmlint: ignore[changed_behavior_has_e2e] A loopback accept fails only for a connection reset before it was accepted or a host out of sockets, neither of which a test can provoke on Linux or macOS; this is the Windows failure it exists to name.
                Err(error) => {
                    report(format!(
                        "loopback server on {}: an accept failed: {error}",
                        listener
                            .local_addr()
                            .map_or_else(|_| "?".to_owned(), |at| at.to_string())
                    ));
                    continue;
                }
            };
            if stop.load(Ordering::SeqCst) {
                break;
            }
            counted.fetch_add(1, Ordering::SeqCst);
            let mut answer = connected();
            thread::spawn(move || {
                let reading = match stream.try_clone() {
                    Ok(reading) => reading,
                    // llmlint: ignore[changed_behavior_has_e2e] Duplicating a socket's handle fails only when the host is out of handles, which no test can arrange without starving the suite around it.
                    Err(error) => {
                        unheard("a connection could not be read", &stream, &error);
                        return;
                    }
                };
                let mut reader = BufReader::new(reading);
                let mut writer = stream;
                loop {
                    let request = match next_request(&mut reader) {
                        Ok(Some(request)) => request,
                        Ok(None) => return,
                        Err(error) => {
                            unheard("a request could not be read", &writer, &error);
                            return;
                        }
                    };
                    let after = answer(&request, &mut writer);
                    if matches!(after, After::Close) || request.closes() {
                        close_gracefully(&mut reader, &writer);
                        return;
                    }
                }
            });
        }
    });
}

/// How long a closing connection waits for its client to close its own side.
const CLOSE_DRAIN: std::time::Duration = std::time::Duration::from_secs(5);

/// End a connection with a FIN rather than a reset: stop writing, then read until the client
/// closes its side. Dropping a socket outright is an abortive close on Windows whenever any byte
/// the client sent is still unread, and the client then reports `os error 10054` instead of the
/// connection having closed — so which one it saw would depend on timing.
fn close_gracefully(reader: &mut BufReader<TcpStream>, writer: &TcpStream) {
    use std::io::Read;
    // A shutdown or a timeout that fails is a connection already gone, which is the end sought.
    let _ = writer.shutdown(std::net::Shutdown::Write);
    let _ = reader.get_ref().set_read_timeout(Some(CLOSE_DRAIN));
    let mut discarded = [0_u8; 4096];
    while matches!(reader.read(&mut discarded), Ok(read) if read > 0) {}
}

/// Every failure a loopback server or proxy in this process has reported, in order.
static REPORTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Say `line` on standard error — which the test harness shows beside the failure of the test
/// that started the server, and nowhere else — and keep it for [`reported`].
fn report(line: String) {
    eprintln!("{line}");
    REPORTED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(line);
}

/// Every failure a loopback server or proxy in this process has reported on standard error, in
/// the order it reported them.
#[must_use]
pub fn reported() -> Vec<String> {
    REPORTED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Report what went wrong on a connection the server was serving, naming both its ends.
fn unheard(what: &str, stream: &TcpStream, error: &io::Error) {
    let end = |at: io::Result<SocketAddr>| at.map_or_else(|_| "?".to_owned(), |at| at.to_string());
    report(format!(
        "loopback server on {}: {what} on the connection from {}: {error}",
        end(stream.local_addr()),
        end(stream.peer_addr())
    ));
}

/// One connection a proxy keeps to the server it forwards to, so that forwarding a client's
/// kept-alive connection does not cost a connection per request on the far side instead.
pub struct Upstream {
    address: SocketAddr,
    connection: Option<BufReader<TcpStream>>,
}

impl Upstream {
    /// A connection to `address`, opened by the first request forwarded.
    #[must_use]
    pub const fn new(address: SocketAddr) -> Self {
        Self {
            address,
            connection: None,
        }
    }

    /// Send `request` and read back the one response it is answered with, whole — or nothing,
    /// when the server could not be reached or closed the connection without an answer, which
    /// the next request then replaces.
    pub fn forward(&mut self, request: &[u8]) -> Vec<u8> {
        let failed = |what: &str, error: &io::Error| {
            report(format!(
                "loopback proxy to {}: {what}: {error}",
                self.address
            ));
            Vec::new()
        };
        let mut connection = match self.connection.take() {
            Some(connection) => connection,
            None => match TcpStream::connect(self.address) {
                Ok(stream) => BufReader::new(stream),
                Err(error) => return failed("could not connect", &error),
            },
        };
        // llmlint: ignore[changed_behavior_has_e2e] A send on a kept connection fails only once the server's reset has arrived, which no test can order against the send; a server closing it is otherwise seen at the read, which tests/loopback_reads.rs proves.
        if let Err(error) = connection.get_mut().write_all(request) {
            return failed("could not send a request", &error);
        }
        let response = match next_request(&mut connection) {
            Ok(Some(response)) => response,
            // Closed unanswered, which a server may do on purpose.
            Ok(None) => return Vec::new(),
            Err(error) => return failed("could not read an answer", &error),
        };
        let whole = response.bytes();
        if !response.closes() {
            self.connection = Some(connection);
        }
        whole
    }
}
