//! The journeys of a document titled through a template, over a tracker that holds its documents
//! as issues: a GitHub Projects board, and a Linear workspace under `plans: issue`.
//!
//! The rules are one contract both sources owe, so each journey is written once here against
//! [`DocumentTracker`] — what a person sees of a tracker, and what they change in it — and each
//! plugin's suite drives it against its own loopback. Every command is a fresh process, and the
//! plans are authored in a folder of Markdown.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Output;

use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{GitHubBoardFields, LinearWorkspace, document};

/// The metadata key that records an issue as a document, spelled as another store reads it.
pub const TITLE_TEMPLATE: &str = "onetaskgraph.title_template";

/// A tracker holding documents as issues, as a person opening it reads and edits it.
pub trait DocumentTracker {
    /// The name the source over it is configured under.
    const SOURCE: &'static str;
    /// How many requests it has answered.
    fn served_count(&self) -> usize;
    /// Every request from `mark` on: its document and its variables.
    fn served_since(&self, mark: usize) -> Vec<(String, Value)>;
    /// Every issue it holds, as it holds them.
    fn issues(&self) -> Vec<Value>;
    /// The one text an issue holds, its metadata slot included.
    fn long_form(&self, id: &str) -> String;
    /// Replace that text, as a person editing the issue does.
    fn set_long_form(&self, id: &str, text: &str);
    /// The text before and after the slot's JSON.
    fn slot_marks() -> (&'static str, &'static str);
    /// The fields of a held issue that move with any write of it, or that hold its one text.
    fn moving() -> &'static [&'static str];
    /// Retitle an issue, as a person does.
    fn retitle(&self, id: &str, title: &str);
    /// Take an issue out of its plan, as a person does, so that it is filed under none.
    fn unfile(&self, id: &str);
    /// Close an issue as completed.
    fn close(&self, id: &str);
    /// Refuse the next write naming the issue `id`.
    fn refuse_the_next_write_of(&self, id: &str);
}

impl DocumentTracker for GitHubBoardFields {
    const SOURCE: &'static str = "board";

    fn served_count(&self) -> usize {
        Self::served_count(self)
    }
    fn served_since(&self, mark: usize) -> Vec<(String, Value)> {
        Self::served_since(self, mark)
    }
    fn issues(&self) -> Vec<Value> {
        Self::issues(self)
    }
    fn long_form(&self, id: &str) -> String {
        self.body(id).as_str().expect("an issue's body").to_owned()
    }
    fn set_long_form(&self, id: &str, text: &str) {
        self.edit_body(id, text);
    }
    fn slot_marks() -> (&'static str, &'static str) {
        ("<!-- onetaskgraph.metadata\n", "\n-->")
    }
    fn moving() -> &'static [&'static str] {
        &["body", "updatedAt", "itemUpdatedAt", "lastEditedAt"]
    }
    fn retitle(&self, id: &str, title: &str) {
        self.edit_title(id, title);
    }
    fn unfile(&self, id: &str) {
        self.file_under(id, None);
    }
    fn close(&self, id: &str) {
        Self::close(self, id, Some("COMPLETED"));
    }
    fn refuse_the_next_write_of(&self, id: &str) {
        self.reject_mutation_of(id);
    }
}

impl DocumentTracker for LinearWorkspace {
    const SOURCE: &'static str = "linear";

    fn served_count(&self) -> usize {
        Self::served_count(self)
    }
    fn served_since(&self, mark: usize) -> Vec<(String, Value)> {
        Self::served_since(self, mark)
    }
    fn issues(&self) -> Vec<Value> {
        self.issue_rows()
    }
    fn long_form(&self, id: &str) -> String {
        Self::long_form(self, "tasks", id).expect("a held issue")
    }
    fn set_long_form(&self, id: &str, text: &str) {
        self.rewrite_long_form("tasks", id, text);
    }
    fn slot_marks() -> (&'static str, &'static str) {
        ("+++ onetaskgraph metadata\n\n`", "`\n\n+++")
    }
    fn moving() -> &'static [&'static str] {
        &["_linear_description", "_editor_state", "_updated"]
    }
    fn retitle(&self, id: &str, title: &str) {
        Self::retitle(self, "tasks", id, title);
    }
    fn unfile(&self, id: &str) {
        self.unfile_sub_issue(id);
    }
    fn close(&self, id: &str) {
        self.move_to_state(id, "Done", "completed");
    }
    fn refuse_the_next_write_of(&self, id: &str) {
        self.refuse_writes_of(id);
    }
}

/// The plan `launch` in a folder of Markdown beside one tracker.
pub struct TitledPlan<T> {
    pub sandbox: Sandbox,
    notes: PathBuf,
    templates: PathBuf,
    pub tracker: T,
}

/// An id without its source.
#[must_use]
pub fn native(qualified: &str) -> &str {
    qualified.split_once(':').expect("a qualified id").1
}

/// Hold `output` to succeeding, and answer its one JSON document.
fn answer(arguments: &[&str], output: &Output) -> Value {
    assert!(
        output.status.success(),
        "`onetaskgraph {}` failed\nstdout:\n{}\nstderr:\n{}",
        arguments.join(" "),
        stdout(output),
        stderr(output)
    );
    serde_json::from_slice(&output.stdout).expect("one JSON document")
}

/// What one plan copy did: where each item landed, and what each was reported as.
#[derive(Debug)]
pub struct Landed(Value);

impl Landed {
    /// Every outcome of the report, whichever copy of the command it belongs to.
    fn outcomes(&self) -> Vec<&Value> {
        let mut outcomes = Vec::new();
        let mut walk = vec![&self.0];
        while let Some(value) = walk.pop() {
            match value {
                Value::Object(fields) => {
                    if fields.contains_key("source") && fields.contains_key("action") {
                        outcomes.push(value);
                    }
                    walk.extend(fields.values());
                }
                Value::Array(items) => walk.extend(items),
                _ => {}
            }
        }
        outcomes
    }

    /// The qualified id the item `source` landed at.
    #[must_use]
    pub fn at(&self, source: &str) -> String {
        self.outcomes()
            .iter()
            .find(|outcome| outcome["source"] == source)
            .and_then(|outcome| outcome["destination"].as_str())
            .unwrap_or_else(|| panic!("{source} landed: {:#}", self.0))
            .to_owned()
    }
}

impl<T: DocumentTracker> TitledPlan<T> {
    /// The plan, empty, beside `tracker`, whose source is configured as `plugin` with `config`.
    pub fn new(sandbox: Sandbox, plugin: &str, config: &Value, tracker: T) -> Self {
        let notes = sandbox.subdirectory("notes");
        let templates = sandbox.subdirectory("templates");
        std::fs::create_dir_all(notes.join("projects")).expect("a projects folder");
        std::fs::write(
            notes.join("projects/launch.md"),
            "---\ntitle: Launch\nstatus: todo\n---\nShip the launch.\n",
        )
        .expect("a project");
        sandbox.project_document(&document(&json!({
            "notes": {"plugin": "local-md", "config": {"root": notes}},
            T::SOURCE: {"plugin": plugin, "config": config},
        })));
        Self {
            sandbox,
            notes,
            templates,
            tracker,
        }
    }

    /// One command, as its own process.
    pub fn run(&self, arguments: &[&str]) -> Output {
        self.sandbox
            .command()
            .args(arguments)
            .arg("--json")
            .assert()
            .get_output()
            .clone()
    }

    /// One command that succeeds, and what it answers.
    pub fn ok(&self, arguments: &[&str]) -> Value {
        answer(arguments, &self.run(arguments))
    }

    /// One command that is refused, what it says on standard error, and every request it sent.
    pub fn refused(&self, arguments: &[&str]) -> (String, Vec<(String, Value)>) {
        let mark = self.tracker.served_count();
        let output = self.run(arguments);
        assert!(
            !output.status.success(),
            "`onetaskgraph {}` was not refused: {}",
            arguments.join(" "),
            stdout(&output)
        );
        (stderr(&output), self.tracker.served_since(mark))
    }

    /// The mutations the tracker was sent since `mark`.
    pub fn writes_since(&self, mark: usize) -> Vec<(String, Value)> {
        writes(self.tracker.served_since(mark))
    }

    /// A template whose front matter states `line` for its title, or nothing, as a file.
    pub fn template(&self, name: &str, title_template: Option<&str>) -> String {
        let stated = title_template
            .map(|text| format!("title_template: {}\n", json!(text)))
            .unwrap_or_default();
        self.template_stating(name, &stated)
    }

    /// A template whose front matter holds `lines` as they stand, as a file.
    pub fn template_stating(&self, name: &str, lines: &str) -> String {
        let path = self.templates.join(format!("{name}.md"));
        std::fs::write(
            &path,
            format!(
                "---\nonetaskgraph_template: 1\n{lines}variables:\n  finding:\n    \
                 type: string\n    description: What was found.\n    default: Nothing yet.\n---\n\
                 The finding: {{{{ finding }}}}\n"
            ),
        )
        .expect("a template");
        path.to_str().expect("a UTF-8 path").to_owned()
    }

    /// A document of the plan titled `title`, rendered from a template stating `title_template`.
    pub fn document(&self, title: &str, title_template: Option<&str>) -> String {
        let template = self.template("origin", title_template);
        self.created(&[
            "document",
            "create",
            "notes",
            "--project",
            "launch",
            "--title",
            title,
            "--template",
            &template,
            "--no-interactive",
        ])
    }

    /// A task of the plan titled `title`.
    pub fn task(&self, title: &str) -> String {
        self.task_in("notes", "launch", title)
    }

    /// A task titled `title` created in `source`, under its `project`.
    pub fn task_in(&self, source: &str, project: &str, title: &str) -> String {
        let body = self.templates.join("task.md");
        std::fs::write(&body, format!("Do {title}.\n")).expect("a body");
        self.created(&[
            "task",
            "create",
            source,
            "--project",
            project,
            "--status",
            "todo",
            "--title",
            title,
            "--body-file",
            body.to_str().expect("a UTF-8 path"),
        ])
    }

    /// A second plan, `title`, copied to the tracker and holding there the one document
    /// `document`: the plan's id, and the document's.
    fn another_plan(&self, title: &str, document: &str) -> (String, String) {
        std::fs::write(
            self.notes.join("projects/another.md"),
            format!("---\ntitle: {title}\nstatus: todo\n---\nWork of another plan.\n"),
        )
        .expect("a project");
        let copied = Landed(self.ok(&["project", "copy", "notes:another", "--to", T::SOURCE]));
        let project = copied.at("notes:another");
        let document = self.created(&[
            "document",
            "create",
            T::SOURCE,
            "--project",
            native(&project),
            "--title",
            document,
            "--template",
            &self.template("another", None),
            "--no-interactive",
        ]);
        (project, document)
    }

    /// The id a create answers.
    pub fn created(&self, arguments: &[&str]) -> String {
        let output = self
            .sandbox
            .command()
            .args(arguments)
            .assert()
            .success()
            .get_output()
            .clone();
        stdout(&output).trim().to_owned()
    }

    /// Render the document `id` again from a template stating `title_template`.
    pub fn render(&self, id: &str, title_template: Option<&str>) -> Value {
        let template = self.template("again", title_template);
        self.ok(&[
            "document",
            "render",
            id,
            "--template",
            &template,
            "--no-interactive",
        ])
    }

    /// Edit the folder's record of the document `id`, as a person editing its file does.
    pub fn edit_record(&self, id: &str, edit: impl FnOnce(String) -> String) {
        let path = self
            .notes
            .join("documents")
            .join(format!("{}.md", native(id)));
        let held = std::fs::read_to_string(&path).expect("the document's file");
        let edited = edit(held.clone());
        assert_ne!(edited, held, "the edit changes {}", path.display());
        std::fs::write(&path, edited).expect("an edit");
    }

    /// State `text` as the title template in the document's own file, replacing what it states.
    fn state_in_record(&self, id: &str, text: &str) {
        self.edit_record(id, |held| {
            let kept: String = held
                .lines()
                .filter(|line| !line.contains(TITLE_TEMPLATE))
                .map(|line| format!("{line}\n"))
                .collect();
            kept.replacen(
                "\nmetadata:\n",
                &format!("\nmetadata:\n  \"{TITLE_TEMPLATE}\": {}\n", json!(text)),
                1,
            )
        });
    }

    /// Hold `text` as a title template in the metadata of the folder's own file of a task or a
    /// project, `kind` naming which.
    fn state_in_work(&self, kind: &str, id: &str, text: &str) {
        let path = self.notes.join(kind).join(format!("{id}.md"));
        let held = std::fs::read_to_string(&path).expect("the item's file");
        assert!(!held.contains("\nmetadata:"), "{held}");
        let stated = held.replacen(
            "---\n",
            &format!("---\nmetadata:\n  \"{TITLE_TEMPLATE}\": {}\n", json!(text)),
            1,
        );
        std::fs::write(&path, stated).expect("an edit");
    }

    /// Take the link to where the document was copied out of its file, so that only its origin
    /// finds its copy.
    fn lose_link(&self, id: &str) {
        self.edit_record(id, |held| {
            held.lines()
                .filter(|line| {
                    !line.contains("onetaskgraph.copies")
                        && !line.contains("onetaskgraph.copy_locations")
                })
                .map(|line| format!("{line}\n"))
                .collect()
        });
    }

    /// The whole plan copied to the tracker, documents and all.
    pub fn copy(&self) -> Landed {
        Landed(self.ok(&[
            "project",
            "copy",
            "notes:launch",
            "--to",
            T::SOURCE,
            "--documents",
        ]))
    }

    /// What `noun list` answers of `project`: each qualified id, and the title reported.
    pub fn listed(&self, noun: &str, project: &str) -> BTreeMap<String, String> {
        self.ok(&[noun, "list", "--source", T::SOURCE, "--project", project])["items"]
            .as_array()
            .expect("a listing")
            .iter()
            .map(|row| {
                (
                    row["id"].as_str().expect("an id").to_owned(),
                    row["item"]["title"].as_str().expect("a title").to_owned(),
                )
            })
            .collect()
    }

    /// The title the tracker shows for `id`.
    pub fn shown(&self, id: &str) -> String {
        self.row(id)["title"].as_str().expect("a title").to_owned()
    }

    fn row(&self, id: &str) -> Value {
        self.tracker
            .issues()
            .into_iter()
            .find(|row| row["id"] == native(id))
            .unwrap_or_else(|| panic!("the tracker holds {id}"))
    }

    /// The issue's text without its slot's JSON, and that JSON.
    fn split(&self, id: &str) -> ((String, String), Value) {
        let held = self.tracker.long_form(native(id));
        let (open, close) = T::slot_marks();
        let start = held.rfind(open).expect("a metadata slot") + open.len();
        let end = start + held[start..].find(close).expect("a closed slot");
        (
            (held[..start].to_owned(), held[end..].to_owned()),
            serde_json::from_str(&held[start..end]).expect("the slot is JSON"),
        )
    }

    /// The metadata the issue's slot holds.
    pub fn slot(&self, id: &str) -> Value {
        self.split(id).1
    }

    /// Set the issue's title template to `value` in the tracker itself, or take it away — which
    /// leaves the issue as release 0.22.0 wrote one.
    pub fn set_title_template(&self, id: &str, value: Option<Value>) {
        let ((before, after), mut slot) = self.split(id);
        let slot_map = slot.as_object_mut().expect("a slot is an object");
        match value {
            Some(value) => slot_map.insert(TITLE_TEMPLATE.to_owned(), value),
            None => slot_map.remove(TITLE_TEMPLATE),
        };
        self.tracker
            .set_long_form(native(id), &format!("{before}{slot}{after}"));
    }

    /// Leave the document at `id` as release 0.22.0 left every one: titled `DESIGN: ` and its own
    /// title, and recorded nowhere as a document.
    fn as_an_earlier_release_left(&self, id: &str, own: &str) {
        self.tracker.retitle(native(id), &format!("DESIGN: {own}"));
        self.set_title_template(id, None);
    }

    /// `sources migrate` of the tracker with `DESIGN: {{ title }}` and `extra`.
    fn migrate(&self, extra: &[&str]) -> Output {
        let mut arguments = vec![
            "sources",
            "migrate",
            T::SOURCE,
            "--document-title",
            "DESIGN: {{ title }}",
        ];
        arguments.extend_from_slice(extra);
        self.run(&arguments)
    }

    fn migrated(&self, extra: &[&str]) -> Value {
        answer(&["sources", "migrate"], &self.migrate(extra))
    }

    /// Hold the attestation of `kind` on the document `id` to being valid.
    pub fn is_valid(&self, id: &str, kind: &str) {
        let checked = self.ok(&[
            "document",
            "attestation",
            "check",
            id,
            "--kind",
            kind,
            "--bar",
            "bar-1",
        ]);
        assert_eq!(checked["state"], "valid", "{kind} on {id}: {checked:#}");
    }

    /// Record an attestation of `kind` on the document `id`.
    pub fn attest(&self, id: &str, kind: &str) {
        self.ok(&[
            "document", "attest", id, "--kind", kind, "--by", "ada", "--bar", "bar-1",
        ]);
    }

    /// Approve the document `id` as its design: a snapshot, then a record under its key.
    pub fn approve(&self, id: &str) {
        let kind = ["--kind", "design-approval", "--bar", "bar-1"];
        let mut snapshot = vec!["document", "approval", "snapshot", id];
        snapshot.extend(kind);
        let key = self.ok(&snapshot);
        let request = self.templates.join("approval.json");
        std::fs::write(
            &request,
            json!({"board_copy": key["board_copy"], "key": key["key"], "actor": "ada"}).to_string(),
        )
        .expect("a request");
        let mut record = vec![
            "document",
            "approval",
            "record",
            "--input",
            request.to_str().expect("a UTF-8 path"),
        ];
        record.extend(kind);
        self.ok(&record);
    }
}

/// The mutations among `requests`.
#[must_use]
pub fn writes(requests: Vec<(String, Value)>) -> Vec<(String, Value)> {
    requests
        .into_iter()
        .filter(|(query, _)| query.trim_start().starts_with("mutation"))
        .collect()
}

/// `id`'s entry in a listing, or a sentence saying what it lists instead.
fn titled(listing: &BTreeMap<String, String>, id: &str) -> String {
    listing
        .get(id)
        .cloned()
        .unwrap_or_else(|| format!("{id} is not among {listing:?}"))
}

/// What a migration names under `member`: each item's id and title, every one held to the form a
/// reader of the answer branches on.
fn named(migrated: &Value, member: &str) -> BTreeMap<String, String> {
    migrated[member]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            assert_eq!(item["kind"], "document", "{item:#}");
            assert_eq!(item["from"], "titled-document", "{item:#}");
            (
                item["id"].as_str().expect("an id").to_owned(),
                item["title"].as_str().expect("a title").to_owned(),
            )
        })
        .collect()
}

/// The requests of the two reads a person or an engine makes of a plan's documents: the listing,
/// and the look-up of one by its origin.
pub struct DocumentReads {
    /// The requests the listing sent.
    pub list: Vec<(String, Value)>,
    /// The requests the look-up sent.
    pub find: Vec<(String, Value)>,
}

/// The two reads a recording counts, in order, each a command of its own.
const READS: [&str; 2] = ["document list", "document copy --dry-run"];

impl DocumentReads {
    /// What a journey saves of these reads for `budget`, at `workload`: the requests of both, and
    /// each one's by the name `operation` gives the query.
    pub fn recording(
        &self,
        budget: &str,
        workload: &str,
        operation: impl Fn(&str) -> String,
    ) -> Value {
        let mut detail = Vec::new();
        let reads: Vec<Value> = READS
            .iter()
            .zip([&self.list, &self.find])
            .map(|(read, requests)| {
                let mut counted = BTreeMap::<String, usize>::new();
                for (query, _) in requests {
                    *counted.entry(operation(query)).or_default() += 1;
                }
                let each: Vec<String> = counted
                    .iter()
                    .map(|(name, count)| format!("{count} {name}"))
                    .collect();
                detail.push(format!("{read}: {}", each.join(", ")));
                json!({"read": read, "requests": counted})
            })
            .collect();
        json!({
            "budget": budget,
            "workload": workload,
            "value": self.list.len() + self.find.len(),
            "detail": detail.join("; "),
            "reads": reads,
        })
    }
}

/// The figure and the detail `recording` holds, refused unless it is of `workload`, holds both
/// reads in order, and its figure is their requests added up.
pub fn recorded_reads(recording: &Value, workload: &str) -> Result<(f64, String), String> {
    if recording["workload"].as_str() != Some(workload) {
        return Err(format!(
            "the recording is not of the workload the budget states, {workload}"
        ));
    }
    let reads = recording["reads"].as_array().ok_or("missing the reads")?;
    let named: Vec<&str> = reads
        .iter()
        .map(|read| read["read"].as_str().unwrap_or_default())
        .collect();
    if named != READS {
        return Err(format!(
            "the recording's reads are {named:?}, not {READS:?}"
        ));
    }
    let mut total = 0_u64;
    for read in reads {
        for count in read["requests"]
            .as_object()
            .ok_or("a read without its requests")?
            .values()
        {
            total += count
                .as_u64()
                .ok_or("a read without a whole number of requests")?;
        }
    }
    let figure = recording["value"]
        .as_u64()
        .ok_or("missing whole-number figure")?;
    if figure != total {
        return Err(format!(
            "the figure {figure} is not the requests of both reads, {total}"
        ));
    }
    let detail = recording["detail"].as_str().ok_or("missing detail")?;
    let figure = u32::try_from(figure).map_err(|_| "figure out of range")?;
    Ok((f64::from(figure), detail.to_owned()))
}

/// A recording of `budget` at `workload`, and that recording broken one way at a time, each with
/// what [`recorded_reads`] says of it: what a report of it is driven over.
pub fn malformed_reads(budget: &str, workload: &str) -> (Value, Vec<(Value, &'static str)>) {
    let request = || (String::from("query"), Value::Null);
    let valid = DocumentReads {
        list: vec![request()],
        find: vec![request(), request()],
    }
    .recording(budget, workload, |_| "one query".to_owned());
    let broken = |change: fn(&mut Value)| {
        let mut recording = valid.clone();
        change(&mut recording);
        recording
    };
    let refused = vec![
        (
            broken(|held| held["workload"] = json!("another plan")),
            "not of the workload the budget states",
        ),
        (
            broken(|held| held["value"] = json!(2)),
            "is not the requests of both reads",
        ),
        (
            broken(|held| held["reads"].as_array_mut().expect("reads").reverse()),
            "the recording's reads are",
        ),
        (
            broken(|held| held["value"] = json!(2.5)),
            "missing whole-number figure",
        ),
    ];
    (valid, refused)
}

/// A plan copied with four documents, each titled its own way — one of them through a text this
/// store has never seen, on both sides — reads back as those documents in a process that has no
/// template: listed under their own titles, found by origin, and never among the plan's tasks.
pub fn four_documents_are_titled_and_read_back<T: DocumentTracker>(
    plan: &TitledPlan<T>,
) -> DocumentReads {
    let tasks: Vec<String> = (1..=8).map(|n| plan.task(&format!("Step {n}"))).collect();
    let stated = [
        ("Overview", None, "Overview"),
        ("Rollout", Some("DESIGN: {{ title }}"), "DESIGN: Rollout"),
        (
            "Queue depth",
            Some("SPIKE: {{ title }}"),
            "SPIKE: Queue depth",
        ),
        (
            "Cold starts",
            Some("[postmortem] {{title}} (final)"),
            "[postmortem] Cold starts (final)",
        ),
    ];
    let documents: Vec<String> = stated
        .iter()
        .map(|(title, template, _)| plan.document(title, *template))
        .collect();
    let landed = plan.copy();
    for (document, (_, _, shown)) in documents.iter().zip(&stated) {
        assert_eq!(plan.shown(&landed.at(document)), *shown);
    }
    std::fs::remove_dir_all(&plan.templates).expect("the templates are gone");

    let project = landed.at("notes:launch");
    let expected: BTreeMap<String, String> = documents
        .iter()
        .zip(&stated)
        .map(|(document, (title, _, _))| (landed.at(document), (*title).to_owned()))
        .collect();
    let mark = plan.tracker.served_count();
    assert_eq!(plan.listed("document", &project), expected);
    let list = plan.tracker.served_since(mark);
    let expected: BTreeMap<String, String> = tasks
        .iter()
        .enumerate()
        .map(|(n, task)| (landed.at(task), format!("Step {}", n + 1)))
        .collect();
    assert_eq!(plan.listed("task", &project), expected);

    // The one whose text is new is found first, while every other record still has its link.
    let mut find = Vec::new();
    for document in documents.iter().rev() {
        plan.lose_link(document);
        let mark = plan.tracker.served_count();
        let found =
            Landed(plan.ok(&["document", "copy", document, "--to", T::SOURCE, "--dry-run"]));
        assert_eq!(found.at(document), landed.at(document));
        if find.is_empty() {
            find = plan.tracker.served_since(mark);
        }
    }
    DocumentReads { list, find }
}

/// A task may be titled as any document is: created, retitled and copied under that title, it
/// stays a task, and no write records it as a document — not even one whose own record holds a
/// title template, nor a plan whose does.
pub fn a_task_titled_as_a_document_stays_a_task<T: DocumentTracker>(plan: &TitledPlan<T>) {
    let copied = [plan.task("DESIGN: X"), plan.task("SPIKE: X")];
    plan.state_in_work("tasks", native(&copied[1]), "SPIKE: {{ title }}");
    plan.state_in_work("projects", "launch", "DESIGN: {{ title }}");
    let landed = plan.copy();
    let project = landed.at("notes:launch");
    let mut expected = BTreeMap::new();
    for (task, title) in copied.iter().zip(["DESIGN: X", "SPIKE: X"]) {
        expected.insert(landed.at(task), title.to_owned());
    }
    for title in ["DESIGN: Y", "SPIKE: Y"] {
        let created = plan.task_in(T::SOURCE, native(&project), title);
        expected.insert(created, title.to_owned());
        let retitled = plan.task_in(T::SOURCE, native(&project), "Plain");
        let after = title.replace('Y', "Z");
        plan.ok(&["task", "update", &retitled, "--title", &after]);
        expected.insert(retitled, after);
    }
    assert_eq!(plan.listed("task", &project), expected);
    assert_eq!(plan.listed("document", &project), BTreeMap::new());
    assert_eq!(plan.shown(&project), "Launch");
    assert_eq!(plan.slot(&project).get(TITLE_TEMPLATE), None);
    for (id, title) in &expected {
        assert_eq!(plan.shown(id), *title);
        assert!(
            !plan.tracker.long_form(native(id)).contains(TITLE_TEMPLATE),
            "{id}"
        );
        let shown = plan.ok(&["task", "show", id]);
        assert_eq!(shown["items"][0]["item"]["title"], *title);
    }
    // Copied again, neither is refused nor written.
    let mark = plan.tracker.served_count();
    plan.copy();
    assert_eq!(plan.writes_since(mark), Vec::new());
}

/// The next copy of a document follows its origin's title template on the issue it already has:
/// gained, changed, and reduced to the title alone — and keeps the tracker's where the origin
/// states none.
pub fn a_changed_title_template_retitles_the_same_issue<T: DocumentTracker>(plan: &TitledPlan<T>) {
    let document = plan.document("Queue depth", None);
    let landed = plan.copy();
    let at = landed.at(&document);
    let project = landed.at("notes:launch");
    assert_eq!(plan.shown(&at), "Queue depth");
    let held = plan.tracker.issues().len();
    for (stated, shown) in [
        ("SPIKE: {{ title }}", "SPIKE: Queue depth"),
        ("REPORT: {{ title }}!", "REPORT: Queue depth!"),
        ("{{ title }}", "Queue depth"),
    ] {
        plan.render(&document, Some(stated));
        assert_eq!(plan.copy().at(&document), at);
        assert_eq!(plan.shown(&at), shown);
        assert_eq!(plan.slot(&at)[TITLE_TEMPLATE], stated);
        assert_eq!(
            plan.listed("document", &project),
            BTreeMap::from([(at.clone(), "Queue depth".to_owned())])
        );
        assert_eq!(plan.tracker.issues().len(), held, "no issue is created");
        let mark = plan.tracker.served_count();
        plan.copy();
        assert_eq!(plan.writes_since(mark), Vec::new(), "{stated}");
    }

    // A label the tracker holds and the origin does not state stays, a write of the document
    // included.
    plan.edit_record(&document, |held| {
        held.lines()
            .filter(|line| !line.contains(TITLE_TEMPLATE))
            .map(|line| format!("{line}\n"))
            .collect()
    });
    plan.tracker.retitle(native(&at), "SPIKE: Queue depth");
    plan.set_title_template(&at, Some(json!("SPIKE: {{ title }}")));
    plan.edit_record(&document, |held| {
        held.replace("The finding: ", "What was found: ")
    });
    assert_eq!(plan.copy().at(&document), at);
    assert_eq!(plan.shown(&at), "SPIKE: Queue depth");
    assert!(
        plan.tracker
            .long_form(native(&at))
            .contains("What was found: ")
    );
    assert_eq!(plan.tracker.issues().len(), held);
    let mark = plan.tracker.served_count();
    plan.copy();
    assert_eq!(plan.writes_since(mark), Vec::new());
}

/// A label once written into a document's own title moves into its template: the issue an earlier
/// release titled `DESIGN: SPIKE: X` becomes `SPIKE: X`, and stays the same issue.
pub fn a_label_moved_out_of_the_title_retitles_the_same_issue<T: DocumentTracker>(
    plan: &TitledPlan<T>,
) {
    let document = plan.document("SPIKE: X", Some("DESIGN: {{ title }}"));
    let landed = plan.copy();
    let at = landed.at(&document);
    assert_eq!(plan.shown(&at), "DESIGN: SPIKE: X");
    let held = plan.tracker.issues().len();

    plan.edit_record(&document, |held| {
        held.replacen("title: 'SPIKE: X'", "title: X", 1)
    });
    plan.render(&document, Some("SPIKE: {{ title }}"));
    assert_eq!(plan.copy().at(&document), at);
    assert_eq!(plan.shown(&at), "SPIKE: X");
    assert_eq!(
        plan.listed("document", &landed.at("notes:launch")),
        BTreeMap::from([(at, "X".to_owned())])
    );
    assert_eq!(plan.tracker.issues().len(), held);
}

/// A title a person changes never changes what an issue is: it reads as a document under what
/// they typed, and the next write of the document puts its title back.
pub fn an_edited_title_leaves_a_document_one<T: DocumentTracker>(plan: &TitledPlan<T>) {
    let document = plan.document("X", Some("SPIKE: {{ title }}"));
    let task = plan.task("Build it");
    let landed = plan.copy();
    let at = landed.at(&document);
    let project = landed.at("notes:launch");
    let work = BTreeMap::from([(landed.at(&task), "Build it".to_owned())]);
    for edited in ["DESIGN: X", "Y", "spike: X"] {
        plan.tracker.retitle(native(&at), edited);
        assert_eq!(
            plan.listed("document", &project),
            BTreeMap::from([(at.clone(), edited.to_owned())])
        );
        assert_eq!(plan.listed("task", &project), work);
        // By id as in a listing: alone, and read beside a task.
        plan.refused(&["task", "show", &at]);
        let both = plan.run(&["task", "show-many", &at, &landed.at(&task)]);
        assert!(!both.status.success(), "{}", stdout(&both));
        assert!(
            !stdout(&both).contains(edited) && stdout(&both).contains("Build it"),
            "{}",
            stdout(&both)
        );
        assert_eq!(plan.copy().at(&document), at);
        assert_eq!(plan.shown(&at), "SPIKE: X");
    }

    // Cut to the title alone it reads as the document unchanged, and the label comes back with
    // the first copy that has something of the document to write.
    plan.tracker.retitle(native(&at), "X");
    assert_eq!(
        plan.listed("document", &project),
        BTreeMap::from([(at.clone(), "X".to_owned())])
    );
    plan.edit_record(&document, |held| {
        held.replace("The finding: ", "What was found: ")
    });
    assert_eq!(plan.copy().at(&document), at);
    assert_eq!(plan.shown(&at), "SPIKE: X");

    // A narrow write is a write of the document too, one of the value a key already holds
    // included: nothing but the title is then owed, and nothing else changes.
    let note = [
        "document",
        "metadata",
        "set",
        &at,
        "caller.note",
        "\"kept\"",
    ];
    plan.ok(&note);
    let held = plan.tracker.long_form(native(&at));
    plan.tracker.retitle(native(&at), "X");
    plan.ok(&note);
    assert_eq!(plan.shown(&at), "SPIKE: X");
    assert_eq!(plan.tracker.long_form(native(&at)), held);
}

/// The migration over a tracker as release 0.22.0 leaves one: every document known by its title
/// alone — in an open plan, in a closed one and filed under none — one reviewed and one approved.
///
/// The dry run names each and writes nothing; the run then records each and changes nothing
/// else the tracker holds, so each is a document under its own title and both records stand. An
/// item it is told to leave, and one whose title does not fit, are left.
pub fn a_migration_records_each_document_and_nothing_else<T: DocumentTracker>(
    plan: &TitledPlan<T>,
) {
    let named_so = ["Rollout", "Budget", "Loose", "Left alone"];
    let documents = named_so.map(|title| plan.document(title, None));
    let task = plan.task("DESIGNS: a title that only begins alike");
    let landed = plan.copy();
    let project = landed.at("notes:launch");
    let [rollout, budget, loose, left] = documents.each_ref().map(|id| landed.at(id));
    let (over, retired) = plan.another_plan("Last year", "Retired");
    plan.attest(&rollout, "design-review");
    plan.approve(&budget);
    for (title, at) in named_so.iter().zip([&rollout, &budget, &loose, &left]) {
        plan.as_an_earlier_release_left(at, title);
    }
    plan.as_an_earlier_release_left(&retired, "Retired");
    // A plan that is over, its document closed with it.
    plan.tracker.close(native(&retired));
    plan.tracker.close(native(&over));
    plan.tracker.unfile(native(&loose));
    let before = plan.tracker.issues();
    let slots: BTreeMap<&String, _> = [&rollout, &budget, &retired, &loose]
        .map(|at| (at, plan.split(at)))
        .into();
    assert_eq!(plan.listed("document", &project), BTreeMap::new());

    let expected: BTreeMap<String, String> = [
        (rollout.clone(), "DESIGN: Rollout".to_owned()),
        (budget.clone(), "DESIGN: Budget".to_owned()),
        (retired.clone(), "DESIGN: Retired".to_owned()),
        (loose.clone(), "DESIGN: Loose".to_owned()),
    ]
    .into();
    let mark = plan.tracker.served_count();
    let dry = plan.migrated(&["--except", &left, "--dry-run"]);
    assert_eq!(dry["dry_run"], true, "{dry:#}");
    assert_eq!(named(&dry, "rewritten"), expected, "{dry:#}");
    let said = stdout(
        plan.sandbox
            .command()
            .args([
                "sources",
                "migrate",
                T::SOURCE,
                "--document-title",
                "DESIGN: {{ title }}",
                "--dry-run",
            ])
            .assert()
            .success()
            .get_output(),
    );
    for (id, title) in &expected {
        assert!(
            said.lines()
                .any(|line| line.contains(id) && line.contains(title)),
            "{id} {title}: {said}"
        );
    }
    assert_eq!(plan.writes_since(mark), Vec::new());
    assert_eq!(plan.tracker.issues(), before);

    let migrated = plan.migrated(&["--except", &left]);
    assert_eq!(named(&migrated, "rewritten"), expected, "{migrated:#}");
    for (at, (text, slot)) in &slots {
        let (text_now, mut slot_now) = plan.split(at);
        assert_eq!(text_now, *text, "{at}'s own text");
        let added = slot_now
            .as_object_mut()
            .expect("a slot is an object")
            .remove(TITLE_TEMPLATE);
        assert_eq!(added, Some(json!("DESIGN: {{ title }}")));
        assert_eq!(slot_now, *slot, "{at}'s other metadata");
    }
    let without_what_a_write_moves = |rows: Vec<Value>, touched: bool| -> Vec<Value> {
        rows.into_iter()
            .filter(|row| {
                let id = format!("{}:{}", T::SOURCE, row["id"].as_str().expect("an id"));
                expected.contains_key(&id) == touched
            })
            .map(|mut row| {
                if touched {
                    let fields = row.as_object_mut().expect("a row is an object");
                    fields.retain(|name, _| !T::moving().contains(&name.as_str()));
                }
                row
            })
            .collect()
    };
    for touched in [true, false] {
        assert_eq!(
            without_what_a_write_moves(plan.tracker.issues(), touched),
            without_what_a_write_moves(before.clone(), touched),
            "recorded items: {touched}"
        );
    }

    plan.is_valid(&rollout, "design-review");
    plan.is_valid(&budget, "design-approval");
    let shown = plan.ok(&["document", "show", &loose]);
    assert_eq!(shown["items"][0]["item"]["title"], "Loose");
    assert_eq!(
        plan.listed("document", &project),
        [
            (rollout, "Rollout".to_owned()),
            (budget, "Budget".to_owned()),
        ]
        .into()
    );
    assert_eq!(
        plan.listed("document", &over),
        [(retired, "Retired".to_owned())].into()
    );
    assert_eq!(plan.listed("task", &over), BTreeMap::new());
    assert_eq!(
        plan.listed("task", &project),
        [
            (left, "DESIGN: Left alone".to_owned()),
            (
                landed.at(&task),
                "DESIGNS: a title that only begins alike".to_owned()
            ),
        ]
        .into()
    );
}

/// The migration run again sends no write, and once more records what was written in between; an
/// item the tracker refuses is reported and stops no other; and nothing is read for a template
/// that every title fits, or for a source that holds no documents as issues.
pub fn a_migration_repeats_and_reports_what_it_could_not_record<T: DocumentTracker>(
    plan: &TitledPlan<T>,
) {
    let first = plan.document("First", None);
    let at = plan.copy().at(&first);
    plan.as_an_earlier_release_left(&at, "First");
    assert_eq!(
        named(&plan.migrated(&[]), "rewritten"),
        BTreeMap::from([(at.clone(), "DESIGN: First".to_owned())])
    );
    let mark = plan.tracker.served_count();
    assert_eq!(named(&plan.migrated(&[]), "rewritten"), BTreeMap::new());
    assert_eq!(plan.writes_since(mark), Vec::new());

    // What an engine not yet moved writes in between is all the next run records.
    let later = plan.document("Later", None);
    let later_at = plan.copy().at(&later);
    plan.as_an_earlier_release_left(&later_at, "Later");
    let recorded_before = plan.tracker.long_form(native(&at));
    assert_eq!(
        named(&plan.migrated(&[]), "rewritten"),
        BTreeMap::from([(later_at.clone(), "DESIGN: Later".to_owned())])
    );
    assert_eq!(plan.tracker.long_form(native(&at)), recorded_before);

    plan.as_an_earlier_release_left(&at, "First");
    plan.as_an_earlier_release_left(&later_at, "Later");
    plan.tracker.refuse_the_next_write_of(native(&at));
    let output = plan.migrate(&[]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let partly: Value = serde_json::from_slice(&output.stdout).expect("one JSON document");
    assert_eq!(
        named(&partly, "rewritten"),
        BTreeMap::from([(later_at.clone(), "DESIGN: Later".to_owned())])
    );
    assert_eq!(
        named(&partly, "failed"),
        BTreeMap::from([(at.clone(), "DESIGN: First".to_owned())])
    );
    let reason = partly["failed"][0]["reason"].as_str().expect("a reason");
    assert!(!reason.is_empty(), "{partly:#}");
    assert_eq!(plan.slot(&later_at)[TITLE_TEMPLATE], "DESIGN: {{ title }}");
    assert_eq!(plan.slot(&at).get(TITLE_TEMPLATE), None);

    let (said, sent) = plan.refused(&[
        "sources",
        "migrate",
        T::SOURCE,
        "--document-title",
        "{{ title }}",
    ]);
    assert!(said.contains("no text of its own"), "{said}");
    assert_eq!(sent, Vec::new());
    let mark = plan.tracker.served_count();
    let elsewhere = plan.ok(&[
        "sources",
        "migrate",
        "notes",
        "--document-title",
        "DESIGN: {{ title }}",
    ]);
    assert_eq!(named(&elsewhere, "rewritten"), BTreeMap::new());
    assert_eq!(plan.tracker.served_since(mark), Vec::new());
}

/// A document whose issue the migration has not recorded is refused by a copy — named, with what
/// records it, and before anything is written — and updates that same issue once it is.
pub fn a_copy_over_an_unrecorded_document_is_refused<T: DocumentTracker>(plan: &TitledPlan<T>) {
    let document = plan.document("Rollout", None);
    let at = plan.copy().at(&document);
    plan.as_an_earlier_release_left(&at, "Rollout");
    plan.edit_record(&document, |held| {
        held.replace("The finding: ", "What was found: ")
    });
    let held = plan.tracker.issues();
    let whole = [
        "project",
        "copy",
        "notes:launch",
        "--to",
        T::SOURCE,
        "--documents",
    ];
    let alone = ["document", "copy", &document, "--to", T::SOURCE];
    for copy in [&whole[..], &alone[..]] {
        for recreate in [false, true] {
            let mut arguments = copy.to_vec();
            if recreate {
                arguments.push("--recreate");
            }
            let (said, sent) = plan.refused(&arguments);
            assert!(
                said.contains(&at) && said.contains("onetaskgraph sources migrate"),
                "{arguments:?}: {said}"
            );
            assert_eq!(writes(sent), Vec::new(), "{arguments:?}");
            assert_eq!(plan.tracker.issues(), held, "{arguments:?}");
        }
    }

    plan.migrated(&[]);
    assert_eq!(plan.copy().at(&document), at);
    assert!(
        plan.tracker
            .long_form(native(&at))
            .contains("What was found: ")
    );
    assert_eq!(plan.shown(&at), "DESIGN: Rollout");
    assert_eq!(plan.tracker.issues().len(), held.len());
}

/// What a person recorded of a document stands when it is given a title template: a review of a
/// report and an approval of a design each check valid, where they were recorded and on the copy.
pub fn records_stand_when_a_title_template_is_given<T: DocumentTracker>(plan: &TitledPlan<T>) {
    let report = plan.document("Queue depth", None);
    let design = plan.document("Rollout", None);
    plan.attest(&report, "design-review");
    plan.attest(&design, "design-approval");
    let landed = plan.copy();
    for (document, stated) in [
        (&report, "SPIKE: {{ title }}"),
        (&design, "DESIGN: {{ title }}"),
    ] {
        plan.render(document, Some(stated));
    }
    plan.copy();
    assert_eq!(plan.shown(&landed.at(&report)), "SPIKE: Queue depth");
    assert_eq!(plan.shown(&landed.at(&design)), "DESIGN: Rollout");
    for (document, kind) in [(&report, "design-review"), (&design, "design-approval")] {
        plan.is_valid(document, kind);
        plan.is_valid(&landed.at(document), kind);
    }
}

/// A document made in the tracker itself takes its template's title template, and one
/// regenerated there follows it on the same issue: gained, taken from the nearest declaration of
/// a chain, and kept by a template stating none.
pub fn a_document_made_in_the_tracker_follows_its_template<T: DocumentTracker>(
    plan: &TitledPlan<T>,
) {
    let project = plan.copy().at("notes:launch");
    let create = |title: &str, template: &str| {
        plan.created(&[
            "document",
            "create",
            T::SOURCE,
            "--project",
            native(&project),
            "--title",
            title,
            "--template",
            template,
            "--no-interactive",
        ])
    };
    let spike = plan.template("spike", Some("SPIKE: {{ title }}"));
    let plain = plan.template("plain", None);
    let declared = create("Queue depth", &spike);
    assert_eq!(plan.shown(&declared), "SPIKE: Queue depth");
    assert_eq!(plan.slot(&declared)[TITLE_TEMPLATE], "SPIKE: {{ title }}");
    let at = create("Cold starts", &plain);
    assert_eq!(plan.shown(&at), "Cold starts");
    assert_eq!(plan.slot(&at)[TITLE_TEMPLATE], "{{ title }}");
    let held = plan.tracker.issues().len();

    // `over` extends a base stating another text, and states its own; `under` states none.
    let base = plan.templates.join("base.md");
    std::fs::write(
        &base,
        "---\nonetaskgraph_template: 1\ntitle_template: \"BASE: {{ title }}\"\n---\n\
         {% block body %}{% endblock %}\n",
    )
    .expect("a base template");
    let extending = |name: &str, lines: &str| {
        let path = plan.templates.join(format!("{name}.md"));
        std::fs::write(
            &path,
            format!(
                "---\nonetaskgraph_template: 1\n{lines}---\n{{% extends \"base.md\" %}}\
                 {{% block body %}}Measured.{{% endblock %}}\n"
            ),
        )
        .expect("an extending template");
        path.to_str().expect("a UTF-8 path").to_owned()
    };
    let over = extending("over", "title_template: \"OVER: {{ title }}\"\n");
    let under = extending("under", "");
    for (template, shown) in [
        (&spike, "SPIKE: Cold starts"),
        (&over, "OVER: Cold starts"),
        (&under, "BASE: Cold starts"),
        (&plain, "BASE: Cold starts"),
    ] {
        plan.ok(&[
            "document",
            "render",
            &at,
            "--template",
            template,
            "--search-path",
            plan.templates.to_str().expect("a UTF-8 path"),
            "--no-interactive",
        ]);
        assert_eq!(plan.shown(&at), shown, "{template}");
        assert_eq!(
            plan.listed("document", &project)[&at],
            "Cold starts",
            "{template}"
        );
        assert_eq!(plan.tracker.issues().len(), held, "{template}");
    }

    // A task rendered from a template that declares one is a task, and records none.
    let task = plan.created(&[
        "task",
        "create",
        T::SOURCE,
        "--project",
        native(&project),
        "--title",
        "Measure it",
        "--status",
        "todo",
        "--template",
        &spike,
        "--no-interactive",
    ]);
    assert_eq!(plan.shown(&task), "Measure it");
    assert_eq!(plan.slot(&task).get(TITLE_TEMPLATE), None);
    assert!(plan.listed("task", &project).contains_key(&task));
}

/// Every text that is not a title template, as front matter spells it, and a part of the rule a
/// refusal of it names.
pub const REFUSED_FORMS: [(&str, &str); 9] = [
    (r#""SPIKE""#, "leaves out"),
    (r#""{{ title }} of {{ title }}""#, "more than once"),
    (r#""{{ label }}: {{ title }}""#, "{{"),
    (r#""{{ title | upper }}""#, "{{"),
    (r#""{% if x %}{{ title }}""#, "{%"),
    (r#""{# note #}{{ title }}""#, "{#"),
    (r#""SPIKE:\n{{ title }}""#, "line break"),
    (r#"" SPIKE: {{ title }}""#, "white space"),
    ("7", "string"),
];

/// A title template that is not one is refused by key and rule wherever one is taken: in a
/// template's front matter and on a write of a document, with nothing sent to the tracker, and on
/// a read of an issue holding it. A title that only looks like a template is put in as it is.
pub fn a_malformed_title_template_is_refused_wherever_one_is_taken<T: DocumentTracker>(
    plan: &TitledPlan<T>,
) {
    let document = plan.document("Rollout", Some("SPIKE: {{ title }}"));
    let landed = plan.copy();
    let at = landed.at(&document);
    let project = landed.at("notes:launch");
    let held = plan.tracker.issues();
    for (stated, rule) in REFUSED_FORMS {
        let names = |said: &str, key: &str| {
            assert!(
                said.contains(key) && said.contains(rule),
                "{stated}: {said}"
            );
        };
        let template = plan.template_stating("broken", &format!("title_template: {stated}\n"));
        let (said, sent) = plan.refused(&[
            "document",
            "create",
            T::SOURCE,
            "--project",
            native(&project),
            "--title",
            "Broken",
            "--template",
            &template,
            "--no-interactive",
        ]);
        names(&said, "title_template");
        assert_eq!(writes(sent), Vec::new(), "{stated}");

        let value: Value = serde_json::from_str(stated).expect("each form is JSON too");
        plan.edit_record(&document, |held| {
            let mut lines: Vec<String> = held
                .lines()
                .filter(|line| !line.contains(TITLE_TEMPLATE))
                .map(str::to_owned)
                .collect();
            let metadata = lines
                .iter()
                .position(|line| line == "metadata:")
                .expect("the record has metadata");
            lines.insert(metadata + 1, format!("  \"{TITLE_TEMPLATE}\": {value}"));
            lines.join("\n") + "\n"
        });
        let (said, sent) = plan.refused(&["document", "copy", &document, "--to", T::SOURCE]);
        names(&said, TITLE_TEMPLATE);
        assert_eq!(sent, Vec::new(), "{stated}");
        assert_eq!(plan.tracker.issues(), held, "{stated}");
    }
    for (stated, rule) in REFUSED_FORMS {
        let value: Value = serde_json::from_str(stated).expect("each form is JSON too");
        plan.set_title_template(&at, Some(value));
        let (said, _) = plan.refused(&["document", "show", &at]);
        assert!(
            said.contains(TITLE_TEMPLATE) && said.contains(rule) && said.contains(native(&at)),
            "{stated}: {said}"
        );
    }
    plan.set_title_template(&at, Some(json!("SPIKE: {{ title }}")));

    let own = "What {{ title }} and {% raw %} mean";
    plan.state_in_record(&document, "SPIKE: {{ title }}");
    let braces = plan.document(own, Some("SPIKE: {{ title }}"));
    let braces_at = plan.copy().at(&braces);
    assert_eq!(plan.shown(&braces_at), format!("SPIKE: {own}"));
    assert_eq!(titled(&plan.listed("document", &project), &braces_at), own);
    let mark = plan.tracker.served_count();
    plan.copy();
    assert_eq!(plan.writes_since(mark), Vec::new());
}
