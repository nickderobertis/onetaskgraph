//! The command surface itself: what `--help` says, what `schema` emits, and what the
//! binary does when the thing it is writing to goes away.
//!
//! Nothing here reaches a source. The journeys that do are in the modules beside this
//! one, and they run against every row of the shared fixture table.

use assert_cmd::Command;
use predicates::str::contains;

use crate::common::Sandbox;

fn onetaskgraph() -> Command {
    let sandbox = Sandbox::new();
    let mut command = sandbox.command();
    command.current_dir(env!("CARGO_MANIFEST_DIR"));
    command
}

/// Every verb and flag the command surface owes, as `--help` must name them.
///
/// Listed here rather than asserted one at a time so that a verb added without help text
/// — or a flag renamed out from under the documentation — fails one obvious test.
const SURFACE: &[(&[&str], &[&str])] = &[
    (
        &["--help"],
        &[
            "sources",
            "task",
            "project",
            "label",
            "search",
            "schema",
            "config",
            "template",
            "cache",
            "--interactive",
            "--no-interactive",
        ],
    ),
    (&["help", "sources"], &["list", "fields", "route"]),
    (&["help", "cache"], &["clear"]),
    (&["help", "cache", "clear"], &["[SOURCE]", "--json"]),
    (&["help", "task", "show"], &["--pin", "--no-comments"]),
    (&["help", "task", "show-many"], &["--pin", "--no-comments"]),
    (&["help", "task", "project-human"], &["--input"]),
    (&["help", "task", "comment", "list"], &["--pin"]),
    (&["help", "task", "deps"], &["--pin", "--direction"]),
    (&["help", "project", "deps"], &["--pin", "--direction"]),
    (&["help", "task", "comment", "add"], &["--expect"]),
    (&["help", "task", "priority", "set"], &["--expect"]),
    (&["help", "task", "copy"], &["--expect", "--target-task"]),
    (
        &["help", "sources", "route"],
        &["<SOURCE>", "--repository", "--json"],
    ),
    (
        &["help", "sources", "fields"],
        &["<SOURCE>", "--apply", "--json"],
    ),
    (
        &["help", "task", "list"],
        &[
            "--source",
            "--label",
            "--not-label",
            "--status",
            "--priority",
            "--project",
            "--members",
            "--no-project",
            "--search",
            "--in",
            "--limit",
            "--page",
            "--explain",
            "--allow-partial",
            "--json",
        ],
    ),
    (&["help", "task", "show"], &["<ID>"]),
    (
        &["help", "task", "comment"],
        &["add", "list", "edit", "delete"],
    ),
    (
        &["help", "task", "comment", "add"],
        &["<ID>", "--body-file", "--author", "--json"],
    ),
    (&["help", "task", "comment", "list"], &["<ID>", "--json"]),
    (
        &["help", "task", "comment", "edit"],
        &["<ID>", "<COMMENT-ID>", "--body-file", "--json"],
    ),
    (
        &["help", "task", "comment", "delete"],
        &["<ID>", "<COMMENT-ID>", "--json"],
    ),
    (&["help", "task", "deps"], &["--direction", "<ID>"]),
    (&["help", "task", "priority"], &["set"]),
    (
        &["help", "task", "priority", "set"],
        &["<ID>", "<PRIORITY>"],
    ),
    (&["help", "task", "content"], &["set"]),
    (&["help", "task", "content", "set"], &["<ID>", "--file"]),
    (
        &["help", "project", "list"],
        &[
            "--source",
            "--label",
            "--status",
            "--search",
            "--in",
            "--limit",
            "--origin",
            "--metadata",
        ],
    ),
    (
        &["help", "document", "list"],
        &[
            "--source",
            "--label",
            "--not-label",
            "--search",
            "--in",
            "--project",
            "--no-project",
            "--metadata",
            "--limit",
        ],
    ),
    (&["help", "project", "show"], &["<ID>"]),
    (&["help", "project", "deps"], &["--direction", "<ID>"]),
    (
        &["help", "project", "graph"],
        &[
            "<ID>",
            "--format",
            "--direction",
            "--group-by",
            "flowchart TD",
            ":::external",
            "classDef external stroke-dasharray: 5 5",
            "subgraph g<j>",
            "\"schema_version\": 1",
            "#quot;",
        ],
    ),
    (&["help", "label", "list"], &["--source"]),
    (&["help", "search"], &["--in", "--kind", "<TEXT>"]),
    (&["help", "template"], &["variables", "render", "validate"]),
    (
        &["help", "template", "validate"],
        &[
            "<FILE>",
            "--search-path",
            "--template-loader",
            "--answers",
            "--var",
            "--partial",
            "--json",
        ],
    ),
    (
        &["help", "template", "variables"],
        &["<FILE>", "--search-path", "--template-loader", "--json"],
    ),
    (
        &["help", "template", "render"],
        &[
            "<FILE>",
            "--search-path",
            "--template-loader",
            "--answers",
            "--var",
            "--no-interactive",
            "--json",
        ],
    ),
    (&["help", "task"], &["create", "render", "answers"]),
    (
        &["help", "task", "create"],
        &[
            "<SOURCE>",
            "--project",
            "--title",
            "--template",
            "--search-path",
            "--template-loader",
            "--answers",
            "--var",
            "--body-file",
            "--status",
            "--label",
            "--repository",
            "--depends-on",
            "--delivers",
            "--metadata",
            "--json",
        ],
    ),
    (
        &["help", "task", "render"],
        &[
            "<ID>",
            "--template",
            "--search-path",
            "--template-loader",
            "--answers",
            "--var",
            "--unset",
            "--dry-run",
            "--json",
        ],
    ),
    (&["help", "task", "answers"], &["<ID>", "--json"]),
    (
        &["help", "task", "assets"],
        &["<SOURCE:ID>", "--output-dir", "--json"],
    ),
    (&["help", "document"], &["create", "render", "answers"]),
    (
        &["help", "document", "create"],
        &[
            "<SOURCE>",
            "--project",
            "--title",
            "--id",
            "--template",
            "--template-loader",
            "--answers",
            "--var",
            "--body-file",
            "--label",
            "--repository",
            "--metadata",
            "--json",
        ],
    ),
    (
        &["help", "document", "render"],
        &[
            "<ID>",
            "--template",
            "--template-loader",
            "--var",
            "--unset",
            "--dry-run",
        ],
    ),
    (&["help", "document", "answers"], &["<ID>", "--json"]),
];

#[test]
fn help_names_every_verb_and_flag_the_command_surface_owes() {
    for (arguments, expected) in SURFACE {
        let assertion = onetaskgraph().args(*arguments).assert().success();
        let rendered = String::from_utf8_lossy(&assertion.get_output().stdout).into_owned();
        for name in *expected {
            assert!(
                rendered.contains(name),
                "`onetaskgraph {}` does not mention {name}:\n{rendered}",
                arguments.join(" ")
            );
        }
    }
}

#[test]
fn a_project_list_has_no_project_filter_because_a_project_has_no_project() {
    let assertion = onetaskgraph()
        .args(["help", "project", "list"])
        .assert()
        .success();
    let rendered = String::from_utf8_lossy(&assertion.get_output().stdout).into_owned();
    assert!(!rendered.contains("--no-project"), "{rendered}");
}

#[test]
fn version_reports_the_crate_version_on_stdout_and_exits_zero() {
    let output = onetaskgraph()
        .arg("--version")
        .assert()
        .success()
        .get_output()
        .clone();

    let stdout = String::from_utf8(output.stdout).expect("utf-8");
    assert_eq!(
        stdout.trim(),
        format!("onetaskgraph {}", env!("CARGO_PKG_VERSION")),
        "--version must report the version this binary was built at"
    );
    assert!(output.stderr.is_empty(), "success stays quiet on stderr");
}

#[test]
fn help_names_the_product_and_every_verb_the_binary_answers() {
    onetaskgraph()
        .arg("--help")
        .assert()
        .success()
        .stdout(contains(
            "One interface over the ticketing systems your work lives in.",
        ))
        .stdout(contains("Usage: onetaskgraph [OPTIONS] <COMMAND>"))
        .stdout(contains("--version"))
        .stderr(predicates::str::is_empty());
}

#[test]
fn help_for_one_verb_explains_that_verb() {
    onetaskgraph()
        .args(["help", "schema"])
        .assert()
        .success()
        .stdout(contains("JSON Schema bundle"))
        .stdout(contains("Usage: onetaskgraph schema"));
}

#[test]
fn schema_emits_a_bundle_covering_every_contract_root_and_plugin_config() {
    // Both SDKs are generated from this document, so it is emitted by the running
    // binary rather than committed: the schema and the types that serialise are
    // the same types and cannot drift.
    let output = onetaskgraph()
        .arg("schema")
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(output.stderr.is_empty(), "success stays quiet on stderr");

    let bundle: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("schema output is valid JSON");

    assert_eq!(bundle["version"], 85);
    // Version 85: an item a migration recorded as a document carries the title its tracker shows.
    let migrated = bundle["roots"]["StoredFormsMigrated"].to_string();
    assert!(migrated.contains(r#""title":"#), "{migrated}");
    // Version 84: a review binds the image content it approved, and a record that predates
    // that is void `images-unbound` over a local image.
    assert!(
        bundle["roots"]["VoidReason"]
            .to_string()
            .contains("images-unbound"),
        "{}",
        bundle["roots"]["VoidReason"]
    );
    // Version 83: an asset's content type admits a file that is not an image, a `linear`
    // source's `plans`, and a copy's `via` admits `into`.
    let html_admitted = bundle["roots"]["Asset"]["$defs"]["AssetContentType"]["oneOf"]
        .as_array()
        .expect("content types")
        .iter()
        .any(|word| word["const"] == "text/html");
    assert!(html_admitted, "{:#}", bundle["roots"]["Asset"]);
    let linear = &bundle["plugin_config"]["linear"];
    assert!(linear["properties"]["plans"].is_object(), "{linear:#}");
    // Version 80: an attestation's `digest_version`, the digest its `content_digest` is.
    let attestation = &bundle["roots"]["Attestation"];
    assert!(
        attestation["properties"]["digest_version"].is_object(),
        "{attestation:#}"
    );
    // Version 79: a `github-projects` source's `web_origin`, the web host its issue links use.
    let github = &bundle["plugin_config"]["github-projects"];
    assert!(github["properties"]["web_origin"].is_object(), "{github:#}");
    // Version 78: an asset's content type admits `image/svg+xml`, for a `.svg` name.
    let svg_admitted = bundle["roots"]["Asset"]["$defs"]["AssetContentType"]["oneOf"]
        .as_array()
        .expect("AssetContentType is a oneOf")
        .iter()
        .any(|variant| variant["const"] == "image/svg+xml");
    assert!(svg_admitted, "{:#}", bundle["roots"]["Asset"]);
    // Version 77: a Linear source states what a write needing a new project does.
    let linear = &bundle["roots"]["LinearConfig"];
    assert_eq!(
        linear["properties"]["new_projects"]["anyOf"][0]["$ref"], "#/$defs/LinearNewProjects",
        "{linear:#}"
    );
    let values: Vec<&serde_json::Value> = linear["$defs"]["LinearNewProjects"]["oneOf"]
        .as_array()
        .expect("LinearNewProjects is a oneOf")
        .iter()
        .map(|value| &value["const"])
        .collect();
    assert_eq!(values, ["reuse", "create"], "{linear:#}");
    // Version 76: a document approval's answer, its request and the note its record keeps.
    let approval = &bundle["roots"]["DocumentApproval"];
    assert_eq!(
        approval["required"],
        serde_json::json!(["board_copy", "key"])
    );
    assert_eq!(
        approval["$defs"]["ApprovalKey"]["pattern"],
        "^v1:[0-9a-f]{64}$"
    );
    let request = &bundle["roots"]["DocumentApprovalRequest"];
    assert_eq!(request["additionalProperties"], false, "{request:#}");
    assert!(bundle["roots"]["ApprovalNote"]["properties"]["on_behalf_of"].is_object());
    // Version 75: a task listing's projected matches and values, and each commented task.
    assert!(bundle["roots"]["TaskQuery"]["properties"]["projected"].is_object());
    assert!(bundle["roots"]["CommentsSince"]["properties"]["tasks"].is_object());
    // Version 74: a sweep reports projects and documents, and how it reached each kind.
    let coverage = &bundle["roots"]["SweepReport"]["$defs"]["SweepCoverage"];
    assert!(coverage["properties"]["kinds"].is_object(), "{coverage:#}");
    // Version 73: what `template validate` answers with, a refusal's variable and pointer
    // present as `null` where it names neither.
    let validation = &bundle["roots"]["TemplateValidation"];
    assert!(
        validation["properties"]["valid"].is_object(),
        "{validation}"
    );
    // `any` is appended, never inserted: both SDKs generate their enum from this order.
    let item_types: Vec<&str> = bundle["roots"]["ItemType"]["oneOf"]
        .as_array()
        .expect("an item vocabulary")
        .iter()
        .filter_map(|branch| branch["const"].as_str())
        .collect();
    assert_eq!(item_types, ["string", "object", "any"], "{item_types:?}");
    // Version 71: a find search's `limit`, at least 1, and its answer's `limited`.
    let find_query =
        bundle["roots"]["FindRequest"]["$defs"]["FindQuery"]["properties"]["limit"].clone();
    assert_eq!(find_query["minimum"], 1, "{find_query:#}");
    let limited =
        bundle["roots"]["FoundTasks"]["$defs"]["FindAnswer"]["properties"]["limited"].clone();
    assert_eq!(limited["default"], false, "{limited:#}");
    // Version 70: the `in-review` status category, right after `in-progress`.
    let words: Vec<&str> = bundle["roots"]["StatusCategory"]["oneOf"]
        .as_array()
        .expect("a status vocabulary")
        .iter()
        .filter_map(|branch| branch["const"].as_str())
        .collect();
    let at = |word: &str| words.iter().position(|w| *w == word);
    assert_eq!(
        at("in-review"),
        at("in-progress").map(|i| i + 1),
        "{words:?}"
    );
    // Version 69: a duplicate close's `duplicate_of`, on a targeted update and on an
    // `update-many` entry, and the `duplicate-of` field it reports written.
    assert!(bundle["roots"]["TaskUpdate"]["properties"]["duplicate_of"].is_object());
    assert!(
        bundle["roots"]["UpdateBatch"]["$defs"]["UpdateBatchItem"]["properties"]["duplicate_of"]
            .is_object()
            || bundle["roots"]["UpdateBatch"]
                .to_string()
                .contains("duplicate_of")
    );
    // Version 68: `SourceQuota`, what `sources quota` answers, and the reading inside it.
    assert_eq!(
        bundle["roots"]["SourceQuota"]["required"],
        serde_json::json!(["source", "resources"])
    );
    assert_eq!(
        bundle["roots"]["QuotaReading"]["required"],
        serde_json::json!(["resource", "limit", "remaining", "used", "resets_at"])
    );
    // Version 67: `StoredFormsMigrated`, what `sources migrate` answers.
    for member in ["source", "dry_run", "rewritten", "current", "failed"] {
        assert!(
            bundle["roots"]["StoredFormsMigrated"]["properties"][member].is_object(),
            "a migration report names {member}"
        );
    }
    // Version 66: `TaskContentDigest`, what `task digest` answers.
    assert_eq!(
        bundle["roots"]["TaskContentDigest"]["required"],
        serde_json::json!(["id", "content_digest", "excludes"]),
        "a content digest names its task, its digest and its exclusions"
    );
    // Version 65: a `project graph` node's `location`.
    assert!(
        bundle["roots"]["ProjectGraph"]["$defs"]["GraphNode"]["properties"]["location"].is_object(),
        "a ProjectGraph node names its location"
    );
    // Version 64: a Linear configuration's `metadata_fields`.
    assert!(
        bundle["roots"]["LinearConfig"]["properties"]["metadata_fields"].is_object(),
        "LinearConfig takes metadata_fields"
    );
    // Version 63: what `task assignee set` answers, and assignees on a task, its update, a
    // batch update and a copy outcome.
    assert!(
        bundle["roots"]["TaskAssigneeSet"].is_object(),
        "TaskAssigneeSet is a root"
    );
    // Version 62: the relation calls' documents and outcomes.
    for root in [
        "ParentBatch",
        "ParentsSet",
        "LinkBatch",
        "LinksWritten",
        "TaskRelations",
    ] {
        assert!(bundle["roots"][root].is_object(), "{root} is a root");
    }
    assert!(bundle["roots"]["HumanTaskProjection"].is_object());
    assert!(bundle["roots"]["HumanTaskProjected"].is_object());
    assert!(bundle["roots"]["LocateReport"].is_object());
    assert_eq!(
        bundle["roots"]["SourceRoute"]["properties"]["reachable"]["type"], "array",
        "{:#}",
        bundle["roots"]["SourceRoute"]
    );
    // Version 47: the `content` a `task content set` answers the task then holds.
    // Version 45: the opaque dependency endpoint, and a dependency read's `unanswered` naming a
    // designator no configured source is.
    assert!(
        bundle["roots"]["QueryResponseOfQualifiedEdge"]["$defs"]
            .get("UnresolvedDesignator")
            .is_some(),
        "{:#}",
        bundle["roots"]["QueryResponseOfQualifiedEdge"]["$defs"]
    );
    // Version 46: the projection map a private destination project records, and the view a
    // task's status set mirrored its category to.
    assert_eq!(
        bundle["roots"]["PublicProjections"]["required"],
        serde_json::json!(["schema_version", "tasks"])
    );
    for root in ["TaskStatusSet", "TaskUpdated"] {
        assert!(
            bundle["roots"][root]["properties"]["projection"].is_object(),
            "{root}"
        );
    }
    // Version 42: each closure item's `kind`, the project item a holding or a contradiction can
    // carry, and what `project status set` answers with.
    for root in ["IssueCompleted", "StatusReconciled"] {
        assert!(
            bundle["roots"][root].to_string().contains("\"kind\""),
            "{root} names each item's kind"
        );
    }
    assert!(bundle["roots"]["HeldTask"]["properties"]["kind"].is_object());
    for root in ["ProjectStatusSet", "ContradictedItem"] {
        assert!(bundle["roots"][root].is_object(), "{root} is a root");
    }
    assert!(
        bundle["commands"]
            .as_array()
            .is_some_and(|commands| commands.contains(&serde_json::json!("project status set"))),
        "project status set writes machine output"
    );
    // Version 41: the two capabilities `task status reconcile` and `task status complete` are
    // asked through, and the documents both verbs answer with.
    for member in ["reconcile_status", "complete_by_issue"] {
        assert!(
            bundle["roots"]["Capabilities"]["properties"][member].is_object(),
            "Capabilities declares {member}"
        );
    }
    for root in ["StatusesReconciled", "IssuesCompleted", "IssueRef"] {
        assert!(bundle["roots"][root].is_object(), "{root} is a root");
    }
    // Version 40: the sources a layer refines but no layer gives a plugin, named by
    // `config show` and left out of the wire when there are none.
    assert_eq!(
        bundle["roots"]["EffectiveConfig"]["properties"]["incomplete_sources"]["type"],
        "array"
    );
    assert!(
        !bundle["roots"]["EffectiveConfig"]["required"]
            .as_array()
            .expect("EffectiveConfig names its required members")
            .contains(&serde_json::json!("incomplete_sources")),
        "an absent list reads back as none"
    );
    // Version 39: a dependency answer's and a project graph's `unanswered`, left out of the
    // wire when every source answered.
    for root in ["ProjectGraph", "QueryResponseOfQualifiedEdge"] {
        let schema = &bundle["roots"][root];
        assert!(schema["properties"]["unanswered"].is_object(), "{root}");
        assert!(
            !schema["required"]
                .as_array()
                .is_some_and(|required| required.iter().any(|name| name == "unanswered")),
            "{root}: a complete answer leaves it out"
        );
    }
    // Version 38: a project's and a document's change token, left out of the wire when absent.
    for root in ["Project", "Document"] {
        assert!(
            bundle["roots"][root]["properties"]["version"].is_object(),
            "{root} carries its version"
        );
    }
    // Version 35: a `github-projects` source's `metadata_fields`, in its configuration and in
    // the `FieldsReport` `sources fields` answers with.
    assert!(
        bundle["plugin_config"]["github-projects"]["properties"]["metadata_fields"].is_object()
    );
    assert!(bundle["roots"]["FieldsReport"]["properties"]["metadata_fields"].is_object());
    assert!(
        bundle["roots"]["FailureDocument"].is_object(),
        "the document a failed command writes under machine output is a root"
    );
    assert_eq!(
        bundle["commands"],
        serde_json::json!([
            "schema",
            "config show",
            "sources list",
            "sources status-options",
            "sources fields",
            "sources route",
            "sources sanitize",
            "sources migrate",
            "sources quota",
            "task list",
            "task show",
            "task show-many",
            "task deps",
            "task copy",
            "task locate",
            "task comment add",
            "task comment list",
            "task comment edit",
            "task comment delete",
            "task comment add-many",
            "task comments",
            "task find",
            "task update-many",
            "task parent set-many",
            "task link add-many",
            "task link remove-many",
            "task relations",
            "task status set",
            "task status reconcile",
            "task status complete",
            "task priority set",
            "task assignee set",
            "task content set",
            "task metadata set",
            "task attest",
            "task attestation check",
            "task digest",
            "task update",
            "task create",
            "task render",
            "task answers",
            "task assets",
            "task project-human",
            "project list",
            "project show",
            "project deps",
            "project graph",
            "project copy",
            "project metadata set",
            "project attest",
            "project attestation check",
            "project attestation check-all",
            "project status set",
            "project create",
            "project render",
            "project answers",
            "document list",
            "document show",
            "document copy",
            "document metadata set",
            "document attest",
            "document attestation check",
            "document approval snapshot",
            "document approval record",
            "document approval undo",
            "document create",
            "document render",
            "document answers",
            "label list",
            "search",
            "cache clear",
            "template variables",
            "template render",
            "template validate"
        ])
    );

    let roots = bundle["roots"].as_object().expect("roots is an object");
    for root in [
        "Task",
        "Project",
        "Label",
        "Capabilities",
        "TaskQuery",
        "ProjectQuery",
        "PageOfTask",
        "SourceError",
        "GlobalId",
        "QueryPlan",
        "SourcePlan",
        "Predicate",
        "QualifiedTask",
        "QueryResponseOfQualifiedTask",
        "StatusOptionsReport",
        "FieldsReport",
        // What `sources fields` writes for a `linear` source, and that source's configuration,
        // whose `status_mapping` and `project` a caller writing one models by name.
        "StatusNamesReport",
        "LinearConfig",
        // The one `status_mapping` grammar both network sources are configured with.
        "StatusMapping",
        "Priority",
        "TaskPrioritySet",
        "TaskContentSet",
        "Document",
        "Location",
        "DocumentQuery",
        "PageOfDocument",
        "QualifiedDocument",
        "QueryResponseOfQualifiedDocument",
        "CopyReport",
        "CopyOutcome",
        "CopyAction",
        "SearchHit",
        "SourceListing",
        "SourceListings",
        "PageToken",
        // `config show --json` emits an EffectiveConfig, so an SDK is generated
        // against it from here like every other machine-readable output.
        "EffectiveConfig",
        "Setting",
        "Origin",
        "SecretsReport",
        // What `task render` and `document render`, and `task answers` and `document
        // answers`, answer with, and the provenance entry a rendered item records.
        "Regenerated",
        "TemplateAnswers",
        "TemplateProvenance",
        // What `task update` is given and answers with, the field vocabulary it reports
        // in, and the outcome a plugin answers a targeted update with.
        "TaskUpdate",
        "TaskUpdated",
        "UpdatedField",
        "TaskUpdateOutcome",
    ] {
        let schema = &roots[root];
        assert!(schema.is_object(), "the bundle is missing {root}");
        // Each root is a self-describing JSON Schema document, which is what a
        // generator needs in order to emit a model from it.
        assert!(
            schema["$schema"].is_string(),
            "{root} is not a self-describing schema document"
        );
    }

    let plugins = bundle["plugin_config"]
        .as_object()
        .expect("plugin_config is an object");
    for kind in ["github-projects", "in-memory", "linear", "local-md"] {
        assert!(
            plugins[kind].is_object(),
            "the registry can name {kind}, so the bundle must carry its config schema"
        );
    }
}

#[test]
fn schema_output_is_stable_across_runs_so_a_generator_can_diff_it() {
    let first = onetaskgraph()
        .arg("schema")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let second = onetaskgraph()
        .arg("schema")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert_eq!(first, second, "the bundle must not vary between runs");
}

#[test]
fn help_documents_the_exit_codes_a_caller_scripts_against() {
    onetaskgraph()
        .arg("--help")
        .assert()
        .success()
        .stdout(contains("Exit codes: `0` on success"))
        .stdout(contains("`2` when the invocation itself was wrong"))
        .stdout(contains("`4` when a query succeeded for some sources"));
}

/// The emitted schema of one root, from a bundle `onetaskgraph schema` printed.
fn root_of<'a>(bundle: &'a serde_json::Value, root: &str) -> &'a serde_json::Value {
    let schema = &bundle["roots"][root];
    assert!(schema.is_object(), "the bundle has no root {root}");
    schema
}

/// `schema` with a `$ref` into its root's own `$defs` followed, once.
fn resolved<'a>(
    root: &'a serde_json::Value,
    schema: &'a serde_json::Value,
) -> &'a serde_json::Value {
    schema["$ref"]
        .as_str()
        .and_then(|reference| reference.strip_prefix("#/$defs/"))
        .map_or(schema, |name| &root["$defs"][name])
}

/// The property names of an object schema.
fn keys(schema: &serde_json::Value) -> Vec<String> {
    schema["properties"]
        .as_object()
        .map(|properties| properties.keys().cloned().collect())
        .unwrap_or_default()
}

/// Every member a root's document carries: its own properties, those of the objects each array
/// property lists, and theirs in turn (`TaskRelations` lists an item's links inside each item)
/// — the shape a relation verb's help spells out.
fn members(root: &serde_json::Value) -> std::collections::BTreeSet<String> {
    fn walk(
        root: &serde_json::Value,
        schema: &serde_json::Value,
        names: &mut std::collections::BTreeSet<String>,
    ) {
        for name in keys(schema) {
            let listed = resolved(root, &schema["properties"][&name]["items"]);
            names.insert(name);
            walk(root, listed, names);
        }
    }
    let mut names = std::collections::BTreeSet::new();
    walk(root, root, &mut names);
    names
}

/// Every `const` a named `$defs` vocabulary of `root` admits.
fn vocabulary(root: &serde_json::Value, def: &str) -> std::collections::BTreeSet<String> {
    let schema = &root["$defs"][def];
    assert!(schema.is_object(), "no {def} in {root}");
    schema["oneOf"]
        .as_array()
        .or_else(|| schema["enum"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|variant| variant["const"].as_str().or_else(|| variant.as_str()))
        .map(str::to_owned)
        .collect()
}

/// The words a help text sets in a given pair of delimiters, one token each.
fn delimited(help: &str, open: char, close: char) -> std::collections::BTreeSet<String> {
    let mut words = std::collections::BTreeSet::new();
    let mut rest = help;
    while let Some(start) = rest.find(open) {
        let after = &rest[start + open.len_utf8()..];
        let Some(end) = after.find(close) else {
            break;
        };
        words.insert(after[..end].to_owned());
        rest = &after[end + close.len_utf8()..];
    }
    words
}

/// One relation verb, as its help is held to the schema.
struct RelationVerb {
    /// The verb's path under `onetaskgraph help`.
    path: &'static [&'static str],
    /// The roots its help names as the documents it reads and answers; empty for a verb whose
    /// help names its documents by another verb's.
    roots: &'static [&'static str],
    /// The root and `$defs` name of the words its answers use.
    vocabulary: (&'static str, &'static str),
    /// Words of that vocabulary the verb never answers.
    never: &'static [&'static str],
}

#[test]
fn each_relation_verb_s_help_names_exactly_the_members_and_outcomes_its_schema_roots_carry() {
    // Each relation verb's help spells out the documents it reads and answers, and the words
    // its answers use. This holds that prose to the roots `onetaskgraph schema` emits, both
    // ways: a member or a vocabulary word the help names that the schema does not carry fails,
    // and so does one the schema gains that the help does not name — unless the verb is stated
    // here never to answer it.
    let output = onetaskgraph().arg("schema").output().expect("schema runs");
    assert!(output.status.success());
    let bundle: serde_json::Value = serde_json::from_slice(&output.stdout).expect("JSON");
    let verbs = [
        RelationVerb {
            path: &["task", "parent", "set-many"],
            roots: &["ParentBatch", "ParentsSet"],
            vocabulary: ("ParentsSet", "ParentOutcome"),
            never: &[],
        },
        RelationVerb {
            path: &["task", "link", "add-many"],
            roots: &["LinkBatch", "LinksWritten"],
            vocabulary: ("LinksWritten", "LinkOutcome"),
            never: &["absent"],
        },
        RelationVerb {
            path: &["task", "link", "remove-many"],
            roots: &[],
            vocabulary: ("LinksWritten", "LinkOutcome"),
            never: &["exists"],
        },
        RelationVerb {
            path: &["task", "relations"],
            roots: &["TaskRelations"],
            vocabulary: ("TaskRelations", "OtherEnd"),
            never: &[],
        },
    ];
    // A write's screening report is stated under its own root, `Sanitization`, wherever a write
    // carries one, rather than in each verb's help.
    let stated_elsewhere = ["sanitization"];
    for RelationVerb {
        path,
        roots,
        vocabulary: (vocabulary_root, vocabulary_def),
        never,
    } in verbs
    {
        let mut args = vec!["help"];
        args.extend(path);
        let output = onetaskgraph().args(&args).output().expect("help runs");
        assert!(output.status.success(), "{path:?}");
        let help = String::from_utf8(output.stdout).expect("UTF-8");
        let named = |schema_root: &str| help.contains(&format!("`{schema_root}`"));

        if !roots.is_empty() {
            let mut carried = std::collections::BTreeSet::new();
            for schema_root in roots {
                assert!(named(schema_root), "{path:?} names {schema_root}: {help}");
                carried.extend(members(root_of(&bundle, schema_root)));
            }
            for elsewhere in stated_elsewhere {
                carried.remove(elsewhere);
            }
            let spelled = delimited(&help, '"', '"');
            assert_eq!(
                spelled, carried,
                "{path:?}: the members its help spells out"
            );
        }

        let words = vocabulary(root_of(&bundle, vocabulary_root), vocabulary_def);
        // The verb's own description, which is what names its answers; its arguments' text
        // follows `Usage:`.
        let description = help.split("Usage:").next().unwrap_or_default();
        let backticked: std::collections::BTreeSet<String> = delimited(description, '`', '`')
            .into_iter()
            .filter(|word| {
                !word.is_empty() && word.chars().all(|c| c.is_ascii_lowercase() || c == '-')
            })
            .filter(|word| !["null", "parent", "sub_issues"].contains(&word.as_str()))
            .collect();
        let expected: std::collections::BTreeSet<String> = words
            .iter()
            .filter(|word| !never.contains(&word.as_str()))
            .cloned()
            .collect();
        assert_eq!(
            backticked, expected,
            "{path:?}: the {vocabulary_def} words its help names"
        );
    }
}

/// `/dev/full` accepts a write and then fails it with ENOSPC, which is the one portable
/// way to make the real binary's stdout fail deterministically. It is Linux-only, so this
/// journey is too; the same two failure paths are covered in-process on every platform by
/// the unit tests beside `emit_schema`.
#[cfg(target_os = "linux")]
#[test]
fn a_failed_write_to_stdout_exits_one_and_names_the_problem_on_stderr() {
    use std::fs::OpenOptions;
    use std::process::Stdio;

    let full = OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .expect("/dev/full exists on Linux");

    let sandbox = Sandbox::new();
    let output = sandbox
        .subprocess(onetaskgraph_e2e_support::binary())
        .arg("schema")
        .stdout(Stdio::from(full))
        .stderr(Stdio::piped())
        .output()
        .expect("the binary runs");

    // 1, not 2: the invocation was correct and the run failed. A caller scripting around
    // this has to be able to tell those apart.
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("onetaskgraph: could not write the schema bundle"),
        "{stderr}"
    );
    assert!(!stderr.contains("panicked"), "{stderr}");
}

#[test]
fn an_unknown_verb_exits_non_zero_and_names_the_problem_on_stderr() {
    onetaskgraph()
        .arg("teleport")
        .assert()
        .failure()
        .code(2)
        .stderr(contains("unrecognized subcommand"))
        .stderr(contains("--help"));
}

#[test]
fn an_unknown_flag_exits_non_zero_and_names_the_problem_on_stderr() {
    onetaskgraph()
        .args(["schema", "--everything"])
        .assert()
        .failure()
        .code(2)
        .stderr(contains("unexpected argument"));
}

/// `--project` and `--no-project` ask for opposite things, so asking for both is refused.
///
/// A task is in a project or it is in none, and a filter cannot keep both sets at once. The
/// two flags are declared mutually exclusive, and a declaration nothing invokes is a
/// declaration that can be dropped in a refactor without anything noticing — so this drives
/// the pair the way a user types them and asserts the invocation exit code and the
/// diagnostic naming both flags, rather than trusting the attribute.
#[test]
fn asking_for_a_project_and_for_no_project_at_once_is_refused_as_a_bad_invocation() {
    onetaskgraph()
        .args(["task", "list", "--project", "P-1", "--no-project"])
        .assert()
        .failure()
        .code(2)
        .stderr(contains("--project"))
        .stderr(contains("cannot be used with"))
        .stderr(contains("--no-project"));
}

#[test]
fn no_verb_at_all_exits_non_zero_and_points_at_help() {
    onetaskgraph()
        .assert()
        .failure()
        .code(2)
        .stderr(contains("Usage: onetaskgraph"));
}

#[test]
fn a_closed_stdout_never_panics_however_the_race_lands() {
    // A user pipes `onetaskgraph schema | head -1`; the downstream end closes
    // early. The binary must report it, not panic and not exit zero having
    // written a truncated bundle.
    use std::io::Read as _;
    use std::process::Stdio;

    let sandbox = Sandbox::new();
    let mut child = sandbox
        .subprocess(onetaskgraph_e2e_support::binary())
        .arg("schema")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary starts");

    drop(child.stdout.take().expect("stdout is piped"));

    let mut stderr = String::new();
    child
        .stderr
        .take()
        .expect("stderr is piped")
        .read_to_string(&mut stderr)
        .expect("stderr reads");
    let status = child.wait().expect("the process exits");

    // Either the write landed before the reader vanished (success) or it failed,
    // in which case the binary says so and exits non-zero — never a panic.
    assert!(
        !stderr.contains("panicked"),
        "a closed pipe must not panic: {stderr}"
    );
    if !status.success() {
        assert!(
            stderr.contains("onetaskgraph: could not write the schema bundle"),
            "{stderr}"
        );
    }
}

/// Wait until `path` can actually be executed.
///
/// The tests of one target run as threads of one process, and a copy made by one thread
/// races every other thread's spawn: `fs::copy` holds a write descriptor, `fork` puts a
/// copy of it in the child's table, and the kernel refuses `execve` on a file anything
/// has open for writing — `ETXTBSY` — before close-on-exec ever gets a chance to run.
/// Nothing in this test's own code can prevent that, because the descriptor belongs to a
/// different test; the window is a few microseconds wide and closes on its own.
///
/// So this waits for it rather than failing the suite over a race it does not own, and
/// fails loudly if the file is still not executable after a wait no real one would need.
fn runnable(path: &std::path::Path) {
    let mut last = None;
    for _ in 0..200 {
        match std::process::Command::new(path).arg("--version").output() {
            Ok(_) => return,
            Err(error) => {
                last = Some(error);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
    panic!(
        "the copied binary would not run after two seconds: {}",
        last.expect("the loop ran at least once")
    );
}

#[test]
fn help_names_the_product_however_the_executable_on_disk_is_named() {
    // Windows appends `.exe` to the file, and clap takes its usage line from argv[0]
    // unless told otherwise — so without a pinned `bin_name` the help there would name
    // `onetaskgraph.exe`, a command no document tells a user to type. Copying the real
    // binary under another file name reproduces that condition on every platform.
    let dir = tempfile::tempdir().expect("a temporary directory");
    let renamed = dir.path().join(format!(
        "onetaskgraph-under-another-name{}",
        std::env::consts::EXE_SUFFIX
    ));
    std::fs::copy(onetaskgraph_e2e_support::binary(), &renamed).expect("the binary copies");
    runnable(&renamed);

    Command::new(&renamed)
        .arg("--help")
        .assert()
        .success()
        .stdout(contains("Usage: onetaskgraph [OPTIONS] <COMMAND>"));

    Command::new(&renamed)
        .args(["help", "schema"])
        .assert()
        .success()
        .stdout(contains("Usage: onetaskgraph schema"));
}

/// The README section that documents the command surface, read from the repository.
///
/// A path relative to this crate's manifest rather than the working directory, because a
/// test's working directory is the crate root and the document is two levels above it.
fn readme() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../README.md")
        .canonicalize()
        .expect("the README sits at the repository root");
    std::fs::read_to_string(path).expect("the README is readable")
}

/// The README's synopsis entry for `command`: its `onetaskgraph <command>` line and every
/// indented line continuing it, or `None` when it has no such entry.
fn synopsis(readme: &str, command: &str) -> Option<String> {
    let head = format!("onetaskgraph {command} ");
    let mut lines = readme.lines().skip_while(|line| !line.starts_with(&head));
    let first = lines.next()?;
    let continued = lines.take_while(|line| line.starts_with(' '));
    Some(
        std::iter::once(first)
            .chain(continued)
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

#[test]
fn each_template_verb_s_readme_entry_names_the_flags_that_verb_takes() {
    // The check above finds a flag anywhere in the README, so a flag moved to the wrong verb's
    // entry passes it. For the verbs a template drives, each flag `<verb> --help` reports is
    // held to that verb's own entry — or, for a `document` verb whose entry says it takes the
    // flags of a `task` verb, to that entry too. Global flags belong to no one verb.
    let global = [
        "set",
        "page-size",
        "default-sources",
        "output",
        "json",
        "interactive",
        "no-interactive",
        "replace",
        "reject",
        "sanitize-dry-run",
        "help",
    ];
    let readme = readme();
    let mut missing = Vec::new();
    for command in [
        // The one list verb whose entry spells out its flags: its filters grew one at a time,
        // and each has to reach the entry a reader looks for it in.
        "task list",
        "task create",
        "task render",
        "task answers",
        "document create",
        "document render",
        "document answers",
        "template variables",
        "template render",
        "template validate",
    ] {
        let own = synopsis(&readme, command)
            .unwrap_or_else(|| panic!("the README has no synopsis entry for `{command}`"));
        let mut entry = own.clone();
        for borrowed in ["task create", "task render"] {
            if own.contains(&format!("of `{borrowed}`")) {
                entry.push_str(&synopsis(&readme, borrowed).unwrap_or_default());
            }
        }
        let help = String::from_utf8(
            onetaskgraph()
                .args(command.split(' '))
                .arg("--help")
                .assert()
                .success()
                .get_output()
                .stdout
                .clone(),
        )
        .expect("help is UTF-8");
        let flags = help.lines().filter_map(|line| {
            let flag = line.trim_start().trim_start_matches("-h, ");
            let name = flag.strip_prefix("--")?;
            Some(name.split([' ', '<']).next().unwrap_or(name).to_owned())
        });
        for flag in flags.filter(|flag| !global.contains(&flag.as_str())) {
            if !entry.contains(&format!("--{flag}")) {
                missing.push(format!("{command} --{flag}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "the README's synopsis entry for each of these verbs does not name the flag:\n  {}",
        missing.join("\n  ")
    );
}

#[test]
fn the_task_update_synopsis_names_exactly_the_flags_that_verb_takes() {
    // Held both ways, because the entry spells out every flag the verb has: one `--help`
    // reports that the entry leaves out, and one the entry names that the verb does not take,
    // each fail here. Global flags belong to no one verb and are left to the check above.
    let global = [
        "set",
        "page-size",
        "default-sources",
        "output",
        "json",
        "interactive",
        "no-interactive",
        "replace",
        "reject",
        "sanitize-dry-run",
        "help",
    ];
    let entry = synopsis(&readme(), "task update")
        .expect("the README has a synopsis entry for `task update`");
    let help = String::from_utf8(
        onetaskgraph()
            .args(["task", "update", "--help"])
            .assert()
            .success()
            .get_output()
            .stdout
            .clone(),
    )
    .expect("help is UTF-8");
    let mut reported: Vec<String> = help
        .lines()
        .filter_map(|line| {
            let flag = line.trim_start().trim_start_matches("-h, ");
            let name = flag.strip_prefix("--")?;
            Some(name.split([' ', '<']).next().unwrap_or(name).to_owned())
        })
        .filter(|flag| !global.contains(&flag.as_str()))
        .collect();
    let mut named: Vec<String> = entry
        .split("--")
        .skip(1)
        .map(|rest| {
            rest.split(|c: char| !(c.is_ascii_lowercase() || c == '-'))
                .next()
                .unwrap_or_default()
                .to_owned()
        })
        .collect();
    reported.sort();
    reported.dedup();
    named.sort();
    named.dedup();
    assert_eq!(
        named, reported,
        "the README's `task update` entry and `task update --help` name different flags"
    );
}

/// The object of every ```json block of `text` that parses as one.
fn json_objects(text: &str) -> Vec<serde_json::Map<String, serde_json::Value>> {
    text.split("```json\n")
        .skip(1)
        .filter_map(|block| block.split("\n```").next())
        .filter_map(|block| serde_json::from_str::<serde_json::Value>(block).ok())
        .filter_map(|value| value.as_object().cloned())
        .collect()
}

#[test]
fn the_documents_spell_the_provenance_entry_and_the_loader_document_as_the_binary_reads_them() {
    // The README and `docs/metadata.md` each show the two shapes a caller writes against: the
    // `onetaskgraph.template` entry an item records, and the loader document a caller supplies.
    // Their keys are held to the emitted `TemplateProvenance` root and to the keys the loader
    // document is read for, so neither example can drift from what the binary does.
    let bundle: serde_json::Value = serde_json::from_slice(
        &onetaskgraph()
            .arg("schema")
            .assert()
            .success()
            .get_output()
            .stdout,
    )
    .expect("schema output is valid JSON");
    let provenance: std::collections::BTreeSet<String> =
        bundle["roots"]["TemplateProvenance"]["properties"]
            .as_object()
            .expect("the provenance root has properties")
            .keys()
            .cloned()
            .collect();
    // llmlint: ignore-block[tests_mirror_real_usage] This is a drift gate between the documents and the one place the loader document's keys are spelled; the CLI reads a loader document and ignores every other key, so no invocation can enumerate the keys it reads, and the provenance half already comes from the binary's own `schema` output.
    let loader: std::collections::BTreeSet<String> = onetaskgraph_core::LoaderDocument::KEYS
        .iter()
        .map(|key| (*key).to_owned())
        .collect();
    // llmlint: ignore-end[tests_mirror_real_usage]
    let metadata_doc = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/metadata.md"),
    )
    .expect("docs/metadata.md is readable");

    for (name, text, owes_provenance) in [
        ("README.md", readme(), false),
        ("docs/metadata.md", metadata_doc, true),
    ] {
        let objects = json_objects(&text);
        let keys = |object: &serde_json::Map<String, serde_json::Value>| {
            object
                .keys()
                .cloned()
                .collect::<std::collections::BTreeSet<String>>()
        };
        let loaders: Vec<_> = objects.iter().filter(|o| o.contains_key("entry")).collect();
        assert!(!loaders.is_empty(), "{name} shows no loader document");
        for object in loaders {
            assert_eq!(keys(object), loader, "{name}'s loader document example");
        }
        let entries: Vec<_> = objects
            .iter()
            .filter(|o| o.contains_key("answers_digest"))
            .collect();
        assert_eq!(
            !entries.is_empty(),
            owes_provenance,
            "{name}'s provenance example"
        );
        for object in entries {
            assert_eq!(keys(object), provenance, "{name}'s provenance example");
        }
    }
}

#[test]
fn the_reserved_key_inventory_names_exactly_the_keys_the_code_spells() {
    // `docs/metadata.md` lists every key of the reserved `onetaskgraph.` namespace, and counts
    // them in words. Both are held to the constants each key is spelled once as, so a key added
    // in code and not in the document — or the reverse — fails here.
    use onetaskgraph_plugin_api::{DependencyEdge, ItemKind, MetadataKey, Repository, TaskRef};
    // llmlint: ignore-block[tests_mirror_real_usage] This is a drift gate between `docs/metadata.md` and the constants each reserved key is spelled once as; the CLI refuses the whole `onetaskgraph.` namespace by prefix, so no invocation enumerates the keys, and reading the constants is what makes a key added in code without the document fail.
    let spelled: std::collections::BTreeSet<&str> = [
        Repository::METADATA_KEY,
        DependencyEdge::RECORDED_KEY,
        TaskRef::DELIVERS_KEY,
        TaskRef::DELIVERED_BY_KEY,
        ItemKind::METADATA_KEY,
        MetadataKey::TEMPLATE_KEY,
        MetadataKey::COPIES_KEY,
        MetadataKey::COPY_LOCATIONS_KEY,
        MetadataKey::MEMBERS_KEY,
        MetadataKey::MEMBER_OF_KEY,
        MetadataKey::COPIED_VERSION_KEY,
        MetadataKey::COPIED_WITH_COMMENTS_KEY,
        MetadataKey::COPIED_DESTINATION_VERSION_KEY,
        MetadataKey::EDGES_ON_RECORD_KEY,
        MetadataKey::ATTESTATIONS_KEY,
        MetadataKey::CREATING_KEY,
        MetadataKey::CREATE_KEY,
        onetaskgraph_core::GlobalId::ORIGIN_KEY,
        onetaskgraph_core::GlobalId::LINEAGE_KEY,
        onetaskgraph_plugin_api::TaskLink::METADATA_KEY,
        onetaskgraph_plugin_api::TitleTemplate::METADATA_KEY,
    ]
    .into_iter()
    .collect();
    // llmlint: ignore-end[tests_mirror_real_usage]
    let document = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/metadata.md"),
    )
    .expect("docs/metadata.md is readable");
    let start = document
        .find("- `onetaskgraph.` belongs to this product.")
        .expect("the reserved-namespace bullet");
    let bullet = &document[start..start + document[start..].find("\n- `").unwrap()];
    let listed: std::collections::BTreeSet<&str> = bullet
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|quoted| {
            quoted.starts_with("onetaskgraph.") && quoted.len() > "onetaskgraph.".len()
        })
        .collect();
    assert_eq!(listed, spelled, "the keys docs/metadata.md lists");
    let words = [
        "",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
        "twenty-one",
    ];
    assert!(
        bullet.contains(&format!("defines exactly {} keys", words[spelled.len()])),
        "docs/metadata.md counts {} keys in words:\n{bullet}",
        spelled.len()
    );
}

#[test]
fn the_readme_documents_the_command_surface_this_binary_actually_has() {
    // The README spells the verbs, the flags and the exit codes a second time, for the
    // person deciding whether to install this at all. A second spelling drifts, and the
    // one that drifts is always the prose — so it is reconciled here against the binary's
    // own help rather than against a list somebody has to remember to update.
    let readme = readme();
    let mut missing = Vec::new();

    for (arguments, expected) in SURFACE {
        for name in *expected {
            // `<ID>` and `<TEXT>` are clap's placeholders, spelled in prose in the README.
            if name.starts_with('<') {
                continue;
            }
            if !readme.contains(name) {
                missing.push(format!("{} — {name}", arguments.join(" ")));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "the README does not document part of the surface `--help` reports:\n  {}",
        missing.join("\n  ")
    );

    // And the exit codes, which are the part a script depends on. `--help` is the
    // binary's own statement of them; every code it names has to appear in the README's
    // table, and the table must not invent one the binary does not use.
    let help = String::from_utf8_lossy(
        &onetaskgraph()
            .arg("--help")
            .assert()
            .success()
            .get_output()
            .stdout,
    )
    .into_owned();
    let documented: Vec<&str> = ["`0`", "`1`", "`2`", "`3`", "`4`"]
        .into_iter()
        .filter(|code| help.contains(code))
        .collect();
    assert_eq!(
        documented.len(),
        5,
        "`--help` no longer names every exit code:\n{help}"
    );
    for code in documented {
        let row = format!("| {code} |");
        assert!(
            readme.contains(&row),
            "the README's exit-code table has no row for {code}"
        );
    }
    let invented = "| `5` |";
    assert!(
        !readme.contains(invented),
        "the README documents {invented}, which this binary never exits with"
    );
}

/// Command lines the README spells in full, each beside the argument — if any — whose values
/// it spells inline as `a|b|c`.
///
/// A word of [`SURFACE`] found anywhere in the README says nothing about whether the verb it
/// belongs to is documented: `set` and `fields` appear in its prose regardless. So each of
/// these is held to the README carrying `onetaskgraph <verb>` itself, and its values to the
/// exact list, in order, that the binary's help reports — a value added to the enum and not
/// the README, or dropped from one and not the other, fails here.
const README_COMMAND_LINES: &[(&[&str], Option<&str>)] = &[
    (&["sources", "fields"], None),
    (&["sources", "route"], None),
    (&["task", "list"], Some("--priority")),
    (&["task", "priority", "set"], Some("<PRIORITY>")),
    (&["task", "content", "set"], None),
    (&["template", "variables"], None),
    (&["template", "render"], None),
    (&["template", "validate"], None),
];

#[test]
fn the_readme_spells_each_command_line_and_its_values_as_the_help_does() {
    let readme = readme();
    let mut drift = Vec::new();
    for (verb, values) in README_COMMAND_LINES {
        let help = String::from_utf8_lossy(
            &onetaskgraph()
                .arg("help")
                .args(*verb)
                .assert()
                .success()
                .get_output()
                .stdout,
        )
        .into_owned();
        let command = format!("onetaskgraph {}", verb.join(" "));
        let Some(line) = readme
            .lines()
            .map(str::trim_start)
            .find(|line| line.starts_with(&command))
        else {
            drift.push(format!("no `{command}` command line"));
            continue;
        };
        let Some(argument) = values else { continue };
        let spelled = possible_values(&help, argument).join("|");
        // A flag's values sit on whichever continuation line holds the flag; a positional
        // argument's sit on the command line itself.
        let documented = if argument.starts_with("--") {
            readme.contains(&format!("{argument} {spelled}"))
        } else {
            line.contains(&spelled)
        };
        if !documented {
            drift.push(format!(
                "`{command}` does not spell {argument} as {spelled}"
            ));
        }
    }
    assert!(
        drift.is_empty(),
        "the README's command lines disagree with `--help`:\n  {}",
        drift.join("\n  ")
    );
}

/// Each command-line vocabulary, the contract root it mirrors, and whether the two spell
/// their values the same way.
///
/// `--status` and `--direction` deliberately borrow the contract's own spellings, so
/// those two must agree value for value. `--in` and `--kind` deliberately do not — a user
/// types `--in both`, not `--in title-or-content`, and `--kind task`, not `--kind tasks` —
/// so for those the reconciliation is that the command line can name **as many** things as
/// the contract has, which is what an added variant breaks.
const VOCABULARIES: &[(&[&str], &str, &str, bool)] = &[
    (
        &["help", "task", "list"],
        "--status",
        "StatusCategory",
        true,
    ),
    (&["help", "task", "deps"], "--direction", "Direction", true),
    (&["help", "task", "list"], "--priority", "Priority", true),
    (&["help", "search"], "--in", "TextFields", false),
    (&["help", "search"], "--kind", "SearchKind", false),
    (
        &["help", "sources", "route"],
        "--classification",
        "Classification",
        true,
    ),
];

/// The values clap says `flag` takes, read out of this help text.
///
/// From the help rather than from the enum itself, because a test target cannot reach a
/// binary crate's own modules — and because what a user can actually type is what the
/// help says, which makes reading it the stronger of the two anyway.
fn possible_values(help: &str, flag: &str) -> Vec<String> {
    let after = help
        .split_once(flag)
        .unwrap_or_else(|| panic!("`{flag}` is not in this help text:\n{help}"))
        .1;
    let block = after
        .split_once("Possible values:")
        .unwrap_or_else(|| panic!("`{flag}` prints no possible values:\n{help}"))
        .1;
    let values: Vec<String> = block
        .lines()
        .map(str::trim)
        .skip_while(|line| line.is_empty())
        .take_while(|line| line.starts_with("- "))
        .map(|line| {
            line.trim_start_matches("- ")
                .split_once(':')
                .expect("clap writes `- value: description`")
                .0
                .to_owned()
        })
        .collect();
    assert!(!values.is_empty(), "`{flag}` lists no values:\n{help}");
    values
}

#[test]
fn the_command_line_accepts_exactly_the_vocabularies_the_contract_declares() {
    // `StatusArg`, `PriorityArg`, `FieldsArg`, `DirectionArg` and `KindArg` each mirror an
    // enum of the contract or the engine, and they exist so that deriving clap's `ValueEnum`
    // does not put clap into the plugin contract's dependencies for the sake of five flags. A
    // mirror drifts: add a status category upstream and nothing here stops compiling,
    // nothing fails, and the command line simply cannot name it any more.
    //
    // So the two are reconciled against the schema bundle this binary emits, which is
    // generated from the contract types themselves and is therefore the one document that
    // cannot disagree with them.
    let sandbox = Sandbox::new();
    let bundle: serde_json::Value = serde_json::from_slice(
        &sandbox
            .command()
            .arg("schema")
            .assert()
            .success()
            .get_output()
            .stdout,
    )
    .expect("the bundle is JSON");

    for (arguments, flag, root, same_spelling) in VOCABULARIES {
        let help = String::from_utf8_lossy(
            &onetaskgraph()
                .args(*arguments)
                .assert()
                .success()
                .get_output()
                .stdout,
        )
        .into_owned();
        let accepted = possible_values(&help, flag);

        // Each variant carries its own doc comment into the bundle, so schemars writes a
        // `oneOf` of `const`s rather than a bare `enum` — which is the shape a generator
        // wants and is where the values are.
        let mut declared: Vec<String> = bundle["roots"][root]["oneOf"]
            .as_array()
            .unwrap_or_else(|| panic!("the bundle's {root} root declares no values"))
            .iter()
            .map(|variant| {
                variant["const"]
                    .as_str()
                    .unwrap_or_else(|| panic!("{root} declares a variant with no value"))
                    .to_owned()
            })
            .collect();

        assert_eq!(
            accepted.len(),
            declared.len(),
            "`{flag}` accepts {accepted:?} while the contract's {root} declares \
             {declared:?}. A variant added to one and not the other is a value a user \
             can never name — add it to the mirror in crates/onetaskgraph/src/cli.rs."
        );

        if *same_spelling {
            let mut accepted = accepted;
            accepted.sort();
            declared.sort();
            assert_eq!(
                accepted, declared,
                "`{flag}` borrows {root}'s own spellings, so the two must agree value for \
                 value"
            );
        }
    }
}

#[test]
fn every_value_the_help_advertises_is_one_the_command_line_actually_takes() {
    // The other half, and it reads the help rather than the bundle on purpose: the test
    // above has already established that the help's vocabulary and the contract's are the
    // same set, so what is left to prove is that each value the help prints is one the
    // running binary accepts rather than merely advertises. Reading the bundle again here
    // would prove the same equality twice and this property not at all.
    let sandbox = Sandbox::new();
    sandbox.project_document(&crate::fixtures::ROWS[0].document(&sandbox));

    for (arguments, flag, _, _) in VOCABULARIES {
        let help = String::from_utf8_lossy(
            &onetaskgraph()
                .args(*arguments)
                .assert()
                .success()
                .get_output()
                .stdout,
        )
        .into_owned();
        for value in possible_values(&help, flag) {
            let verb: Vec<&str> = match *flag {
                "--status" | "--priority" => vec!["task", "list"],
                "--direction" => vec!["task", "deps", "work:T-1"],
                "--classification" => vec!["sources", "route", "work"],
                _ => vec!["search", "alpha"],
            };
            sandbox
                .command()
                .args(verb)
                .args([*flag, value.as_str()])
                .assert()
                .success();
        }
    }
}

#[test]
fn the_readme_names_every_word_of_the_copy_reports_via_and_link() {
    // The README lists `via` as one field of five words and `link` as one of three, because
    // a reader of a copy report sees one field rather than the two types the SDKs generate
    // for `via`. That list is held here to the words the binary's own schema emits for both,
    // so a word added to either vocabulary, or dropped from it, fails until the README says
    // so too.
    let output = onetaskgraph()
        .arg("schema")
        .assert()
        .success()
        .get_output()
        .clone();
    let bundle: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("schema output is valid JSON");
    let action = &bundle["roots"]["CopyAction"];
    let words = |schema: &serde_json::Value| -> Vec<String> {
        schema["oneOf"]
            .as_array()
            .expect("a vocabulary is a oneOf of words")
            .iter()
            .map(|word| word["const"].as_str().expect("a word").to_owned())
            .collect()
    };
    let mut via = words(&action["$defs"]["CopyVia"]);
    via.extend(words(&action["$defs"]["NoCounterpart"]));
    let link = words(&action["$defs"]["CopyLink"]);
    let actions: Vec<String> = action["oneOf"]
        .as_array()
        .expect("the actions are a oneOf")
        .iter()
        .map(|variant| {
            variant["properties"]["action"]["const"]
                .as_str()
                .expect("an action")
                .to_owned()
        })
        .collect();
    assert_eq!(via.len(), 8, "{via:?}");
    assert_eq!(link.len(), 4, "{link:?}");

    let readme = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md"),
    )
    .expect("README.md is readable");
    let start = readme
        .find("`via` is one field with eight words")
        .expect("the README's paragraph on `via` and `link`");
    let paragraph = &readme[start..start + readme[start..].find("\n<!--").unwrap()];
    let named: std::collections::BTreeSet<&str> = paragraph.split('`').skip(1).step_by(2).collect();
    // Every word of both vocabularies, the four actions the paragraph names them on, and the
    // five names it uses for the fields, the flag and the three generated types — and
    // nothing else, so a word this schema no longer emits cannot linger there either.
    let mut expected: std::collections::BTreeSet<&str> = via
        .iter()
        .chain(&link)
        .chain(&actions)
        .map(String::as_str)
        .collect();
    expected.extend([
        "via",
        "link",
        "--match-by",
        "--into",
        "--no-link",
        "CopyVia",
        "NoCounterpart",
        "CopyLink",
    ]);
    assert_eq!(named, expected, "the README's paragraph:\n{paragraph}");
}

#[test]
fn the_readmes_example_of_a_copy_report_validates_against_the_schema_the_binary_emits() {
    // The README shows what `--json` gives a script by example, and a script is generated
    // against the schema, so the example is held to that schema rather than to the prose.
    let readme = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md"),
    )
    .expect("README.md is readable");
    let lead = "`--json` gives one entry per item for a script to read:\n\n```json\n";
    let start = readme
        .find(lead)
        .expect("the README's example of a copy report")
        + lead.len();
    let example: serde_json::Value =
        serde_json::from_str(&readme[start..start + readme[start..].find("```").unwrap()])
            .expect("the example is JSON");
    crate::machine::validates(
        &crate::machine::bundle(&Sandbox::new()),
        "CopyReport",
        &example,
        "the README's example of a copy report",
    );
    // An example of a copy that found its counterpart, so it shows both fields a script reads
    // beside `action`.
    let item = &example["items"][0];
    assert!(
        item.get("via").is_some() && item.get("link").is_some(),
        "{example}"
    );
}
