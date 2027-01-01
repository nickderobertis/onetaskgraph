//! The title template a document's own template states, over a folder of Markdown: `document
//! create` and `document render` store it in the document's metadata, which is all it is there,
//! and a text that is not one is refused before anything is written.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Output;

use onetaskgraph_e2e_support::titled_documents::{REFUSED_FORMS, TITLE_TEMPLATE};
use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::document;

/// Two folders of Markdown, `notes` holding the plan `launch`, and a folder of templates.
struct Folders {
    sandbox: Sandbox,
    notes: PathBuf,
    templates: PathBuf,
}

impl Folders {
    fn new() -> Self {
        let sandbox = Sandbox::new();
        let notes = sandbox.subdirectory("notes");
        let other = sandbox.subdirectory("other");
        let templates = sandbox.subdirectory("templates");
        for root in [&notes, &other] {
            std::fs::create_dir_all(root.join("projects")).expect("a projects folder");
            std::fs::write(
                root.join("projects/launch.md"),
                "---\ntitle: Launch\nstatus: todo\n---\nShip it.\n",
            )
            .expect("a project");
        }
        sandbox.project_document(&document(&json!({
            "notes": {"plugin": "local-md", "config": {"root": notes}},
            "other": {"plugin": "local-md", "config": {"root": other}},
        })));
        Self {
            sandbox,
            notes,
            templates,
        }
    }

    /// The template `name`, its front matter holding `lines`, its text `text`.
    fn template(&self, name: &str, lines: &str, text: &str) -> String {
        let path = self.templates.join(name);
        std::fs::write(
            &path,
            format!("---\nonetaskgraph_template: 1\n{lines}---\n{text}\n"),
        )
        .expect("a template");
        path.to_str().expect("a UTF-8 path").to_owned()
    }

    fn run(&self, arguments: &[&str]) -> Output {
        self.sandbox
            .command()
            .args(arguments)
            .assert()
            .get_output()
            .clone()
    }

    fn ok(&self, arguments: &[&str]) -> String {
        let output = self.run(arguments);
        assert!(
            output.status.success(),
            "{arguments:?}: {}",
            stderr(&output)
        );
        stdout(&output).trim().to_owned()
    }

    /// `noun create notes`, titled `title`, from `template`: its id, or how it was refused.
    fn create(&self, noun: &str, title: &str, template: &str) -> Output {
        self.run(&[
            noun,
            "create",
            "notes",
            "--project",
            "launch",
            "--title",
            title,
            "--template",
            template,
            "--search-path",
            self.templates.to_str().expect("a UTF-8 path"),
            "--no-interactive",
        ])
    }

    fn created(&self, noun: &str, title: &str, template: &str) -> String {
        let output = self.create(noun, title, template);
        assert!(output.status.success(), "{}", stderr(&output));
        stdout(&output).trim().to_owned()
    }

    fn render(&self, id: &str, template: &str) -> String {
        self.ok(&[
            "document",
            "render",
            id,
            "--template",
            template,
            "--search-path",
            self.templates.to_str().expect("a UTF-8 path"),
            "--no-interactive",
        ])
    }

    /// The item `id` as `noun show` reads it back.
    fn shown(&self, noun: &str, id: &str) -> Value {
        let shown: Value = serde_json::from_str(&self.ok(&[noun, "show", id, "--json"]))
            .expect("one JSON document");
        shown["items"][0]["item"].clone()
    }

    fn stated(&self, id: &str) -> Value {
        self.shown("document", id)["metadata"][TITLE_TEMPLATE].clone()
    }

    fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(directory: &Path, into: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in std::fs::read_dir(directory).expect("a folder") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    walk(&path, into);
                } else {
                    into.insert(path.clone(), std::fs::read(&path).expect("a file"));
                }
            }
        }
        let mut files = BTreeMap::new();
        walk(&self.notes, &mut files);
        files
    }
}

#[test]
fn a_document_stores_the_title_template_its_template_states() {
    let folders = Folders::new();
    let declaring = folders.template(
        "spike.md",
        "title_template: \"SPIKE: {{title}}\"\n",
        "Found.",
    );
    let silent = folders.template("silent.md", "", "Found.");

    let declared = folders.created("document", "Queue depth", &declaring);
    assert_eq!(folders.stated(&declared), "SPIKE: {{title}}");
    // Here it is the document's metadata and nothing more: no title is made from it.
    assert_eq!(folders.shown("document", &declared)["title"], "Queue depth");

    let plain = folders.created("document", "Cold starts", &silent);
    assert_eq!(folders.stated(&plain), Value::Null);
    folders.render(&plain, &declaring);
    assert_eq!(folders.stated(&plain), "SPIKE: {{title}}");
    // A template stating none leaves what the document holds.
    folders.render(&plain, &silent);
    assert_eq!(folders.stated(&plain), "SPIKE: {{title}}");

    // A copy into another such source carries it as it carries any other metadata.
    folders.ok(&["document", "copy", &declared, "--to", "other"]);
    let copied = folders.ok(&["document", "list", "--source", "other", "--json"]);
    let copied: Value = serde_json::from_str(&copied).expect("one JSON document");
    assert_eq!(copied["items"][0]["item"]["title"], "Queue depth");
    assert_eq!(
        copied["items"][0]["item"]["metadata"][TITLE_TEMPLATE],
        "SPIKE: {{title}}"
    );

    // A task has a title of its own, whatever its template states for a document.
    let task = folders.created("task", "Measure it", &declaring);
    let task = folders.shown("task", &task);
    assert_eq!(task["title"], "Measure it");
    assert_eq!(task["metadata"].get(TITLE_TEMPLATE), None);
}

#[test]
fn the_nearest_title_template_of_a_chain_is_the_documents() {
    let folders = Folders::new();
    let block = "{% block body %}{% endblock %}";
    folders.template("base.md", "title_template: \"BASE: {{ title }}\"\n", block);
    folders.template(
        "middle.md",
        "title_template: \"MIDDLE: {{ title }}\"\n",
        &format!("{{% extends \"base.md\" %}}{{% block body %}}{block}{{% endblock %}}")
            .replace("block body %}{% endblock", "block inner %}{% endblock"),
    );
    let extending = |name: &str, over: &str, lines: &str| {
        folders.template(
            name,
            lines,
            &format!("{{% extends \"{over}\" %}}{{% block body %}}Measured.{{% endblock %}}"),
        )
    };
    for (name, over, lines, expected) in [
        (
            "own.md",
            "middle.md",
            "title_template: \"OWN: {{ title }}\"\n",
            "OWN: {{ title }}",
        ),
        ("from-middle.md", "middle.md", "", "MIDDLE: {{ title }}"),
        ("from-base.md", "base.md", "", "BASE: {{ title }}"),
    ] {
        let template = extending(name, over, lines);
        let id = folders.created("document", name, &template);
        assert_eq!(folders.stated(&id), expected, "{name}");
    }
}

#[test]
fn a_front_matter_title_template_that_is_not_one_is_refused_and_writes_nothing() {
    let folders = Folders::new();
    let good = folders.template(
        "good.md",
        "title_template: \"SPIKE: {{ title }}\"\n",
        "Found.",
    );
    let id = folders.created("document", "Queue depth", &good);
    let held = folders.files();
    for (stated, rule) in REFUSED_FORMS {
        let template = folders.template(
            "broken.md",
            &format!("title_template: {stated}\n"),
            "Found.",
        );
        let created = folders.create("document", "Broken", &template);
        let rendered = folders.run(&[
            "document",
            "render",
            &id,
            "--template",
            &template,
            "--no-interactive",
        ]);
        for output in [created, rendered] {
            assert_eq!(output.status.code(), Some(1), "{stated}");
            let said = stderr(&output);
            assert!(
                said.contains("title_template")
                    && said.contains(rule)
                    && said.contains("broken.md"),
                "{stated}: {said}"
            );
        }
        assert_eq!(folders.files(), held, "{stated}");
    }
}

#[test]
fn a_migration_given_what_it_cannot_use_is_refused_naming_it() {
    let folders = Folders::new();
    let held = folders.files();
    let titled = ["--document-title", "DESIGN: {{ title }}"];
    for (arguments, code, said) in [
        (vec!["--document-title", "DESIGN:"], 2, "leaves out"),
        (vec!["--except", "notes:design"], 2, "--document-title"),
        (
            [&titled[..], &["--except", "other:design"]].concat(),
            1,
            "--except names other:design",
        ),
        (
            vec!["--document-title", "{{ title }}"],
            1,
            "no text of its own",
        ),
    ] {
        let mut all = vec!["sources", "migrate", "notes"];
        all.extend(&arguments);
        let output = folders.run(&all);
        assert_eq!(
            output.status.code(),
            Some(code),
            "{arguments:?}: {}",
            stderr(&output)
        );
        assert!(
            stderr(&output).contains(said),
            "{arguments:?}: {}",
            stderr(&output)
        );
    }
    assert_eq!(folders.files(), held);
}
