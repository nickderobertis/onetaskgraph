//! A public copy screens a private GitHub board by asking it only about what the copied text
//! names.
//!
//! A task in a private folder of Markdown is copied into a public one while the fixture board is
//! declared private. Every journey drives the binary against the loopback board and asserts on
//! what landed and on what the board was sent: a body naming none of its items sends nothing, and
//! one naming an item by its URL or its qualified id sends the board's reads by reference or by
//! id, never a page of the board.

use std::path::PathBuf;
use std::process::Output;

use onetaskgraph_github_projects::graphql;
use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{GitHubBoardFields, document, github_projects_with_board};

/// A private folder `drafts`, the fixture board `board` declared private, with GitHub's own
/// issue URLs, and a public folder `public`, under a write policy passing everything.
struct Setup {
    sandbox: Sandbox,
    board: GitHubBoardFields,
    drafts: PathBuf,
    public: PathBuf,
}

impl Setup {
    fn new() -> Self {
        Self::configured_with(json!({}), json!({}))
    }

    /// [`Setup::new`], with the board's configuration naming `origin` as its `web_origin`.
    fn with_web_origin(origin: &str) -> Self {
        Self::configured_with(json!({"web_origin": origin}), json!({}))
    }

    /// [`Setup::new`], with `settings` set in the board's own configuration and `extra` on the
    /// board source beside its plugin and configuration.
    fn configured_with(settings: Value, extra: Value) -> Self {
        let sandbox = Sandbox::new();
        let (mut config, board) = github_projects_with_board(&sandbox);
        if let Value::Object(settings) = settings {
            for (key, value) in settings {
                config[key] = value;
            }
        }
        board.use_canonical_issue_urls();
        let drafts = sandbox.subdirectory("drafts");
        let public = sandbox.subdirectory("public");
        for folder in [&drafts, &public] {
            std::fs::create_dir_all(folder.join("tasks")).expect("a folder");
        }
        let mut configured: Value = serde_json::from_str(&document(&json!({
            "drafts": {"plugin": "local-md", "config": {"root": drafts}, "visibility": "private"},
            "board": board_source(config, extra),
            "public": {"plugin": "local-md", "config": {"root": public}},
        })))
        .expect("a configuration document");
        configured["write_policy"] = json!({
            "check_command": ["python3", "-c",
                "import sys; sys.stdin.read(); print('{\"verdict\": \"pass\"}')"],
            "visibility_command": ["python3", "-c",
                "import sys; sys.stdin.read(); print('{\"visibility\": \"private\"}')"],
        });
        sandbox.project_document(&configured.to_string());
        Self {
            sandbox,
            board,
            drafts,
            public,
        }
    }

    /// One of the board's issues: its native id and its URL.
    fn an_issue(&self) -> (String, String) {
        self.an_issue_at("https://github.com/")
    }

    /// One of the board's issues whose URL begins `prefix`: its native id and its URL.
    fn an_issue_at(&self, prefix: &str) -> (String, String) {
        let output = self.run(&["task", "list", "--source", "board", "--json"]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let listed: Value = serde_json::from_str(&stdout(&output)).expect("JSON");
        let issue = listed["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|entry| &entry["item"])
            .find(|item| {
                item["url"]
                    .as_str()
                    .is_some_and(|url| url.starts_with(prefix))
            })
            .unwrap_or_else(|| panic!("an issue at its GitHub URL: {listed}"));
        let id = issue["id"].as_str().expect("an id");
        (
            id.strip_prefix("board:").unwrap_or(id).to_owned(),
            issue["url"].as_str().expect("a URL").to_owned(),
        )
    }

    fn draft(&self, id: &str, front: &str, body: &str) {
        std::fs::write(
            self.drafts.join("tasks").join(format!("{id}.md")),
            format!("---\n{front}\nstatus: todo\n---\n{body}\n"),
        )
        .expect("a record");
    }

    fn run(&self, arguments: &[&str]) -> Output {
        self.sandbox
            .command()
            .args(arguments)
            .assert()
            .get_output()
            .clone()
    }

    /// `task copy drafts:<id> --to public --json`, and the documents the board was sent.
    fn copy(&self, id: &str) -> (Output, Vec<String>) {
        let mark = self.board.served_count();
        let output = self.run(&[
            "task",
            "copy",
            &format!("drafts:{id}"),
            "--to",
            "public",
            "--json",
        ]);
        let served = self
            .board
            .served_since(mark)
            .into_iter()
            .map(|(document, _)| document)
            .collect();
        (output, served)
    }

    /// [`Setup::copy`], which must succeed: the public copy's content and the documents sent.
    fn copied(&self, id: &str) -> (String, Vec<String>) {
        let (output, served) = self.copy(id);
        assert_eq!(
            output.status.code(),
            Some(0),
            "copying drafts:{id}\n{}{}",
            stdout(&output),
            stderr(&output)
        );
        let report: Value = serde_json::from_str(&stdout(&output)).expect("JSON");
        let destination = report["items"][0]["destination"]
            .as_str()
            .unwrap_or_else(|| panic!("a destination: {report}"))
            .to_owned();
        let shown = self.run(&["task", "show", &destination, "--json"]);
        let shown: Value = serde_json::from_str(&stdout(&shown)).expect("JSON");
        let content = shown["items"][0]["item"]["content"]
            .as_str()
            .unwrap_or_else(|| panic!("a content: {shown}"))
            .to_owned();
        (content, served)
    }

    /// [`Setup::copy`], which must be refused naming `field` and not `address`, writing nothing.
    fn refused(&self, id: &str, field: &str, address: &str) {
        let before = self.public_files();
        let (output, served) = self.copy(id);
        assert_eq!(
            output.status.code(),
            Some(1),
            "copying drafts:{id} was expected to be refused\n{}{}",
            stdout(&output),
            stderr(&output)
        );
        let failure: Value = serde_json::from_str(&stdout(&output)).expect("a failure document");
        assert_eq!(
            failure["failure"]["kind"], "boundary-refused",
            "drafts:{id}: {failure}"
        );
        let said = stderr(&output);
        assert!(
            said.contains(field) && said.contains("names a private record"),
            "drafts:{id} is refused naming {field}: {said}"
        );
        assert!(
            !said.contains(address),
            "the refusal names the field, never the address: {said}"
        );
        only_lookups(&served, &format!("refusing drafts:{id}"));
        assert_eq!(
            self.public_files(),
            before,
            "drafts:{id}: nothing is written"
        );
    }

    fn public_files(&self) -> Vec<String> {
        let mut files: Vec<String> = std::fs::read_dir(self.public.join("tasks"))
            .expect("the public folder")
            .map(|entry| {
                let entry = entry.expect("an entry");
                let text = std::fs::read_to_string(entry.path()).expect("a record");
                format!("{}\n{text}", entry.file_name().to_string_lossy())
            })
            .collect();
        files.sort();
        files
    }
}

/// The private board's source: the fixture board's `config`, and `extra` beside it.
fn board_source(config: Value, extra: Value) -> Value {
    let mut source =
        json!({"plugin": "github-projects", "config": config, "visibility": "private"});
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            source[key] = value;
        }
    }
    source
}

/// The board was asked about the items named, and only by reference or by id: no page of the
/// board's items, open, closed or whole.
fn only_lookups(served: &[String], what: &str) {
    assert!(!served.is_empty(), "{what}: the item named was asked about");
    for document in served {
        assert!(
            [graphql::ISSUES_BY_REFERENCE, graphql::ISSUE].contains(&document.as_str()),
            "{what}: only a read by reference or by id is sent, never a listing: {document}"
        );
    }
}

#[test]
fn a_body_naming_none_of_the_boards_items_sends_the_board_nothing() {
    let setup = Setup::new();
    setup.draft(
        "copied",
        "title: The copied task",
        "Read [the guide](https://example.com/guide) and \
         [another repository's issue](https://github.com/someone/elsewhere/pull/7).",
    );
    let (content, served) = setup.copied("copied");
    assert!(
        served.is_empty(),
        "a body naming none of the board's items sends the board nothing: {served:?}"
    );
    assert!(
        content.contains("[the guide](https://example.com/guide)"),
        "links to nothing private are kept: {content}"
    );
}

#[test]
fn a_public_copy_asks_the_board_only_about_the_items_its_text_names() {
    let setup = Setup::new();
    let (id, url) = setup.an_issue();

    setup.draft(
        "linked",
        "title: Linked",
        &format!("Follows [the private issue]({url}) closely."),
    );
    for copy in 1..=2 {
        let (content, served) = setup.copied("linked");
        only_lookups(&served, &format!("copy {copy}"));
        assert!(
            !content.contains(&url) && content.contains("Follows the private issue closely."),
            "copy {copy}: the item's link is removed and its label kept: {content}"
        );
    }

    let qualified = format!("board:{id}");
    setup.draft(
        "named",
        "title: Named",
        &format!("Follows {qualified} closely."),
    );
    let (content, served) = setup.copied("named");
    only_lookups(&served, "the qualified id");
    assert!(
        !content.contains(&qualified) && content.contains("closely."),
        "the item's qualified id is removed: {content}"
    );

    setup.draft("titled", &format!("title: Port {qualified}"), "Plain.");
    setup.refused("titled", "its title", &qualified);
    setup.draft(
        "noted",
        &format!("title: Noted\nmetadata: {{caller.note: {qualified}}}"),
        "Plain.",
    );
    setup.refused("noted", "its metadata key `caller.note`", &qualified);
}

#[test]
fn more_issues_than_one_read_by_reference_holds_are_read_in_further_batches_and_screened() {
    let setup = Setup::new();
    let (_, url) = setup.an_issue();
    // Fifty issue URLs the board holds nothing at, spelled to sort and to read before the held
    // one, so the held issue is the one past the first batch of fifty.
    let mut body: String = (1..=onetaskgraph_github_projects::REFERENCE_BATCH)
        .map(|n| format!("[unheld {n}](https://github.com/0000/fillers/issues/{n}).\n"))
        .collect();
    body.push_str(&format!("Follows [the private issue]({url}) closely.\n"));
    setup.draft("many", "title: Many", &body);
    let (content, served) = setup.copied("many");
    only_lookups(&served, "a body naming 51 issues");
    assert_eq!(
        served
            .iter()
            .filter(|document| document.as_str() == graphql::ISSUES_BY_REFERENCE)
            .count(),
        2,
        "51 references are two reads of at most fifty: {served:?}"
    );
    assert!(
        !content.contains(&url) && content.contains("Follows the private issue closely."),
        "the held issue of the second batch is removed, its label kept: {content}"
    );
    assert!(
        content.contains("[unheld 50](https://github.com/0000/fillers/issues/50)"),
        "an issue the board does not hold is kept: {content}"
    );
}

#[test]
fn an_issue_url_on_the_boards_enterprise_host_is_read_by_reference_and_removed() {
    let setup = Setup::new();
    // The loopback board's endpoint is on this host, as a GitHub Enterprise server's API is on
    // the host its issue URLs name.
    setup.board.use_enterprise_issue_urls("https://127.0.0.1");
    let (_, url) = setup.an_issue_at("https://127.0.0.1/");
    setup.draft(
        "linked",
        "title: Linked",
        &format!(
            "Follows [the private issue]({url}) and [the elsewhere issue]\
             (https://ghe.example.com/acme/work/issues/1)."
        ),
    );
    let (content, served) = setup.copied("linked");
    only_lookups(&served, "an Enterprise issue URL");
    assert!(
        !content.contains(&url) && content.contains("Follows the private issue and"),
        "the issue on the board's own host is removed, its label kept: {content}"
    );
    assert!(
        content.contains("[the elsewhere issue](https://ghe.example.com/acme/work/issues/1)"),
        "an issue URL on another host is not the board's and is kept: {content}"
    );
}

/// A web host of this installation's own, distinct from the loopback endpoint's `127.0.0.1`, as a
/// GitHub Enterprise installation serving its issue pages apart from its API is.
const WEB_HOST: &str = "localhost:8443";

#[test]
fn an_issue_url_on_the_configured_web_origin_is_read_by_reference_and_removed() {
    screened_on_web_origin(&format!("https://{WEB_HOST}"));
}

#[test]
fn an_issue_url_on_a_plain_http_loopback_web_origin_is_read_by_reference_and_removed() {
    screened_on_web_origin(&format!("http://{WEB_HOST}"));
}

/// With `origin` as the board's `web_origin` and its issue pages served there, a public copy
/// reads the issue its link names by reference, removes that link, and keeps one on another host.
fn screened_on_web_origin(origin: &str) {
    let setup = Setup::with_web_origin(origin);
    setup.board.use_enterprise_issue_urls(origin);
    let (_, url) = setup.an_issue_at(&format!("{origin}/"));
    setup.draft(
        "linked",
        "title: Linked",
        &format!(
            "Follows [the private issue]({url}) and [the elsewhere issue]\
             (https://ghe.example.com/acme/work/issues/1)."
        ),
    );
    let (content, served) = setup.copied("linked");
    only_lookups(&served, "an issue URL on the web origin");
    assert!(
        served.contains(&graphql::ISSUES_BY_REFERENCE.to_owned()),
        "the web origin's issue is read by reference: {served:?}"
    );
    assert!(
        !content.contains(&url) && content.contains("Follows the private issue and"),
        "the issue on the configured web origin is removed, its label kept: {content}"
    );
    assert!(
        content.contains("[the elsewhere issue](https://ghe.example.com/acme/work/issues/1)"),
        "an issue URL on another host is not the board's and is kept: {content}"
    );
}

#[test]
fn without_web_origin_a_distinct_web_host_is_not_recognised_and_other_hosts_are_as_before() {
    let setup = Setup::new();

    // github.com, as before.
    let (_, canonical) = setup.an_issue();
    setup.draft(
        "canonical",
        "title: Canonical",
        &format!("Follows [the private issue]({canonical}) closely."),
    );
    let (content, served) = setup.copied("canonical");
    only_lookups(&served, "a github.com issue URL");
    assert!(
        !content.contains(&canonical) && content.contains("Follows the private issue closely."),
        "a github.com issue URL is still removed: {content}"
    );

    // The distinct web host, unconfigured: not one of the board's addresses, so never asked.
    setup
        .board
        .use_enterprise_issue_urls(&format!("https://{WEB_HOST}"));
    let (_, web) = setup.an_issue_at(&format!("https://{WEB_HOST}/"));
    setup.draft(
        "web",
        "title: Web",
        &format!("Follows [the private issue]({web}) closely."),
    );
    let (content, served) = setup.copied("web");
    assert!(
        served.is_empty(),
        "an issue URL on an unconfigured web host sends the board nothing: {served:?}"
    );
    assert!(
        content.contains(&format!("[the private issue]({web})")),
        "an issue URL on an unconfigured web host is not recognised and is kept: {content}"
    );

    // The endpoint's own host, as before.
    setup.board.use_enterprise_issue_urls("https://127.0.0.1");
    let (_, endpoint) = setup.an_issue_at("https://127.0.0.1/");
    setup.draft(
        "endpoint",
        "title: Endpoint",
        &format!("Follows [the private issue]({endpoint}) closely."),
    );
    let (content, served) = setup.copied("endpoint");
    only_lookups(&served, "an endpoint-host issue URL");
    assert!(
        !content.contains(&endpoint) && content.contains("Follows the private issue closely."),
        "an issue URL on the endpoint's host is still removed: {content}"
    );
}
