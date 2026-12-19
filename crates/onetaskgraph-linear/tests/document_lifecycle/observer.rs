//! A transport observer forwards requests unchanged and records only successful creates.
//!
//! Started [`guarded`], it also holds the lane to its run's [`Namespace`]: a request naming
//! another run's record is answered with that refusal and never reaches Linear.
use super::journal::Journal;
use super::namespace::Namespace;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::Arc,
};

#[allow(
    dead_code,
    reason = "this module is compiled into both lanes' test binaries, and the asset lane's only observer is the guarded one"
)]
pub fn start(upstream: &str, key: &str, journal: Journal) -> String {
    serve(upstream, key, journal, None)
}

/// [`start`], refusing every request outside `namespace`.
pub fn guarded(upstream: &str, key: &str, journal: Journal, namespace: Arc<Namespace>) -> String {
    serve(upstream, key, journal, Some(namespace))
}

fn serve(upstream: &str, key: &str, journal: Journal, namespace: Option<Arc<Namespace>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback observer");
    let endpoint = format!("http://{}/graphql", listener.local_addr().unwrap());
    let upstream = upstream.to_owned();
    let key = key.to_owned();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let client = reqwest::Client::new();
        'connections: for mut stream in listener.incoming().flatten() {
            let mut bytes = Vec::new();
            let mut buf = [0; 8192];
            let request: Value = loop {
                let n = match stream.read(&mut buf) {
                    Ok(0) | Err(_) => continue 'connections,
                    Ok(n) => n,
                };
                bytes.extend_from_slice(&buf[..n]);
                assert!(bytes.len() < 2_000_000, "bounded live request");
                if let Some(split) = bytes.windows(4).position(|b| b == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&bytes[..split]).to_ascii_lowercase();
                    let size: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: "))
                        .unwrap()
                        .parse()
                        .unwrap();
                    if bytes.len() >= split + 4 + size {
                        break serde_json::from_slice(&bytes[split + 4..split + 4 + size]).unwrap();
                    }
                }
            };
            if let Some(refusal) = namespace
                .as_ref()
                .and_then(|namespace| namespace.admit(&request).err())
            {
                let body = json!({"errors":[{"message":refusal}]}).to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 Refused\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                continue;
            }
            let response = runtime.block_on(
                client
                    .post(&upstream)
                    .header("Authorization", &key)
                    .json(&request)
                    .send(),
            );
            match response {
                Ok(response) => {
                    let status = response.status().as_u16();
                    let body = runtime.block_on(response.bytes()).unwrap();
                    if let Ok(value) = serde_json::from_slice::<Value>(&body) {
                        journal.observe(&request, &value);
                        if upstream.starts_with("https://") {
                            evidence::observed(&request, status, &value);
                        }
                        if let Some(namespace) = &namespace {
                            namespace.learn(&value);
                        }
                    }
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status} Observed\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(&body);
                }
                Err(_) => {
                    let _ = stream.write_all(b"HTTP/1.1 502 Upstream unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
            }
        }
    });
    endpoint
}

/// Temporary: what Linear answered about this run's throwaway documents and comment, for one run.
pub mod evidence {
    use serde_json::{Value, json};
    use std::io::Write;
    use std::sync::Mutex;

    static DOCUMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static COMMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

    fn say(line: &str) {
        // Written straight to the stream, which the test harness does not capture.
        let _ = writeln!(std::io::stderr(), "LINEAR-EVIDENCE {line}");
    }

    /// `text` with every address in it left out.
    fn unaddressed(text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find("https://") {
            out.push_str(&rest[..at]);
            out.push_str("<address>");
            let end = rest[at..]
                .find([')', '>', ' ', '"', '\n', '\\'])
                .map_or(rest.len(), |end| at + end);
            rest = &rest[end..];
        }
        out + rest
    }

    /// The named members alone, so no name, address or record of anybody else's is printed.
    fn kept(value: &Value) -> Value {
        const KEEP: [&str; 19] = [
            "data",
            "errors",
            "message",
            "extensions",
            "code",
            "type",
            "userPresentableMessage",
            "document",
            "comment",
            "comments",
            "nodes",
            "commentCreate",
            "commentUpdate",
            "commentDelete",
            "success",
            "id",
            "projectId",
            "body",
            "documentContentId",
        ];
        match value {
            Value::Object(members) => members
                .iter()
                .filter(|(name, _)| KEEP.contains(&name.as_str()))
                .map(|(name, value)| (name.clone(), kept(value)))
                .collect(),
            Value::Array(items) => items.iter().map(kept).collect(),
            Value::String(text) => json!(unaddressed(text)),
            other => other.clone(),
        }
    }

    pub fn observed(request: &Value, status: u16, answer: &Value) {
        let query = request["query"].as_str().unwrap_or_default();
        if let Some(id) = answer["data"]["documentCreate"]["document"]["id"].as_str() {
            DOCUMENTS.lock().unwrap().push(id.to_owned());
        }
        let variables = &request["variables"];
        if !variables["input"]["issueId"].is_null() {
            return;
        }
        if let Some(id) = answer["data"]["commentCreate"]["comment"]["id"].as_str() {
            COMMENTS.lock().unwrap().push(id.to_owned());
        }
        let ours = [
            "commentCreate(",
            "commentUpdate(",
            "commentDelete(",
            "comments(filter:",
        ]
        .iter()
        .any(|root| query.contains(root))
            || query.contains("comment(id:") && !query.contains("issue{id}");
        if ours {
            say(&format!("ASKED {}", unaddressed(query)));
            say(&format!("ANSWERED {status} {}", kept(answer)));
        }
    }

    /// Asks Linear for every document and comment this run created, once its cleanup is over.
    #[allow(
        dead_code,
        reason = "temporary: the asset lane compiles this module too and does not ask"
    )]
    pub async fn after_cleanup(endpoint: &str, key: &str) {
        let documents = DOCUMENTS.lock().unwrap().clone();
        let comments = COMMENTS.lock().unwrap().clone();
        say(&format!(
            "CREATED {} documents {documents:?} and {} document comments {comments:?}",
            documents.len(),
            comments.len()
        ));
        for (query, ids) in [
            ("query($id:String!){ document(id:$id){ id } }", documents),
            ("query($id:String!){ comment(id:$id){ id } }", comments),
        ] {
            for id in ids {
                let answer = reqwest::Client::new()
                    .post(endpoint)
                    .header("Authorization", key)
                    .json(&json!({"query": query, "variables": {"id": id}}))
                    .send()
                    .await
                    .expect("an answer after cleanup");
                let status = answer.status().as_u16();
                let body: Value = answer.json().await.expect("a JSON answer after cleanup");
                say(&format!(
                    "AFTER-CLEANUP {id} {query} -> {status} {}",
                    kept(&body)
                ));
            }
        }
    }
}
