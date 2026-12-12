//! Human task projection through the binary: `task project-human --input FILE --json` against
//! loopback GitHub boards — the lifecycle of one item, its retries, its crashes, its routing and
//! its refusals, each observed as the tickets the boards hold and the requests they answered.

use std::path::PathBuf;

use onetaskgraph_e2e_support::common::{Sandbox, stderr, stdout};
use onetaskgraph_e2e_support::fixtures::{GitHubBoardFields, document, github_projects_with_items};
use onetaskgraph_github_projects::graphql;
use serde_json::{Value, json};

/// The host every journey's configuration names as the authority over its projections.
pub(super) const HOST: &str = "projection-host";

/// The repository the boards create their issues in.
pub(super) const PUBLIC_REPOSITORY: &str = "synthco/public-widgets";

/// The project issue every planless item is filed under.
pub(super) const PROJECT: &str = "PROJECT-1";

/// The project issue a board holds for planless human tasks.
pub(super) fn project_item(id: &str, repository: &str) -> Value {
    json!({"item":format!("ITEM-{id}"),"id":id,"type":"Issue","title":"Human tasks",
        "body":"Work waiting on a person.\n\n<!-- onetaskgraph.metadata\n{\"onetaskgraph.item_kind\":\"project\"}\n-->",
        "state":"OPEN","reason":null,"parent":null,"repo":repository,"status":"Todo",
        "origin":"","labels":[]})
}

/// One loopback board configured as a source, with the request that reaches it.
pub(super) struct Board {
    pub fields: GitHubBoardFields,
    pub config: Value,
}

/// A board holding `items` beside the human-task project, creating its issues in
/// [`PUBLIC_REPOSITORY`] and answering canonical issue URLs.
pub(super) fn board(sandbox: &Sandbox, mut items: Vec<Value>) -> Board {
    items.push(project_item(PROJECT, PUBLIC_REPOSITORY));
    let (mut config, fields) = github_projects_with_items(sandbox, items);
    config["repository"] = json!(PUBLIC_REPOSITORY);
    config["priority_mapping"] = json!({"urgent": "Urgent"});
    fields.use_repository(PUBLIC_REPOSITORY);
    fields.use_canonical_issue_urls();
    fields.file_new_items_without_status(true);
    Board { fields, config }
}

/// A store holding one public board, `human`, whose projections this host is authoritative
/// over.
pub(super) struct Store {
    pub sandbox: Sandbox,
    pub board: Board,
    pub intents: PathBuf,
}

impl Store {
    pub fn new(items: Vec<Value>) -> Self {
        let sandbox = Sandbox::new();
        let board = board(&sandbox, items);
        let intents = sandbox.subdirectory("intents");
        let store = Self {
            sandbox,
            board,
            intents,
        };
        store.configure(json!({}));
        store
    }

    /// Write the configuration, `extra` sources beside `human`.
    pub fn configure(&self, extra: Value) {
        let mut sources = json!({"human": {
            "plugin": "github-projects",
            "config": self.board.config,
            "cache": {"dir": self.sandbox.subdirectory("cache-human")},
            "task_projection": {"host": HOST, "directory": self.intents, "project": PROJECT}
        }});
        for (name, source) in extra.as_object().unwrap() {
            sources[name] = source.clone();
        }
        self.sandbox.project_document(&document(&sources));
    }

    /// Write `request` to a file and project it from this host.
    pub fn project(&self, request: &Value) -> std::process::Output {
        self.project_from(request, HOST)
    }

    /// Write `request` to a file and project it from the host `host`.
    pub fn project_from(&self, request: &Value, host: &str) -> std::process::Output {
        let path = self.sandbox.project().join(format!(
            "request-{}.json",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, request.to_string()).unwrap();
        self.sandbox
            .command()
            .args(["task", "project-human", "--input"])
            .arg(&path)
            .arg("--json")
            .env("ONETASKGRAPH_HOST", host)
            .output()
            .unwrap()
    }

    /// The requests the board has answered so far.
    pub fn requests(&self) -> usize {
        self.board.fields.served().len()
    }

    /// The operations the board answered from request `from` on.
    pub fn operations_since(&self, from: usize) -> Vec<&'static str> {
        self.board.fields.served()[from..]
            .iter()
            .map(|(query, _)| super::plan_copy::operation_name(query))
            .collect()
    }

    /// Every issue on the board whose body carries `item_id` as its human item.
    pub fn tickets(&self, item_id: &str) -> Vec<String> {
        let needle = format!("\"human.item_id\":\"{item_id}\"");
        self.board
            .fields
            .issues()
            .into_iter()
            .filter(|issue| {
                issue["body"]
                    .as_str()
                    .is_some_and(|body| body.contains(&needle))
            })
            .map(|issue| issue["id"].as_str().unwrap().to_owned())
            .collect()
    }
}

/// A v1 request for `item_id`, open, with `repositories`.
pub(super) fn request(item_id: &str, repositories: &[&str]) -> Value {
    json!({"schema_version": 1, "item_id": item_id,
        "owner": {"session": "session-1", "run": null, "plan": null},
        "title": format!("Decide on {item_id}"), "body": "Choose the next public example.",
        "priority": "high",
        "repositories": repositories.iter().map(|r| format!("github.com/{r}")).collect::<Vec<_>>(),
        "project": null, "source": "human", "state": "open", "reason": null})
}

/// The answer a successful projection printed.
pub(super) fn projected(output: &std::process::Output) -> Value {
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        stdout(output),
        stderr(output)
    );
    serde_json::from_str(&stdout(output)).expect("a HumanTaskProjected document")
}

/// The native id of the answer's task.
pub(super) fn native(answer: &Value) -> String {
    answer["task"]
        .as_str()
        .unwrap()
        .split_once(':')
        .unwrap()
        .1
        .to_owned()
}

/// The metadata slot of one issue's body.
pub(super) fn slot(fields: &GitHubBoardFields, id: &str) -> Value {
    let body = fields.body(id);
    let body = body.as_str().expect("the board holds the issue");
    let (_, inner) = body
        .split_once("<!-- onetaskgraph.metadata")
        .expect("the body carries its metadata slot");
    let (inner, _) = inner.split_once("-->").expect("the slot is closed");
    serde_json::from_str(inner.trim()).expect("the slot is JSON")
}

#[test]
fn an_item_is_created_once_bound_and_settled_once_and_a_conflicting_terminal_is_refused() {
    let store = Store::new(Vec::new());
    let open = request("item-1", &[PUBLIC_REPOSITORY]);

    let before = store.requests();
    let answer = projected(&store.project(&open));
    let created = native(&answer);
    // The set of members: a parsed object keeps the binary's own order of them, which is no
    // part of what this answer promises.
    let mut members = answer.as_object().unwrap().keys().collect::<Vec<_>>();
    members.sort();
    assert_eq!(members, ["project", "source", "task", "url"]);
    assert_eq!(answer["source"], "human");
    assert_eq!(answer["project"], PROJECT);
    assert_eq!(
        answer["url"],
        format!(
            "https://github.com/{PUBLIC_REPOSITORY}/issues/{}",
            onetaskgraph_e2e_support::fixtures::github_number(&created)
        )
    );
    assert_eq!(store.tickets("item-1"), std::slice::from_ref(&created));
    let held = slot(&store.board.fields, &created);
    assert_eq!(held["human.item_id"], "item-1");
    assert!(
        held.get("human.state").is_none(),
        "the state is the issue's own: {held}"
    );
    assert!(
        held["onetaskgraph.origin"]
            .as_str()
            .unwrap()
            .starts_with(&format!("human-task:{HOST}:"))
    );
    assert_eq!(
        store.board.fields.priority(&created).as_deref(),
        Some("High")
    );
    assert_eq!(store.board.fields.status(&created).as_deref(), Some("Todo"));
    let created_with = store.operations_since(before);
    assert!(
        !created_with
            .iter()
            .any(|operation| operation.contains("comment")),
        "{created_with:?}"
    );

    // A retry of a bound item answers the same ticket and asks the board nothing.
    let before = store.requests();
    assert_eq!(projected(&store.project(&open)), answer);
    assert_eq!(store.requests(), before, "a bound retry sent requests");

    // Dismissed with no reason: closed as not planned, the reason left absent.
    let mut dismissed = open.clone();
    dismissed["state"] = json!("dismissed");
    let before = store.requests();
    assert_eq!(projected(&store.project(&dismissed)), answer);
    let settled_with = store.operations_since(before);
    assert_eq!(
        store.board.fields.state(&created),
        ("CLOSED".to_owned(), Some("NOT_PLANNED".to_owned()))
    );
    let held = slot(&store.board.fields, &created);
    assert!(held.get("human.reason").is_none(), "{held}");
    assert_eq!(
        store.board.fields.status(&created).as_deref(),
        Some("Cancelled")
    );
    assert!(
        !settled_with
            .iter()
            .any(|operation| operation.starts_with("reading")),
        "a terminal write after the create read the issue again: {settled_with:?}"
    );

    // The same terminal again is a no-op; a different one is refused, writing nothing.
    let before = store.requests();
    assert_eq!(projected(&store.project(&dismissed)), answer);
    assert_eq!(store.requests(), before);
    let mut completed = open.clone();
    completed["state"] = json!("completed");
    let refused = store.project(&completed);
    assert_ne!(refused.status.code(), Some(0));
    assert!(
        stderr(&refused).contains("conflicting terminal"),
        "{}",
        stderr(&refused)
    );
    let failure: Value = serde_json::from_str(&stdout(&refused)).unwrap();
    assert_eq!(failure["failure"]["kind"], "projection-refused");
    assert_eq!(store.requests(), before);
    let mut reopened = open.clone();
    reopened["state"] = json!("open");
    assert_ne!(store.project(&reopened).status.code(), Some(0));
    assert_eq!(store.board.fields.state(&created).0, "CLOSED");
    assert_eq!(store.tickets("item-1"), [created]);
}

impl Store {
    /// Write `request` where the binary reads it.
    fn request_file(&self, request: &Value) -> PathBuf {
        let path = self.sandbox.project().join(format!(
            "request-{}.json",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, request.to_string()).unwrap();
        path
    }

    /// Project `request` and kill the binary as soon as the board has applied the first
    /// request `matches` holds of — before its answer reaches the binary: a crash at that
    /// point of the sequence.
    pub fn project_killed(
        &self,
        request: &Value,
        matches: impl Fn(&str, &Value) -> bool + Send + 'static,
    ) {
        let path = self.request_file(request);
        let mut command = self.sandbox.subprocess(onetaskgraph_e2e_support::binary());
        command
            .args(["task", "project-human", "--input"])
            .arg(&path)
            .arg("--json")
            .env("ONETASKGRAPH_HOST", HOST)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let child = std::sync::Arc::new(std::sync::Mutex::new(command.spawn().unwrap()));
        let killed = std::sync::Arc::clone(&child);
        self.board.fields.after_request(matches, 0, move |_| {
            let _ = killed.lock().unwrap().kill();
        });
        let status = loop {
            if let Some(status) = child.lock().unwrap().try_wait().unwrap() {
                break status;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert!(
            !status.success(),
            "the binary finished before the crash point"
        );
    }
}

/// A request matching a document carrying `operation`.
fn carrying(operation: &'static str) -> impl Fn(&str, &Value) -> bool + Send + 'static {
    move |query: &str, _: &Value| query.contains(operation)
}

/// The operation names of the requests the board answered from `from` on.
fn creates_since(store: &Store, from: usize) -> usize {
    store
        .operations_since(from)
        .iter()
        .filter(|operation| **operation == "creating an issue")
        .count()
}

#[test]
fn a_dismissal_keeps_its_reason_and_a_lost_terminal_answer_is_retried_without_writing_again() {
    let store = Store::new(Vec::new());
    let open = request("item-reason", &[PUBLIC_REPOSITORY]);
    let created = native(&projected(&store.project(&open)));
    let mut dismissed = open.clone();
    dismissed["state"] = json!("dismissed");
    dismissed["reason"] = json!("Superseded by another example.");
    // The close lands and its answer never reaches the binary.
    store.project_killed(&dismissed, carrying("updateIssue(input"));
    assert_eq!(store.board.fields.state(&created).0, "CLOSED");

    // A fresh process reads the issue once, finds the terminal state there, and writes nothing.
    let before = store.requests();
    let answer = projected(&store.project(&dismissed));
    assert_eq!(native(&answer), created);
    assert_eq!(store.operations_since(before), ["reading one issue"]);
    let held = slot(&store.board.fields, &created);
    assert_eq!(held["human.reason"], "Superseded by another example.");
    assert_eq!(
        store.board.fields.state(&created),
        ("CLOSED".to_owned(), Some("NOT_PLANNED".to_owned()))
    );
    // Acknowledged now, so the next retry asks the board nothing.
    let before = store.requests();
    projected(&store.project(&dismissed));
    assert_eq!(store.requests(), before);

    // An omitted reason is the same request as a null one.
    let other = request("item-omitted", &[PUBLIC_REPOSITORY]);
    let mut omitted = other.clone();
    omitted.as_object_mut().unwrap().remove("reason");
    omitted["state"] = json!("completed");
    let completed = native(&projected(&store.project(&omitted)));
    let held = slot(&store.board.fields, &completed);
    assert!(held.get("human.reason").is_none(), "{held}");
    assert_eq!(
        store.board.fields.status(&completed).as_deref(),
        Some("Done")
    );
    assert_eq!(
        store.board.fields.state(&completed),
        ("CLOSED".to_owned(), Some("COMPLETED".to_owned()))
    );
    let mut nulled = other;
    nulled["state"] = json!("completed");
    let before = store.requests();
    assert_eq!(native(&projected(&store.project(&nulled))), completed);
    assert_eq!(store.requests(), before);
}

#[test]
fn a_create_whose_answer_was_lost_is_bound_by_its_one_verified_origin_match() {
    let store = Store::new(Vec::new());
    let open = request("item-lost", &[PUBLIC_REPOSITORY]);
    // Its board fields written — the last write of the create — and the answer lost.
    store.project_killed(&open, carrying(graphql::WRITE_FIELD_VALUES));
    let tickets = store.tickets("item-lost");
    assert_eq!(tickets.len(), 1);

    let before = store.requests();
    let answer = projected(&store.project(&open));
    assert_eq!(native(&answer), tickets[0]);
    assert_eq!(
        answer["url"],
        format!(
            "https://github.com/{PUBLIC_REPOSITORY}/issues/{}",
            onetaskgraph_e2e_support::fixtures::github_number(&tickets[0])
        )
    );
    assert_eq!(creates_since(&store, before), 0);
    assert_eq!(
        store.operations_since(before),
        [super::plan_copy::operation_name(graphql::ORIGIN_LOOKUP)],
        "recovery is one origin read"
    );
    // Bound: the same answer again costs nothing, and resolving it writes the one ticket.
    let before = store.requests();
    assert_eq!(projected(&store.project(&open)), answer);
    assert_eq!(store.requests(), before);
    let mut completed = open;
    completed["state"] = json!("completed");
    assert_eq!(projected(&store.project(&completed)), answer);
    assert_eq!(store.board.fields.state(&tickets[0]).0, "CLOSED");
    assert_eq!(store.tickets("item-lost"), tickets);
}

#[test]
fn a_pending_create_with_no_verifiable_match_is_refused_and_never_sent_again() {
    // Crashed before the create reached the board: nothing carries the origin.
    let store = Store::new(Vec::new());
    let open = request("item-unsent", &[PUBLIC_REPOSITORY]);
    store.project_killed(&open, move |query: &str, _: &Value| {
        onetaskgraph_e2e_support::fixtures::is_creation_context_under_parent(query)
    });
    assert!(store.tickets("item-unsent").is_empty());
    let before = store.requests();
    let refused = store.project(&open);
    assert_ne!(refused.status.code(), Some(0));
    assert!(
        stderr(&refused).contains("no second create was sent"),
        "{}",
        stderr(&refused)
    );
    assert_eq!(creates_since(&store, before), 0);
    assert!(store.tickets("item-unsent").is_empty());

    // Created — on the board and under its project, by the create itself — and crashed before
    // its board fields were written: the one issue carrying the origin is verified, its fields
    // are written, and only then is it bound; nothing is created again.
    let open = request("item-unfinished", &[PUBLIC_REPOSITORY]);
    store.project_killed(&open, carrying("createIssue(input"));
    let tickets = store.tickets("item-unfinished");
    assert_eq!(tickets.len(), 1);
    assert_eq!(store.board.fields.priority(&tickets[0]), None);
    let before = store.requests();
    let answer = projected(&store.project(&open));
    assert_eq!(native(&answer), tickets[0]);
    assert_eq!(creates_since(&store, before), 0);
    assert_eq!(store.tickets("item-unfinished"), tickets);
    assert_eq!(
        store.board.fields.priority(&tickets[0]).as_deref(),
        Some("High")
    );
    assert_eq!(
        store.board.fields.status(&tickets[0]).as_deref(),
        Some("Todo")
    );
}

#[test]
fn two_issues_carrying_one_pending_origin_are_refused_without_a_third() {
    let store = Store::new(Vec::new());
    let open = request("item-twice", &[PUBLIC_REPOSITORY]);
    store.project_killed(&open, carrying(graphql::WRITE_FIELD_VALUES));
    let first = store.tickets("item-twice");
    assert_eq!(first.len(), 1);
    // A person duplicates the issue, body, origin and all.
    let mut twin = store
        .board
        .fields
        .issues()
        .into_iter()
        .find(|issue| issue["id"] == json!(first[0]))
        .unwrap();
    twin["id"] = json!("TWIN-1");
    twin["item"] = json!("ITEM-TWIN-1");
    store.board.fields.add_items(vec![twin]);
    let before = store.requests();
    let refused = store.project(&open);
    assert_ne!(refused.status.code(), Some(0));
    assert!(
        stderr(&refused).contains("zero or multiple origin matches"),
        "{}",
        stderr(&refused)
    );
    assert_eq!(creates_since(&store, before), 0);
    assert_eq!(store.tickets("item-twice").len(), 2);
}

#[test]
fn simultaneous_managers_projecting_one_item_share_one_ticket() {
    let store = Store::new(Vec::new());
    let open = request("item-shared", &[PUBLIC_REPOSITORY]);
    let answers: Vec<Value> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..6)
            .map(|_| scope.spawn(|| projected(&store.project(&open))))
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect()
    });
    assert!(
        answers.iter().all(|answer| *answer == answers[0]),
        "{answers:?}"
    );
    assert_eq!(store.tickets("item-shared"), [native(&answers[0])]);
}

#[test]
fn another_host_a_changed_payload_and_a_malformed_request_are_refused_writing_nothing() {
    let store = Store::new(Vec::new());
    let open = request("item-guarded", &[PUBLIC_REPOSITORY]);

    let before = store.requests();
    let refused = store.project_from(&open, "another-host");
    assert_ne!(refused.status.code(), Some(0));
    assert!(
        stderr(&refused).contains("another-host"),
        "{}",
        stderr(&refused)
    );
    assert_eq!(store.requests(), before);
    assert!(store.tickets("item-guarded").is_empty());

    let created = native(&projected(&store.project(&open)));
    let mut changed = open.clone();
    changed["title"] = json!("A different decision");
    let before = store.requests();
    let refused = store.project(&changed);
    assert_ne!(refused.status.code(), Some(0));
    assert!(
        stderr(&refused).contains("differs in owner, payload, route or privacy"),
        "{}",
        stderr(&refused)
    );
    assert_eq!(store.requests(), before);
    assert_eq!(store.tickets("item-guarded"), [created]);

    let mut malformed = Vec::new();
    for field in [
        "item_id", "owner", "title", "priority", "source", "state", "project",
    ] {
        let mut missing = open.clone();
        missing.as_object_mut().unwrap().remove(field);
        malformed.push((format!("without {field}"), missing));
    }
    for (what, field, value) in [
        ("a question", "state", json!("question")),
        ("another version", "schema_version", json!(2)),
        ("an unknown priority", "priority", json!("critical")),
        ("a blank title", "title", json!("  ")),
        ("a repository list of numbers", "repositories", json!([1])),
        ("an unqualified owner", "owner", json!({"session": "s"})),
    ] {
        let mut wrong = open.clone();
        wrong[field] = value;
        malformed.push((what.to_owned(), wrong));
    }
    for extra in ["question", "kind", "classification"] {
        let mut wrong = open.clone();
        wrong[extra] = json!("question");
        malformed.push((format!("with {extra}"), wrong));
    }
    for (what, request) in malformed {
        let refused = store.project(&request);
        assert_ne!(refused.status.code(), Some(0), "{what} was accepted");
        let failure: Value = serde_json::from_str(&stdout(&refused)).unwrap();
        assert_eq!(
            failure["failure"]["kind"], "projection-input",
            "{what}: {failure}"
        );
    }
    assert_eq!(store.requests(), before);
}

#[test]
fn an_edit_a_person_makes_before_the_terminal_projection_survives_it() {
    let store = Store::new(Vec::new());
    for (item, reason) in [
        ("item-edited", None),
        ("item-edited-reason", Some("Superseded by another example.")),
    ] {
        let open = request(item, &[PUBLIC_REPOSITORY]);
        let created = native(&projected(&store.project(&open)));
        let body = store.board.fields.body(&created);
        let (_, slotted) = body
            .as_str()
            .unwrap()
            .split_once("<!-- onetaskgraph.metadata")
            .unwrap();
        let edited = format!(
            "A person rewrote this between the create and the decision.\n\n<!-- onetaskgraph.metadata{slotted}"
        );
        store.board.fields.edit_body(&created, &edited);

        let mut dismissed = open;
        dismissed["state"] = json!("dismissed");
        dismissed["reason"] = json!(reason);
        let before = store.requests();
        projected(&store.project(&dismissed));
        let body = store.board.fields.body(&created);
        let body = body.as_str().unwrap();
        assert!(
            body.starts_with("A person rewrote this between the create and the decision."),
            "{item}: {body}"
        );
        assert_eq!(
            store.board.fields.state(&created),
            ("CLOSED".to_owned(), Some("NOT_PLANNED".to_owned()))
        );
        match reason {
            // Nothing of the body is written: the state is the issue's own.
            None => {
                assert_eq!(body, edited, "{item}");
                assert!(
                    !store
                        .operations_since(before)
                        .iter()
                        .any(|operation| operation.starts_with("reading")),
                    "{item}"
                );
            }
            // The reason is written against the body as it reads now: the `Status` write answers
            // with the issue whole, and the body is composed against that answer — still two
            // requests, neither of them a read of its own.
            Some(reason) => {
                assert_eq!(slot(&store.board.fields, &created)["human.reason"], reason);
                assert_eq!(
                    store.operations_since(before),
                    [
                        super::plan_copy::operation_name(graphql::UPDATE_FIELD_WHOLE),
                        // Answered with the issue's token, for the version the update reports.
                        super::plan_copy::operation_name(graphql::UPDATE_ISSUE_TOKEN),
                    ],
                    "{item}"
                );
            }
        }
    }
}

#[test]
fn a_later_cold_process_takes_the_kept_placement_and_a_changed_option_is_read_afresh() {
    let store = Store::new(Vec::new());
    let setup = super::plan_copy::operation_name(graphql::CREATION_CONTEXT);
    let created_with = |item: &str| {
        let before = store.requests();
        let answer = projected(&store.project(&request(item, &[PUBLIC_REPOSITORY])));
        assert_eq!(
            store.board.fields.status(&native(&answer)).as_deref(),
            Some("Todo"),
            "{item}"
        );
        store.operations_since(before)
    };
    // The first create reads its context beside the project issue it is filed under, in one
    // request.
    let first = created_with("item-first");
    assert_eq!(
        first.first().copied(),
        Some(super::plan_copy::CREATION_CONTEXT_UNDER_PARENT),
        "{first:?}"
    );
    assert_eq!(first.len(), 4, "{first:?}");
    // Kept in the source's own cache directory, beside nothing of anybody's work: ids under a
    // token, no title and no body.
    let kept = std::fs::read_to_string(store.sandbox.project().join("cache-human/placement.json"))
        .expect("the placement is kept in the source's cache directory");
    assert!(kept.contains("\"token\""), "{kept}");
    assert!(
        !kept.contains("item-first") && !kept.contains("Choose the next"),
        "{kept}"
    );
    // The binding keeps the written issue's ids and nothing of its work or its state.
    let journals: Vec<String> = std::fs::read_dir(&store.intents)
        .unwrap()
        .flat_map(|identity| std::fs::read_dir(identity.unwrap().path()).unwrap())
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();
    let journal: Value = serde_json::from_str(
        journals
            .iter()
            .find(|text| text.contains("\"item-first\""))
            .unwrap(),
    )
    .unwrap();
    let written = journal["phase"]["written"].to_string();
    let kept_ids = journal["phase"]["written"].as_object().unwrap();
    for id in ["issue", "item", "board"] {
        assert!(kept_ids[id].is_string(), "{written}");
    }
    for work in ["Decide on item-first", "Choose the next", "human."] {
        assert!(!written.contains(work), "{work} in {written}");
    }
    for state in [
        "title", "body", "slot", "status", "option", "closed", "reason",
    ] {
        assert!(!kept_ids.contains_key(state), "{state} in {written}");
    }
    // A second process reads the project issue it is filed under, finds the kept placement's
    // token unchanged there, and reads no board fields or repository: still four requests.
    let second = created_with("item-second");
    assert!(!second.contains(&setup), "{second:?}");
    assert_eq!(second.first().copied(), Some("reading one issue"));
    assert_eq!(second.len(), 4, "{second:?}");

    // An option given a new id moves the token: the next process reads its context afresh,
    // writes the option's new id, and keeps that context for the one after it.
    store.board.fields.remint_status_option("Todo");
    assert!(created_with("item-third").contains(&setup));
    assert!(!created_with("item-fourth").contains(&setup));
}

#[test]
fn a_request_on_standard_input_is_projected_and_a_half_landed_terminal_is_finished() {
    use std::io::Write as _;
    let store = Store::new(Vec::new());
    let open = request("item-stdin", &[PUBLIC_REPOSITORY]);
    let mut child = store
        .sandbox
        .subprocess(onetaskgraph_e2e_support::binary())
        .args(["task", "project-human", "--input", "-", "--json"])
        .env("ONETASKGRAPH_HOST", HOST)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(open.to_string().as_bytes())
        .unwrap();
    let created = native(&projected(&child.wait_with_output().unwrap()));
    assert_eq!(store.tickets("item-stdin"), std::slice::from_ref(&created));

    // A reason is recorded only for a dismissal.
    let mut completed = open.clone();
    completed["state"] = json!("completed");
    completed["reason"] = json!("Done early.");
    let before = store.requests();
    assert_ne!(store.project(&completed).status.code(), Some(0));
    assert_eq!(store.requests(), before);

    // The card moves and the close is refused: the retry reads the issue and sends only the
    // close the tracker does not hold yet.
    completed["reason"] = Value::Null;
    store.board.fields.refuse_once("updateIssue(input");
    assert_ne!(store.project(&completed).status.code(), Some(0));
    assert_eq!(store.board.fields.state(&created).0, "OPEN");
    let before = store.requests();
    projected(&store.project(&completed));
    assert_eq!(
        store.operations_since(before),
        [
            "reading one issue",
            super::plan_copy::operation_name(graphql::UPDATE_ISSUE_TOKEN)
        ]
    );
    assert_eq!(
        store.board.fields.state(&created),
        ("CLOSED".to_owned(), Some("COMPLETED".to_owned()))
    );
    assert_eq!(store.board.fields.status(&created).as_deref(), Some("Done"));
}

#[test]
fn kept_contexts_that_cannot_be_read_are_declined_and_read_afresh() {
    let store = Store::new(Vec::new());
    projected(&store.project(&request("item-kept", &[PUBLIC_REPOSITORY])));

    // A kept placement that is not one — an empty repository id — is declined: the next create
    // reads its context and keeps a sound one.
    let kept = store.sandbox.project().join("cache-human/placement.json");
    let mut placement: Value =
        serde_json::from_str(&std::fs::read_to_string(&kept).unwrap()).unwrap();
    placement["repository_id"] = json!("");
    std::fs::write(&kept, placement.to_string()).unwrap();
    let before = store.requests();
    let open = request("item-after-corruption", &[PUBLIC_REPOSITORY]);
    let created = native(&projected(&store.project(&open)));
    assert!(
        store
            .operations_since(before)
            .contains(&super::plan_copy::CREATION_CONTEXT_UNDER_PARENT)
    );

    // A written context naming another board is declined: the terminal write reads the issue
    // first, then settles it.
    let journal = std::fs::read_dir(&store.intents)
        .unwrap()
        .flat_map(|identity| std::fs::read_dir(identity.unwrap().path()).unwrap())
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
                && std::fs::read_to_string(path)
                    .unwrap()
                    .contains("\"item-after-corruption\"")
        })
        .expect("the item's journal");
    let mut held: Value =
        serde_json::from_str(&std::fs::read_to_string(&journal).unwrap()).unwrap();
    held["phase"]["written"]["number"] = json!(999);
    std::fs::write(&journal, held.to_string()).unwrap();
    let mut completed = open;
    completed["state"] = json!("completed");
    let before = store.requests();
    projected(&store.project(&completed));
    assert_eq!(
        store.operations_since(before).first().copied(),
        Some("reading one issue")
    );
    assert_eq!(
        store.board.fields.state(&created),
        ("CLOSED".to_owned(), Some("COMPLETED".to_owned()))
    );
}

#[test]
fn a_create_answered_without_its_url_reads_it_and_one_with_no_canonical_url_is_refused() {
    // The create's answer names no URL: the issue is read once for it, and the card's URL is
    // still the issue's canonical address.
    let store = Store::new(Vec::new());
    store.board.fields.omit_created_issue_urls();
    let before = store.requests();
    let answer = projected(&store.project(&request("item-unaddressed", &[PUBLIC_REPOSITORY])));
    let created = native(&answer);
    assert_eq!(
        answer["url"],
        format!(
            "https://github.com/{PUBLIC_REPOSITORY}/issues/{}",
            onetaskgraph_e2e_support::fixtures::github_number(&created)
        )
    );
    assert_eq!(
        store.operations_since(before).last().copied(),
        Some("reading one issue"),
        "the URL was read after the create"
    );

    // No address the tracker gives is canonical HTTPS: the projection is refused rather than
    // answered with a link a card cannot use, and a retry sends no second create.
    let store = Store::new(Vec::new());
    store.board.fields.serve_insecure_issue_urls();
    let open = request("item-insecure", &[PUBLIC_REPOSITORY]);
    let refused = store.project(&open);
    assert_ne!(refused.status.code(), Some(0));
    assert!(
        stderr(&refused).contains("canonical"),
        "{}",
        stderr(&refused)
    );
    assert_eq!(store.tickets("item-insecure").len(), 1);
    let before = store.requests();
    let retried = store.project(&open);
    assert_ne!(retried.status.code(), Some(0));
    assert_eq!(creates_since(&store, before), 0, "no second create");
    assert_eq!(store.tickets("item-insecure").len(), 1);
}

/// The fixture board's credential, as a plugin built outside the binary is handed it.
struct FixtureToken;

impl onetaskgraph_plugin_api::SecretResolver for FixtureToken {
    fn get(&self, _: &str) -> Option<secrecy::SecretString> {
        Some("test-token".to_owned().into())
    }
}

#[test]
fn a_primed_update_changing_the_body_without_moving_an_option_reads_the_body_first() {
    use onetaskgraph_plugin_api::{ItemWrite, MetadataKey, SourceName, SourcePlugin as _, Task};
    // One process writes the issue and keeps its ids; a person then edits the issue; a later
    // process primes those ids and sends an update that changes the body's metadata and no
    // status. Nothing moves an option, so the body is read before it is composed.
    let store = Store::new(Vec::new());
    let name = SourceName::new("human").unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let task: Task = serde_json::from_value(json!({
        "id": "item-primed", "title": "Decide on item-primed",
        "content": "Choose the next public example.", "status": {"category": "todo", "name": "Todo"},
        "priority": "high", "labels": [], "project": PROJECT, "url": null,
        "created_at": null, "updated_at": null, "metadata": {"human.item_id": "item-primed"},
        "repositories": [format!("github.com/{PUBLIC_REPOSITORY}")]}))
    .unwrap();
    let writer = onetaskgraph_github_projects::Plugin
        .build(&name, &store.board.config, &FixtureToken)
        .unwrap();
    let id = runtime
        .block_on(writer.write_task(&ItemWrite {
            target: None,
            item: task.clone(),
            depends_on: Vec::new(),
        }))
        .unwrap();
    let kept = writer
        .written_context(&id)
        .expect("ids of the issue written");
    let body = store.board.fields.body(&id.0);
    let (_, slotted) = body
        .as_str()
        .unwrap()
        .split_once("<!-- onetaskgraph.metadata")
        .unwrap();
    store.board.fields.edit_body(
        &id.0,
        &format!("A person rewrote this.\n\n<!-- onetaskgraph.metadata{slotted}"),
    );

    let later = onetaskgraph_github_projects::Plugin
        .build(&name, &store.board.config, &FixtureToken)
        .unwrap();
    let mut primed = task;
    primed.id = id.clone();
    assert!(later.prime_written(&id, &kept, &primed));
    let before = store.requests();
    let mut update = onetaskgraph_plugin_api::TaskUpdate::default();
    update.metadata_set.insert(
        MetadataKey::new("human.reason".to_owned()).unwrap(),
        json!("Superseded."),
    );
    runtime
        .block_on(later.update_task(&id, &update))
        .unwrap()
        .expect("the issue is held");
    assert_eq!(
        store.operations_since(before),
        [
            "reading one issue",
            super::plan_copy::operation_name(graphql::UPDATE_ISSUE_TOKEN)
        ]
    );
    let body = store.board.fields.body(&id.0);
    assert!(
        body.as_str().unwrap().starts_with("A person rewrote this."),
        "{body}"
    );
    assert_eq!(
        slot(&store.board.fields, &id.0)["human.reason"],
        "Superseded."
    );
    assert_eq!(
        slot(&store.board.fields, &id.0)["human.item_id"],
        "item-primed"
    );
}

#[test]
fn without_a_named_host_the_machines_own_name_is_the_authority_and_text_names_the_card() {
    // The host the `hostname` command names is the one a configuration declares.
    let output = std::process::Command::new("hostname").output().unwrap();
    let machine = String::from_utf8(output.stdout).unwrap().trim().to_owned();
    let store = Store::new(Vec::new());
    let configured = std::fs::read_to_string(store.sandbox.project().join("onetaskgraph.yaml"))
        .unwrap()
        .replace(HOST, &machine);
    store.sandbox.project_document(&configured);
    let path = store.request_file(&request("item-machine", &[PUBLIC_REPOSITORY]));
    let answered = store
        .sandbox
        .command()
        .args(["task", "project-human", "--input"])
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(answered.status.code(), Some(0), "{}", stderr(&answered));
    // Without --json, one line: the task and the URL a card links to.
    let created = store.tickets("item-machine");
    assert_eq!(created.len(), 1);
    assert_eq!(
        stdout(&answered).trim(),
        format!(
            "human:{} https://github.com/{PUBLIC_REPOSITORY}/issues/{}",
            created[0],
            onetaskgraph_e2e_support::fixtures::github_number(&created[0])
        )
    );

    // Named otherwise, the host is another one, and is refused.
    let refused = store
        .sandbox
        .command()
        .args(["task", "project-human", "--input"])
        .arg(&path)
        .env("ONETASKGRAPH_HOST", "not-this-machine")
        .output()
        .unwrap();
    assert_ne!(refused.status.code(), Some(0));
    assert!(
        stderr(&refused).contains("not-this-machine"),
        "{}",
        stderr(&refused)
    );
}

#[test]
fn a_primed_record_stays_unread_through_a_bodiless_update_and_a_failed_read() {
    use onetaskgraph_plugin_api::{
        ItemWrite, MetadataKey, SourceName, SourcePlugin as _, Status, StatusCategory, Task,
        TaskUpdate,
    };
    let store = Store::new(Vec::new());
    let name = SourceName::new("human").unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let task: Task = serde_json::from_value(json!({
        "id": "item-sequence", "title": "Decide on item-sequence",
        "content": "Choose the next public example.", "status": {"category": "todo", "name": "Todo"},
        "priority": "high", "labels": [], "project": PROJECT, "url": null,
        "created_at": null, "updated_at": null, "metadata": {"human.item_id": "item-sequence"},
        "repositories": [format!("github.com/{PUBLIC_REPOSITORY}")]}))
    .unwrap();
    let writer = onetaskgraph_github_projects::Plugin
        .build(&name, &store.board.config, &FixtureToken)
        .unwrap();
    let id = runtime
        .block_on(writer.write_task(&ItemWrite {
            target: None,
            item: task.clone(),
            depends_on: Vec::new(),
        }))
        .unwrap();
    let kept = writer.written_context(&id).unwrap();
    let body = store.board.fields.body(&id.0);
    let (_, slotted) = body
        .as_str()
        .unwrap()
        .split_once("<!-- onetaskgraph.metadata")
        .unwrap();
    let edited = format!("A person rewrote this.\n\n<!-- onetaskgraph.metadata{slotted}");
    store.board.fields.edit_body(&id.0, &edited);

    let later = onetaskgraph_github_projects::Plugin
        .build(&name, &store.board.config, &FixtureToken)
        .unwrap();
    let mut primed = task;
    primed.id = id.clone();
    assert!(later.prime_written(&id, &kept, &primed));
    // A status update writes no body, and leaves the body as the person left it.
    let closing = TaskUpdate {
        status: Some(Status {
            category: StatusCategory::Cancelled,
            name: "cancelled".to_owned(),
        }),
        ..TaskUpdate::default()
    };
    runtime
        .block_on(later.update_task(&id, &closing))
        .unwrap()
        .unwrap();
    assert_eq!(store.board.fields.body(&id.0), json!(edited));

    // The next update changes the body: its read of the issue is refused, so it writes nothing;
    // retried, the same update reads the body first and keeps the person's edit.
    let mut reason = TaskUpdate::default();
    reason.metadata_set.insert(
        MetadataKey::new("human.reason".to_owned()).unwrap(),
        json!("Superseded."),
    );
    let reads = |from: usize| {
        store
            .operations_since(from)
            .iter()
            .filter(|operation| operation.starts_with("reading"))
            .count()
    };
    let before = store.requests();
    store.board.fields.refuse_once("query($id:ID!");
    assert!(runtime.block_on(later.update_task(&id, &reason)).is_err());
    assert_eq!(store.board.fields.body(&id.0), json!(edited));
    runtime
        .block_on(later.update_task(&id, &reason))
        .unwrap()
        .unwrap();
    assert!(reads(before) >= 1, "{:?}", store.operations_since(before));
    let body = store.board.fields.body(&id.0);
    assert!(
        body.as_str().unwrap().starts_with("A person rewrote this."),
        "{body}"
    );
    assert_eq!(
        slot(&store.board.fields, &id.0)["human.reason"],
        "Superseded."
    );
}

#[test]
fn a_status_write_answered_without_the_body_is_refused_and_the_retry_writes_the_reason() {
    let store = Store::new(Vec::new());
    let open = request("item-bodiless", &[PUBLIC_REPOSITORY]);
    let created = native(&projected(&store.project(&open)));
    let body = store.board.fields.body(&created);
    let mut dismissed = open;
    dismissed["state"] = json!("dismissed");
    dismissed["reason"] = json!("Superseded by another example.");
    // The `Status` write that should answer with the body answers without it: no body is
    // composed from anything else, and nothing of the body is written.
    store.board.fields.omit_from_writes(&["body"]);
    let refused = store.project(&dismissed);
    assert_ne!(refused.status.code(), Some(0));
    assert!(
        stderr(&refused).contains("no issue body"),
        "{}",
        stderr(&refused)
    );
    assert_eq!(store.board.fields.body(&created), body);
    // Answered whole again, the retry reads the issue and records the reason against it.
    store.board.fields.omit_from_writes(&[]);
    projected(&store.project(&dismissed));
    assert_eq!(
        slot(&store.board.fields, &created)["human.reason"],
        "Superseded by another example."
    );
    assert_eq!(
        store.board.fields.state(&created),
        ("CLOSED".to_owned(), Some("NOT_PLANNED".to_owned()))
    );
}

#[test]
fn a_relative_intent_directory_is_refused_when_the_configuration_is_read() {
    let store = Store::new(Vec::new());
    let configured = std::fs::read_to_string(store.sandbox.project().join("onetaskgraph.yaml"))
        .unwrap()
        .replace(
            &serde_json::to_string(&store.intents).unwrap(),
            "\"relative/intents\"",
        );
    assert!(configured.contains("relative/intents"), "{configured}");
    store.sandbox.project_document(&configured);
    let refused = store.project(&request("item-relative", &[PUBLIC_REPOSITORY]));
    assert_ne!(refused.status.code(), Some(0));
    let failure: Value = serde_json::from_str(&stdout(&refused)).unwrap();
    assert_eq!(failure["failure"]["kind"], "config-setting", "{failure}");
    assert!(
        stderr(&refused).contains("task_projection.directory")
            && stderr(&refused).contains("not an absolute directory"),
        "{}",
        stderr(&refused)
    );
    assert_eq!(store.requests(), 0, "nothing was sent");
}

#[test]
fn a_projection_with_no_project_a_source_with_no_remote_and_a_deleted_ticket_are_refused() {
    let store = Store::new(Vec::new());
    let folder = store.sandbox.subdirectory("notes");
    // A destination configuring no project takes no planless item.
    store.sandbox.project_document(&document(&json!({"human": {
        "plugin": "github-projects", "config": store.board.config,
        "cache": {"dir": store.sandbox.subdirectory("cache-human")},
        "task_projection": {"host": HOST, "directory": store.intents}}})));
    let refused = store.project(&request("item-unfiled", &[PUBLIC_REPOSITORY]));
    assert_ne!(refused.status.code(), Some(0));
    assert!(
        stderr(&refused).contains("configures none"),
        "{}",
        stderr(&refused)
    );
    assert_eq!(store.requests(), 0);

    // A source with no remote tracker has no stable identity to key its intents by.
    store.configure(
        json!({"notes": {"plugin": "local-md", "config": {"root": folder},
        "task_projection": {"host": HOST, "directory": store.intents, "project": "P-1"}}}),
    );
    let mut local = request("item-local", &[]);
    local["source"] = json!("notes");
    let refused = store.project(&local);
    assert_ne!(refused.status.code(), Some(0));
    assert!(
        stderr(&refused).contains("names no remote tracker"),
        "{}",
        stderr(&refused)
    );

    // A bound ticket deleted on the tracker is never replaced: the terminal projection is
    // refused, and no second create is sent.
    let open = request("item-deleted", &[PUBLIC_REPOSITORY]);
    let created = native(&projected(&store.project(&open)));
    store.board.fields.delete_issue(&created);
    // GitHub answers a write naming the deleted issue's board item as a node that no longer
    // resolves.
    store
        .board
        .fields
        .refuse_as_stale_once("updateProjectV2ItemFieldValue");
    let mut completed = open;
    completed["state"] = json!("completed");
    let before = store.requests();
    let refused = store.project(&completed);
    assert_ne!(refused.status.code(), Some(0), "{}", stdout(&refused));
    assert_eq!(creates_since(&store, before), 0, "no replacement create");
    assert!(store.tickets("item-deleted").is_empty());
    assert!(
        stderr(&refused).contains("Could not resolve"),
        "{}",
        stderr(&refused)
    );
    // Retried, the terminal intent reads the ticket, finds none, and refuses — still creating
    // nothing in its place.
    let before = store.requests();
    let refused = store.project(&completed);
    assert_ne!(refused.status.code(), Some(0), "{}", stdout(&refused));
    assert!(
        stderr(&refused).contains("no longer in the tracker"),
        "{}",
        stderr(&refused)
    );
    assert_eq!(creates_since(&store, before), 0, "no replacement create");
    assert!(store.tickets("item-deleted").is_empty());
}

#[test]
fn with_the_cache_on_kept_contexts_cross_processes_through_the_cached_source() {
    let store = Store::new(Vec::new());
    let cache = store.sandbox.subdirectory("cache-human");
    store.sandbox.project_document(&document(&json!({"human": {
        "plugin": "github-projects", "config": store.board.config,
        "cache": {"enabled": true, "dir": cache},
        "task_projection": {"host": HOST, "directory": store.intents, "project": PROJECT}}})));
    let setup = super::plan_copy::operation_name(graphql::CREATION_CONTEXT);
    projected(&store.project(&request("item-cached-first", &[PUBLIC_REPOSITORY])));
    // A later process, its source behind the store's cache, takes the kept placement…
    let open = request("item-cached", &[PUBLIC_REPOSITORY]);
    let before = store.requests();
    let created = native(&projected(&store.project(&open)));
    let sent = store.operations_since(before);
    assert!(!sent.contains(&setup), "{sent:?}");
    assert!(
        !sent.contains(&super::plan_copy::CREATION_CONTEXT_UNDER_PARENT),
        "{sent:?}"
    );
    // …and a later one still settles the ticket by the ids it kept, reading nothing first.
    let mut completed = open;
    completed["state"] = json!("completed");
    let before = store.requests();
    projected(&store.project(&completed));
    assert!(
        !store
            .operations_since(before)
            .iter()
            .any(|operation| operation.starts_with("reading")),
        "{:?}",
        store.operations_since(before)
    );
    assert_eq!(
        store.board.fields.state(&created),
        ("CLOSED".to_owned(), Some("COMPLETED".to_owned()))
    );
}

#[test]
fn an_unreadable_request_and_an_unknown_host_are_refused_before_any_source() {
    let store = Store::new(Vec::new());
    let failure = |output: &std::process::Output| -> Value {
        assert_ne!(output.status.code(), Some(0));
        serde_json::from_str(&stdout(output)).unwrap()
    };

    // A request file that is not there.
    let missing = store
        .sandbox
        .command()
        .args([
            "task",
            "project-human",
            "--input",
            "no-such-request.json",
            "--json",
        ])
        .env("ONETASKGRAPH_HOST", HOST)
        .output()
        .unwrap();
    assert_eq!(failure(&missing)["failure"]["kind"], "projection-input");
    assert!(
        stderr(&missing).contains("no-such-request.json"),
        "{}",
        stderr(&missing)
    );

    // Standard input that cannot be read: a directory in its place.
    #[cfg(unix)]
    {
        let unreadable = store
            .sandbox
            .subprocess(onetaskgraph_e2e_support::binary())
            .args(["task", "project-human", "--input", "-", "--json"])
            .env("ONETASKGRAPH_HOST", HOST)
            .stdin(std::fs::File::open(store.sandbox.project()).unwrap())
            .output()
            .unwrap();
        assert_eq!(failure(&unreadable)["failure"]["kind"], "projection-input");
        assert!(
            stderr(&unreadable).contains("standard input"),
            "{}",
            stderr(&unreadable)
        );
    }

    // A host no source's task_projection names, refused from the configuration alone.
    let path = store.request_file(&request("item-unknown-host", &[PUBLIC_REPOSITORY]));
    let unknown = store
        .sandbox
        .command()
        .args(["task", "project-human", "--input"])
        .arg(&path)
        .arg("--json")
        .env("ONETASKGRAPH_HOST", "no-source-names-this-host")
        .output()
        .unwrap();
    assert_eq!(failure(&unknown)["failure"]["kind"], "projection-host");
    assert!(
        stderr(&unknown).contains("no-source-names-this-host"),
        "{}",
        stderr(&unknown)
    );

    // No host named, and — where the platform finds none without a PATH — no `hostname`
    // command to ask; either way no source names the host this process ends up with.
    let path = store.request_file(&request("item-hostless", &[PUBLIC_REPOSITORY]));
    let hostless = store
        .sandbox
        .command()
        .args(["task", "project-human", "--input"])
        .arg(&path)
        .arg("--json")
        .env("PATH", store.sandbox.subdirectory("empty-path"))
        .output()
        .unwrap();
    assert_eq!(failure(&hostless)["failure"]["kind"], "projection-host");
    assert!(
        stderr(&hostless).contains("ONETASKGRAPH_HOST"),
        "{}",
        stderr(&hostless)
    );
    assert_eq!(store.requests(), 0, "nothing was sent");
}

#[test]
fn a_human_task_carrying_a_declared_term_is_projected_and_dismissed_with_it_replaced() {
    let store = Store::new(Vec::new());
    // A public board under the released onevcs's sanitise command, replacing an invented term.
    let mut home = onetaskgraph_e2e_support::onevcs::OnevcsHome::new(&store.sandbox);
    home.private("hiddenco", "quietharbor")
        .public("synthco", "public-widgets");
    let mut document: Value = serde_json::from_str(
        &std::fs::read_to_string(store.sandbox.project().join("onetaskgraph.yaml")).unwrap(),
    )
    .unwrap();
    document["sources"]["human"]["visibility"] = json!("public");
    document["write_policy"] =
        home.sanitizing_write_policy(json!([{"term": "quietharbor", "with": "harbor-x"}]));
    store.sandbox.project_document(&document.to_string());
    let project = |request: &Value| {
        let path = store.sandbox.project().join("request-term.json");
        std::fs::write(&path, request.to_string()).unwrap();
        store
            .sandbox
            .command()
            .args(["task", "project-human", "--input"])
            .arg(&path)
            .arg("--json")
            .env("ONETASKGRAPH_HOST", HOST)
            .env("ONEVCS_HOME", home.path())
            .output()
            .unwrap()
    };
    let mut open = request("item-term", &[PUBLIC_REPOSITORY]);
    open["title"] = json!("Decide on the quietharbor port");
    open["body"] = json!("Choose how quietharbor's retry lands.");
    let created = native(&projected(&project(&open)));
    let issue = store
        .board
        .fields
        .issues()
        .into_iter()
        .find(|issue| issue["id"] == json!(created))
        .expect("the ticket");
    assert_eq!(
        issue["title"],
        json!("Decide on the harbor-x port"),
        "{issue}"
    );
    let body = store.board.fields.body(&created);
    assert!(
        body.as_str()
            .is_some_and(|body| body.contains("Choose how harbor-x's retry lands.")
                && !body.contains("quietharbor")),
        "{body}"
    );

    let mut dismissed = open.clone();
    dismissed["state"] = json!("dismissed");
    dismissed["reason"] = json!("Superseded by the quietharbor rewrite.");
    projected(&project(&dismissed));
    let held = slot(&store.board.fields, &created);
    assert_eq!(
        held["human.reason"],
        json!("Superseded by the harbor-x rewrite."),
        "{held}"
    );
}

/// The phase of the intent journal this store keeps for `item_id`: `ready`, `creating` or
/// `bound`, with the binding when it is bound.
fn journal(store: &Store, item_id: &str) -> Value {
    let needle = format!("\"item_id\":\"{item_id}\"");
    let text = std::fs::read_dir(&store.intents)
        .unwrap()
        .flat_map(|identity| std::fs::read_dir(identity.unwrap().path()).unwrap())
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .map(|path| std::fs::read_to_string(path).unwrap())
        .find(|text| text.contains(&needle))
        .expect("the item's journal");
    serde_json::from_str::<Value>(&text).unwrap()["phase"].clone()
}

/// The operations a new task's create sends, in order, from its first read to its field write.
fn created_in_four() -> [&'static str; 4] {
    [
        super::plan_copy::CREATION_CONTEXT_UNDER_PARENT,
        super::plan_copy::operation_name(graphql::CREATE_ISSUE),
        super::plan_copy::operation_name(graphql::CREATED_BOARD_ITEMS),
        super::plan_copy::operation_name(graphql::WRITE_FIELD_VALUES),
    ]
}

/// The board-field write a create holds back and its retry sends, which the loopback refuses.
const FIELD_WRITE: &str = "updateProjectV2ItemFieldValue(";

/// An issue deletion, alone or one of several.
const ISSUE_DELETE: &str = "deleteIssue(";

#[test]
fn a_new_task_is_created_on_the_board_under_its_project_in_four_requests_and_bound_after_its_fields()
 {
    let store = Store::new(Vec::new());
    let open = request("item-four", &[PUBLIC_REPOSITORY]);
    let before = store.requests();
    let answer = projected(&store.project(&open));
    let created = native(&answer);
    // The board's fields, the repository's ids and the project issue in one read; the create
    // naming the board and the project; the board item GitHub filed; its field values. Nothing
    // adds it to the board or files it under its project afterwards.
    assert_eq!(store.operations_since(before), created_in_four());
    let served = store.board.fields.served()[before..].to_vec();
    let input = &served[1].1["input"];
    assert_eq!(input["projectV2Ids"], json!(["PVT-board"]), "{input}");
    assert_eq!(input["parentIssueId"], PROJECT, "{input}");
    assert_eq!(store.tickets("item-four"), std::slice::from_ref(&created));
    assert_eq!(store.board.fields.status(&created).as_deref(), Some("Todo"));
    assert_eq!(
        store.board.fields.priority(&created).as_deref(),
        Some("High")
    );
    assert_eq!(journal(&store, "item-four")["kind"], "bound");

    // The field write lands and its answer never reaches the process: nothing was bound, so the
    // tracker is bound only once that write was accepted.
    let lost = request("item-four-lost", &[PUBLIC_REPOSITORY]);
    store.project_killed(&lost, carrying(graphql::WRITE_FIELD_VALUES));
    assert_eq!(store.tickets("item-four-lost").len(), 1);
    assert_eq!(journal(&store, "item-four-lost")["kind"], "creating");
}

#[test]
fn a_new_task_naming_three_repositories_is_created_in_its_projects_repository_in_four_requests() {
    // A project issue in another repository of the same owner than the one the source creates
    // in: where a task naming several repositories lands is its project's repository, whichever.
    let elsewhere = "synthco/human-desk";
    let store = Store::new(vec![project_item("PROJECT-2", elsewhere)]);
    // The project's repository named second, so neither the first nor the last named decides it.
    let named = [
        "synthco/alpha-tools",
        PUBLIC_REPOSITORY,
        "synthco/omega-site",
    ];
    let open = request("item-three", &named);
    let before = store.requests();
    let answer = projected(&store.project(&open));
    let created = native(&answer);
    // The board's fields, the configured repository's ids and the project issue in one read;
    // the create naming the board and the project; the board item; its field values.
    assert_eq!(store.operations_since(before), created_in_four());
    let served = store.board.fields.served()[before..].to_vec();
    let input = &served[1].1["input"];
    assert_eq!(input["projectV2Ids"], json!(["PVT-board"]), "{input}");
    assert_eq!(input["parentIssueId"], PROJECT, "{input}");
    // Filed where the store files a task naming several repositories: its project issue's.
    assert_eq!(
        store.board.fields.repository_of(&created).as_deref(),
        Some(PUBLIC_REPOSITORY)
    );
    assert_eq!(store.tickets("item-three"), std::slice::from_ref(&created));
    assert_eq!(store.board.fields.status(&created).as_deref(), Some("Todo"));
    assert_eq!(
        store.board.fields.priority(&created).as_deref(),
        Some("High")
    );
    assert_eq!(journal(&store, "item-three")["kind"], "bound");

    // Under a project whose issue is in another repository, the configured one read beside it
    // is not where the issue goes: that repository is read for itself, and the issue lands in
    // it — as many requests as reading the project and then the create's context. A store of
    // its own, so no placement the first create kept is taken.
    let store = Store::new(vec![project_item("PROJECT-2", elsewhere)]);
    let mut open = request("item-three-elsewhere", &named);
    open["project"] = json!("human:PROJECT-2");
    let before = store.requests();
    let answer = projected(&store.project(&open));
    let created = native(&answer);
    let mut sent = created_in_four().to_vec();
    sent.insert(1, super::plan_copy::operation_name(graphql::REPOSITORY));
    assert_eq!(store.operations_since(before), sent);
    let served = store.board.fields.served()[before..].to_vec();
    assert_eq!(served[2].1["input"]["parentIssueId"], "PROJECT-2");
    assert_eq!(
        store.board.fields.repository_of(&created).as_deref(),
        Some(elsewhere)
    );
    assert_eq!(store.board.fields.status(&created).as_deref(), Some("Todo"));
}

#[test]
fn a_refused_field_write_whose_issue_was_taken_back_lets_the_next_projection_create_it_once() {
    let store = Store::new(Vec::new());
    let open = request("item-taken-back", &[PUBLIC_REPOSITORY]);
    store.board.fields.refuse_once(FIELD_WRITE);
    let before = store.requests();
    let refused = store.project(&open);
    assert_ne!(refused.status.code(), Some(0));
    // The four requests of a create, the last refused; the issue taken back; and a read saying
    // it is gone, which is what releases the intent.
    let mut taken_back = created_in_four().to_vec();
    taken_back.extend([
        super::plan_copy::operation_name(graphql::DELETE_ISSUES),
        super::plan_copy::operation_name(graphql::ISSUE),
    ]);
    assert_eq!(store.operations_since(before), taken_back);
    assert!(
        stderr(&refused).contains(FIELD_WRITE),
        "{}",
        stderr(&refused)
    );
    // The issue it created is gone, nothing is bound, and the intent is released.
    assert!(store.tickets("item-taken-back").is_empty());
    assert_eq!(journal(&store, "item-taken-back")["kind"], "ready");

    let before = store.requests();
    let answer = projected(&store.project(&open));
    let created = native(&answer);
    assert_eq!(creates_since(&store, before), 1);
    assert_eq!(store.operations_since(before), created_in_four());
    assert_eq!(
        store.tickets("item-taken-back"),
        std::slice::from_ref(&created)
    );
    assert_eq!(
        journal(&store, "item-taken-back")["binding"]["task"],
        answer["task"]
    );
}

#[test]
fn a_refused_field_write_whose_issue_was_not_taken_back_is_completed_never_created_again() {
    let store = Store::new(Vec::new());
    let open = request("item-kept", &[PUBLIC_REPOSITORY]);
    // The finish's field write is refused, and so is every deletion of what it created.
    store.board.fields.refuse_once(FIELD_WRITE);
    store.board.fields.refuse_once(ISSUE_DELETE);
    store.board.fields.refuse_once(ISSUE_DELETE);
    let refused = store.project(&open);
    assert_ne!(refused.status.code(), Some(0));
    let tickets = store.tickets("item-kept");
    assert_eq!(tickets.len(), 1, "the issue the board would not delete");
    assert_eq!(store.board.fields.priority(&tickets[0]), None);
    assert_eq!(store.board.fields.origin(&tickets[0]), json!(""));
    assert_eq!(journal(&store, "item-kept")["kind"], "creating");

    // Field writes still refused: the issue is not created again, and nothing is bound.
    store.board.fields.refuse_once(FIELD_WRITE);
    let before = store.requests();
    let refused = store.project(&open);
    assert_ne!(refused.status.code(), Some(0));
    assert_eq!(creates_since(&store, before), 0);
    assert_eq!(store.tickets("item-kept"), tickets);
    assert_eq!(journal(&store, "item-kept")["kind"], "creating");

    // Accepted now: the one issue's board fields are written, and only then is it bound.
    let before = store.requests();
    let answer = projected(&store.project(&open));
    let sent = store.operations_since(before);
    assert_eq!(creates_since(&store, before), 0, "{sent:?}");
    // Its origin was one of the field values never written, so the origin lookup finds nothing
    // and the payload digest its body carries finds it; its fields are written, the binding
    // after them.
    assert_eq!(
        sent,
        [
            super::plan_copy::operation_name(graphql::ORIGIN_LOOKUP),
            super::plan_copy::operation_name(graphql::SEARCH_ISSUES),
            super::plan_copy::operation_name(graphql::BOARD_FIELDS),
            super::plan_copy::operation_name(graphql::UPDATE_FIELDS),
            super::plan_copy::operation_name(graphql::ISSUE_DEPENDENCIES),
        ]
    );
    assert_eq!(native(&answer), tickets[0]);
    assert_eq!(store.tickets("item-kept"), tickets);
    assert_eq!(
        store.board.fields.priority(&tickets[0]).as_deref(),
        Some("High")
    );
    assert_eq!(
        store.board.fields.status(&tickets[0]).as_deref(),
        Some("Todo")
    );
    assert_eq!(
        store.board.fields.origin(&tickets[0]),
        slot(&store.board.fields, &tickets[0])["onetaskgraph.origin"]
    );
    assert_eq!(
        journal(&store, "item-kept")["binding"]["task"],
        answer["task"]
    );
}

#[test]
fn a_bound_task_settles_with_the_requests_it_always_settled_with() {
    let store = Store::new(Vec::new());
    let token = super::plan_copy::operation_name(graphql::UPDATE_FIELD_TOKEN);
    let whole = super::plan_copy::operation_name(graphql::UPDATE_FIELD_WHOLE);
    let issue = super::plan_copy::operation_name(graphql::UPDATE_ISSUE_TOKEN);
    for (n, state, reason, sends) in [
        (1, "completed", None, [token, issue]),
        (2, "dismissed", None, [token, issue]),
        (3, "dismissed", Some("Superseded."), [whole, issue]),
    ] {
        let open = request(&format!("item-settled-{n}"), &[PUBLIC_REPOSITORY]);
        let answer = projected(&store.project(&open));
        // A bound retry asks the board nothing.
        let before = store.requests();
        assert_eq!(projected(&store.project(&open)), answer);
        assert_eq!(store.requests(), before);
        let mut terminal = open;
        terminal["state"] = json!(state);
        terminal["reason"] = json!(reason);
        let before = store.requests();
        assert_eq!(projected(&store.project(&terminal)), answer);
        assert_eq!(store.operations_since(before), sends, "{state} {reason:?}");
        assert_eq!(store.board.fields.state(&native(&answer)).0, "CLOSED");
    }
}

#[test]
fn a_project_the_board_does_not_hold_or_holds_as_a_draft_is_refused_creating_nothing() {
    let mut draft = project_item("DRAFT-PROJECT", PUBLIC_REPOSITORY);
    draft["type"] = json!("DraftIssue");
    let store = Store::new(vec![draft]);
    for (item, project, refusal) in [
        (
            "item-nowhere",
            "human:PROJECT-GONE",
            "was not found on the board",
        ),
        ("item-drafted", "human:DRAFT-PROJECT", "is a draft"),
    ] {
        let mut open = request(item, &[PUBLIC_REPOSITORY]);
        open["project"] = json!(project);
        let before = store.requests();
        let refused = store.project(&open);
        assert_ne!(refused.status.code(), Some(0), "{item}");
        assert!(
            stderr(&refused).contains(refusal),
            "{item}: {}",
            stderr(&refused)
        );
        let sent = store.operations_since(before);
        // The project is read beside the create's context, and nothing is created under it.
        assert_eq!(
            sent.first().copied(),
            Some(super::plan_copy::CREATION_CONTEXT_UNDER_PARENT),
            "{item}: {sent:?}"
        );
        assert_eq!(creates_since(&store, before), 0, "{item}: {sent:?}");
        assert!(store.tickets(item).is_empty(), "{item}");
    }
}
