//! Copies driven through the binary, including refusal, re-copy and virtual-time workloads.
use super::asset_board::{Board, Call, Kind, Refusal, Stage};
use onetaskgraph_e2e_support::{
    binary,
    clock::SimulatedClock,
    common::{Sandbox, stderr, stdout},
    fixtures::{GitHubBoardFields, document, github_projects_with_board},
    images,
};
use onetaskgraph_plugin_api::asset_sha256;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    process::{Child, Output, Stdio},
    time::{Duration, Instant},
};

struct Plan {
    sandbox: Sandbox,
    root: PathBuf,
    board: Board,
    github: GitHubBoardFields,
    clock: SimulatedClock,
    client: usize,
    config: Value,
}
impl Plan {
    fn new(clock: &SimulatedClock, client: usize, shared: Option<&Board>) -> Self {
        let sandbox = Sandbox::new();
        let (mut config, github) = github_projects_with_board(&sandbox);
        let board = Board::new(config["endpoint"].as_str().unwrap(), clock, client, shared);
        config["endpoint"] = json!(board.endpoint);
        config["pacing"] = json!({});
        let root = sandbox.subdirectory("notes");
        for directory in ["projects", "tasks", "documents"] {
            std::fs::create_dir_all(root.join(directory)).unwrap();
        }
        sandbox.project_document(&document(&json!({
            "notes": {"plugin":"local-md","config":{"root":root}},
            "board": {"plugin":"github-projects","config": config}
        })));
        Self {
            sandbox,
            root,
            board,
            github,
            clock: clock.clone(),
            client,
            config,
        }
    }
    fn author(
        &self,
        kind: &str,
        id: &str,
        parent: bool,
        sizes: &[usize],
        seed: u64,
    ) -> Vec<Vec<u8>> {
        let mut body = String::new();
        let directory = self.root.join(format!("{kind}s/{id}.assets"));
        std::fs::create_dir_all(&directory).unwrap();
        let bytes: Vec<_> = sizes
            .iter()
            .enumerate()
            .map(|(index, size)| {
                let bytes = images::png(seed + index as u64, *size);
                std::fs::write(directory.join(format!("shot-{index}.png")), &bytes).unwrap();
                body.push_str(&format!("![Written alt {index}](./shot-{index}.png)\n"));
                bytes
            })
            .collect();
        std::fs::write(
            self.root.join(format!("{kind}s/{id}.md")),
            format!(
                "---\ntitle: {id}\n{}{}---\n{body}",
                if kind == "task" || kind == "project" {
                    "status: todo\n"
                } else {
                    ""
                },
                if parent { "project: P\n" } else { "" }
            ),
        )
        .unwrap();
        bytes
    }
    /// [`Self::author`] again over a record a copy already linked, keeping the link that copy
    /// recorded in its front matter, so the next copy follows it to the record it updates — or
    /// [`Self::author`] alone, for a record not written yet.
    fn reauthor(&self, kind: &str, id: &str, sizes: &[usize], seed: u64) -> Vec<Vec<u8>> {
        let path = self.root.join(format!("{kind}s/{id}.md"));
        let Ok(linked) = std::fs::read_to_string(&path) else {
            return self.author(kind, id, false, sizes, seed);
        };
        let metadata = linked
            .strip_prefix("---\n")
            .and_then(|front| front.split_once("\n---\n"))
            .and_then(|(front, _)| front.find("metadata:").map(|at| front[at..].to_owned()))
            .unwrap_or_default();
        let bytes = self.author(kind, id, false, sizes, seed);
        let written = std::fs::read_to_string(&path).unwrap();
        let (front, body) = written
            .strip_prefix("---\n")
            .and_then(|rest| rest.split_once("---\n"))
            .unwrap();
        std::fs::write(&path, format!("---\n{front}{metadata}\n---\n{body}")).unwrap();
        bytes
    }
    fn spawn(&self, kind: &str, id: &str) -> Child {
        self.sandbox
            .subprocess(binary())
            .args([
                kind,
                "copy",
                &format!("notes:{id}"),
                "--to",
                "board",
                "--json",
            ])
            .envs(self.clock.client_env(self.client))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }
    fn copy(&self, kind: &str, id: &str) -> Value {
        let output = self.spawn(kind, id).wait_with_output().unwrap();
        success(&output)
    }
    fn assert_record(&self, report: &Value, source: &str, bytes: &[Vec<u8>]) -> Value {
        let destination = report["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["source"] == source)
            .unwrap()["destination"]
            .as_str()
            .unwrap();
        let id = destination.strip_prefix("board:").unwrap();
        let body = self.github.body(id);
        let body = body.as_str().unwrap();
        assert!(!body.contains("](./"), "unrewritten body: {body}");
        let output = self
            .sandbox
            .command()
            .args([
                if source.contains(":D") {
                    "document"
                } else {
                    "task"
                },
                "show",
                destination,
                "--json",
            ])
            .envs(self.clock.client_env(self.client))
            .assert()
            .get_output()
            .clone();
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let shown: Value = serde_json::from_str(&stdout(&output)).unwrap();
        let record = shown["items"][0]["item"]["metadata"]["onetaskgraph.assets"].clone();
        for (index, bytes) in bytes.iter().enumerate() {
            let upload = &record[format!("shot-{index}.png")];
            assert_eq!(upload["sha256"], asset_sha256(bytes));
            let url = upload["url"].as_str().unwrap();
            assert!(
                body.contains(&format!("![Written alt {index}]({url})")),
                "{body}"
            );
            let path = url
                .strip_prefix(self.board.endpoint.trim_end_matches("/graphql"))
                .unwrap();
            assert!(self.board.calls().iter().any(|call| {
                call.path == path
                    && call.status == 200
                    && call
                        .headers
                        .to_ascii_lowercase()
                        .contains("authorization: bearer test-token")
            }));
        }
        record
    }
    fn bundle_outputs(&self) -> Vec<Output> {
        let lease = self.clock.lease(self.client);
        let mut outputs = vec![self.spawn("project", "P").wait_with_output().unwrap()];
        for id in ["D-0", "D-1", "D-2"] {
            lease.wait_for_detach();
            outputs.push(self.spawn("document", id).wait_with_output().unwrap());
        }
        outputs
    }
    fn bundle(&self) -> Vec<Value> {
        self.bundle_outputs().iter().map(success).collect()
    }
    fn long(&self) -> Vec<Vec<u8>> {
        self.author("project", "P", false, &[], 0);
        for index in 0..7 {
            self.author("task", &format!("T-{index}"), true, &[], 0);
        }
        let mut bytes = Vec::new();
        for index in 0..3 {
            bytes.extend(self.author(
                "document",
                &format!("D-{index}"),
                true,
                if index < 2 { &[480_000; 12] } else { &[] },
                (index * 20) as u64 + self.client as u64 * 100,
            ));
        }
        bytes
    }
}
fn success(output: &Output) -> Value {
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}\n{}",
        stdout(output),
        stderr(output)
    );
    serde_json::from_str(&stdout(output)).unwrap()
}
fn uploads(calls: &[Call]) -> Vec<&Call> {
    calls
        .iter()
        .filter(|call| call.path.starts_with("/user-attachments/assets?"))
        .collect()
}
fn attachment_reads(calls: &[Call]) -> usize {
    calls
        .iter()
        .filter(|call| call.path.starts_with("/user-attachments/assets/"))
        .count()
}
fn record(
    budget: &str,
    value: f64,
    workload: super::budget_runner::Workload,
    copies: &[Vec<Vec<u8>>],
) {
    let workload = workload.label();
    let directory = super::budget_runner::directory();
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(onetaskgraph_e2e_support::telemetry::file_in(&directory,budget), serde_json::to_vec(&json!({
        "budget":budget,"value":value,"detail":"Requests and simulated time observed by the real binary's loopback endpoint",
        "workload":workload,"repetitions":if workload=="unchanged" {3} else {1},"images":copies.iter().map(|copy|copy.iter().map(Vec::len).collect::<Vec<_>>()).collect::<Vec<_>>()
    })).unwrap()).unwrap();
}

#[test]
fn task_and_document_assets_are_uploaded_verified_reused_and_replaced() {
    let clock = SimulatedClock::start(1);
    let plan = Plan::new(&clock, 0, None);
    let docs = plan.author(
        "document",
        "D",
        false,
        &[55_000, 100_000, 200_000, 300_000, 400_000, 480_000],
        10,
    );
    let tasks = plan.author("task", "T", false, &[50_500, 480_000], 30);
    let mut new_requests = 0;
    let mut records = Vec::new();
    for (kind, id, bytes) in [("document", "D", &docs), ("task", "T", &tasks)] {
        let before = plan.board.calls().len();
        let report = plan.copy(kind, id);
        let calls = plan.board.calls();
        let calls = &calls[before..];
        assert_eq!(uploads(calls).len(), bytes.len());
        assert_eq!(attachment_reads(calls), bytes.len());
        for (index, call) in uploads(calls).iter().enumerate() {
            assert!(call.path.contains(&format!("name=shot-{index}.png")));
            assert!(call.path.contains("content_type=image%2Fpng"));
            assert!(call.path.contains("repository_id=123456"));
            assert_eq!(&call.bytes, &bytes[index], "the server receives every byte");
        }
        new_requests += uploads(calls).len() + attachment_reads(calls);
        records.push(plan.assert_record(&report, &format!("notes:{id}"), bytes));
    }
    // Two copies' requests through the proxy, two processes apart, reach the board behind it
    // over the one connection the proxy keeps to it.
    assert_eq!(
        plan.github.connections(),
        1,
        "the proxy opened a connection to the board per request rather than keeping one"
    );
    // A copy creating a record reads the repository's numeric id beside the board's fields, in
    // the one read that finds nothing copied there yet, so it sends no repository read at all.
    assert_eq!(
        plan.board
            .calls()
            .iter()
            .filter(|call| call.path.starts_with("/repos/"))
            .count(),
        0,
        "no repository read where a create's own context read carried its id"
    );
    record(
        "github-asset-requests-per-new-asset",
        new_requests as f64 / 8.0,
        super::budget_runner::Workload::New,
        &[docs.clone(), tasks.clone()],
    );
    let before = plan.board.calls().len();
    for _ in 0..3 {
        for (kind, id, bytes) in [("document", "D", &docs), ("task", "T", &tasks)] {
            let report = plan.copy(kind, id);
            plan.assert_record(&report, &format!("notes:{id}"), bytes);
        }
    }
    let calls = plan.board.calls();
    assert!(uploads(&calls[before..]).is_empty());
    assert_eq!(attachment_reads(&calls[before..]), 0);
    record(
        "github-asset-requests-per-unchanged-asset",
        0.0,
        super::budget_runner::Workload::Unchanged,
        &[docs.clone(), tasks.clone()],
    );
    for (position, kind, id, mut bytes) in [(0, "document", "D", docs), (1, "task", "T", tasks)] {
        bytes[0] = images::png(90 + position as u64, 250_000);
        std::fs::write(
            plan.root.join(format!("{kind}s/{id}.assets/shot-0.png")),
            &bytes[0],
        )
        .unwrap();
        let before = plan.board.calls().len();
        let report = plan.copy(kind, id);
        let calls = plan.board.calls();
        assert_eq!(uploads(&calls[before..]).len(), 1);
        assert_eq!(attachment_reads(&calls[before..]), 1);
        // One repository read per fresh binary instance updating a record with a new image:
        // nothing it read before the upload carried the repository's numeric id.
        assert_eq!(
            calls[before..]
                .iter()
                .filter(|call| call.path.starts_with("/repos/"))
                .count(),
            1,
            "one repository read per fresh binary instance"
        );
        let changed = plan.assert_record(&report, &format!("notes:{id}"), &bytes);
        assert_ne!(changed["shot-0.png"], records[position]["shot-0.png"]);
        for index in 1..bytes.len() {
            assert_eq!(
                changed[format!("shot-{index}.png")],
                records[position][format!("shot-{index}.png")]
            );
        }
    }
    // An unpublished attachment is private: anonymous 404 beside an authenticated 200.
    let path = plan
        .board
        .calls()
        .iter()
        .find(|call| call.path.starts_with("/user-attachments/assets/"))
        .unwrap()
        .path
        .clone();
    let address = plan
        .board
        .endpoint
        .strip_prefix("http://")
        .unwrap()
        .split('/')
        .next()
        .unwrap();
    let mut stream = std::net::TcpStream::connect(address).unwrap();
    use std::io::{Read, Write};
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 404"), "{response}");
}

#[test]
fn a_reviewed_task_uploads_its_assets_ahead_of_its_create_and_lands_its_review_valid() {
    let clock = SimulatedClock::start(1);
    let plan = Plan::new(&clock, 0, None);
    let bytes = plan.author("task", "T", false, &[50_500, 120_000], 40);
    let binary_json = |args: &[&str]| -> Value {
        let output = plan
            .sandbox
            .command()
            .args(args)
            .envs(plan.clock.client_env(plan.client))
            .assert()
            .get_output()
            .clone();
        success(&output)
    };
    let review = ["--kind", "plan-review", "--bar", "bar-1", "--json"];
    let attested = binary_json(
        &[
            ["task", "attest", "notes:T", "--by", "ada"].as_slice(),
            &review,
        ]
        .concat(),
    );
    assert_eq!(attested["record"]["digest_version"], 4, "{attested}");

    let before = plan.board.calls().len();
    let report = plan.copy("task", "T");
    let calls = plan.board.calls();
    let calls = &calls[before..];
    assert_eq!(
        uploads(calls).len(),
        bytes.len(),
        "each asset uploaded once"
    );
    // The create is sent with its references already pointed at the uploads, so the review is
    // re-keyed over what it sends and no follow-up rewrites the issue's body.
    let sent: Vec<String> = calls
        .iter()
        .map(|call| String::from_utf8_lossy(&call.bytes).into_owned())
        .collect();
    let creates: Vec<&String> = sent
        .iter()
        .filter(|body| body.contains("createIssue(input:"))
        .collect();
    assert_eq!(creates.len(), 1, "one issue created");
    assert!(
        creates[0].contains("/user-attachments/assets/") && !creates[0].contains("](./"),
        "the create was sent with unserved references: {}",
        creates[0]
    );
    assert!(
        !sent.iter().any(|body| body.contains("updateIssue(input:")),
        "a reviewed create uploaded ahead was followed by a body rewrite"
    );
    plan.assert_record(&report, "notes:T", &bytes);

    let copy = report["items"][0]["destination"]
        .as_str()
        .unwrap()
        .to_owned();
    let checked = binary_json(
        &[
            ["task", "attestation", "check", copy.as_str()].as_slice(),
            &review,
        ]
        .concat(),
    );
    assert_eq!(checked["state"], "valid", "{checked}");
    assert_eq!(checked["record"]["digest_version"], 4, "{checked}");
}

#[test]
fn an_svg_asset_is_uploaded_as_svg_xml_referenced_by_its_url_and_not_sent_again_unchanged() {
    let clock = SimulatedClock::start(1);
    let plan = Plan::new(&clock, 0, None);
    let svg = images::svg(70);
    let png = images::png(71, 50_000);
    for (kind, id) in [("document", "S-D"), ("task", "S-T")] {
        let directory = plan.root.join(format!("{kind}s/{id}.assets"));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("diagram.svg"), &svg).unwrap();
        std::fs::write(directory.join("shot.png"), &png).unwrap();
        std::fs::write(
            plan.root.join(format!("{kind}s/{id}.md")),
            format!(
                "---\ntitle: {id}\n{}---\n![The flow](./diagram.svg)\n![The screen](./shot.png)\n",
                if kind == "task" { "status: todo\n" } else { "" }
            ),
        )
        .unwrap();

        let before = plan.board.calls().len();
        let report = plan.copy(kind, id);
        let calls = plan.board.calls();
        let sent = uploads(&calls[before..]);
        assert_eq!(sent.len(), 2, "{kind}: one upload per image");
        let upload = sent
            .iter()
            .find(|call| call.path.contains("name=diagram.svg"))
            .unwrap_or_else(|| panic!("{kind}: the SVG was uploaded"));
        assert!(
            upload.path.contains("content_type=image%2Fsvg%2Bxml"),
            "{}",
            upload.path
        );
        assert!(
            upload
                .headers
                .to_ascii_lowercase()
                .contains("content-type: image/svg+xml"),
            "{}",
            upload.headers
        );
        assert_eq!(
            upload.bytes, svg,
            "{kind}: the SVG's bytes are sent unchanged"
        );
        // Beside it the PNG keeps its own content type.
        let other = sent
            .iter()
            .find(|call| call.path.contains("name=shot.png"))
            .unwrap();
        assert!(other.path.contains("content_type=image%2Fpng"));

        // The issue body references the uploaded URL in place of `./diagram.svg`.
        let destination = report["items"][0]["destination"].as_str().unwrap();
        let shown: Value = serde_json::from_str(&stdout(
            plan.sandbox
                .command()
                .args([kind, "show", destination, "--json"])
                .envs(plan.clock.client_env(plan.client))
                .assert()
                .success()
                .get_output(),
        ))
        .unwrap();
        let recorded = &shown["items"][0]["item"]["metadata"]["onetaskgraph.assets"];
        assert_eq!(recorded["diagram.svg"]["sha256"], asset_sha256(&svg));
        let url = recorded["diagram.svg"]["url"].as_str().unwrap();
        let body = plan
            .github
            .body(destination.strip_prefix("board:").unwrap());
        let body = body.as_str().unwrap();
        assert!(body.contains(&format!("![The flow]({url})")), "{body}");
        assert!(!body.contains("./diagram.svg"), "{body}");

        // A second copy of unchanged bytes uploads nothing.
        let before = plan.board.calls().len();
        plan.copy(kind, id);
        let calls = plan.board.calls();
        assert!(
            uploads(&calls[before..]).is_empty(),
            "{kind}: nothing re-sent"
        );
        assert_eq!(attachment_reads(&calls[before..]), 0, "{kind}");
    }
}

#[test]
fn refused_uploads_and_broken_verified_urls_never_write_an_issue_body() {
    for (stage, status) in [
        (Stage::Upload, 401),
        (Stage::Upload, 403),
        (Stage::Upload, 422),
        (Stage::Read, 404),
        (Stage::Read, 500),
        (Stage::Repository, 404),
        (Stage::Repository, 500),
    ] {
        let clock = SimulatedClock::start(1);
        let plan = Plan::new(&clock, 0, None);
        // The repository's numeric id is read on its own only by a write that read nothing else
        // carrying it — an update of a record already on the board — so that stage is driven
        // by one: the document copied first without its image, then with it.
        if stage == Stage::Repository {
            plan.author("document", "D", false, &[], 1);
            plan.copy("document", "D");
        }
        plan.reauthor("document", "D", &[480_000], 1);
        plan.board.refuse(Refusal {
            stage,
            status,
            headers: String::new(),
            body: "refused".into(),
            remaining: usize::MAX,
        });
        let before = plan.board.calls().len();
        let output = plan.spawn("document", "D").wait_with_output().unwrap();
        assert!(!output.status.success());
        let message = format!("{}{}", stdout(&output), stderr(&output));
        assert!(
            message.contains("shot-0.png") && message.contains(&status.to_string()),
            "{message}"
        );
        if stage == Stage::Upload {
            assert!(
                message.contains("token type may not be accepted"),
                "{message}"
            );
        } else if stage == Stage::Read {
            assert!(message.contains("/user-attachments/assets/1"), "{message}");
        }
        // Nothing of the refused copy's content reached an issue: no create, and no update
        // carrying its image — the one an update's undo sends puts the body back as it was.
        assert!(
            !plan.board.calls()[before..].iter().any(|call| {
                let sent = String::from_utf8_lossy(&call.bytes);
                sent.contains("createIssue(input:")
                    || (sent.contains("updateIssue(input:") && sent.contains("shot-0"))
            }),
            "{stage:?} {status}: an issue body was written"
        );
    }
}

#[test]
fn asset_requests_take_mutation_slots_and_each_limiter_recovers_or_exhausts_its_budget() {
    #[derive(Clone, Copy)]
    enum Hint {
        Server,
        Missing,
        Invalid,
    }
    for stage in [Stage::Upload, Stage::Read, Stage::Repository] {
        for primary in [false, true] {
            for hint in [Hint::Server, Hint::Missing, Hint::Invalid] {
                for persistent in [false, true] {
                    let clock = SimulatedClock::start(1);
                    let plan = Plan::new(&clock, 0, None);
                    // The repository's own read is made only by an update — see
                    // `refused_uploads_and_broken_verified_urls_never_write_an_issue_body`.
                    if stage == Stage::Repository {
                        plan.author("document", "D", false, &[], 1);
                        plan.copy("document", "D");
                    }
                    plan.reauthor("document", "D", &[480_000, 480_000], 1);
                    let headers = match (primary, hint) {
                        (true, Hint::Server) => format!(
                            "x-ratelimit-remaining: 0\r\nx-ratelimit-reset: {}\r\n",
                            chrono::Utc::now().timestamp() + 2
                        ),
                        (false, Hint::Server) => "Retry-After: 1\r\n".into(),
                        (true, Hint::Missing) => "x-ratelimit-remaining: 0\r\n".into(),
                        (false, Hint::Missing) => String::new(),
                        (true, Hint::Invalid) => {
                            "x-ratelimit-remaining: 0\r\nx-ratelimit-reset: not-a-time\r\n".into()
                        }
                        (false, Hint::Invalid) => "Retry-After: not-a-time\r\n".into(),
                    };
                    plan.board.refuse(Refusal {
                        stage,
                        status: 403,
                        headers,
                        body: if primary {
                            "rate limit exceeded"
                        } else {
                            "You have exceeded a secondary rate limit"
                        }
                        .into(),
                        remaining: if persistent {
                            usize::MAX
                        } else if matches!(hint, Hint::Server) {
                            1
                        } else {
                            3
                        },
                    });
                    let output = plan.spawn("document", "D").wait_with_output().unwrap();
                    let calls = plan.board.calls();
                    let attempts: Vec<_> = calls
                        .iter()
                        .filter(|call| match stage {
                            Stage::Upload => call.path.starts_with("/user-attachments/assets?"),
                            Stage::Read => call.path.starts_with("/user-attachments/assets/"),
                            Stage::Repository => call.path.starts_with("/repos/"),
                        })
                        .collect();
                    assert!(attempts.len() > 1, "no backoff attempt");
                    assert!(
                        attempts[1].at.saturating_sub(attempts[0].at) >= Duration::from_secs(1)
                    );
                    if !matches!(hint, Hint::Server) {
                        assert!(attempts.len() >= 4);
                        let latency =
                            Duration::from_millis(if stage == Stage::Upload { 800 } else { 200 });
                        for (pair, seconds) in attempts.windows(2).take(3).zip([1, 2, 4]) {
                            assert_eq!(
                                pair[1].at - pair[0].at,
                                latency + Duration::from_secs(seconds),
                                "hintless retries did not double the backoff"
                            );
                        }
                    }
                    if persistent {
                        assert!(!output.status.success());
                        let message = format!("{}{}", stdout(&output), stderr(&output));
                        for text in [
                            "shot-0.png",
                            if primary {
                                "primary API rate limit"
                            } else {
                                "secondary rate limit"
                            },
                            match stage {
                                Stage::Upload => "upload",
                                Stage::Read => "verification",
                                Stage::Repository => "reading repository id",
                            },
                        ] {
                            assert!(message.contains(text), "{message}");
                        }
                        assert!(
                            clock.now() < Duration::from_secs(125),
                            "past retry budget: {:?}",
                            clock.now()
                        );
                        // Nothing past the setup's own create — for the repository stage,
                        // the copy that made the document this one updates — created anything.
                        assert_eq!(
                            plan.github
                                .documents()
                                .iter()
                                .filter(|query| query.contains("createIssue(input:"))
                                .count(),
                            usize::from(stage == Stage::Repository)
                        );
                    } else {
                        let report = success(&output);
                        plan.assert_record(
                            &report,
                            "notes:D",
                            &[images::png(1, 480_000), images::png(2, 480_000)],
                        );
                        // Pacing is by GitHub's windows, and a copy of one document is nowhere
                        // near filling one: every wait the binary made was answering the
                        // refusal, none was pacing.
                        assert!(
                            clock.slept().iter().all(|slept| matches!(
                                slept.cause.as_deref(),
                                Some("retry-after" | "primary-reset" | "backoff")
                            )),
                            "{:?}",
                            clock.slept()
                        );
                        let last_upload = uploads(&calls).last().unwrap().at;
                        let read = calls
                            .iter()
                            .find(|call| {
                                call.at >= last_upload
                                    && call.path.starts_with("/user-attachments/assets/")
                            })
                            .unwrap();
                        assert_eq!(
                            read.at - last_upload,
                            Duration::from_millis(800),
                            "verification follows upload latency with no pacing slot"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn measure_single_and_three_concurrent_project_copies_in_virtual_time() {
    let clock = SimulatedClock::start(1);
    let plan = Plan::new(&clock, 0, None);
    let bytes = plan.long();
    let started = clock.now();
    let reports = plan.bundle();
    let elapsed = clock.now() - started;
    assert_eq!(
        reports
            .iter()
            .map(|report| report["items"].as_array().unwrap().len())
            .sum::<usize>(),
        11
    );
    assert_eq!(uploads(&plan.board.calls()).len(), 24);
    for (call, bytes) in uploads(&plan.board.calls()).iter().zip(&bytes) {
        assert_eq!(&call.bytes, bytes);
    }
    let calls = plan.board.calls();
    let upload_count = uploads(&calls).len();
    let reads = attachment_reads(&calls);
    let other = calls.len() - upload_count - reads;
    let holds = Duration::from_millis((upload_count * 800 + (reads + other) * 200) as u64);
    eprintln!(
        "single bundle: {} uploads ({}s holds), {} verifying reads ({}s holds), {} other requests ({}s holds), {:?} pacing, {} limiter refusals; total {:?}",
        upload_count,
        upload_count as f64 * 0.8,
        reads,
        reads as f64 * 0.2,
        other,
        other as f64 * 0.2,
        elapsed.saturating_sub(holds),
        calls.iter().filter(|call| call.status == 403).count(),
        elapsed
    );
    record(
        "github-asset-copy-seconds",
        elapsed.as_secs_f64(),
        super::budget_runner::Workload::Single,
        &[bytes],
    );
    let real = Instant::now();
    let clock = SimulatedClock::start(3);
    let first = Plan::new(&clock, 0, None);
    first.board.enforce_limit();
    let second = Plan::new(&clock, 1, Some(&first.board));
    let third = Plan::new(&clock, 2, Some(&first.board));
    let plans = [first, second, third];
    let bytes: Vec<_> = plans.iter().map(Plan::long).collect();
    let results = std::thread::scope(|scope| {
        let bundles: Vec<_> = plans
            .iter()
            .map(|plan| {
                let clock = &clock;
                scope.spawn(move || {
                    let started = clock.now();
                    let outputs = plan.bundle_outputs();
                    (outputs, clock.now() - started)
                })
            })
            .collect();
        bundles
            .into_iter()
            .map(|bundle| bundle.join().unwrap())
            .collect::<Vec<_>>()
    });
    let elapsed = results.iter().map(|(_, elapsed)| *elapsed).max().unwrap();
    assert_eq!(results.len(), 3);
    let refused = results
        .iter()
        .filter(|(bundle, _)| bundle.iter().any(|output| !output.status.success()))
        .count();
    for (bundle, _) in &results {
        for output in bundle {
            success(output);
        }
    }
    let calls = plans[0].board.calls();
    let starts: Vec<_> = (0..3)
        .map(|client| calls.iter().find(|call| call.client == client).unwrap().at)
        .collect();
    assert!(
        starts
            .iter()
            .max()
            .unwrap()
            .saturating_sub(*starts.iter().min().unwrap())
            < Duration::from_secs(1)
    );
    for client in 0..3 {
        let delivered: Vec<_> = uploads(&calls)
            .into_iter()
            .filter(|call| call.client == client && call.status == 201)
            .collect();
        assert_eq!(delivered.len(), 24);
        // Asset ordering belongs to each record, not project iteration order.
        for bytes in &bytes[client] {
            assert!(delivered.iter().any(|call| call.bytes == *bytes));
        }
    }
    assert!(
        calls.iter().any(|call| call.status == 403),
        "the concurrent workload never met the shared limiter"
    );
    eprintln!(
        "three concurrent copies: real {:?}, simulated {:?}",
        real.elapsed(),
        elapsed
    );
    assert!(real.elapsed() < Duration::from_secs(60));
    record(
        "github-concurrent-copies-refused",
        refused as f64,
        super::budget_runner::Workload::Concurrent,
        &bytes,
    );
    record(
        "github-concurrent-copy-seconds",
        elapsed.as_secs_f64(),
        super::budget_runner::Workload::Concurrent,
        &bytes,
    );
}

#[test]
fn hosted_asset_reads_and_rendering_updates_cross_the_real_source_boundary() {
    use onetaskgraph_plugin_api::{
        AssetName, AssetPayload, AssetUploads, AssetWrite, NativeId, SecretResolver, SourceName,
        SourcePlugin, body_digest,
    };
    struct Secrets;
    impl SecretResolver for Secrets {
        fn get(&self, variable: &str) -> Option<secrecy::SecretString> {
            (variable == "GITHUB_PROJECTS_FIXTURE_TOKEN").then(|| "test-token".into())
        }
    }
    for (kind, id) in [("task", "T"), ("document", "D")] {
        let clock = SimulatedClock::start(1);
        let plan = Plan::new(&clock, 0, None);
        let bytes = plan.author(kind, id, false, &[480_000], 65);
        let report = plan.copy(kind, id);
        let recorded = plan.assert_record(&report, &format!("notes:{id}"), &bytes);
        let target = report["items"][0]["destination"]
            .as_str()
            .unwrap()
            .strip_prefix("board:")
            .unwrap();
        let id = NativeId(target.to_owned());
        let lease = clock.lease(0);
        lease.wait_for_detach();
        let environment = onetaskgraph_core::Environment::from_pairs(clock.client_env(0));
        let clock = onetaskgraph_core::process_clock(&environment).unwrap();
        let source = onetaskgraph_github_projects::Plugin
            .build_with_clock(
                &SourceName::new("board").unwrap(),
                &plan.config,
                &Secrets,
                clock,
            )
            .unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let list=if kind=="task" {source.task_assets(&id).await} else {source.document_assets(&id).await}.unwrap();
            assert_eq!(list.len(),1);assert_eq!(list[0].sha256,asset_sha256(&bytes[0]));assert!(list[0].path.is_none());
            let image=if kind=="task" {source.task_asset(&id,&list[0].name).await} else {source.document_asset(&id,&list[0].name).await}.unwrap();
            assert_eq!(image.as_ref(),Some(&bytes[0]));
            let before_wrong_kind=attachment_reads(&plan.board.calls());
            let wrong_kind=if kind=="task" {source.document_asset(&id,&list[0].name).await} else {source.task_asset(&id,&list[0].name).await}.unwrap();
            assert!(wrong_kind.is_none());
            assert_eq!(attachment_reads(&plan.board.calls()),before_wrong_kind,"wrong-kind read fetched an attachment");
            let missing=NativeId("no-such-issue".into());let absent=AssetName::new("absent.png").unwrap();
            if kind=="task" {
                assert!(source.task_assets(&missing).await.unwrap().is_empty());
                assert!(source.task_asset(&missing,&absent).await.unwrap().is_none());
                assert!(source.task_asset(&id,&absent).await.unwrap().is_none());
                assert!(source.document_assets(&id).await.unwrap().is_empty());
            } else {
                assert!(source.document_assets(&missing).await.unwrap().is_empty());
                assert!(source.document_asset(&missing,&absent).await.unwrap().is_none());
                assert!(source.document_asset(&id,&absent).await.unwrap().is_none());
                assert!(source.task_assets(&id).await.unwrap().is_empty());
            }
            let content="![Render kept](./shot-0.png)\n![Render new](./next.png)\n";
            let provenance=json!({"template":"unchanged template","digest":"kept digest","answers_digest":"kept answers","body_digest":body_digest(content)});
            let existing_uploads:AssetUploads=serde_json::from_value(recorded).unwrap();
            let mut reused=AssetPayload::of(AssetName::new("shot-0.png").unwrap(),bytes[0].clone());reused.bytes=None;
            let next=images::png(99,480_000);
            let write=AssetWrite {assets:vec![reused,AssetPayload::of(AssetName::new("next.png").unwrap(),next.clone())],recorded_assets:Some(existing_uploads)};
            let before=plan.board.calls().len();
            let written=if kind=="task" {source.set_task_rendering_with_assets(&id,content,&provenance,&Default::default(),&write).await} else {source.set_document_rendering_with_assets(&id,content,&provenance,&Default::default(),&write).await}.unwrap().unwrap();
            let calls=plan.board.calls();assert_eq!(uploads(&calls[before..]).len(),1);assert_eq!(attachment_reads(&calls[before..]),1);
            let body=plan.github.body(&id.0);let body=body.as_str().unwrap();
            let rewritten=written.content.as_deref().unwrap();assert!(body.contains(rewritten));assert!(!rewritten.contains("](./"));
            source.end_command().await.unwrap();
            let (metadata,stored_content)=if kind=="task" {let item=source.get_task(&id).await.unwrap().unwrap();(item.metadata,item.content)} else {let item=source.get_document(&id).await.unwrap().unwrap();(item.metadata,item.content)};
            let template=&metadata["onetaskgraph.template"];
            assert_eq!(template["template"],provenance["template"]);assert_eq!(template["digest"],provenance["digest"]);assert_eq!(template["answers_digest"],provenance["answers_digest"]);
            assert_eq!(template["body_digest"],body_digest(stored_content.as_deref().unwrap()));
            let held=AssetUploads::read(&metadata).unwrap().unwrap();
            let mut changed=write.clone();changed.recorded_assets=Some(held);changed.assets[1]=AssetPayload::of(AssetName::new("next.png").unwrap(),images::png(100,480_000));
            let before=plan.github.body(&id.0);
            plan.board.refuse(Refusal {stage:Stage::Read,status:404,headers:String::new(),body:"broken".into(),remaining:1});
            let error=if kind=="task" {source.set_task_rendering_with_assets(&id,content,&provenance,&Default::default(),&changed).await} else {source.set_document_rendering_with_assets(&id,content,&provenance,&Default::default(),&changed).await}.unwrap_err();
            assert!(error.to_string().contains("404"));assert_eq!(plan.github.body(&id.0),before,"failed verification changed the issue body");
            let missing=if kind=="task" {source.set_task_rendering_with_assets(&missing,"",&json!({}),&Default::default(),&AssetWrite::default()).await} else {source.set_document_rendering_with_assets(&missing,"",&json!({}),&Default::default(),&AssetWrite::default()).await}.unwrap();
            assert!(missing.is_none());
        });
    }
}

#[test]
fn malformed_asset_inputs_and_http_answers_refuse_writes_and_renders_without_changing_the_issue() {
    use onetaskgraph_plugin_api::{
        AssetName, AssetPayload, AssetUpload, AssetUploads, AssetWrite, ItemWrite, NativeId,
        SecretResolver, SourceName, SourcePlugin,
    };
    struct Secrets;
    impl SecretResolver for Secrets {
        fn get(&self, variable: &str) -> Option<secrecy::SecretString> {
            (variable == "GITHUB_PROJECTS_FIXTURE_TOKEN").then(|| "test-token".into())
        }
    }
    #[derive(Clone, Copy)]
    enum Fault {
        Digest,
        Bytes,
        RepositoryJson,
        RepositoryId,
        RepositoryZero,
        RepositoryTransport,
        RepositoryTruncated,
        UploadJson,
        MissingUrl,
        InvalidUrl,
        ForeignUrl,
        ForeignPort,
        HttpUrl,
        UnrelatedPath,
        EmptyPath,
        UsernameUrl,
        PasswordUrl,
        Truncated,
        ReusedUrl,
        Transport,
    }
    for (kind, record) in [("task", "T"), ("document", "D")] {
        let clock = SimulatedClock::start(1);
        let plan = Plan::new(&clock, 0, None);
        plan.author(kind, record, false, &[480_000], 80);
        let report = plan.copy(kind, record);
        let target = NativeId(
            report["items"][0]["destination"]
                .as_str()
                .unwrap()
                .strip_prefix("board:")
                .unwrap()
                .to_owned(),
        );
        let lease = clock.lease(0);
        lease.wait_for_detach();
        let shared = onetaskgraph_core::process_clock(&onetaskgraph_core::Environment::from_pairs(
            clock.client_env(0),
        ))
        .unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            for fault in [Fault::Digest,Fault::Bytes,Fault::RepositoryJson,Fault::RepositoryId,Fault::RepositoryZero,Fault::RepositoryTransport,Fault::RepositoryTruncated,Fault::UploadJson,Fault::MissingUrl,Fault::InvalidUrl,Fault::ForeignUrl,Fault::ForeignPort,Fault::HttpUrl,Fault::UnrelatedPath,Fault::EmptyPath,Fault::UsernameUrl,Fault::PasswordUrl,Fault::Truncated,Fault::ReusedUrl,Fault::Transport] {
                let source=onetaskgraph_github_projects::Plugin.build_with_clock(&SourceName::new("board").unwrap(),&plan.config,&Secrets,shared.clone()).unwrap();
                let content="![Unwritten change](./next.png)";
                let task=if kind=="task" {let mut item=source.get_task(&target).await.unwrap().unwrap();item.content=Some(content.into());Some(item)} else {None};
                let document=if kind=="document" {let mut item=source.get_document(&target).await.unwrap().unwrap();item.content=Some(content.into());Some(item)} else {None};
                let mut payload=AssetPayload::of(AssetName::new("next.png").unwrap(),images::png(81,480_000));
                let mut recorded_assets=None;
                match fault {
                    Fault::Digest=>payload.sha256="0".repeat(64),
                    Fault::Bytes=>payload.bytes=None,
                    Fault::ReusedUrl=>{
                        recorded_assets=Some(AssetUploads(std::collections::BTreeMap::from([(payload.name.clone(),AssetUpload {sha256:payload.sha256.clone(),url:"not-a-url".into()})])));
                        payload.bytes=None;
                    },
                    _=>(),
                }
                let assets=AssetWrite {assets:vec![payload],recorded_assets};
                for rendering in [false,true] {
                    match fault {
                        Fault::RepositoryJson|Fault::RepositoryId|Fault::RepositoryZero|Fault::UploadJson|Fault::MissingUrl|Fault::InvalidUrl|Fault::ForeignUrl|Fault::ForeignPort|Fault::HttpUrl|Fault::UnrelatedPath|Fault::EmptyPath|Fault::UsernameUrl|Fault::PasswordUrl=>{
                            let (stage,body)=match fault {
                                Fault::RepositoryJson=>(Stage::Repository,"not json"),
                                Fault::RepositoryId=>(Stage::Repository,"{\"id\":\"opaque\"}"),
                                Fault::RepositoryZero=>(Stage::Repository,r#"{"id":0}"#),
                                Fault::UploadJson=>(Stage::Upload,"not json"),
                                Fault::MissingUrl=>(Stage::Upload,"{\"href\":\"https://github.com/user-attachments/assets/example\"}"),
                                Fault::InvalidUrl=>(Stage::Upload,"{\"url\":\"not-a-url\"}"),
                                Fault::ForeignUrl=>(Stage::Upload,"{\"url\":\"https://example.invalid/image.png\"}"),
                                Fault::ForeignPort=>(Stage::Upload,r#"{"url":"https://github.com:8443/user-attachments/assets/example"}"#),
                                Fault::HttpUrl=>(Stage::Upload,r#"{"url":"http://github.com/user-attachments/assets/example"}"#),
                                Fault::UnrelatedPath=>(Stage::Upload,r#"{"url":"https://github.com/unrelated/example"}"#),
                                Fault::EmptyPath=>(Stage::Upload,r#"{"url":"https://github.com/user-attachments/assets/"}"#),
                                Fault::UsernameUrl=>(Stage::Upload,"{\"url\":\"https://user@github.com/user-attachments/assets/example\"}"),
                                Fault::PasswordUrl=>(Stage::Upload,"{\"url\":\"https://:secret@github.com/user-attachments/assets/example\"}"),
                                _=>unreachable!(),
                            };
                            let body=if matches!(fault,Fault::UsernameUrl|Fault::PasswordUrl) {
                                let authority=plan.board.endpoint.strip_prefix("http://").unwrap().split('/').next().unwrap();
                                let credentials=if matches!(fault,Fault::UsernameUrl) {"user"} else {":secret"};
                                json!({"url":format!("http://{credentials}@{authority}/user-attachments/assets/example")}).to_string()
                            } else {body.into()};
                            plan.board.refuse(Refusal {stage,status:200,headers:String::new(),body,remaining:1});
                        },
                        Fault::Truncated=>plan.board.truncate_next(Stage::Upload),
                        Fault::RepositoryTruncated=>plan.board.truncate_next(Stage::Repository),
                        Fault::RepositoryTransport=>plan.board.disconnect_next(Stage::Repository),
                        Fault::Transport=>plan.board.disconnect_next(Stage::Upload),
                        _=>(),
                    }
                    let before=plan.github.body(&target.0);
                    let error=if rendering {
                        if kind=="task" {source.set_task_rendering_with_assets(&target,content,&json!({"body_digest":"original"}),&Default::default(),&assets).await.unwrap_err()}
                        else {source.set_document_rendering_with_assets(&target,content,&json!({"body_digest":"original"}),&Default::default(),&assets).await.unwrap_err()}
                    } else if let Some(task)=&task {
                        source.write_task_with_assets(&ItemWrite {target:Some(target.clone()),item:task.clone(),depends_on:vec![]},None,&assets).await.unwrap_err()
                    } else {
                        source.write_document_with_assets(&ItemWrite {target:Some(target.clone()),item:document.as_ref().unwrap().clone(),depends_on:vec![]},None,&assets).await.unwrap_err()
                    };
                    assert!(error.to_string().contains("next.png"),"{error}");
                    if matches!(fault,Fault::ForeignPort|Fault::HttpUrl|Fault::UnrelatedPath|Fault::EmptyPath|Fault::UsernameUrl|Fault::PasswordUrl) {assert!(error.to_string().contains("unexpected attachment URL"),"{error}");}
                    if matches!(fault,Fault::Truncated|Fault::RepositoryTruncated) {assert!(error.to_string().contains("response could not be read"),"{error}");}
                    if matches!(fault,Fault::Transport|Fault::RepositoryTransport) {assert!(names_its_cause(&error.to_string()),"a connection that got no answer names what it met: {error}");}
                    assert_eq!(plan.github.body(&target.0),before,"a preparation refusal changed the issue");
                }
            }
        });
    }
    // A draft belongs to no repository: both entry points refuse before creating content.
    let clock = SimulatedClock::start(1);
    let plan = Plan::new(&clock, 0, None);
    let mut config = onetaskgraph_e2e_support::fixtures::github_projects_with_draft(&plan.sandbox);
    let board = Board::new(config["endpoint"].as_str().unwrap(), &clock, 0, None);
    config["endpoint"] = json!(board.endpoint);
    let shared = onetaskgraph_core::process_clock(&onetaskgraph_core::Environment::from_pairs(
        clock.client_env(0),
    ))
    .unwrap();
    let source = onetaskgraph_github_projects::Plugin
        .build_with_clock(
            &SourceName::new("board").unwrap(),
            &config,
            &Secrets,
            shared,
        )
        .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let id = NativeId("DRAFT-1".into());
        let before = source.get_task(&id).await.unwrap().unwrap();
        let mut item = before.clone();
        item.content = Some("![Cannot attach](./next.png)".into());
        let assets = AssetWrite {
            assets: vec![AssetPayload::of(
                AssetName::new("next.png").unwrap(),
                images::png(82, 480_000),
            )],
            recorded_assets: None,
        };
        let write = ItemWrite {
            target: Some(id.clone()),
            item,
            depends_on: vec![],
        };
        let error = source
            .write_task_with_assets(&write, None, &assets)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("repository"));
        let error = source
            .set_task_rendering_with_assets(
                &id,
                write.item.content.as_deref().unwrap(),
                &json!({}),
                &Default::default(),
                &assets,
            )
            .await
            .unwrap_err();
        assert!(error.to_string().contains("repository"));
        source.end_command().await.unwrap();
        assert_eq!(source.get_task(&id).await.unwrap().unwrap(), before);
        assert!(!board.calls().iter().any(|call| call.creating));
    });
}

#[test]
fn attachment_accounting_matches_the_real_http_responses() {
    use onetaskgraph_github_projects::{
        Plugin,
        accounting::{Accounting, AttachmentOperation, Mode, Outcome},
    };
    use onetaskgraph_plugin_api::{
        AssetName, AssetPayload, AssetWrite, NativeId, SecretResolver, SourceName,
    };
    struct Secrets;
    impl SecretResolver for Secrets {
        fn get(&self, variable: &str) -> Option<secrecy::SecretString> {
            (variable == "GITHUB_PROJECTS_FIXTURE_TOKEN").then(|| "test-token".into())
        }
    }
    for (stage, status, outcome) in [
        (Stage::Upload, 201, Outcome::Answered),
        (Stage::Upload, 0, Outcome::Refused),
        (Stage::Upload, 422, Outcome::Refused),
        (Stage::Read, 404, Outcome::Refused),
        (Stage::Upload, 403, Outcome::RateLimited),
        (Stage::Read, 403, Outcome::RateLimited),
    ] {
        let clock = SimulatedClock::start(1);
        let plan = Plan::new(&clock, 0, None);
        plan.author("document", "D", false, &[], 1);
        let report = plan.copy("document", "D");
        let target = NativeId(
            report["items"][0]["destination"]
                .as_str()
                .unwrap()
                .strip_prefix("board:")
                .unwrap()
                .into(),
        );
        let mut config = plan.config.clone();
        // No real-time waits: this journey inspects accounting, not pacing or retry recovery.
        config["pacing"] = json!({"min_mutation_interval_ms":0,"retry_budget_ms":0});
        let ledger = std::sync::Arc::new(Accounting::new());
        let source = Plugin
            .build_recording_into(
                &SourceName::new("board").unwrap(),
                &config,
                &Secrets,
                ledger.clone(),
            )
            .unwrap();
        if status == 0 {
            plan.board.disconnect_next(Stage::Upload);
        } else if status != 201 {
            plan.board.refuse(Refusal {
                stage, status,
                headers:"x-ratelimit-limit: 5000\r\nx-ratelimit-remaining: 4999\r\nx-ratelimit-used: 1\r\nx-ratelimit-reset: 12345\r\nx-ratelimit-resource: core\r\nRetry-After: 1\r\n".into(),
                body:if status == 403 {"You have exceeded a secondary rate limit"} else {"refused"}.into(), remaining:1,
            });
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = runtime.block_on(source.set_document_rendering_with_assets(
            &target,
            "![Accounting image](./ledger.png)",
            &json!({}),
            &Default::default(),
            &AssetWrite {
                assets: vec![AssetPayload::of(
                    AssetName::new("ledger.png").unwrap(),
                    images::png(150, 480_000),
                )],
                recorded_assets: None,
            },
        ));
        assert_eq!(result.is_ok(), status == 201, "{result:?}");
        let attachments = ledger.attachment_responses();
        assert_eq!(
            attachments.len(),
            if status == 0 {
                0
            } else if stage == Stage::Upload && status != 201 {
                1
            } else {
                2
            }
        );
        for (index, response) in attachments.iter().enumerate() {
            let operation = if index == 0 {
                AttachmentOperation::Upload
            } else {
                AttachmentOperation::Read
            };
            assert_eq!(response.operation, operation);
            assert_eq!(response.name.as_str(), "ledger.png");
            assert_eq!(
                response.url.origin().ascii_serialization(),
                plan.board.endpoint.trim_end_matches("/graphql")
            );
            assert_eq!(
                response.status.as_u16(),
                if index == attachments.len() - 1 {
                    if status == 201 { 200 } else { status }
                } else {
                    201
                }
            );
            if index == 0 {
                assert_eq!(response.url.path(), "/user-attachments/assets");
                assert!(response.url.query().unwrap().contains("name=ledger.png"));
            } else {
                assert_eq!(response.url.path(), "/user-attachments/assets/1");
            }
        }
        let snapshot = ledger.snapshot();
        let last = snapshot
            .requests()
            .iter()
            .find(|request| {
                request.name()
                    == if stage == Stage::Upload && status != 201 {
                        "POST /user-attachments/assets"
                    } else {
                        "GET /user-attachments/assets/{asset}"
                    }
            })
            .unwrap();
        assert_eq!(last.outcome(), outcome);
        assert_eq!(last.attempt(), 1);
        assert_eq!(
            last.response_outcome(),
            if status == 0 {
                onetaskgraph_github_projects::accounting::ResponseOutcome::TransportError
            } else if status == 201 {
                onetaskgraph_github_projects::accounting::ResponseOutcome::Success
            } else {
                onetaskgraph_github_projects::accounting::ResponseOutcome::HttpError
            }
        );
        assert_eq!(
            last.mode(),
            if stage == Stage::Upload && status != 201 {
                Mode::Write
            } else {
                Mode::Read
            }
        );
        if status == 0 {
            assert_eq!(last.rate_limit().limit(), None);
            assert_eq!(last.rate_limit().remaining(), None);
            assert_eq!(last.rate_limit().used_by_the_account(), None);
            assert_eq!(last.rate_limit().reset(), None);
            assert_eq!(last.rate_limit().resource(), None);
        } else if status != 201 {
            let limits = last.rate_limit();
            assert_eq!(limits.limit(), Some(5000));
            assert_eq!(limits.remaining(), Some(4999));
            assert_eq!(limits.used_by_the_account(), Some(1));
            assert_eq!(limits.reset(), Some(12345));
            assert_eq!(limits.resource(), Some("core"));
        }
    }
}

#[test]
fn malformed_stored_assets_refuse_reads_and_assets_without_content_are_persisted() {
    use onetaskgraph_github_projects::Plugin;
    use onetaskgraph_plugin_api::{
        AssetName, AssetPayload, AssetUploads, AssetWrite, ItemWrite, NativeId, SecretResolver,
        SourceName, SourcePlugin,
    };
    struct Secrets;
    impl SecretResolver for Secrets {
        fn get(&self, variable: &str) -> Option<secrecy::SecretString> {
            (variable == "GITHUB_PROJECTS_FIXTURE_TOKEN").then(|| "test-token".into())
        }
    }
    for (kind, record) in [("task", "T"), ("document", "D")] {
        let clock = SimulatedClock::start(1);
        let plan = Plan::new(&clock, 0, None);
        plan.author(kind, record, false, &[], 1);
        let report = plan.copy(kind, record);
        let target = NativeId(
            report["items"][0]["destination"]
                .as_str()
                .unwrap()
                .strip_prefix("board:")
                .unwrap()
                .into(),
        );
        let mut config = plan.config.clone();
        config["pacing"] =
            json!({"min_mutation_interval_ms":0,"retry_backoff_ms":1000,"retry_budget_ms":2000});
        let lease = clock.lease(0);
        lease.wait_for_detach();
        let shared = onetaskgraph_core::process_clock(&onetaskgraph_core::Environment::from_pairs(
            clock.client_env(0),
        ))
        .unwrap();
        let source = Plugin
            .build_with_clock(
                &SourceName::new("board").unwrap(),
                &config,
                &Secrets,
                shared,
            )
            .unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            if kind == "task" {
                let mut item = source.get_task(&target).await.unwrap().unwrap();
                item.metadata
                    .insert("onetaskgraph.assets".into(), json!("malformed"));
                source
                    .write_task(&ItemWrite {
                        target: Some(target.clone()),
                        item,
                        depends_on: vec![],
                    })
                    .await
                    .unwrap();
            } else {
                let mut item = source.get_document(&target).await.unwrap().unwrap();
                item.metadata
                    .insert("onetaskgraph.assets".into(), json!("malformed"));
                source
                    .write_document(&ItemWrite {
                        target: Some(target.clone()),
                        item,
                        depends_on: vec![],
                    })
                    .await
                    .unwrap();
            }
            source.end_command().await.unwrap();
            assert!(
                plan.github
                    .body(&target.0)
                    .as_str()
                    .unwrap()
                    .contains("malformed")
            );
            let name = AssetName::new("held.png").unwrap();
            let list = if kind == "task" {
                source.task_assets(&target).await
            } else {
                source.document_assets(&target).await
            };
            assert!(
                list.unwrap_err()
                    .to_string()
                    .contains("onetaskgraph.assets")
            );
            let read = if kind == "task" {
                source.task_asset(&target, &name).await
            } else {
                source.document_asset(&target, &name).await
            };
            assert!(
                read.unwrap_err()
                    .to_string()
                    .contains("onetaskgraph.assets")
            );
            let bytes = images::png(151, 480_000);
            let assets = AssetWrite {
                assets: vec![AssetPayload::of(name.clone(), bytes.clone())],
                recorded_assets: None,
            };
            let written = if kind == "task" {
                let mut item = source.get_task(&target).await.unwrap().unwrap();
                item.content = None;
                item.metadata.remove("onetaskgraph.assets");
                source
                    .write_task_with_assets(
                        &ItemWrite {
                            target: Some(target.clone()),
                            item,
                            depends_on: vec![],
                        },
                        None,
                        &assets,
                    )
                    .await
                    .unwrap()
            } else {
                let mut item = source.get_document(&target).await.unwrap().unwrap();
                item.content = None;
                item.metadata.remove("onetaskgraph.assets");
                source
                    .write_document_with_assets(
                        &ItemWrite {
                            target: Some(target.clone()),
                            item,
                            depends_on: vec![],
                        },
                        None,
                        &assets,
                    )
                    .await
                    .unwrap()
            };
            assert!(written.content.is_none());
            assert_eq!(written.id, target);
            source.end_command().await.unwrap();
            let metadata = if kind == "task" {
                source.get_task(&target).await.unwrap().unwrap().metadata
            } else {
                source
                    .get_document(&target)
                    .await
                    .unwrap()
                    .unwrap()
                    .metadata
            };
            let held = AssetUploads::read(&metadata).unwrap().unwrap();
            assert_eq!(held.0[&name].sha256, asset_sha256(&bytes));
            assert_eq!(held.0.len(), 1);
            assert_eq!(
                held.0[&name].url,
                plan.board
                    .endpoint
                    .replace("/graphql", "/user-attachments/assets/1")
            );
            let calls = plan.board.calls();
            assert_eq!(uploads(&calls).len(), 1);
            assert_eq!(attachment_reads(&calls), 1);
            for url in ["not-a-url", held.0[&name].url.as_str()] {
                let mut uploads = held.clone();
                uploads.0.get_mut(&name).unwrap().url = url.into();
                if kind == "task" {
                    let mut item = source.get_task(&target).await.unwrap().unwrap();
                    item.metadata.insert(
                        "onetaskgraph.assets".into(),
                        serde_json::to_value(&uploads).unwrap(),
                    );
                    source
                        .write_task(&ItemWrite {
                            target: Some(target.clone()),
                            item,
                            depends_on: vec![],
                        })
                        .await
                        .unwrap();
                } else {
                    let mut item = source.get_document(&target).await.unwrap().unwrap();
                    item.metadata.insert(
                        "onetaskgraph.assets".into(),
                        serde_json::to_value(&uploads).unwrap(),
                    );
                    source
                        .write_document(&ItemWrite {
                            target: Some(target.clone()),
                            item,
                            depends_on: vec![],
                        })
                        .await
                        .unwrap();
                }
                source.end_command().await.unwrap();
                let before = attachment_reads(&plan.board.calls());
                let read = if kind == "task" {
                    source.task_asset(&target, &name).await
                } else {
                    source.document_asset(&target, &name).await
                };
                if url == "not-a-url" {
                    assert!(read.unwrap_err().to_string().contains("invalid URL"));
                    assert_eq!(attachment_reads(&plan.board.calls()), before);
                } else {
                    assert_eq!(read.unwrap(), Some(bytes.clone()));
                }
            }
            let before_body = plan.github.body(&target.0);
            for failure in ["http", "transport", "truncated", "primary", "secondary"] {
                if failure == "transport" {
                    plan.board.disconnect_next(Stage::Read);
                } else if failure == "truncated" {
                    plan.board.truncate_next(Stage::Read);
                } else {
                    let (status, headers, body) = match failure {
                        "http" => (404, String::new(), "missing"),
                        "primary" => (
                            403,
                            format!(
                                "x-ratelimit-remaining: 0\r\nx-ratelimit-reset: {}\r\n",
                                chrono::Utc::now().timestamp() + 1
                            ),
                            "API rate limit exceeded",
                        ),
                        "secondary" => (
                            403,
                            "Retry-After: 1\r\n".into(),
                            "You have exceeded a secondary rate limit",
                        ),
                        _ => unreachable!(),
                    };
                    plan.board.refuse(Refusal {
                        stage: Stage::Read,
                        status,
                        headers,
                        body: body.into(),
                        remaining: 1,
                    });
                }
                let before = clock.now();
                let read = if kind == "task" {
                    source.task_asset(&target, &name).await
                } else {
                    source.document_asset(&target, &name).await
                };
                if matches!(failure, "primary" | "secondary") {
                    assert_eq!(read.unwrap(), Some(bytes.clone()));
                    assert!(clock.now() - before >= Duration::from_secs(1));
                } else {
                    let error = read.unwrap_err().to_string();
                    assert!(
                        error.contains("held.png") && error.contains("reading attachment"),
                        "{error}"
                    );
                    if failure == "http" {
                        assert!(error.contains("404"));
                    }
                    let recovered = if kind == "task" {
                        source.task_asset(&target, &name).await
                    } else {
                        source.document_asset(&target, &name).await
                    };
                    assert_eq!(recovered.unwrap(), Some(bytes.clone()));
                }
                assert_eq!(plan.github.body(&target.0), before_body);
            }
            let removed = if kind == "task" {
                source
                    .set_task_rendering_with_assets(
                        &target,
                        "Images removed",
                        &json!({}),
                        &Default::default(),
                        &AssetWrite::default(),
                    )
                    .await
                    .unwrap()
                    .unwrap()
            } else {
                source
                    .set_document_rendering_with_assets(
                        &target,
                        "Images removed",
                        &json!({}),
                        &Default::default(),
                        &AssetWrite::default(),
                    )
                    .await
                    .unwrap()
                    .unwrap()
            };
            assert_eq!(removed.content.as_deref(), Some("Images removed"));
            source.end_command().await.unwrap();
            let empty = if kind == "task" {
                source.get_task(&target).await.unwrap().unwrap().metadata
            } else {
                source
                    .get_document(&target)
                    .await
                    .unwrap()
                    .unwrap()
                    .metadata
            };
            assert!(AssetUploads::read(&empty).unwrap().is_none());
            assert!(
                !plan
                    .github
                    .body(&target.0)
                    .as_str()
                    .unwrap()
                    .contains("onetaskgraph.assets")
            );
            if kind == "task" {
                let mut item = source.get_task(&target).await.unwrap().unwrap();
                item.content = Some("![Restored](./held.png)".into());
                source
                    .write_task_with_assets(
                        &ItemWrite {
                            target: Some(target.clone()),
                            item,
                            depends_on: vec![],
                        },
                        None,
                        &assets,
                    )
                    .await
                    .unwrap();
            } else {
                let mut item = source.get_document(&target).await.unwrap().unwrap();
                item.content = Some("![Restored](./held.png)".into());
                source
                    .write_document_with_assets(
                        &ItemWrite {
                            target: Some(target.clone()),
                            item,
                            depends_on: vec![],
                        },
                        None,
                        &assets,
                    )
                    .await
                    .unwrap();
            }
            source.end_command().await.unwrap();
            if kind == "task" {
                let mut item = source.get_task(&target).await.unwrap().unwrap();
                assert!(AssetUploads::read(&item.metadata).unwrap().is_some());
                item.content = Some("Assets removed by write".into());
                source
                    .write_task_with_assets(
                        &ItemWrite {
                            target: Some(target.clone()),
                            item,
                            depends_on: vec![],
                        },
                        None,
                        &AssetWrite::default(),
                    )
                    .await
                    .unwrap();
            } else {
                let mut item = source.get_document(&target).await.unwrap().unwrap();
                assert!(AssetUploads::read(&item.metadata).unwrap().is_some());
                item.content = Some("Assets removed by write".into());
                source
                    .write_document_with_assets(
                        &ItemWrite {
                            target: Some(target.clone()),
                            item,
                            depends_on: vec![],
                        },
                        None,
                        &AssetWrite::default(),
                    )
                    .await
                    .unwrap();
            }
            source.end_command().await.unwrap();
            let empty = if kind == "task" {
                source.get_task(&target).await.unwrap().unwrap().metadata
            } else {
                source
                    .get_document(&target)
                    .await
                    .unwrap()
                    .unwrap()
                    .metadata
            };
            assert!(AssetUploads::read(&empty).unwrap().is_none());
            assert!(
                !plan
                    .github
                    .body(&target.0)
                    .as_str()
                    .unwrap()
                    .contains("onetaskgraph.assets")
            );
        });
    }
}

#[test]
fn truncated_asset_responses_are_refused_and_accounted_without_changing_issue_bodies() {
    use onetaskgraph_github_projects::{
        Plugin,
        accounting::{Accounting, Outcome},
    };
    use onetaskgraph_plugin_api::{
        AssetName, AssetPayload, AssetWrite, NativeId, SecretResolver, SourceName,
    };
    struct Secrets;
    impl SecretResolver for Secrets {
        fn get(&self, variable: &str) -> Option<secrecy::SecretString> {
            (variable == "GITHUB_PROJECTS_FIXTURE_TOKEN").then(|| "test-token".into())
        }
    }
    // The two ways an attachment request fails in transit: its answer cut short after the
    // headers, and its connection closed with nothing answered.
    for (cut_short, stage, held) in [
        (true, Stage::Repository, false),
        (true, Stage::Upload, false),
        (true, Stage::Read, false),
        (true, Stage::Read, true),
        (false, Stage::Upload, false),
        (false, Stage::Read, true),
    ] {
        let clock = SimulatedClock::start(1);
        let plan = Plan::new(&clock, 0, None);
        plan.author("document", "D", false, &[], 1);
        let report = plan.copy("document", "D");
        let target = NativeId(
            report["items"][0]["destination"]
                .as_str()
                .unwrap()
                .strip_prefix("board:")
                .unwrap()
                .into(),
        );
        let mut config = plan.config.clone();
        config["pacing"] = json!({"min_mutation_interval_ms":0,"retry_budget_ms":0});
        let ledger = std::sync::Arc::new(Accounting::new());
        let source = Plugin
            .build_recording_into(
                &SourceName::new("board").unwrap(),
                &config,
                &Secrets,
                ledger.clone(),
            )
            .unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let name = AssetName::new("truncated.png").unwrap();
        let assets = AssetWrite {
            assets: vec![AssetPayload::of(name.clone(), images::png(155, 480_000))],
            recorded_assets: None,
        };
        let content = "![Never broken](./truncated.png)";
        if held {
            runtime
                .block_on(source.set_document_rendering_with_assets(
                    &target,
                    content,
                    &json!({}),
                    &Default::default(),
                    &assets,
                ))
                .unwrap()
                .unwrap();
            runtime.block_on(source.end_command()).unwrap();
        }
        let before = plan.github.body(&target.0);
        let mark = plan.board.calls_count();
        if cut_short {
            plan.board.truncate_next(stage);
        } else {
            plan.board.disconnect_next(stage);
        }
        let error = if held {
            runtime
                .block_on(source.document_asset(&target, &name))
                .unwrap_err()
        } else {
            runtime
                .block_on(source.set_document_rendering_with_assets(
                    &target,
                    content,
                    &json!({}),
                    &Default::default(),
                    &assets,
                ))
                .unwrap_err()
        };
        // It keeps the words naming the attachment and its stage, and what failed of it …
        let said = error.to_string();
        let named = format!(
            "GitHub asset truncated.png {} {}",
            match (stage, held) {
                (Stage::Repository, _) => "reading repository id".to_owned(),
                (Stage::Upload, _) => "upload".to_owned(),
                (Stage::Read, true) => "reading attachment".to_owned(),
                // A verification names the address it read, which the upload answered with.
                (Stage::Read, false) => String::new(),
            },
            if cut_short {
                "response could not be read"
            } else {
                "request failed"
            }
        );
        if stage == Stage::Read && !held {
            assert!(
                said.contains("GitHub asset truncated.png verification of ")
                    && said.contains(" response could not be read"),
                "{said}"
            );
        } else {
            assert!(said.contains(&named), "{named:?} in {said}");
        }
        // … states how long the source had been idle since its previous response …
        assert!(
            said.contains("s after this source's previous response: "),
            "{said}"
        );
        // … and says the outcome is unknown for the one stage that writes, and for no read.
        assert_eq!(
            said.contains("(a write: it may or may not have taken effect)"),
            stage == Stage::Upload,
            "{said}"
        );
        // The board received a failed upload exactly once: it is never sent again.
        if stage == Stage::Upload {
            let answered = uploads(&plan.board.calls_since(mark)).len();
            let unanswered = plan
                .board
                .disconnected()
                .iter()
                .filter(|stage| **stage == Stage::Upload)
                .count();
            assert_eq!(
                (answered, unanswered),
                if cut_short { (1, 0) } else { (0, 1) },
                "{said}"
            );
        }
        assert_eq!(plan.github.body(&target.0), before);
        let snapshot = ledger.snapshot();
        let last = snapshot.requests().last().unwrap();
        assert_eq!(
            last.name(),
            match stage {
                Stage::Repository => "GET /repos/{owner}/{repo}",
                Stage::Upload => "POST /user-attachments/assets",
                Stage::Read => "GET /user-attachments/assets/{asset}",
            }
        );
        assert_eq!(last.outcome(), Outcome::Refused);
        assert_eq!(last.rate_limit().remaining(), None);
    }
}

#[test]
fn attachment_redirects_preserve_trusted_reads_and_refuse_foreign_destinations() {
    for case in [
        "trusted",
        "foreign",
        "credentials",
        "scheme",
        "port",
        "other-bucket",
        "storage-lookalike",
        "chain",
    ] {
        let trusted = case == "trusted";
        let clock = SimulatedClock::start(1);
        let plan = Plan::new(&clock, 0, None);
        plan.author("document", "D", false, &[480_000], 42);
        let foreign = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        foreign.set_nonblocking(true).unwrap();
        let origin = plan.board.endpoint.trim_end_matches("/graphql");
        let attachment = format!("{origin}/user-attachments/assets/1");
        let destination = match case {
            "trusted" | "chain" => attachment,
            "credentials" => attachment.replacen("http://", "http://user:password@", 1),
            "scheme" => "http://github.com/user-attachments/assets/1".into(),
            "port" => "https://github.com:444/user-attachments/assets/1".into(),
            "other-bucket" => "https://other-bucket.s3.amazonaws.com/attachment.png".into(),
            "storage-lookalike" => "https://github-production-user-asset-6210df.s3.amazonaws.com.example.org/attachment.png".into(),
            "foreign" => format!("http://{}/foreign.png", foreign.local_addr().unwrap()),
            _ => unreachable!(),
        };
        plan.board.refuse(Refusal {
            stage: Stage::Read,
            status: 302,
            headers: format!("Location: {destination}\r\n"),
            body: String::new(),
            remaining: if case == "chain" { usize::MAX } else { 1 },
        });
        // The foreign listener answers if reached, so an unchecked redirect would falsely succeed.
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopping = stop.clone();
        let reached = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let observed = reached.clone();
        let listener = std::thread::spawn(move || {
            use std::io::{Read, Write};
            while !stopping.load(std::sync::atomic::Ordering::SeqCst) {
                if let Ok((mut stream, _)) = foreign.accept() {
                    observed.store(true, std::sync::atomic::Ordering::SeqCst);
                    let mut request = [0; 4096];
                    let _ = stream.read(&mut request);
                    stream
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                        )
                        .unwrap();
                } else {
                    std::thread::yield_now();
                }
            }
        });
        let output = plan.spawn("document", "D").wait_with_output().unwrap();
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        listener.join().unwrap();
        if trusted {
            success(&output);
        } else {
            assert!(!output.status.success(), "{case} redirect was accepted");
            assert!(
                !reached.load(std::sync::atomic::Ordering::SeqCst),
                "foreign destination was contacted"
            );
            assert!(
                stderr(&output).contains("shot-0.png"),
                "{}",
                stderr(&output)
            );
            if case == "chain" {
                assert_eq!(
                    plan.board
                        .calls()
                        .iter()
                        .filter(|call| call.status == 302)
                        .count(),
                    10
                );
            }
            assert!(
                !plan
                    .github
                    .documents()
                    .iter()
                    .any(|query| query.contains("createIssue(input:"))
            );
        }
    }
}

#[test]
fn changed_assets_follow_the_existing_issues_repository_after_a_transfer() {
    for (kind, id) in [("task", "T"), ("document", "D")] {
        let clock = SimulatedClock::start(1);
        let plan = Plan::new(&clock, 0, None);
        plan.author(kind, id, false, &[480_000], 101);
        let report = plan.copy(kind, id);
        let target = report["items"][0]["destination"]
            .as_str()
            .unwrap()
            .strip_prefix("board:")
            .unwrap();
        plan.board.transfer_issue(target, "fixture/transferred");
        let bytes = plan.author(kind, id, false, &[480_000], 102);
        let before = plan.board.calls().len();
        let report = plan.copy(kind, id);
        let calls = plan.board.calls();
        assert!(
            calls[before..]
                .iter()
                .any(|call| call.path == "/repos/fixture/transferred")
        );
        let sent = uploads(&calls[before..]);
        assert_eq!(sent.len(), 1);
        assert!(sent[0].path.contains("repository_id=654321"));
        assert_eq!(sent[0].bytes, bytes[0]);
        plan.assert_record(&report, &format!("notes:{id}"), &bytes);
    }
}

#[test]
fn github_signed_storage_redirect_reaches_the_proxy_and_refuses_a_transport_failure() {
    use std::io::{Read, Write};
    let clock = SimulatedClock::start(1);
    let plan = Plan::new(&clock, 0, None);
    plan.author("document", "D", false, &[480_000], 103);
    let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    proxy.set_nonblocking(true).unwrap();
    let proxy_address = proxy.local_addr().unwrap();
    plan.board.refuse(Refusal {
        stage: Stage::Read,
        status: 302,
        headers: "Location: https://github-production-user-asset-6210df.s3.amazonaws.com/attachment.png?X-Amz-Algorithm=AWS4-HMAC-SHA256\r\n".into(),
        body: String::new(),
        remaining: 1,
    });
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stopping = stop.clone();
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        while !stopping.load(std::sync::atomic::Ordering::SeqCst) {
            if let Ok((mut stream, _)) = proxy.accept() {
                // Windows hands the accepted stream the listener's non-blocking mode, so a
                // read before the request arrives would fail `WouldBlock` there.
                stream.set_nonblocking(false).unwrap();
                let mut request = [0; 4096];
                let length = stream.read(&mut request).unwrap();
                requests.push(String::from_utf8_lossy(&request[..length]).into_owned());
                stream.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            } else {
                std::thread::yield_now();
            }
        }
        requests
    });
    // A CONNECT proxy observes the real HTTPS destination without contacting GitHub.
    // Its transport refusal must still prevent the issue from being written.
    let output = plan
        .sandbox
        .subprocess(binary())
        .args(["document", "copy", "notes:D", "--to", "board", "--json"])
        .envs(clock.client_env(0))
        .env("HTTPS_PROXY", format!("http://{proxy_address}"))
        .env("https_proxy", format!("http://{proxy_address}"))
        .env("NO_PROXY", "127.0.0.1,localhost")
        .env("no_proxy", "127.0.0.1,localhost")
        .output()
        .unwrap();
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    let requests = server.join().unwrap();
    assert_eq!(
        requests.len(),
        1,
        "the GitHub storage redirect was refused before reaching its HTTPS boundary"
    );
    assert!(
        requests[0]
            .starts_with("CONNECT github-production-user-asset-6210df.s3.amazonaws.com:443 ")
    );
    assert!(
        !requests[0]
            .to_ascii_lowercase()
            .contains("authorization: bearer")
    );
    assert!(!output.status.success());
    assert!(stderr(&output).contains("shot-0.png"));
    assert!(
        !plan
            .github
            .documents()
            .iter()
            .any(|query| query.contains("createIssue(input:"))
    );
}

#[test]
fn attachment_retry_records_both_http_outcomes_and_the_recovered_attempt() {
    use onetaskgraph_github_projects::{
        Plugin,
        accounting::{Accounting, ResponseOutcome},
    };
    use onetaskgraph_plugin_api::{
        AssetName, AssetPayload, AssetWrite, NativeId, SecretResolver, SourceName,
    };
    struct Secrets;
    impl SecretResolver for Secrets {
        fn get(&self, variable: &str) -> Option<secrecy::SecretString> {
            (variable == "GITHUB_PROJECTS_FIXTURE_TOKEN").then(|| "test-token".into())
        }
    }
    let clock = SimulatedClock::start(1);
    let plan = Plan::new(&clock, 0, None);
    plan.author("document", "D", false, &[], 1);
    let report = plan.copy("document", "D");
    let target = NativeId(
        report["items"][0]["destination"]
            .as_str()
            .unwrap()
            .strip_prefix("board:")
            .unwrap()
            .into(),
    );
    let mut config = plan.config.clone();
    config["pacing"] =
        json!({"min_mutation_interval_ms":0,"retry_backoff_ms":1,"retry_budget_ms":1000});
    let ledger = std::sync::Arc::new(Accounting::new());
    let source = Plugin
        .build_recording_into(
            &SourceName::new("board").unwrap(),
            &config,
            &Secrets,
            ledger.clone(),
        )
        .unwrap();
    plan.board.refuse(Refusal {
        stage: Stage::Upload,
        status: 403,
        headers: "Retry-After: 0\r\n".into(),
        body: "You have exceeded a secondary rate limit".into(),
        remaining: 1,
    });
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime
        .block_on(source.set_document_rendering_with_assets(
            &target,
            "![Retry image](./retry.png)",
            &json!({}),
            &Default::default(),
            &AssetWrite {
                assets: vec![AssetPayload::of(
                    AssetName::new("retry.png").unwrap(),
                    images::png(151, 480_000),
                )],
                recorded_assets: None,
            },
        ))
        .unwrap();
    let snapshot = ledger.snapshot();
    let uploads: Vec<_> = snapshot
        .requests()
        .iter()
        .filter(|request| request.name() == "POST /user-attachments/assets")
        .collect();
    assert_eq!(uploads.len(), 2);
    assert_eq!(uploads[0].response_outcome(), ResponseOutcome::HttpError);
    assert_eq!(uploads[0].attempt(), 1);
    assert_eq!(uploads[1].response_outcome(), ResponseOutcome::Success);
    assert_eq!(uploads[1].attempt(), 2);
    assert!(snapshot.requests().iter().any(|request| request.name()
        == "GET /user-attachments/assets/{asset}"
        && request.response_outcome() == ResponseOutcome::Success));
}

/// Whether a failed request's message carries what its connection met after the request line
/// reqwest reports — `error sending request for url (…): <cause>` — rather than stopping at it.
fn names_its_cause(message: &str) -> bool {
    message
        .split_once("error sending request for url (")
        .and_then(|(_, rest)| rest.split_once("): "))
        .is_some_and(|(_, cause)| !cause.trim().is_empty())
}

#[test]
fn task_assets_writes_each_uploaded_image_a_board_task_holds_under_its_reference_name() {
    let clock = SimulatedClock::start(1);
    let plan = Plan::new(&clock, 0, None);
    let bytes = plan.author("task", "T", false, &[60_000, 120_000], 70);
    plan.author("task", "U", false, &[], 0);
    let landed = |report: &Value| {
        report["items"][0]["destination"]
            .as_str()
            .expect("a copied task")
            .to_owned()
    };
    let pictured = landed(&plan.copy("task", "T"));
    let plain = landed(&plan.copy("task", "U"));
    let assets = |id: &str, out: &std::path::Path| {
        plan.sandbox
            .command()
            .args(["task", "assets", id, "--output-dir"])
            .arg(out)
            .arg("--json")
            .envs(plan.clock.client_env(plan.client))
            .assert()
            .get_output()
            .clone()
    };
    let written = |out: &std::path::Path| {
        let mut names: Vec<String> = std::fs::read_dir(out)
            .expect("the output directory")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    };

    let out = plan.sandbox.subdirectory("out");
    let listed = success(&assets(&pictured, &out));
    assert_eq!(listed, json!(["shot-0.png", "shot-1.png"]));
    assert_eq!(written(&out), ["shot-0.png", "shot-1.png"]);
    for (index, expected) in bytes.iter().enumerate() {
        let read = std::fs::read(out.join(format!("shot-{index}.png"))).expect("written");
        assert!(
            &read == expected,
            "shot-{index}.png is not the uploaded image byte for byte"
        );
    }

    let empty = plan.sandbox.subdirectory("empty");
    assert_eq!(success(&assets(&plain, &empty)), json!([]));
    assert!(written(&empty).is_empty());

    let missing = assets("board:no-such-item", &empty);
    assert_eq!(missing.status.code(), Some(1), "{}", stderr(&missing));
    assert!(
        stderr(&missing).contains("board:no-such-item"),
        "{}",
        stderr(&missing)
    );
    assert!(written(&empty).is_empty());
}

/// A request gate recording every request it is asked about, refusing each upload — the one
/// content-creating REST request — when `refusing` says so.
struct UploadGate {
    asked: std::sync::Mutex<Vec<onetaskgraph_plugin_api::GatedRequest>>,
    /// Every report it was handed, in the order handed.
    reports: std::sync::Mutex<Vec<onetaskgraph_plugin_api::RequestReport>>,
    refusing: bool,
}

impl UploadGate {
    fn new(refusing: bool) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            asked: std::sync::Mutex::new(Vec::new()),
            reports: std::sync::Mutex::new(Vec::new()),
            refusing,
        })
    }

    fn reports(&self) -> Vec<onetaskgraph_plugin_api::RequestReport> {
        self.reports.lock().unwrap().clone()
    }

    /// The reports it was handed of the attachment stage `operation` names.
    fn reports_of(&self, operation: &str) -> Vec<onetaskgraph_plugin_api::RequestReport> {
        self.reports()
            .into_iter()
            .filter(|report| report.operation == operation)
            .collect()
    }
}

/// The names a report gives the four attachment stages.
const LOOKUP: &str = "asset repository lookup";
const UPLOAD: &str = "asset upload";
const VERIFICATION: &str = "asset verification";
const READ: &str = "asset read";

/// What every engine of one journey is built from: `plan`'s configuration as loaded, and the
/// simulated clock this process attached to once.
struct Linked {
    loaded: onetaskgraph_core::config::Loaded,
    attached: onetaskgraph_plugin_api::SharedClock,
}

impl Linked {
    fn to(plan: &Plan, clock: &SimulatedClock) -> Self {
        let environment = onetaskgraph_core::Environment::from_pairs([(
            "XDG_CONFIG_HOME",
            plan.sandbox.config_home().to_string_lossy().into_owned(),
        )]);
        let loaded = onetaskgraph_core::config::load(
            &plan.sandbox.project(),
            &environment,
            &onetaskgraph_core::config::Layer::default(),
        )
        .expect("the configuration loads");
        let attached = onetaskgraph_core::process_clock(
            &onetaskgraph_core::Environment::from_pairs(clock.client_env(0)),
        )
        .expect("the clock attaches");
        Self { loaded, attached }
    }

    /// The engine the binary links, as a process of its own would build it, with `gate`
    /// installed.
    fn engine(&self, gate: std::sync::Arc<UploadGate>) -> onetaskgraph_core::Engine {
        onetaskgraph_core::Engine::build_with_clock(
            &self.loaded.config,
            &self.loaded.secrets,
            &self.attached,
        )
        .with_request_gate(gate)
    }
}

/// A copy of the one item `id` into the source `destination`.
fn copy_of(
    id: &str,
    scope: onetaskgraph_core::CopyScope,
    destination: &str,
) -> onetaskgraph_core::CopyRequest {
    onetaskgraph_core::CopyRequest {
        items: onetaskgraph_core::CopyItems::new(vec![id.parse().unwrap()]).unwrap(),
        scope,
        destination: onetaskgraph_plugin_api::SourceName::new(destination).unwrap(),
        target_task: None,
        into: None,
        match_by: None,
        recreate: false,
        create: false,
        dry_run: false,
        comments: false,
        no_link: false,
        expect: None,
        status_policy: onetaskgraph_core::StatusPolicy::Source,
        statuses: Vec::new(),
        conditions: Default::default(),
    }
}

/// No report, serialized as the JSON an embedder would keep, holds the credential or any run
/// of eight bytes of an image the calls carried.
#[track_caller]
fn assert_reports_hold_no_credential_and_no_image(
    reports: &[onetaskgraph_plugin_api::RequestReport],
    images: &[Vec<u8>],
) {
    let kept = serde_json::to_string(reports).expect("reports serialize");
    assert!(!kept.contains("test-token"), "{kept}");
    let runs: std::collections::HashSet<&[u8]> =
        images.iter().flat_map(|image| image.windows(8)).collect();
    assert!(!runs.is_empty(), "an image to look for");
    assert!(
        !kept.as_bytes().windows(8).any(|run| runs.contains(run)),
        "a run of an image's bytes is in {kept}"
    );
}

/// A plan whose document `D` holds one image, landed on the board and then given another: so
/// the next copy of it, by an engine that has read nothing yet, sends every attachment request
/// of a write — the repository lookup, the upload and its verification. Answers every image
/// the journey carries.
fn landed_and_changed(plan: &Plan, linked: &Linked) -> Vec<Vec<u8>> {
    let mut images = plan.author("document", "D", false, &[50_500], 30);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(linked.engine(UploadGate::new(false)).copy(&copy_of(
            "notes:D",
            onetaskgraph_core::CopyScope::Documents,
            "board",
        )))
        .expect("the first copy lands");
    images.extend(plan.reauthor("document", "D", &[50_700], 31));
    images
}

#[test]
fn every_attachment_request_is_reported_once_with_its_stage_however_it_ended() {
    use onetaskgraph_plugin_api::{RequestOutcome, SourcePlugin as _};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let to_board = || copy_of("notes:D", onetaskgraph_core::CopyScope::Documents, "board");
    let count = |calls: &[Call], kind: Kind| calls.iter().filter(|call| call.kind == kind).count();

    // A document holding an image copied to the board — the repository lookup, the upload and
    // its verification — and a task holding one beside it; then each image read back.
    let clock = SimulatedClock::start(1);
    let plan = Plan::new(&clock, 0, None);
    let linked = Linked::to(&plan, &clock);
    let mut images = landed_and_changed(&plan, &linked);
    images.extend(plan.author("task", "T", false, &[50_900], 40));
    let mark = plan.board.calls_count();
    let gate = UploadGate::new(false);
    let engine = linked.engine(gate.clone());
    let landed = |copied: onetaskgraph_core::CopyReport| {
        serde_json::to_value(&copied).unwrap()["items"][0]["destination"]
            .as_str()
            .expect("the board's record")
            .to_owned()
    };
    let document = landed(
        runtime
            .block_on(engine.copy(&to_board()))
            .expect("the document's copy lands"),
    );
    let task = landed(
        runtime
            .block_on(engine.copy(&copy_of(
                "notes:T",
                onetaskgraph_core::CopyScope::Tasks,
                "board",
            )))
            .expect("the task's copy lands"),
    );
    // The task's image through the engine's own read of a task's assets …
    let held = runtime
        .block_on(engine.task_assets(&task.parse().unwrap()))
        .expect("the task's image is read back");
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].bytes, images[2]);
    // … and the document's through the source's read of one, inside the same gate's scope as
    // the engine makes each of its calls: the engine itself reads a document's image only to
    // carry it into a render.
    let through_the_engine = gate.reports().len();
    struct Secrets;
    impl onetaskgraph_plugin_api::SecretResolver for Secrets {
        fn get(&self, variable: &str) -> Option<secrecy::SecretString> {
            (variable == "GITHUB_PROJECTS_FIXTURE_TOKEN").then(|| "test-token".into())
        }
    }
    let source = onetaskgraph_github_projects::Plugin
        .build_with_clock(
            &onetaskgraph_plugin_api::SourceName::new("board").unwrap(),
            &plan.config,
            &Secrets,
            linked.attached.clone(),
        )
        .unwrap();
    let installed: std::sync::Arc<dyn onetaskgraph_plugin_api::RequestGate> = gate.clone();
    let read = runtime
        .block_on(<dyn onetaskgraph_plugin_api::RequestGate>::scope(
            installed,
            source.document_asset(
                &onetaskgraph_plugin_api::NativeId(
                    document.strip_prefix("board:").unwrap().to_owned(),
                ),
                &onetaskgraph_plugin_api::AssetName::new("shot-0.png").unwrap(),
            ),
        ))
        .expect("the document's image is read back");
    assert_eq!(read.as_ref(), Some(&images[1]));
    let calls = plan.board.calls_since(mark);
    // One report for each attachment request the board served, named for its own stage …
    let operations: Vec<String> = gate
        .reports()
        .iter()
        .map(|report| report.operation.clone())
        .collect();
    assert_eq!(gate.reports_of(LOOKUP).len(), 1, "{operations:#?}");
    assert_eq!(gate.reports_of(UPLOAD).len(), 2, "{operations:#?}");
    assert_eq!(gate.reports_of(VERIFICATION).len(), 2, "{operations:#?}");
    assert_eq!(gate.reports_of(READ).len(), 2, "{operations:#?}");
    assert_eq!(count(&calls, Kind::Repository), 1);
    assert_eq!(count(&calls, Kind::Upload), 2);
    assert_eq!(attachment_reads(&calls), 4, "two verifications, two reads");
    // … beside the reports of the GraphQL requests the same calls sent: one per request the
    // board served, in the order it served them.
    let reports = gate.reports();
    assert_eq!(reports.len(), calls.len(), "{operations:#?}");
    for (report, call) in reports.iter().zip(&calls) {
        let stages: &[&str] = match call.kind {
            Kind::Repository => &[LOOKUP],
            Kind::Upload => &[UPLOAD],
            Kind::Verification => &[VERIFICATION, READ],
            _ => &[],
        };
        if stages.is_empty() {
            assert!(
                ["query", "mutation"].contains(&report.kind.as_str()),
                "{report:?}"
            );
        } else {
            assert_eq!(report.kind, "asset", "{report:?}");
            assert!(
                stages.contains(&report.operation.as_str()),
                "{} is reported as {}",
                call.path,
                report.operation
            );
        }
        assert_eq!(report.source, "board");
        assert_eq!(report.outcome, RequestOutcome::Answered, "{report:?}");
        assert_eq!(report.http_status, Some(call.status), "{report:?}");
        assert_eq!(report.attempt, 1);
        assert_eq!(report.error, None);
    }
    assert!(reports.iter().any(|report| report.kind == "mutation"));
    // On the simulated clock each time is exact: a request took as long as the board held its
    // answer, and the source had been idle since the board released the answer before it —
    // none before, for the first request the engine's source sent.
    let millis = |time: Duration| u64::try_from(time.as_millis()).unwrap();
    assert_eq!(reports[0].idle_ms, None);
    for at in 0..through_the_engine {
        assert_eq!(
            reports[at].elapsed_ms,
            millis(calls[at].answered - calls[at].at),
            "request {at}: {:?}",
            reports[at]
        );
        assert!(reports[at].elapsed_ms > 0, "the board held every answer");
        if at > 0 {
            assert_eq!(
                reports[at].idle_ms,
                Some(millis(calls[at].at - calls[at - 1].answered)),
                "request {at}: {:?}",
                reports[at]
            );
        }
    }
    let sizes = |operation: &str, size: fn(&onetaskgraph_plugin_api::RequestReport) -> u64| {
        gate.reports_of(operation)
            .iter()
            .map(size)
            .collect::<Vec<u64>>()
    };
    let (changed, tasks) = (images[1].len() as u64, images[2].len() as u64);
    assert_eq!(
        sizes(UPLOAD, |report| report.request_bytes),
        [changed, tasks]
    );
    assert_eq!(
        sizes(READ, |report| report.response_bytes.unwrap_or_default()),
        [tasks, changed]
    );
    assert_reports_hold_no_credential_and_no_image(&reports, &images);

    // An attachment request that fails in transit — its answer cut short after the headers,
    // or its connection closed with nothing answered — has one report saying so, with the
    // status the board sent when it sent one.
    for (cut_short, stage, operation) in [
        (true, Stage::Repository, LOOKUP),
        (true, Stage::Upload, UPLOAD),
        (true, Stage::Read, VERIFICATION),
        (false, Stage::Repository, LOOKUP),
        (false, Stage::Upload, UPLOAD),
        (false, Stage::Read, VERIFICATION),
    ] {
        let clock = SimulatedClock::start(1);
        let plan = Plan::new(&clock, 0, None);
        let linked = Linked::to(&plan, &clock);
        let images = landed_and_changed(&plan, &linked);
        let mark = plan.board.calls_count();
        let gate = UploadGate::new(false);
        let engine = linked.engine(gate.clone());
        if cut_short {
            plan.board.truncate_next(stage);
        } else {
            plan.board.disconnect_next(stage);
        }
        let failed = runtime.block_on(engine.copy(&to_board()));
        let said = match &failed {
            Ok(report) => serde_json::to_string(report).unwrap(),
            Err(error) => error.to_string(),
        };
        let reported = gate.reports_of(operation);
        assert_eq!(reported.len(), 1, "{operation} {cut_short}: {said}");
        assert_eq!(reported[0].kind, "asset");
        assert_eq!(reported[0].outcome, RequestOutcome::TransportError);
        assert!(reported[0].error.is_some(), "{:?}", reported[0]);
        let sent = if cut_short {
            let calls = plan.board.calls_since(mark);
            let served: Vec<&Call> = calls
                .iter()
                .filter(|call| match stage {
                    Stage::Repository => call.kind == Kind::Repository,
                    Stage::Upload => call.kind == Kind::Upload,
                    Stage::Read => call.kind == Kind::Verification,
                })
                .collect();
            assert_eq!(served.len(), 1, "{operation}: the board served it once");
            Some(served[0].status)
        } else {
            assert_eq!(plan.board.disconnected(), [stage]);
            None
        };
        assert_eq!(reported[0].http_status, sent, "{operation} {cut_short}");
        assert_reports_hold_no_credential_and_no_image(&gate.reports(), &images);
    }

    // An upload the board refuses outright, with a status that is no rate limit: one report,
    // refused, and it is not sent again.
    let clock = SimulatedClock::start(1);
    let plan = Plan::new(&clock, 0, None);
    let linked = Linked::to(&plan, &clock);
    let images = landed_and_changed(&plan, &linked);
    let gate = UploadGate::new(false);
    let engine = linked.engine(gate.clone());
    plan.board.refuse(Refusal {
        stage: Stage::Upload,
        status: 422,
        headers: String::new(),
        body: "Unprocessable".into(),
        remaining: 1,
    });
    let refused = runtime.block_on(engine.copy(&to_board()));
    let said = match &refused {
        Ok(report) => serde_json::to_string(report).unwrap(),
        Err(error) => error.to_string(),
    };
    assert!(said.contains("upload returned HTTP 422"), "{said}");
    let reported = gate.reports_of(UPLOAD);
    assert_eq!(reported.len(), 1, "{reported:#?}");
    assert_eq!(reported[0].outcome, RequestOutcome::Refused);
    assert_eq!(reported[0].http_status, Some(422));
    assert_eq!(reported[0].error, None);
    assert_reports_hold_no_credential_and_no_image(&gate.reports(), &images);

    // An upload the board refuses with a rate limit, and answers when it is sent again.
    let clock = SimulatedClock::start(1);
    let plan = Plan::new(&clock, 0, None);
    let linked = Linked::to(&plan, &clock);
    let images = landed_and_changed(&plan, &linked);
    let mark = plan.board.calls_count();
    let gate = UploadGate::new(false);
    let engine = linked.engine(gate.clone());
    plan.board.refuse(Refusal {
        stage: Stage::Upload,
        status: 403,
        headers: "Retry-After: 1\r\n".into(),
        body: "You have exceeded a secondary rate limit".into(),
        remaining: 1,
    });
    runtime
        .block_on(engine.copy(&to_board()))
        .expect("the copy lands on the retry");
    let reported = gate.reports_of(UPLOAD);
    assert_eq!(reported.len(), 2, "{reported:#?}");
    assert_eq!(reported[0].attempt, 1);
    assert_eq!(reported[0].outcome, RequestOutcome::RateLimited);
    assert_eq!(reported[0].http_status, Some(403));
    assert_eq!(reported[1].attempt, 2);
    assert_eq!(reported[1].outcome, RequestOutcome::Answered);
    assert_eq!(uploads(&plan.board.calls_since(mark)).len(), 2);
    assert_reports_hold_no_credential_and_no_image(&gate.reports(), &images);
}

#[async_trait::async_trait]
impl onetaskgraph_plugin_api::RequestGate for UploadGate {
    async fn before_request(
        &self,
        request: &onetaskgraph_plugin_api::GatedRequest,
    ) -> Result<(), onetaskgraph_plugin_api::SourceError> {
        self.asked.lock().unwrap().push(request.clone());
        if self.refusing && request.resource == "core" && request.content_creating {
            return Err(onetaskgraph_plugin_api::SourceError::Refused {
                message: "the caller's gate refused the upload".into(),
            });
        }
        Ok(())
    }

    fn after_response(&self, _readings: &[onetaskgraph_plugin_api::QuotaReading]) {}

    fn request_reported(&self, report: &onetaskgraph_plugin_api::RequestReport) {
        self.reports.lock().unwrap().push(report.clone());
    }
}

#[test]
fn a_request_gate_is_asked_before_each_upload_and_its_refusal_uploads_nothing() {
    for refusing in [false, true] {
        let clock = SimulatedClock::start(1);
        let plan = Plan::new(&clock, 0, None);
        let bytes = plan.author("task", "T", false, &[50_500], 30);
        let gate = UploadGate::new(refusing);
        let engine = Linked::to(&plan, &clock).engine(gate.clone());
        let request = copy_of("notes:T", onetaskgraph_core::CopyScope::Tasks, "board");
        let copied = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(engine.copy(&request));
        let asked = gate.asked.lock().unwrap().clone();
        assert!(
            asked
                .iter()
                .any(|request| request.resource == "core" && request.content_creating),
            "the upload was asked about: {asked:?}"
        );
        let calls = plan.board.calls();
        if refusing {
            let said = match &copied {
                Ok(report) => serde_json::to_string(report).unwrap(),
                Err(error) => error.to_string(),
            };
            assert!(said.contains("refused the upload"), "{said}");
            assert!(uploads(&calls).is_empty(), "nothing was uploaded");
            // Never sent, so never reported: no report names the upload stage.
            assert_eq!(gate.reports_of(UPLOAD), []);
            assert!(!gate.reports().is_empty(), "the requests before it were");
        } else {
            copied.expect("the copy lands");
            assert_eq!(uploads(&calls).len(), bytes.len());
            assert_eq!(gate.reports_of(UPLOAD).len(), bytes.len());
        }
        assert_reports_hold_no_credential_and_no_image(&gate.reports(), &bytes);
    }
}
