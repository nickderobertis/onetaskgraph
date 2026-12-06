//! A public copy out of a private folder of Markdown asks that folder only about the records the
//! copied texts name.
//!
//! The private folder `vault` also holds a file whose front matter does not parse and, on Unix,
//! one nobody may read: a screen that listed the folder would fail on either, so a copy that
//! succeeds beside them read neither. A URL is the one candidate that reads the folder's front
//! matter, since a record's front-matter `url` is an address of it; that read fails on either
//! file, as a listing did, rather than pass over the record the URL may name. Every journey drives the binary and asserts on what landed
//! in the public folder `public`, or on the refusal and that nothing landed.

use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};

/// The private folder `vault`, holding the records `secret`, `second`, `third` and `fourth`, a
/// malformed record and an unreadable one, and the public folder `public`.
struct Store {
    sandbox: Sandbox,
    vault: PathBuf,
    public: PathBuf,
}

impl Store {
    fn new() -> Self {
        let sandbox = Sandbox::new();
        let vault = sandbox.subdirectory("vault");
        let public = sandbox.subdirectory("public");
        for folder in [&vault, &public] {
            std::fs::create_dir_all(folder.join("tasks")).expect("a folder");
        }
        let store = Self {
            sandbox,
            vault,
            public,
        };
        for id in ["secret", "second", "third", "fourth"] {
            store.record(id, &format!("title: The {id} record"), "Private work.");
        }
        std::fs::write(
            store.vault.join("tasks").join("broken.md"),
            "---\ntitle: [unclosed\nstatus: todo\n---\nNot a record.\n",
        )
        .expect("a malformed file");
        unreadable(&store.vault.join("tasks").join("locked.md"));
        let configuration = json!({
            "sources": {
                "vault": {"plugin": "local-md", "config": {"root": store.vault},
                          "visibility": "private"},
                "public": {"plugin": "local-md", "config": {"root": store.public}},
            },
            "write_policy": {
                "check_command": ["python3", "-c",
                    "import sys; sys.stdin.read(); print('{\"verdict\": \"pass\"}')"],
                "visibility_command": ["python3", "-c",
                    "import sys; sys.stdin.read(); print('{\"visibility\": \"private\"}')"],
            },
        });
        store
            .sandbox
            .project_document(&serde_json::to_string_pretty(&configuration).expect("YAML"));
        store
    }

    /// Record the private task `id`, `front` its front matter beside its status.
    fn record(&self, id: &str, front: &str, body: &str) {
        std::fs::write(
            self.vault.join("tasks").join(format!("{id}.md")),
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

    fn comment(&self, id: &str, body: &str) {
        let path = self.sandbox.project().join("comment.md");
        std::fs::write(&path, body).expect("a comment");
        let output = self.run(&[
            "task",
            "comment",
            "add",
            id,
            "--body-file",
            &path.display().to_string(),
        ]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    }

    /// Copy `ids` to `public` with their comments, which must succeed: each copy's id.
    fn copied(&self, ids: &[&str]) -> Vec<String> {
        let mut arguments = vec!["task", "copy"];
        arguments.extend(ids);
        arguments.extend(["--to", "public", "--comments", "--json"]);
        let output = self.run(&arguments);
        assert_eq!(
            output.status.code(),
            Some(0),
            "copying {ids:?}\n{}{}",
            stdout(&output),
            stderr(&output)
        );
        let report: Value = serde_json::from_str(&stdout(&output)).expect("JSON");
        ids.iter()
            .map(|id| {
                report["items"]
                    .as_array()
                    .expect("outcomes")
                    .iter()
                    .find(|outcome| outcome["source"] == *id)
                    .and_then(|outcome| outcome["destination"].as_str())
                    .unwrap_or_else(|| panic!("{id} landed: {report}"))
                    .to_owned()
            })
            .collect()
    }

    fn content(&self, id: &str) -> String {
        let output = self.run(&["task", "show", id, "--json"]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let shown: Value = serde_json::from_str(&stdout(&output)).expect("JSON");
        shown["items"][0]["item"]["content"]
            .as_str()
            .unwrap_or_else(|| panic!("a content: {shown}"))
            .to_owned()
    }

    /// Copy `ids` to `public`, which must be refused naming `field` and not `address`, writing
    /// nothing.
    fn refused(&self, ids: &[&str], field: &str, address: &str) {
        let before = self.public_files();
        let mut arguments = vec!["task", "copy"];
        arguments.extend(ids);
        arguments.extend(["--to", "public", "--comments", "--json"]);
        let output = self.run(&arguments);
        assert_eq!(
            output.status.code(),
            Some(1),
            "copying {ids:?} was expected to be refused\n{}{}",
            stdout(&output),
            stderr(&output)
        );
        let failure: Value = serde_json::from_str(&stdout(&output)).expect("a failure document");
        assert_eq!(failure["failure"]["kind"], "boundary-refused", "{failure}");
        let said = stderr(&output);
        assert!(
            said.contains(field) && said.contains("names a private record"),
            "{ids:?} is refused naming {field}: {said}"
        );
        assert!(
            !said.contains(address),
            "the refusal names the field, never the address: {said}"
        );
        assert_eq!(self.public_files(), before, "{ids:?}: nothing is written");
    }

    /// Every file under the public folder, with what it holds.
    fn public_files(&self) -> Vec<String> {
        let mut files = Vec::new();
        collect(&self.public, &mut files);
        files.sort();
        files
    }
}

fn collect(folder: &Path, files: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).expect("a folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            collect(&path, files);
        } else {
            let text = std::fs::read_to_string(&path).expect("a file");
            files.push(format!("{}\n{text}", path.display()));
        }
    }
}

/// A record nobody may read, on a platform that can say so.
fn unreadable(path: &Path) {
    std::fs::write(path, "---\ntitle: Locked\nstatus: todo\n---\nLocked.\n").expect("a file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000))
            .expect("permissions");
    }
}

#[test]
fn a_public_copy_reads_only_the_private_records_its_body_names() {
    let store = Store::new();
    store.record(
        "linked",
        "title: Linked",
        "Follows [the secret](secret.md) closely.",
    );
    store.record(
        "plain",
        "title: Plain",
        "Read [the notes](../notes/elsewhere.md) and [the outline](/elsewhere/outline.md).",
    );
    store.record("named", "title: Named", "Follows vault:secret closely.");

    let copies = store.copied(&["vault:linked"]);
    let content = store.content(&copies[0]);
    assert!(
        !content.contains("secret.md") && content.contains("Follows the secret closely."),
        "the private record's path is removed and its label kept: {content}"
    );

    let copies = store.copied(&["vault:plain"]);
    let content = store.content(&copies[0]);
    assert!(
        content.contains("[the notes](../notes/elsewhere.md)")
            && content.contains("[the outline](/elsewhere/outline.md)"),
        "a body naming no record under the private folder lands as written: {content}"
    );

    let copies = store.copied(&["vault:named"]);
    let content = store.content(&copies[0]);
    assert!(
        !content.contains("vault:secret")
            && content.contains("Follows")
            && content.contains("closely."),
        "a record named only by its qualified id has the id removed: {content}"
    );

    store.record("titled", "title: Port vault:secret", "Plain.");
    store.refused(&["vault:titled"], "its title", "vault:secret");
    store.record(
        "noted",
        "title: Noted\nmetadata: {caller.note: vault:secret}",
        "Plain.",
    );
    store.refused(
        &["vault:noted"],
        "its metadata key `caller.note`",
        "vault:secret",
    );
}

#[test]
fn one_copy_of_several_items_screens_each_against_the_records_it_newly_names() {
    let store = Store::new();
    store.record("first", "title: First", "Follows [the secret](secret.md).");
    store.record("body", "title: Body", "Then [the second](second.md).");
    store.record("commented", "title: Commented", "Plain.");
    store.comment("vault:commented", "See [the third](third.md) for why.");
    store.record(
        "noted",
        "title: Noted\nmetadata: {caller.note: vault:fourth}",
        "Plain.",
    );

    store.refused(
        &[
            "vault:first",
            "vault:body",
            "vault:commented",
            "vault:noted",
        ],
        "its metadata key `caller.note`",
        "vault:fourth",
    );

    let copies = store.copied(&["vault:first", "vault:body", "vault:commented"]);
    assert!(
        store.content(&copies[1]).contains("Then the second."),
        "the second item's newly named record is removed: {}",
        store.content(&copies[1])
    );
    let output = store.run(&["task", "comment", "list", &copies[2], "--json"]);
    let comments: Value = serde_json::from_str(&stdout(&output)).expect("JSON");
    assert_eq!(
        comments["comments"][0]["body"]
            .as_str()
            .expect("a comment")
            .trim_end(),
        "See the third for why.",
        "the carried comment's newly named record is removed"
    );
    let landed = store.public_files().join("\n");
    for named in [
        "secret.md",
        "second.md",
        "third.md",
        "vault:secret",
        "vault:second",
        "vault:third",
        "vault:fourth",
    ] {
        assert!(
            !landed.contains(named),
            "no link to or id of {named} reaches the public folder: {landed}"
        );
    }
}

#[test]
fn a_link_to_a_private_records_front_matter_url_is_removed() {
    let store = Store::new();
    let tracked = "https://tracker.example/issues/7";
    store.record(
        "mirrored",
        &format!("title: Mirrored\nurl: {tracked}"),
        "Private work.",
    );
    store.record(
        "pointing",
        "title: Pointing",
        &format!(
            "Mirrors [the tracker issue]({tracked}) and [the guide](https://example.com/guide)."
        ),
    );

    // A URL reads every record's front matter, and a file it cannot read might be the record.
    let before = store.public_files();
    let output = store.run(&["task", "copy", "vault:pointing", "--to", "public", "--json"]);
    assert_ne!(
        output.status.code(),
        Some(0),
        "a URL the folder cannot rule out refuses the copy\n{}{}",
        stdout(&output),
        stderr(&output)
    );
    assert_eq!(store.public_files(), before, "nothing is written");

    std::fs::remove_file(store.vault.join("tasks").join("broken.md")).expect("a removal");
    let locked = store.vault.join("tasks").join("locked.md");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600))
            .expect("permissions");
    }
    std::fs::remove_file(locked).expect("a removal");

    let copies = store.copied(&["vault:pointing"]);
    let content = store.content(&copies[0]);
    assert!(
        !content.contains(tracked) && content.contains("Mirrors the tracker issue and"),
        "the link to the private record's front-matter url is removed, its label kept: {content}"
    );
    assert!(
        content.contains("[the guide](https://example.com/guide)"),
        "a URL no private record carries is kept: {content}"
    );
}

#[test]
fn an_address_climbing_out_of_a_record_folder_names_no_record_and_reads_nothing() {
    let store = Store::new();
    // A file beside the record folders, which no record id names and whose front matter does
    // not parse: reading it as a record would refuse the copy.
    std::fs::write(
        store.vault.join("outside.md"),
        "---\ntitle: [unclosed\n---\nNot a record.\n",
    )
    .expect("a file outside the record folders");
    std::fs::create_dir_all(store.vault.join("tasks").join("sub")).expect("a folder");
    store.record(
        "climbing",
        "title: Climbing",
        "See vault:../outside and [the climb](sub/../../outside.md).",
    );
    let copies = store.copied(&["vault:climbing"]);
    let content = store.content(&copies[0]);
    assert!(
        content.contains("vault:../outside")
            && content.contains("[the climb](sub/../../outside.md)"),
        "an id or a path climbing out of the record folders names no record and lands as \
         written: {content}"
    );
}
