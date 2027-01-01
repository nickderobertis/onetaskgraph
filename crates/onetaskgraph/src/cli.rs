//! The command line, and the configuration layer it contributes.
//!
//! Flags are the highest of the three layers, and every setting is reachable here —
//! including every field of every named source, through `--set`. That is what makes
//! the product scriptable: a caller who can name a setting in a document can name the
//! same setting on the command line, at the same dotted path.

use std::num::NonZeroU32;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use clap::{Args, Parser, Subcommand, ValueEnum};
use onetaskgraph_core::config::{Layer, Origin, Setting, SettingPath, value_from_text};
use onetaskgraph_core::{GlobalId, OutputFormat, PluginKind, SearchKind};
use onetaskgraph_plugin_api::{
    Classification, Direction, IssueRef, MetadataMatch, NativeId, Priority, Repository,
    StatusCategory, TextFields, TitleTemplate,
};
use serde_json::Value;

/// One interface over the ticketing systems your work lives in.
///
/// Exit codes: `0` on success, `1` when a command failed while running, `2` when the
/// invocation itself was wrong (clap's own code for that), `3` when an `attestation check`
/// ran and the record it checked is not valid, `4` when a query succeeded
/// for some sources and failed for others without `--allow-partial`, or when a write landed
/// and a task it delivers could not be kept in step with it. `0` means success
/// and nothing else: a run that reached no source, or lost one, never exits `0` unless
/// you asked for a partial answer. A dependency read (`task deps`, `project graph`) of an
/// item outside a source declared private names, in its `unanswered` and as a notice on
/// standard error, a private source it could not ask what it records: the item lives
/// elsewhere, so that is not a lost source, and `--complete` makes it one.
#[derive(Debug, Parser)]
// `bin_name` is pinned rather than left to clap, which takes it from argv[0] — and on
// Windows argv[0] is `onetaskgraph.exe`, so the usage line would name a different command
// there than the one this declares and than the one the documentation tells a user to type.
#[command(name = "onetaskgraph", bin_name = "onetaskgraph", version)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,

    #[command(flatten)]
    pub overrides: Overrides,
}

/// The verbs this binary answers.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Host one compiled-in source over the stdio plugin protocol.
    #[command(hide = true)]
    PluginServe {
        /// The compiled-in plugin kind to host.
        source: PluginKind,
    },

    /// Print the JSON Schema bundle the contract types generate.
    ///
    /// Both SDKs are generated from this document, so it is emitted from the
    /// running binary rather than committed: the schema and the types that
    /// serialise cannot drift when they are the same types.
    Schema,

    /// Work with the configuration this command reads.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },

    /// Work with the sources this configuration names.
    Sources {
        #[command(subcommand)]
        command: SourcesCommand,
    },

    /// List, show and walk tasks.
    Task {
        #[command(subcommand)]
        command: TaskCommand,
    },

    /// List, show and walk projects.
    Project {
        #[command(subcommand)]
        command: ProjectCommand,
    },

    /// List, show and copy documents.
    ///
    /// A document is not work: it has no status and takes part in no dependency graph, so
    /// this group carries no `--status` filter and no `deps` verb.
    Document {
        #[command(subcommand)]
        command: DocumentCommand,
    },

    /// List the labels the sources know.
    Label {
        #[command(subcommand)]
        command: LabelCommand,
    },

    /// Search tasks, projects, or both.
    Search(SearchArgs),

    /// Work with the local cache of the sources configured with one.
    Cache {
        #[command(subcommand)]
        command: CacheCommand,
    },

    /// Read a task template's variables, and render it from answers.
    ///
    /// A template is minijinja with YAML front matter declaring its variables. `extends`,
    /// `include` and `import` resolve over the --search-path directories alone.
    Template {
        #[command(subcommand)]
        command: TemplateCommand,
    },
}

/// What `onetaskgraph cache` can do.
#[derive(Debug, Subcommand)]
pub enum CacheCommand {
    /// Empty one source's local cache, or every source's.
    ///
    /// Only the entries this store writes there are removed. The next read of a task goes to
    /// its source and fills the cache again.
    Clear(CacheClearArgs),
}

/// `onetaskgraph cache clear`.
#[derive(Debug, Args)]
pub struct CacheClearArgs {
    /// The source whose cache to empty; every source's when left out.
    // llmlint: ignore-block[invalid_states_unrepresentable] As `SelectionArgs::source`: a `SourceName` here would refuse a malformed name as a bad invocation under clap's wording; `main` converts it before anything is read and names the configured sources.
    #[arg(value_name = "SOURCE")]
    pub source: Option<String>,
    // llmlint: ignore-end[invalid_states_unrepresentable]
}

/// The version of a task a write says it knows: `--expect`.
#[derive(Debug, Default, Args)]
pub struct ExpectArgs {
    /// The version of the task, as a read of it reported, that this write expects to find:
    /// the write takes the task's ids and current values from the source's local cache at
    /// that version or a later one, and sends only its mutations — one read first when the
    /// cache does not hold them. Not a precondition: a person's edit to a field this write
    /// sets is overwritten. Needs the source's `cache.enabled`. On `document metadata set` it
    /// is the document's version, held as a precondition: the document is read first, and the
    /// write refused, writing nothing, when it is at another version. That needs no cache.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — a version is the source's own opaque
    /// token, which only the source that spelled it reads; there is no narrower type.
    #[arg(long, value_name = "VERSION")]
    pub expect: Option<String>,
}

/// The version of a task a write is held to: `--if-version`.
#[derive(Debug, Default, Args)]
pub struct IfVersionArgs {
    /// Write only while the task is at this version, as a read of it reported (`task show`'s
    /// `version`): a task at any other version — changed by somebody since that read — is
    /// refused as `version-moved`, naming the version it is at, and nothing is written. A folder
    /// of Markdown and an in-memory source check and write as one step; a GitHub board and
    /// Linear, which take no conditional write, read the task immediately before writing it.
    /// Unlike `--expect`, needs no cache, and the two may be given together.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `ExpectArgs::expect`: a version is
    /// the source's own opaque token, which only the source that spelled it reads.
    #[arg(long = "if-version", value_name = "VERSION")]
    pub if_version: Option<String>,
}

/// What `onetaskgraph template` can do.
#[derive(Debug, Subcommand)]
pub enum TemplateCommand {
    /// List every variable a template's chain declares, and the chain's digest.
    Variables(TemplateVariablesArgs),
    /// Render a template from answers, asking for the rest when interactive.
    ///
    /// Each variable takes the first of: --var, the answers file, a prompt (when
    /// interactive), its default. Every refusal of an answer exits 2.
    Render(TemplateRenderArgs),
    /// Check answers against a template's declared variables, without rendering it.
    ///
    /// Each answer is held to its variable's type and `schema`, and every answer must name a
    /// declared variable; every required variable with no default must be answered unless
    /// --partial is given. Never prompts and never renders. Exits 0 when the answers conform,
    /// 2 when they are refused — under --json with `{"valid": false, "refusal": {kind,
    /// variable, pointer, message}}` on standard output — and 1 when the template cannot be
    /// loaded.
    Validate(TemplateValidateArgs),
}

/// `onetaskgraph template variables`.
// llmlint: ignore-block[invalid_states_unrepresentable] clap's derive has no one-field spelling for mutually exclusive options, so the template's sources are separate optional fields; the ArgGroup and `conflicts_with` on them refuse any two together where they are typed (exit 2), and `template::input` converts them to the one `TemplateInput` enum before anything else reads them.
#[derive(Debug, Args)]
#[command(group = clap::ArgGroup::new("template_source").required(true).args(["file", "template_loader"]))]
pub struct TemplateVariablesArgs {
    /// The template to read, at a path. It is known to its chain, and in its digest, by its
    /// file name; its own directory is not searched unless it is also a --search-path.
    #[arg(value_name = "FILE")]
    pub file: Option<std::path::PathBuf>,

    /// Resolve `extends`, `include` and `import` names in this directory. Repeat for several,
    /// searched in order; the working directory is never searched unless it is named.
    #[arg(
        long = "search-path",
        value_name = "DIR",
        conflicts_with = "template_loader"
    )]
    pub search_path: Vec<std::path::PathBuf>,

    /// Read the template from a loader document in place of FILE: a JSON object naming its
    /// `entry`, the `search_path` and inline `templates` its chain resolves over, and a
    /// `reference`; `-` reads standard input.
    #[arg(long = "template-loader", value_name = "FILE")]
    pub template_loader: Option<std::path::PathBuf>,
}
// llmlint: ignore-end[invalid_states_unrepresentable]

/// `onetaskgraph template render`.
// llmlint: ignore-block[invalid_states_unrepresentable] clap's derive has no one-field spelling for mutually exclusive options, so the template's sources are separate optional fields; the ArgGroup and `conflicts_with` on them refuse any two together where they are typed (exit 2), and `template::input` converts them to the one `TemplateInput` enum before anything else reads them.
#[derive(Debug, Args)]
#[command(group = clap::ArgGroup::new("template_source").required(true).args(["file", "template_loader"]))]
pub struct TemplateRenderArgs {
    /// The template to read, at a path. It is known to its chain, and in its digest, by its
    /// file name; its own directory is not searched unless it is also a --search-path.
    #[arg(value_name = "FILE")]
    pub file: Option<std::path::PathBuf>,

    /// Resolve `extends`, `include` and `import` names in this directory. Repeat for several,
    /// searched in order; the working directory is never searched unless it is named.
    #[arg(
        long = "search-path",
        value_name = "DIR",
        conflicts_with = "template_loader"
    )]
    pub search_path: Vec<std::path::PathBuf>,

    /// Read the template from a loader document in place of FILE; `-` reads standard input.
    #[arg(long = "template-loader", value_name = "FILE")]
    pub template_loader: Option<std::path::PathBuf>,

    /// Read answers from this YAML file, a mapping from variable name to value; `-` reads
    /// standard input.
    #[arg(long, value_name = "FILE")]
    pub answers: Option<std::path::PathBuf>,

    /// Answer one variable, over the answers file: literal text for a `string` or `text`
    /// variable, YAML for any other type. Repeat for several.
    #[arg(
        long = "var",
        value_name = "NAME=VALUE",
        allow_hyphen_values = true,
        value_parser = var_assignment
    )]
    pub var: Vec<VarAssignment>,
}
// llmlint: ignore-end[invalid_states_unrepresentable]

/// `onetaskgraph template validate`.
// llmlint: ignore-block[invalid_states_unrepresentable] clap's derive has no one-field spelling for mutually exclusive options, so the template's sources are separate optional fields; the ArgGroup and `conflicts_with` on them refuse any two together where they are typed (exit 2), and `template::input` converts them to the one `TemplateInput` enum before anything else reads them.
#[derive(Debug, Args)]
#[command(group = clap::ArgGroup::new("template_source").required(true).args(["file", "template_loader"]))]
pub struct TemplateValidateArgs {
    /// The template to validate against, at a path, as `template render` reads it.
    #[arg(value_name = "FILE")]
    pub file: Option<std::path::PathBuf>,

    /// Resolve `extends`, `include` and `import` names in this directory. Repeat for several,
    /// searched in order; the working directory is never searched unless it is named.
    #[arg(
        long = "search-path",
        value_name = "DIR",
        conflicts_with = "template_loader"
    )]
    pub search_path: Vec<std::path::PathBuf>,

    /// Read the template from a loader document in place of FILE; `-` reads standard input.
    #[arg(long = "template-loader", value_name = "FILE")]
    pub template_loader: Option<std::path::PathBuf>,

    /// Read answers from this YAML file, a mapping from variable name to value; `-` reads
    /// standard input.
    #[arg(long, value_name = "FILE")]
    pub answers: Option<std::path::PathBuf>,

    /// Answer one variable, over the answers file, as `template render --var` does. Repeat
    /// for several.
    #[arg(
        long = "var",
        value_name = "NAME=VALUE",
        allow_hyphen_values = true,
        value_parser = var_assignment
    )]
    pub var: Vec<VarAssignment>,

    /// Hold only the answers given: a required variable left unanswered is not refused, so
    /// one answer can be checked against its schema without inventing the others.
    #[arg(long)]
    pub partial: bool,
}
// llmlint: ignore-end[invalid_states_unrepresentable]

/// One `--var NAME=VALUE`, split where it was typed.
///
/// The value stays text: whether it is taken literally or read as YAML is decided by the type
/// the template declares for `name`, which is not known until the template is loaded.
#[derive(Debug, Clone)]
pub struct VarAssignment {
    /// The variable answered: a name a variable could be declared with. Private, so the only
    /// way to build one is `var_assignment` below, which refuses any other name.
    name: String,
    /// The answer, as typed.
    value: String,
}

impl VarAssignment {
    /// The variable answered.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The answer, as typed.
    pub fn value(&self) -> &str {
        &self.value
    }
}

/// Split one `--var` at its first `=`, refusing one with none, or whose name no variable
/// could be declared with.
fn var_assignment(raw: &str) -> Result<VarAssignment, String> {
    let (name, value) = raw.split_once('=').ok_or_else(|| {
        "that is not NAME=VALUE; next: write it as --var NAME=VALUE, for example \
         --var title=\"Ship it\""
            .to_owned()
    })?;
    if !onetaskgraph_core::template::is_variable_name(name) {
        return Err(format!(
            "{name:?} is not a variable name, which matches ^[a-z][a-z0-9_]*$; next: name a \
             variable the template declares — `onetaskgraph template variables` lists them"
        ));
    }
    Ok(VarAssignment {
        name: name.to_owned(),
        value: value.to_owned(),
    })
}

/// What `onetaskgraph sources` can do.
#[derive(Debug, Subcommand)]
pub enum SourcesCommand {
    /// List every configured source, its plugin, and what it declares it can do.
    ///
    /// A source that could not be built is listed too, with the reason — one broken
    /// credential is a source you can see is broken, not a command that stops working.
    List,
    /// Safely report or add configured GitHub Projects board Status options.
    ///
    /// The Status-only form of `sources fields`, which supersedes it. The default is a
    /// read-only plan. `--apply` preserves every existing option id and verifies every
    /// existing item assignment after GitHub replaces the option list.
    StatusOptions(SetupArgs),
    /// Safely report or set up every board field a GitHub Projects source's configuration
    /// names: its Status options, and its Priority field when `priority_mapping` is set.
    ///
    /// The default is a read-only plan. `--apply` adds missing options, creates a missing
    /// Priority field holding the mapped options, preserves every existing option's id,
    /// name, color and description, and verifies every item's values afterwards.
    Fields(SetupArgs),
    /// Say where an item written to a source would land, by that source's `routes`.
    ///
    /// Reads configuration alone, never a source: the destination is the source a route
    /// sends an item with these repositories to, or SOURCE itself when none matches.
    Route(RouteArgs),
    /// Find the records of one source already carrying a declared private term — its tasks
    /// with their comments, its projects and its documents — and rewrite every field and
    /// comment the policy's replacements can fix.
    ///
    /// Asks the policy's `terms_command` for the terms, then searches the source once per term
    /// and record kind — never listing it — and puts every record a search returns to the
    /// policy's sanitisation before rewriting it, a project or document only while it still
    /// holds what was read, and otherwise reported `conflict`. A search cannot reach every
    /// class of record, and the report names each one it did not cover — a kind the source
    /// cannot search among them; `--complete` reads every task, project and document once
    /// instead. `coverage.kinds` says how each kind was reached: `read`, `searched`,
    /// `unsupported` where the source holds none of it, or `uncovered`. A folder of Markdown is
    /// always read whole. Exits 0 when everything matched was fixed and coverage is
    /// complete, 1 when anything is left unfixable or in conflict, 2 when the policy could not
    /// decide, and 3 when coverage is incomplete and nothing else failed.
    // llmlint: ignore[new_command_or_client_gets_its_own_project] This subcommand belongs to the existing binary and engine projects, has no independent executable or package, and affected selection already selects both.
    Sanitize(SanitizeArgs),
    /// Rewrite every item of one source still held in a stored form its plugin no longer writes
    /// into the form it writes now, changing nothing a read gives back.
    ///
    /// A `linear` source once kept each item's metadata in an HTML comment at the end of its
    /// description or content, which Linear shows as text; it now writes one collapsed block,
    /// and still reads the old spellings. This sends one update for each task, project and
    /// document still held in an old spelling, and nothing for an item already current, so a
    /// second run rewrites nothing. A source of any other plugin has nothing to migrate and is
    /// sent nothing. Exits 0 when nothing failed and 1 when any item could not be rewritten,
    /// each named with why.
    ///
    /// With `--document-title` it records documents instead: a tracker whose documents an earlier
    /// release told by their titles alone holds them as tasks until this has run over it.
    // llmlint: ignore[new_command_or_client_gets_its_own_project] This subcommand belongs to the existing binary and engine projects, has no independent executable or package, and affected selection already selects both.
    Migrate(MigrateArgs),
    /// Report what the source's backend says is left of each rate-limit window it meters the
    /// source's credential by — one row per window, each as the backend reported it.
    ///
    /// Asked afresh every time, a cached source's included, and costs nothing a source
    /// meters: a GitHub board reads `GET /rate_limit`, a Linear source answers what its last
    /// response's headers said, and a source with nothing to report — a folder of Markdown, a
    /// stdio plugin whose handshake does not declare `quota` — answers no resources. The store
    /// reports the reading; what it means is the caller's to decide.
    // llmlint: ignore[new_command_or_client_gets_its_own_project] This subcommand belongs to the existing binary and engine projects, has no independent executable or package, and affected selection already selects both.
    Quota(QuotaArgs),
}

/// `onetaskgraph sources quota`.
#[derive(Debug, Args)]
pub struct QuotaArgs {
    /// The configured source to ask.
    // llmlint: ignore[invalid_states_unrepresentable] Clap collects this token as text so an unknown name is refused naming the configured ones; the command converts it to a `SourceName` before any lookup.
    pub source: String,
}

/// `onetaskgraph sources migrate`.
#[derive(Debug, Args)]
pub struct MigrateArgs {
    /// The configured source to migrate.
    // llmlint: ignore[invalid_states_unrepresentable] Clap collects this token as text so an unknown name is refused naming the configured ones; the command converts it to a `SourceName` before any lookup.
    pub source: String,
    /// Record as a document each item whose title is this template's text around a title, such as
    /// `REPORT: {{ title }}`, in place of rewriting stored forms.
    ///
    /// A source that keeps its documents as issues tells one by the title template its metadata
    /// records, never by its title. This sets `onetaskgraph.title_template` on every item, open or
    /// closed, whose title fits and that records none, and changes nothing else. A template with
    /// no text of its own is refused.
    #[arg(long, value_name = "TITLE_TEMPLATE", value_parser = title_template)]
    pub document_title: Option<TitleTemplate>,
    /// Leave this item alone, by its qualified id, although its title fits. Repeat for several.
    #[arg(long = "except", value_name = "ID", requires = "document_title", value_parser = except)]
    pub except: Vec<GlobalId>,
    /// Send reads only, and no write: report each item that would be rewritten.
    #[arg(long)]
    pub dry_run: bool,
}

/// A title template as a command line hands one over.
fn title_template(value: &str) -> Result<TitleTemplate, String> {
    TitleTemplate::parse(value).map_err(|rule| rule.to_string())
}

/// An item a migration leaves alone, as a command line names it.
fn except(value: &str) -> Result<GlobalId, String> {
    value.parse::<GlobalId>().map_err(|error| error.to_string())
}

/// `onetaskgraph sources sanitize`.
#[derive(Debug, Args)]
pub struct SanitizeArgs {
    /// The configured source to sweep.
    // llmlint: ignore[invalid_states_unrepresentable] Clap collects this token as text so an unknown name is refused naming the configured ones; the command converts it to a `SourceName` before any lookup.
    pub source: String,
    /// Send every search and read, and no write: report what would be rewritten.
    #[arg(long)]
    pub dry_run: bool,
    /// Read the source whole once — every task with its comments and metadata, then every
    /// project and document of a kind it holds — rather than searching it, covering every
    /// class of record a search cannot.
    #[arg(long)]
    pub complete: bool,
}

/// `onetaskgraph sources route`.
#[derive(Debug, Args)]
pub struct RouteArgs {
    /// The configured source the item would be written to.
    // llmlint: ignore[invalid_states_unrepresentable] Clap collects this token as text so an unknown name is refused naming the configured ones; the command converts it to a `SourceName` before any lookup.
    pub source: String,
    /// One repository the item concerns, as a normalized origin `host/owner/name`. Repeat
    /// for several; none at all matches no route.
    #[arg(long = "repository", value_name = "R", value_parser = repository)]
    pub repository: Vec<Repository>,
    /// The item's classification: `public` (the default) or `private`. A private item is
    /// placed only where it may be written — a source declared private.
    #[arg(long = "classification", value_name = "CLASSIFICATION")]
    pub classification: Option<ClassificationArg>,
}

/// A repository origin as a command line hands one over.
fn repository(value: &str) -> Result<Repository, String> {
    Repository::try_from(value.to_owned())
}

/// Which configured source a guarded board setup inspects, and whether to apply its plan.
#[derive(Debug, Args)]
pub struct SetupArgs {
    /// The configured `github-projects` source name.
    // llmlint: ignore[invalid_states_unrepresentable] Clap collects this token as text;
    // the command converts it to `SourceName` before the configuration lookup or I/O.
    pub source: String,
    /// Add missing configured options and verify existing ids and assignments afterwards.
    #[arg(long)]
    // llmlint: ignore[invalid_states_unrepresentable] A presence-only CLI flag is
    // intrinsically boolean; the command immediately maps it to `SetupMode`.
    pub apply: bool,
}

/// What `onetaskgraph task` can do.
#[derive(Debug, Subcommand)]
pub enum TaskCommand {
    /// List tasks across the selected sources.
    List(TaskListArgs),
    /// Show one task by its qualified id, `<source>:<native-id>`.
    Show(TaskShowArgs),
    /// Show several tasks by their qualified ids, each as `task show` reports it.
    ///
    /// One detail per id, in the order given, and the ids may span sources. An id that cannot
    /// be read — no such task, a source nothing configures, comments a source refuses — says
    /// why in its own detail's `errors` and does not refuse the others; the command exits
    /// non-zero exactly when some detail carries an error. Each source is asked for its ids
    /// together, so a source that reads many items in one request answers in few.
    ShowMany(TaskShowManyArgs),
    /// Walk one task's dependency edges.
    ///
    /// A task's edges include what each source declared private records of it. One of those
    /// that could not be asked — its credential absent or refused, or it unreachable or
    /// rate-limited — is not a source this read lost, because the task lives elsewhere: it is
    /// named in the answer's `unanswered` and as a notice on standard error, and the read
    /// succeeds. `--complete` counts it as lost instead.
    Deps(TaskDependencyArgs),
    /// Copy tasks into another configured source, by qualified id or by the narrowing
    /// `task list` takes.
    Copy(TaskCopyArgs),
    /// Say where `task copy --to SOURCE` would put each task, and write nothing anywhere.
    ///
    /// Each task is read, classified and placed by the very path `task copy` places it through
    /// — over SOURCE's routes — and its counterpart there is looked up by copy's own rules in
    /// copy's order: its `onetaskgraph.copies` link, its own `onetaskgraph.origin`, then the
    /// destination's origin query, read to its last page. Every refusal that lookup makes before
    /// a copy writes is made here with the copy's error. The answer names the destination, the
    /// route entry, the class, the counterpart and every item carrying the task's origin, and
    /// the repository a create there would file the issue in. It never runs the boundary check
    /// command and never reads a destination's live visibility.
    Locate(TaskLocateArgs),
    /// Add, list, edit and delete one task's comments.
    ///
    /// A copy without --comments writes no comment at either end, and reads one only to confirm
    /// the matches of a --commented-since query; with it, it keeps the destination's copies of
    /// the source's comments in step.
    Comment {
        #[command(subcommand)]
        command: CommentCommand,
    },
    /// List every comment one source's tasks hold that was made or edited since an instant,
    /// oldest first, across every page, with the watermark a later read may start from.
    ///
    /// Each comment carries the task it is on, its id, its URL, its author and whether that is
    /// a `person`, a `bot` or `unknown` — the source's own call — its version at the backend's
    /// own precision, and its body. The watermark is set back by the source's own consistency
    /// window (a search index's lag included), so a caller reading again from it never loses a
    /// comment the source had not yet shown; one read twice carries the same id and version.
    Comments(TaskCommentsArgs),
    /// Run many narrowed searches of one source in one call, each answered under its own key
    /// with every matching task across every page.
    ///
    /// Reads `{"schema_version": 1, "queries": [{"key", "text", "in", "metadata", "origin",
    /// "status"}]}` and answers `{"schema_version": 1, "answers": [{"key", "items", "complete",
    /// "reason"}]}`, `onetaskgraph schema`'s `FindRequest` and `FoundTasks`. A query narrowed
    /// by none of `text`, `metadata` and `origin` is refused naming its key, and nothing is
    /// read. The searches are asked together, in as few requests as the source can answer
    /// them; a page the source refuses ends that search alone, answered `complete: false` with
    /// a reason naming the page, and the command exits 4.
    Find(TaskFindArgs),
    /// Apply many held updates to tasks of one source in one call, each answered on its own.
    ///
    /// Reads `{"schema_version": 1, "updates": [{"item", "if_version", "title", "body",
    /// "status", "priority", "when_priority", "metadata", "remove_metadata",
    /// "repositories"}]}` — every member but `item` optional — and answers
    /// `{"schema_version": 1, "results": [{"item", "outcome", "version", "current_version",
    /// "reason"}]}`, `onetaskgraph schema`'s `UpdateBatch` and `TasksUpdated`. Each update is
    /// one held write of every field it names: `written`, `held` when its priority guard
    /// declines, `version-moved` when its task moved past `if_version`, or `error` naming why;
    /// no item's failure writes or refuses another. Exits 4 when any is `version-moved` or
    /// `error`.
    UpdateMany(TaskBatchArgs),
    /// Set or remove the parent of many tasks in one call, each answered on its own.
    ///
    /// A parent is a task of its child's own source: a GitHub sub-issue under a source's
    /// `sub_issues: parent`, a Linear issue's parent, or a stored field of a folder of Markdown
    /// or an in-memory source.
    Parent {
        #[command(subcommand)]
        command: ParentCommand,
    },
    /// Add or remove many typed links between tasks in one call, each answered on its own.
    ///
    /// A link is a type name over a directed pair of tasks of any configured sources, held in
    /// the store's metadata on both ends and listed in each one's `## Links` section; a type a
    /// source's `link_types` mirrors natively is also written as that tracker's own relation.
    Link {
        #[command(subcommand)]
        command: LinkCommand,
    },
    /// Read the parent, children and links of each task named, in one call.
    ///
    /// Answers `{"schema_version": 1, "items": [{"item", "parent", "children",
    /// "children_complete", "links": [{"type", "direction", "other", "other_end"}],
    /// "links_complete"}]}`, `onetaskgraph schema`'s `TaskRelations`. A link's `other_end` is
    /// `present` or `missing` when its other item is among the ids named, and `unread`
    /// otherwise, so the comparison costs no request.
    Relations(TaskRelationsArgs),
    /// Set one task's status, and nothing else about it.
    ///
    /// Every task it delivers is kept in step with it afterwards, and each is reported.
    Status {
        #[command(subcommand)]
        command: StatusCommand,
    },
    /// Set one task's priority, and nothing else about it.
    ///
    /// Priority is not status: no task it delivers is re-evaluated.
    Priority {
        #[command(subcommand)]
        command: PriorityCommand,
    },
    /// Set the one person a task is assigned to, and nothing else about it.
    ///
    /// Only for a source whose configuration sets `assignees: true`.
    Assignee {
        #[command(subcommand)]
        command: AssigneeCommand,
    },
    /// Replace one task's content, and nothing else about it.
    ///
    /// Content is not status: no task it delivers is re-evaluated.
    Content {
        #[command(subcommand)]
        command: ContentCommand,
    },
    /// Set one key of one task's metadata, and nothing else about it.
    ///
    /// Metadata is not status: no task it delivers is re-evaluated.
    Metadata {
        #[command(subcommand)]
        command: MetadataCommand,
    },
    /// Record one attestation on one task: who cleared its authored content, against which
    /// bar, keyed on a digest of that content the store computes.
    ///
    /// A record of the same kind is replaced; every other kind's is kept. The record goes
    /// void the moment the task's title, body, template answers, repositories, dependency
    /// edges or a caller-owned metadata key not excluded moves.
    Attest(AttestArgs),
    /// Check attestations recorded on one task.
    Attestation {
        #[command(subcommand)]
        command: AttestationCommand,
    },
    /// Print the version-1 digest of one task's authored content: the `content_digest` a
    /// `digest_version` 1 attestation records for the same content and the same --exclude keys,
    /// the same bytes in every release. Reads, writes nothing.
    Digest(TaskDigestArgs),
    /// Update one task: every field named, and nothing else.
    ///
    /// A field already holding the value named is not written, and an update in which nothing
    /// differs writes nothing at all. Naming a status or a list of tasks it delivers keeps every
    /// task it delivers in step with it afterwards, and each is reported; naming neither
    /// re-evaluates nothing.
    Update(TaskUpdateArgs),
    /// Create a task in one source, its body rendered from a template or given as it is.
    ///
    /// Rendered from a template, it records where it came from under the reserved
    /// `onetaskgraph.template` metadata key, and a source that keeps an authoring file
    /// (local-md) stores the answers beside it for a later `task render`. An image its body
    /// references as `![alt](./<name>)` is stored with it from --asset.
    Create(TaskCreateArgs),
    /// Regenerate one task's content from its template in place, and nothing else about it.
    ///
    /// The answers start from the ones stored beside it when they are in step with its
    /// provenance; --var, --answers and --unset are laid over them. It keeps every stored
    /// image asset the new content still references, --asset replacing one by name.
    Render(ItemRenderArgs),
    /// Print the template answers stored beside one task.
    Answers(AnswersArgs),
    /// Write every image asset one task holds into a directory, each as `<DIR>/<name>` under
    /// the name its content references it by.
    ///
    /// Read through the task's source, so it works the same on every store that keeps assets;
    /// a task holding none writes nothing. Under --json it prints the names it wrote, as a list.
    Assets(TaskAssetsArgs),
    /// Project one human action item into its tracker, idempotently, by its `item_id`.
    ///
    /// The input is the v1 `HumanTaskProjection` document `onetaskgraph schema` publishes,
    /// and the answer the `HumanTaskProjected` one: the task, its canonical issue URL, its
    /// project and its source. The item is routed by the source's `purpose: human-task`
    /// routes and created at most once — a durable intent under the destination's
    /// `task_projection` directory is committed before the create is sent, so a retry after a
    /// lost answer binds the same issue or refuses, and never creates a second. A terminal
    /// state is written once and a conflicting one refused.
    // llmlint: ignore[new_command_or_client_gets_its_own_project] The approved design places the human projection verb in the existing CLI over the existing task-write engine, with no alternate tracker client, and the manager ruled (c-adcfc828) that it stays here rather than in a crate of its own; its journeys stay in the per-plugin e2e projects so selection stays targeted. A drafted follow-up weighs moving it.
    ProjectHuman(TaskProjectHumanArgs),
}

/// `onetaskgraph task comments`.
#[derive(Debug, Args)]
pub struct TaskCommentsArgs {
    /// The configured source whose tasks' comments to list.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `StatusReconcileArgs::source`: a
    /// name that cannot be a source name and one naming no configured source are the same typo,
    /// and both owe the same next action.
    #[arg(value_name = "SOURCE")]
    pub source: String,

    /// List the comments made or edited at or after this instant, an RFC 3339 time with its
    /// offset (`2026-09-28T12:00:00Z`) — the `watermark` an earlier read answered.
    #[arg(long, value_name = "RFC3339", value_parser = instant)]
    pub since: DateTime<Utc>,

    /// Keep the tasks whose metadata holds this string, as `task list --metadata` does. Repeat
    /// to require several.
    #[arg(long = "metadata", value_name = "KEY[/SEGMENT...]=VALUE", value_parser = metadata_match)]
    pub metadata: Vec<MetadataMatch>,

    /// Keep the tasks whose projected field holds this value now, as `task list --projected`
    /// does: on a GitHub board, the field's own text, decided from the reads this listing
    /// already makes. Repeat to require several. A location holding an array or an object is
    /// refused, naming it.
    #[arg(long = "projected", value_name = "KEY[/SEGMENT...]=VALUE", value_parser = metadata_match)]
    pub projected: Vec<MetadataMatch>,

    /// Keep the tasks in this status category. Repeat for several.
    #[arg(long = "status", value_name = "S")]
    pub status: Vec<StatusArg>,

    /// Keep only this task, qualified, of SOURCE. Repeat for several.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `StatusSetArgs::id`: `qualified`
    /// in `main` converts it with the next action a user needs.
    #[arg(long = "item", value_name = "ID")]
    pub item: Vec<String>,
}

/// `onetaskgraph task find`.
#[derive(Debug, Args)]
pub struct TaskFindArgs {
    /// The configured source whose tasks are searched.
    // llmlint: ignore[invalid_states_unrepresentable] — as `TaskCommentsArgs::source`: a name that cannot be a source name and one naming no configured source are the same typo, and both owe the same next action.
    #[arg(value_name = "SOURCE")]
    pub source: String,

    /// The file holding the `FindRequest`, or `-` for standard input.
    #[arg(long, value_name = "FILE")]
    pub queries: std::path::PathBuf,
}

/// `onetaskgraph task update-many` and `task comment add-many`.
#[derive(Debug, Args)]
pub struct TaskBatchArgs {
    /// The configured source whose tasks are written.
    // llmlint: ignore[invalid_states_unrepresentable] — as `TaskCommentsArgs::source`.
    #[arg(value_name = "SOURCE")]
    pub source: String,

    /// The file holding the batch, or `-` for standard input.
    #[arg(long, value_name = "FILE")]
    pub input: std::path::PathBuf,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// What `onetaskgraph task parent` can do.
#[derive(Debug, Subcommand)]
pub enum ParentCommand {
    /// Set or remove many tasks' parents, each answered on its own.
    ///
    /// Reads `{"schema_version": 1, "edges": [{"child", "parent", "if_version"}]}` — `parent`
    /// a qualified id of the child's own source, or `null` to remove the child's parent — and
    /// answers `{"schema_version": 1, "results": [{"child", "parent", "outcome", "version",
    /// "reason"}]}`, `onetaskgraph schema`'s `ParentBatch` and `ParentsSet`: `written`,
    /// `unchanged`, `version-moved`, `refused` (a cycle, a parent in another source, or a
    /// limit of the destination, named) or `error`. No edge's answer writes or refuses
    /// another. Exits 4 when any is not `written` or `unchanged`.
    SetMany(RelationBatchArgs),
}

/// What `onetaskgraph task link` can do.
#[derive(Debug, Subcommand)]
pub enum LinkCommand {
    /// Add many typed links, each answered on its own.
    ///
    /// Reads `{"schema_version": 1, "links": [{"from", "to", "type"}]}` and answers
    /// `{"schema_version": 1, "results": [{"from", "to", "type", "outcome", "from_version",
    /// "to_version", "reason"}]}`, `onetaskgraph schema`'s `LinkBatch` and `LinksWritten`:
    /// `written`, `exists` when both ends already hold it, `partial` naming the one end that
    /// landed, or `error`. Repeating an add restores an end that lost the link. Exits 4 when
    /// any is `partial` or `error`.
    AddMany(RelationBatchArgs),
    /// Remove many typed links, each answered on its own: `written`, `absent` when neither end
    /// holds it, `partial` or `error`. A native relation is removed only with the last
    /// mirrored link between its two tasks. Exits 4 when any is `partial` or `error`.
    RemoveMany(RelationBatchArgs),
}

/// `onetaskgraph task parent set-many`, `task link add-many` and `task link remove-many`.
#[derive(Debug, Args)]
pub struct RelationBatchArgs {
    /// The file holding the batch, or `-` for standard input.
    #[arg(long, value_name = "FILE")]
    pub input: std::path::PathBuf,
}

/// `onetaskgraph task relations`.
#[derive(Debug, Args)]
pub struct TaskRelationsArgs {
    /// The tasks' qualified ids, `<source>:<native-id>`.
    // llmlint: ignore[invalid_states_unrepresentable] As `ShowArgs::id`: `qualified` in `main` converts each through `GlobalId::from_str` before anything is read, with the next action a user typing an unqualified id needs.
    #[arg(value_name = "ID", required = true)]
    pub ids: Vec<String>,

    /// Refuse the answer when any item's children were not read whole.
    #[arg(long)]
    pub complete: bool,
}

/// `onetaskgraph task project-human`.
#[derive(Debug, Args)]
pub struct TaskProjectHumanArgs {
    /// The file holding the `HumanTaskProjection` request, or `-` for standard input.
    #[arg(long, value_name = "FILE")]
    pub input: std::path::PathBuf,
}

/// `onetaskgraph task assets`.
#[derive(Debug, Args)]
pub struct TaskAssetsArgs {
    /// The task's qualified id, `<source>:<native-id>`.
    // llmlint: ignore[invalid_states_unrepresentable] As `ShowArgs::id`: `qualified` in `main` converts it through `GlobalId::from_str` before anything is read, with the next action a user typing an unqualified id needs.
    #[arg(value_name = "SOURCE:ID")]
    pub id: String,
    /// The directory each asset is written into, created when it is not there. A file already
    /// there under an asset's name is replaced.
    #[arg(long, value_name = "DIR")]
    pub output_dir: std::path::PathBuf,
}

/// Where a created item's body comes from: exactly one of a template file, a loader
/// document, a body file, or — with none of them — standard input.
// llmlint: ignore-block[invalid_states_unrepresentable] clap's derive has no one-field spelling for mutually exclusive options, so the template's sources are separate optional fields; the ArgGroup and `conflicts_with` on them refuse any two together where they are typed (exit 2), and `template::input` converts them to the one `TemplateInput` enum before anything else reads them.
#[derive(Debug, Args)]
pub struct CreateBodyArgs {
    /// Render the body from this template file, recorded by its absolute path.
    #[arg(long, value_name = "FILE", conflicts_with_all = ["template_loader", "body_file"])]
    pub template: Option<std::path::PathBuf>,

    /// Resolve the template's `extends`, `include` and `import` names in this directory.
    /// Repeat for several.
    #[arg(long = "search-path", value_name = "DIR", requires = "template")]
    pub search_path: Vec<std::path::PathBuf>,

    /// Render the body from the template a loader document states, recorded by its
    /// `reference`; `-` reads standard input.
    #[arg(
        long = "template-loader",
        value_name = "FILE",
        conflicts_with = "body_file"
    )]
    pub template_loader: Option<std::path::PathBuf>,

    /// Read the template's answers from this YAML file; `-` reads standard input.
    #[arg(long, value_name = "FILE", requires = "rendered")]
    pub answers: Option<std::path::PathBuf>,

    /// Answer one template variable, over the answers file. Repeat for several.
    #[arg(
        long = "var",
        value_name = "NAME=VALUE",
        allow_hyphen_values = true,
        value_parser = var_assignment,
        requires = "rendered"
    )]
    pub var: Vec<VarAssignment>,

    /// Read the body from this file, byte for byte, rather than rendering it.
    #[arg(long = "body-file", value_name = "PATH")]
    pub body_file: Option<std::path::PathBuf>,
}
// llmlint: ignore-end[invalid_states_unrepresentable]

/// What every create names about the item besides its body.
#[derive(Debug, Args)]
pub struct CreateItemArgs {
    /// The configured source to create it in.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `CopyArgs::to`: `main` converts
    /// it through `SourceName::new` with the next action a user needs.
    #[arg(value_name = "SOURCE")]
    pub source: String,

    /// The project to file it under, by the source's own id (or qualified with that source).
    #[arg(long, value_name = "P")]
    pub project: String,

    /// Its title.
    #[arg(long, value_name = "TITLE")]
    pub title: String,

    /// Give it this label. Repeat for several.
    #[arg(long = "label", value_name = "L")]
    pub label: Vec<String>,

    /// A repository its work changes, as a normalized origin (`github.com/owner/name`). Repeat
    /// for several.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — `main` converts each through the
    /// contract's own `Repository` and refuses one naming the problem.
    #[arg(long = "repository", value_name = "R")]
    pub repository: Vec<String>,

    /// Set one caller-owned metadata key to one JSON value. Repeat for several; a key in the
    /// reserved `onetaskgraph.` namespace is refused.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `MetadataSetArgs::key`: `main`
    /// converts each through `MetadataKey::new` and parses its value as JSON before anything
    /// is built.
    #[arg(long = "metadata", value_name = "KEY=JSON", allow_hyphen_values = true)]
    pub metadata: Vec<String>,

    /// Who may read it: `public` or `private`. Its repositories and its project tighten it,
    /// and nothing loosens it — a project already private stays private.
    #[arg(long = "classification", value_name = "CLASSIFICATION")]
    pub classification: Option<ClassificationArg>,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,

    #[command(flatten)]
    pub body: CreateBodyArgs,
}

/// `onetaskgraph task create`.
#[derive(Debug, Args)]
#[command(group = clap::ArgGroup::new("rendered").args(["template", "template_loader"]).multiple(false))]
pub struct TaskCreateArgs {
    #[command(flatten)]
    pub item: CreateItemArgs,

    /// Its status category; `todo` when none is given.
    #[arg(long = "status", value_name = "CATEGORY")]
    pub status: Option<StatusArg>,

    /// A task it depends on, qualified (`work:T-1`). Repeat for several.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `ShowArgs::id`.
    #[arg(long = "depends-on", value_name = "ID")]
    pub depends_on: Vec<String>,

    /// A task it delivers, qualified. Repeat for several; each is kept in step with it.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `ShowArgs::id`.
    #[arg(long = "delivers", value_name = "ID")]
    pub delivers: Vec<String>,

    /// The one person it is assigned to, as its source names a person — a GitHub login, a
    /// Linear display name, the string as given in a folder or in memory. Taken at most once,
    /// and only by a source whose configuration sets `assignees: true`; without it the create
    /// names nobody — a destination's own default, such as a Linear team's template or triage
    /// rule, may still assign someone.
    #[arg(long = "assignee", value_name = "PERSON")]
    pub assignee: Option<String>,

    #[command(flatten)]
    pub assets: AssetArgs,
}

/// The image assets a create or a render stores with a task or a document.
#[derive(Debug, Args)]
pub struct AssetArgs {
    /// Store this file with it, under the file's base name: an image (.png, .jpg, .jpeg, .gif,
    /// .webp or .svg), which its content references as `![alt](./<name>)`, or any other file,
    /// referenced as a link, `[text](./<name>)`. Repeat for several; each must be referenced.
    #[arg(long = "asset", value_name = "PATH")]
    pub asset: Vec<std::path::PathBuf>,
}

/// `onetaskgraph task render` and `onetaskgraph document render`: what every render names, and
/// the image assets to store with the item.
#[derive(Debug, Args)]
pub struct ItemRenderArgs {
    #[command(flatten)]
    pub render: RenderArgs,

    #[command(flatten)]
    pub assets: AssetArgs,
}

/// `onetaskgraph document create`.
#[derive(Debug, Args)]
#[command(group = clap::ArgGroup::new("rendered").args(["template", "template_loader"]).multiple(false))]
pub struct DocumentCreateArgs {
    #[command(flatten)]
    pub item: CreateItemArgs,

    /// Write it under this id: a document the source holds by it is replaced, and otherwise
    /// one is created under it.
    #[arg(long = "id", value_name = "DOC", value_parser = native_id)]
    pub id: Option<NativeId>,

    #[command(flatten)]
    pub assets: AssetArgs,
}

/// `onetaskgraph project create`.
///
/// What `document create` names about an item, less the project it is filed under — a project
/// is filed under none — with the id it is written under required, and a status.
#[derive(Debug, Args)]
#[command(group = clap::ArgGroup::new("rendered").args(["template", "template_loader"]).multiple(false))]
pub struct ProjectCreateArgs {
    /// The configured source to create it in.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `CopyArgs::to`: `main` converts
    /// it through `SourceName::new` with the next action a user needs.
    #[arg(value_name = "SOURCE")]
    pub source: String,

    /// Write it under this id: a project the source holds by it is replaced, and otherwise
    /// one is created under it.
    #[arg(long = "id", value_name = "NATIVE-ID", value_parser = native_id)]
    pub id: NativeId,

    /// Its title.
    #[arg(long, value_name = "TITLE")]
    pub title: String,

    /// Its status category: `todo` for a new project when none is given, and the status it
    /// holds for one being replaced.
    #[arg(long = "status", value_name = "CATEGORY")]
    pub status: Option<StatusArg>,

    /// Give it this label. Repeat for several; given, they replace the labels a project being
    /// replaced holds.
    #[arg(long = "label", value_name = "L")]
    pub label: Vec<String>,

    /// A repository it concerns, as a normalized origin (`github.com/owner/name`). Repeat for
    /// several; given, they replace the repositories a project being replaced holds.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — `main` converts each through the
    /// contract's own `Repository` and refuses one naming the problem.
    #[arg(long = "repository", value_name = "R")]
    pub repository: Vec<String>,

    /// Set one caller-owned metadata key to one JSON value. Repeat for several; a key in the
    /// reserved `onetaskgraph.` namespace is refused, and every other key a project being
    /// replaced holds is kept.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `MetadataSetArgs::key`: `main`
    /// converts each through `MetadataKey::new` and parses its value as JSON before anything
    /// is built.
    #[arg(long = "metadata", value_name = "KEY=JSON", allow_hyphen_values = true)]
    pub metadata: Vec<String>,

    /// Who may read it: `public` or `private`. Its repositories and its project tighten it,
    /// and nothing loosens it — a project already private stays private.
    #[arg(long = "classification", value_name = "CLASSIFICATION")]
    pub classification: Option<ClassificationArg>,

    /// Render the project — and every member its template declares — and print what would be
    /// created, writing nothing.
    #[arg(long = "dry-run")]
    pub dry_run: bool,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,

    #[command(flatten)]
    pub body: CreateBodyArgs,
}

/// `onetaskgraph task render`, `onetaskgraph project render` and `onetaskgraph document render`.
// llmlint: ignore-block[invalid_states_unrepresentable] clap's derive has no one-field spelling for mutually exclusive options, so the template's sources are separate optional fields; the ArgGroup and `conflicts_with` on them refuse any two together where they are typed (exit 2), and `template::input` converts them to the one `TemplateInput` enum before anything else reads them.
#[derive(Debug, Args)]
pub struct RenderArgs {
    /// The item's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `ShowArgs::id`.
    #[arg(value_name = "ID")]
    pub id: String,

    /// Render this template file rather than the one the item records.
    #[arg(long, value_name = "FILE", conflicts_with = "template_loader")]
    pub template: Option<std::path::PathBuf>,

    /// Resolve the template's `extends`, `include` and `import` names in this directory —
    /// the given template's, or the recorded file's. Repeat for several.
    #[arg(
        long = "search-path",
        value_name = "DIR",
        conflicts_with = "template_loader"
    )]
    pub search_path: Vec<std::path::PathBuf>,

    /// Render the template a loader document states, which a recorded reference that is not
    /// a readable file requires; `-` reads standard input.
    #[arg(long = "template-loader", value_name = "FILE")]
    pub template_loader: Option<std::path::PathBuf>,

    /// Read answers from this YAML file, laid over the base; `-` reads standard input.
    #[arg(long, value_name = "FILE")]
    pub answers: Option<std::path::PathBuf>,

    /// Answer one variable, over the answers file. Repeat for several.
    #[arg(
        long = "var",
        value_name = "NAME=VALUE",
        allow_hyphen_values = true,
        value_parser = var_assignment
    )]
    pub var: Vec<VarAssignment>,

    /// Drop the answer this variable held, so it takes its default. Repeat for several.
    #[arg(long = "unset", value_name = "NAME", value_parser = variable_name)]
    pub unset: Vec<String>,

    /// Render and report, and write nothing.
    #[arg(long = "dry-run")]
    pub dry_run: bool,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}
// llmlint: ignore-end[invalid_states_unrepresentable]

/// `onetaskgraph task answers`, `onetaskgraph project answers` and
/// `onetaskgraph document answers`.
#[derive(Debug, Args)]
pub struct AnswersArgs {
    /// The item's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `ShowArgs::id`.
    #[arg(value_name = "ID")]
    pub id: String,
}

/// One `--unset NAME`, refused unless a variable could be declared with it.
fn variable_name(raw: &str) -> Result<String, String> {
    if onetaskgraph_core::template::is_variable_name(raw) {
        Ok(raw.to_owned())
    } else {
        Err(format!(
            "{raw:?} is not a variable name, which matches ^[a-z][a-z0-9_]*$; next: name a \
             variable the template declares — `onetaskgraph template variables` lists them"
        ))
    }
}

/// `onetaskgraph task update`.
///
/// Every flag names one field of the task, and at least one is required — refused by
/// `update::update_task` rather than by a required group, which would spell every flag into the
/// usage line. A list flag given once or more replaces that list whole; its `--no-…` twin
/// replaces it with none.
// llmlint: ignore-block[invalid_states_unrepresentable] clap's derive has no one-field spelling for "a list, or explicitly none, or not named", so each replaceable list is a repeated option beside a `--no-…` flag; `conflicts_with` refuses the two together where they are typed (exit 2), and `update::request` folds each pair into the contract's own `Option<Vec<_>>` before anything else reads them.
#[derive(Debug, Args)]
pub struct TaskUpdateArgs {
    /// The task's qualified id, `<source>:<native-id>`.
    #[arg(value_name = "ID")]
    pub id: String,

    /// Its title.
    #[arg(long, value_name = "TITLE")]
    pub title: Option<String>,

    /// Replace its content with this file's bytes.
    #[arg(long = "body-file", value_name = "PATH")]
    pub body_file: Option<std::path::PathBuf>,

    /// Its status category.
    #[arg(long = "status", value_name = "CATEGORY")]
    pub status: Option<StatusArg>,

    /// The status's own word, where the source keeps one — a folder of Markdown writes it as
    /// it is, and a source mapping statuses by category writes the category's option. The
    /// category's own word when left out.
    #[arg(long = "status-name", value_name = "NAME", requires = "status")]
    pub status_name: Option<String>,

    /// Its priority; `none` clears it.
    #[arg(long = "priority", value_name = "PRIORITY")]
    pub priority: Option<PriorityArg>,

    /// Set one caller-owned metadata key to one JSON value. Repeat for several; every other
    /// key is kept.
    #[arg(long = "metadata", value_name = "KEY=JSON", allow_hyphen_values = true)]
    pub metadata: Vec<String>,

    /// Remove one caller-owned metadata key. Repeat for several; a key the task does not hold
    /// is no write.
    #[arg(long = "remove-metadata", value_name = "KEY")]
    pub remove_metadata: Vec<String>,

    /// A task it delivers, qualified. Repeat for several; together they replace the list.
    #[arg(long = "delivers", value_name = "ID", conflicts_with = "no_delivers")]
    pub delivers: Vec<String>,

    /// Replace the list of tasks it delivers with none.
    #[arg(long = "no-delivers")]
    pub no_delivers: bool,

    /// A task it depends on, qualified, or a dependency endpoint as a JSON object of `id` and
    /// `kind` — and `designator` for the opaque form. Repeat for several; together they replace
    /// its dependencies. Onto a source not declared private, one naming a task of a source that
    /// is, by its native id, is written as that source's designator and the id; an object
    /// carrying any other key is refused naming the key.
    #[arg(
        long = "depends-on",
        value_name = "ID",
        conflicts_with = "no_depends_on"
    )]
    pub depends_on: Vec<String>,

    /// Replace its dependencies with none.
    #[arg(long = "no-depends-on")]
    pub no_depends_on: bool,

    /// A repository it names, as its origin — `github.com/owner/name`. Repeat for several;
    /// together they replace its repositories list, and nothing else about it. Where its issue
    /// lives is never moved.
    #[arg(
        long = "repository",
        value_name = "ORIGIN",
        value_parser = repository,
        conflicts_with = "no_repositories"
    )]
    pub repository: Vec<Repository>,

    /// Replace its repositories list with none.
    #[arg(long = "no-repositories")]
    pub no_repositories: bool,

    /// Close it as a duplicate of this task, the survivor, qualified — natively where the
    /// backend can say so, GitHub's duplicate closure and Linear's duplicate relation — and
    /// record the typed `duplicate` link at both ends. It implies `--status cancelled`, and any
    /// other status beside it is refused, writing nothing.
    // llmlint: ignore[invalid_states_unrepresentable] As `id`: a `GlobalId` here would refuse an unqualified id as a bad invocation under clap's wording, and `qualified` converts it immediately with the next action a user needs.
    #[arg(long = "duplicate-of", value_name = "ID")]
    pub duplicate_of: Option<String>,

    /// Write the update only while the task holds this priority — `none` for a task with none.
    /// Repeat for several. At any other, nothing of the update is written — none of its fields —
    /// and the answer's `guard` says `held` with the priority the task holds; every field it
    /// names is otherwise written together, in one write held to the version the guard read.
    #[arg(long = "when-priority", value_name = "PRIORITY")]
    pub when_priority: Vec<PriorityArg>,

    #[command(flatten)]
    pub expect: ExpectArgs,

    #[command(flatten)]
    pub held: IfVersionArgs,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}
// llmlint: ignore-end[invalid_states_unrepresentable]

/// What `onetaskgraph task priority` can do.
#[derive(Debug, Subcommand)]
pub enum PriorityCommand {
    /// Set one task's priority, and nothing else about it; `none` clears it.
    Set(PrioritySetArgs),
}

/// `onetaskgraph task priority set`.
#[derive(Debug, Args)]
pub struct PrioritySetArgs {
    /// The task's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `StatusSetArgs::id`: a `GlobalId`
    /// here would refuse an unqualified id as a bad invocation under clap's wording, and
    /// `qualified` in `main` converts it immediately with the next action a user needs.
    #[arg(value_name = "ID")]
    pub id: String,

    /// The priority to set.
    #[arg(value_name = "PRIORITY")]
    pub priority: PriorityArg,

    /// Write only while the task holds this priority — `none` for a task with none. Repeat for
    /// several. At any other the task keeps its own, nothing is written, and the answer's
    /// `outcome` is `held`, with `priority_condition` naming what it holds: the semantics of
    /// `task copy --when-destination-priority`. Costs one read of the task before the write.
    #[arg(long = "when-priority", value_name = "PRIORITY")]
    pub when_priority: Vec<PriorityArg>,

    #[command(flatten)]
    pub expect: ExpectArgs,

    #[command(flatten)]
    pub held: IfVersionArgs,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// What `onetaskgraph task assignee` can do.
#[derive(Debug, Subcommand)]
pub enum AssigneeCommand {
    /// Assign one task to one person, replacing every person it held — or, naming none, to
    /// nobody — and nothing else about it.
    Set(AssigneeSetArgs),
}

/// `onetaskgraph task assignee set`.
#[derive(Debug, Args)]
pub struct AssigneeSetArgs {
    /// The task's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `StatusSetArgs::id`.
    #[arg(value_name = "ID")]
    pub id: String,

    /// The person to assign it to, as its source names a person — a GitHub login, a Linear
    /// display name, the string as given in a folder or in memory. Left out, the task is
    /// unassigned. Every person it held before is replaced.
    #[arg(value_name = "PERSON")]
    pub person: Option<String>,

    #[command(flatten)]
    pub held: IfVersionArgs,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// What `onetaskgraph task content` can do.
#[derive(Debug, Subcommand)]
pub enum ContentCommand {
    /// Replace one task's content with a file's bytes, and nothing else about it.
    ///
    /// Status, priority, metadata, labels, repositories and dependencies are left as they
    /// were. There is no compare-and-set: the file's bytes replace whatever the task holds.
    Set(ContentSetArgs),
}

/// `onetaskgraph task content set`.
#[derive(Debug, Args)]
pub struct ContentSetArgs {
    /// The task's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `StatusSetArgs::id`.
    #[arg(value_name = "ID")]
    pub id: String,

    /// Read the new content from this file, byte for byte.
    #[arg(long, value_name = "PATH")]
    pub file: std::path::PathBuf,

    #[command(flatten)]
    pub expect: ExpectArgs,

    #[command(flatten)]
    pub held: IfVersionArgs,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// What `onetaskgraph task metadata`, `project metadata` and `document metadata` can do.
#[derive(Debug, Subcommand)]
pub enum MetadataCommand {
    /// Set one metadata key to one JSON value, adding the key or replacing what it holds.
    ///
    /// Every other key, and every other field of the record, is left as it was; a key already
    /// holding the value is not written at all.
    Set(MetadataSetArgs),
}

/// `onetaskgraph <task|project|document> metadata set`.
#[derive(Debug, Args)]
pub struct MetadataSetArgs {
    /// The record's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `StatusSetArgs::id`: a `GlobalId`
    /// here would refuse an unqualified id as a bad invocation under clap's wording, and
    /// `qualified` in `main` converts it immediately with the next action a user needs.
    #[arg(value_name = "ID")]
    pub id: String,

    /// The key, `<namespace>.<name>`: two or more non-empty dot-separated segments, never in
    /// the `onetaskgraph.` namespace.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `id` above: `metadata_key` in
    /// `main` converts it through `MetadataKey::new` before anything is built, and a clap
    /// value parser would report the same refusal as a bad invocation without its next action.
    #[arg(value_name = "KEY")]
    pub key: String,

    /// The value, as exactly one JSON value: `null`, `true`, `3`, `"text"`, `[…]` or `{…}`.
    ///
    /// Parsed strictly as JSON and never as YAML, so a bare word such as `yes` or a date such
    /// as `2026-01-01` is refused rather than silently given a type; quote a string.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `key` above: `metadata_value` in
    /// `main` parses it before anything is built, naming the parse error and the next action.
    #[arg(value_name = "VALUE", allow_hyphen_values = true)]
    pub value: String,

    /// As `--expect` on every task write, for a task's metadata; a project's takes none. A
    /// document's write is made only while the document is at that version: it is read first,
    /// and refused, writing nothing, when it is at another.
    #[command(flatten)]
    pub expect: ExpectArgs,

    #[command(flatten)]
    pub held: IfVersionArgs,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// `onetaskgraph task attest`, `project attest` and `document attest`.
#[derive(Debug, Args)]
pub struct AttestArgs {
    /// The item's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `MetadataSetArgs::id`: `qualified`
    /// in `main` converts it with the next action a user needs.
    #[arg(value_name = "ID")]
    pub id: String,

    /// The kind of attestation, such as `design-approval`: letters, digits, `.`, `_` and `-`.
    /// A record of this kind the item already holds is replaced.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — `attest` converts it through
    /// `AttestationKind::new`, which names the flag and what is wrong, before anything is read.
    #[arg(long, value_name = "KIND")]
    pub kind: String,

    /// Who attests, as you label them: one line.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `kind`: `attest` converts it through
    /// `AttestationLabel::new`, which names the flag and what is wrong, before anything is read;
    /// a clap value parser would refuse it as a bad invocation without that next action.
    #[arg(long, value_name = "LABEL")]
    pub by: String,

    /// The fingerprint of the bar the content is cleared against, as you compute it: a later
    /// check given another bar answers `void` with `bar-moved`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `by`, through `AttestationLabel::new`.
    #[arg(long, value_name = "FINGERPRINT")]
    pub bar: String,

    /// Leave this caller-owned metadata key out of the digest, so a change to it does not
    /// void the record. Repeat for several; the record lists them as `excludes`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `MetadataSetArgs::key`: converted
    /// through `MetadataKey::new` before anything is read.
    #[arg(long = "exclude", value_name = "KEY")]
    pub exclude: Vec<String>,

    /// A note recorded with it.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `by`, through `AttestationNote::new`.
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,

    /// Record it only while the item is at this version, as a read of it reported: it is
    /// read first, and refused, writing nothing, at any other.
    #[arg(long = "if-version", value_name = "VERSION")]
    pub if_version: Option<String>,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// What `onetaskgraph document approval` can do: the three steps of the protocol
/// `onetaskgraph_core::attestation::approval` states.
#[derive(Debug, Subcommand)]
pub enum ApprovalCommand {
    /// Print `{"board_copy": ID, "key": KEY}` for one document as it stands, writing nothing.
    ///
    /// The key binds the document's content digest — the one an attestation records — the
    /// kind and the bar. It is opaque: hand it back to `record` and `undo` unchanged. Where the
    /// source's cache is on, the document's whole plan is read and held on this host with it, so
    /// `record` need not read the document again.
    Snapshot(ApprovalSnapshotArgs),
    /// Record the attestation of KIND against BAR, only while the document's key is still the
    /// one read on standard input.
    ///
    /// Standard input — or the file --input names — is JSON, `{"board_copy": ID, "key": KEY,
    /// "actor": LABEL, "on_behalf_of": LABEL|null}`. It always prints JSON `{"board_copy", "key"}` and exits 0 in two cases:
    /// with the key given, once the attestation is written — `by` the actor, its note the JSON
    /// `{"actor", "on_behalf_of"}` — and with another key, the document's current one, when
    /// the content or the bar is not what the key given names, nothing having been written.
    /// Any other outcome exits non-zero.
    ///
    /// On a GitHub board the approval is a comment on the document, and in Linear one on the
    /// project the document is filed in, never written into its body. Its one visible line names
    /// --label and the approver. Approving again adds another and leaves the earlier one: the
    /// newest counts. On a board, where this host holds what the key was made of, adding it is
    /// the one request made, and a document that is no longer the one the key names has the
    /// comment taken back.
    Record(ApprovalRecordArgs),
    /// Remove the attestation of KIND recorded under the key read on standard input, and
    /// print that `{"board_copy", "key"}` once no such record is left.
    ///
    /// It reads what `record` read. The record is matched by the key it was recorded
    /// under — its own bar and the content it cleared — not by what the document or the bar
    /// are now. A document holding no record of the kind is already undone (exit 0); one
    /// holding a record under another key keeps it, and the command exits non-zero. Every
    /// other kind's record and every other metadata key is left as it was.
    ///
    /// On a GitHub board or Linear it deletes every approval comment of KIND this source's
    /// account wrote, once one is under the key, and writes nothing else.
    Undo(ApprovalUndoArgs),
}

/// `onetaskgraph document approval snapshot`.
#[derive(Debug, Args)]
pub struct ApprovalSnapshotArgs {
    /// The document's qualified id, `<source>:<native-id>`.
    // llmlint: ignore[invalid_states_unrepresentable] Clap collects the id as text so one that is not qualified is refused with the next action a user needs; the command converts it to a `GlobalId` before any source is read.
    #[arg(value_name = "ID")]
    pub id: String,

    #[command(flatten)]
    pub bound: ApprovalBoundArgs,

    /// The content digest of the document as you read it, `sha256:` and 64 lowercase hex
    /// digits. Where this host holds the document at that digest the key is made from it, and
    /// its source is asked nothing; any other digest leaves the document to be read.
    // llmlint: ignore[invalid_states_unrepresentable] Clap collects the digest as text so a malformed one is refused as a failure document naming the flag; the command converts it to a `Sha256Digest` before any source is read.
    #[arg(long, value_name = "DIGEST")]
    pub content_digest: Option<String>,
}

/// The kind and the bar an approval key binds beside the content.
#[derive(Debug, Args)]
pub struct ApprovalBoundArgs {
    /// The kind of attestation, such as `design-approval`: letters, digits, `.`, `_` and `-`.
    // llmlint: ignore[invalid_states_unrepresentable] Clap collects the kind as text so a malformed one is refused as a failure document naming the flag; the command converts it to an `AttestationKind` before any source is read.
    #[arg(long, value_name = "KIND")]
    pub kind: String,

    /// The fingerprint of the bar the content is cleared against, as you compute it: one
    /// line, not blank.
    // llmlint: ignore[invalid_states_unrepresentable] Clap collects the bar as text so a blank one is refused as a failure document naming the flag; the command converts it to an `AttestationLabel` before any source is read.
    #[arg(long, value_name = "FINGERPRINT")]
    pub bar: String,
}

/// `onetaskgraph document approval record`.
#[derive(Debug, Args)]
pub struct ApprovalRecordArgs {
    #[command(flatten)]
    pub bound: ApprovalBoundArgs,

    /// The noun the one visible line of a hosted approval comment approves, such as `Design`:
    /// one line, not blank. KIND when it is left out. A record kept in the document itself
    /// carries none.
    // llmlint: ignore[invalid_states_unrepresentable] Clap collects the label as text so a blank or multi-line one is refused as a failure document naming the flag; the command converts it to an `AttestationLabel` before any source is read.
    #[arg(long, value_name = "TEXT")]
    pub label: Option<String>,

    /// The file holding the request, or `-` for standard input.
    #[arg(long, value_name = "FILE", default_value = "-")]
    pub input: std::path::PathBuf,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// `onetaskgraph document approval undo`.
#[derive(Debug, Args)]
pub struct ApprovalUndoArgs {
    /// The kind of attestation to remove.
    // llmlint: ignore[invalid_states_unrepresentable] Clap collects the kind as text so a malformed one is refused as a failure document naming the flag; the command converts it to an `AttestationKind` before any source is read.
    #[arg(long, value_name = "KIND")]
    pub kind: String,

    /// The file holding the request, or `-` for standard input.
    #[arg(long, value_name = "FILE", default_value = "-")]
    pub input: std::path::PathBuf,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// What `onetaskgraph task attestation` and `document attestation` can do.
#[derive(Debug, Subcommand)]
pub enum AttestationCommand {
    /// Check one kind of attestation: `valid` (exit 0) when its record's content is the
    /// item's and, given --bar, its bar is that bar; `void` with a reason, or `absent`, exit 3.
    Check(AttestationCheckArgs),
}

/// What `onetaskgraph project attestation` can do.
#[derive(Debug, Subcommand)]
pub enum ProjectAttestationCommand {
    /// Check one kind of attestation on the project — or, with --tasks, on every task filed
    /// under it, one entry per task. Exit 0 only when every record checked is valid, else 3.
    Check(ProjectAttestationCheckArgs),
    /// Check the project, its tasks and its documents together, for several kinds and bars.
    /// Read each listing and document comments once across kinds. Exit 0 if all are valid, else 3.
    ///
    /// With --json, answers {project, entries}; each entry names its qualified id, record
    /// (project, task or document), kind, state and reason. Each --require KIND[=BAR] checks
    /// its own optional bar. Task filters apply only to tasks; --metadata selects documents.
    CheckAll(ProjectAttestationBatchArgs),
}

/// `onetaskgraph task attestation check` and `document attestation check`.
#[derive(Debug, Args)]
pub struct AttestationCheckArgs {
    /// The item's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `AttestArgs::id`.
    #[arg(value_name = "ID")]
    pub id: String,

    /// The kind of attestation to check.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `AttestArgs::kind`.
    #[arg(long, value_name = "KIND")]
    pub kind: String,

    /// The fingerprint of the bar as it is now: a record cleared against another answers
    /// `void` with `bar-moved`. Left out, the bar is not checked.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `AttestArgs::bar`: converted through
    /// `AttestationLabel::new`, naming the flag, before anything is read.
    #[arg(long, value_name = "FINGERPRINT")]
    pub bar: Option<String>,
}

/// `onetaskgraph task digest`.
#[derive(Debug, Args)]
pub struct TaskDigestArgs {
    /// The task's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `AttestArgs::id`.
    #[arg(value_name = "ID")]
    pub id: String,

    /// A caller-owned metadata key to leave out of the digest, as `task attest --exclude`
    /// leaves it out. Repeat for several.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `AttestArgs::exclude`: converted
    /// through `MetadataKey::new`, naming the flag, before anything is read.
    #[arg(long, value_name = "KEY")]
    pub exclude: Vec<String>,
}

/// `onetaskgraph project attestation check`.
#[derive(Debug, Args)]
pub struct ProjectAttestationCheckArgs {
    #[command(flatten)]
    pub check: AttestationCheckArgs,

    /// Check every task filed under the project rather than the project itself.
    #[arg(long)]
    pub tasks: bool,

    /// With --tasks, keep only the tasks at this status category; repeat for several. A task
    /// left out is not read for its record.
    #[arg(long, value_name = "CATEGORY", requires = "tasks")]
    pub status: Vec<StatusArg>,

    /// With --tasks, leave out the tasks at this status category; repeat for several.
    #[arg(long = "not-status", value_name = "CATEGORY", requires = "tasks")]
    pub not_status: Vec<StatusArg>,

    /// With --tasks, keep only the tasks whose check answers this state; repeat for several.
    /// The exit is still 0 only when every task listed is `valid`.
    #[arg(long, value_name = "STATE", requires = "tasks")]
    pub state: Vec<CheckStateArg>,
}

/// `project attestation check-all`.
#[derive(Debug, Args)]
pub struct ProjectAttestationBatchArgs {
    /// The project's qualified id.
    #[arg(value_name = "ID")]
    pub id: String,
    /// Kind and optional bar, KIND[=BAR]. Repeat for several independent requirements.
    #[arg(long = "require", value_name = "KIND[=BAR]", required = true)]
    pub requirements: Vec<String>,
    /// Keep tasks at these status categories; repeat for several.
    #[arg(long, value_name = "CATEGORY")]
    pub status: Vec<StatusArg>,
    /// Leave out tasks at these status categories.
    #[arg(long = "not-status", value_name = "CATEGORY")]
    pub not_status: Vec<StatusArg>,
    /// Keep task answers in these states, independently for each kind.
    #[arg(long, value_name = "STATE")]
    pub state: Vec<CheckStateArg>,
    /// Keep documents matching every metadata predicate, as `document list --metadata`.
    #[arg(long = "metadata", value_name = "KEY[/SEGMENT...]=VALUE", value_parser = metadata_match)]
    pub metadata: Vec<MetadataMatch>,
}

/// An attestation check's state, as the command line spells it: a mirror of
/// [`onetaskgraph_core::attestation::AttestationState`] for the reason [`StatusArg`] is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CheckStateArg {
    /// The record holds.
    Valid,
    /// A record is there and no longer holds.
    Void,
    /// No record of the kind is there.
    Absent,
}

impl From<CheckStateArg> for onetaskgraph_core::attestation::AttestationState {
    fn from(value: CheckStateArg) -> Self {
        match value {
            CheckStateArg::Valid => Self::Valid,
            CheckStateArg::Void => Self::Void,
            CheckStateArg::Absent => Self::Absent,
        }
    }
}

/// The other way round, matched exhaustively, so a state the core gains fails to compile here
/// until `--state` can spell it, rather than going missing from its choices.
impl From<onetaskgraph_core::attestation::AttestationState> for CheckStateArg {
    fn from(value: onetaskgraph_core::attestation::AttestationState) -> Self {
        use onetaskgraph_core::attestation::AttestationState;
        match value {
            AttestationState::Valid => Self::Valid,
            AttestationState::Void => Self::Void,
            AttestationState::Absent => Self::Absent,
        }
    }
}

/// What `onetaskgraph task status` can do.
#[derive(Debug, Subcommand)]
pub enum StatusCommand {
    /// Set one task's status to a category, and nothing else about it.
    Set(StatusSetArgs),
    /// Bring every card of one source in line with its issue's closure — an on-demand tool,
    /// run by a person after closures made outside the stack.
    ///
    /// An item needs it when its issue is closed with a reason that reads `done` (completed,
    /// or no reason) or `cancelled` (not planned, duplicate) and its card does not sit at the
    /// option the source's `status_mapping` gives that category. Only the card is written —
    /// never the issue's state, which already says it — one write per item through the
    /// source's own write pacing. Open items, other closures and items already in line are
    /// never written and never listed.
    ///
    /// Candidates come from the board's own `is:closed` filter, never its unfiltered items,
    /// and each is confirmed from what that read carries. A source whose status is its closure
    /// — Linear, a folder of Markdown, an in-memory source, and a plugin that does not declare
    /// `reconcile_status` — answers no items and is sent no request.
    ///
    /// Exits 0 when every listed item was updated (or would be, under --dry-run), 4 when any
    /// failed, and 1 when the whole command was refused.
    Reconcile(StatusReconcileArgs),
    /// Move to `done` every item the configured sources hold for the issues a landing closed,
    /// by issue reference.
    ///
    /// Every source the configuration declares is asked — not only the default selection — or
    /// only those --source names, one after another in configuration order; each whose plugin
    /// declares `complete_by_issue` is read once per 50 references, and no board is read whole.
    /// Every other source is sent no request and listed under `unsupported`.
    ///
    /// Per reference and source: no item for the issue, or an issue the source's credential
    /// cannot see, is `absent`; an issue closed as not planned or duplicate is `skipped`; one
    /// closed as completed whose card already reads `done` is `unchanged`; every other item is
    /// written `done` through the status write — its card moved, and its issue closed as
    /// completed if it is still open, never reopened — and `updated`, with every task it
    /// delivers kept in step as `task status set` keeps them.
    ///
    /// Exits 0 when no item failed, 4 when any failed or a delivered task could not be kept in
    /// step, and 1 when the whole command was refused.
    Complete(StatusCompleteArgs),
}

/// `onetaskgraph task status reconcile`.
#[derive(Debug, Args)]
pub struct StatusReconcileArgs {
    /// The configured source whose cards to bring in line. A source name, never a qualified
    /// id.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `CopyArgs::to`: a name that cannot
    /// be a source name and one that names no configured source are the same typo, and both
    /// owe the same next action.
    #[arg(long, value_name = "SOURCE")]
    pub source: String,

    /// Read and list every item that would be brought in line, and write nothing.
    #[arg(long = "dry-run")]
    pub dry_run: bool,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// `onetaskgraph task status complete`.
#[derive(Debug, Args)]
pub struct StatusCompleteArgs {
    /// An issue a landing closed, as `owner/name#N` — the spelling a landing event's `closes`
    /// reports. Repeat it, or give several after one flag; a reference named twice is answered
    /// once per source.
    #[arg(long = "issue", value_name = "REF", num_args = 1.., required = true, value_parser = issue_ref)]
    pub issue: Vec<IssueRef>,

    /// Ask only this configured source. Repeat for several. Without it, every configured
    /// source is asked.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `StatusReconcileArgs::source`.
    #[arg(long = "source", value_name = "SOURCE")]
    pub source: Vec<String>,

    /// Read and list every item that would be moved, and write nothing.
    #[arg(long = "dry-run")]
    pub dry_run: bool,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// An issue reference, refused as a usage error naming it.
fn issue_ref(value: &str) -> Result<IssueRef, String> {
    value.parse()
}

/// `onetaskgraph task status set`.
#[derive(Debug, Args)]
pub struct StatusSetArgs {
    /// The task's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `CommentAddArgs::id`: a `GlobalId`
    /// here would refuse an unqualified id as a bad invocation under clap's wording, and
    /// `qualified` in `main` converts it immediately with the next action a user needs.
    #[arg(value_name = "ID")]
    pub id: String,

    /// The status category to set.
    #[arg(value_name = "CATEGORY")]
    pub category: StatusArg,

    /// Close it as a duplicate of this task, the survivor, qualified: only beside `cancelled`,
    /// and natively where the backend can say so — GitHub's duplicate closure, Linear's
    /// duplicate relation — with the typed `duplicate` link recorded at both ends. Beside any
    /// other category it is refused, writing nothing.
    // llmlint: ignore[invalid_states_unrepresentable] As `id`: `qualified` in `main` converts it immediately, with the next action a user needs.
    #[arg(long = "duplicate-of", value_name = "ID")]
    pub duplicate_of: Option<String>,

    #[command(flatten)]
    pub expect: ExpectArgs,

    #[command(flatten)]
    pub held: IfVersionArgs,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// What `onetaskgraph project status` can do.
#[derive(Debug, Subcommand)]
pub enum ProjectStatusCommand {
    /// Set one project's status to a category, and nothing else about it — its title, content,
    /// labels, metadata, repositories, dependencies and tasks stay as they are.
    ///
    /// The category lands where the source's own mapping sends it for a project. On a GitHub
    /// board a terminal category selects the project kind's option and then closes the
    /// project's issue — as completed for `done`, as not planned for `cancelled` — leaving an
    /// issue already closed with a reason that reads that category as it is, and an open
    /// category reopens a closed issue and then selects its option. A project delivers no task,
    /// so nothing is kept in step after it.
    ///
    /// Exits 0 when the status was written, and 1 when the write was refused.
    Set(ProjectStatusSetArgs),
}

/// `onetaskgraph project status set`.
#[derive(Debug, Args)]
pub struct ProjectStatusSetArgs {
    /// The project's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `StatusSetArgs::id`: `qualified` in
    /// `main` converts it immediately, with the next action a user needs.
    #[arg(value_name = "ID")]
    pub id: String,

    /// The status category to set — the categories `task status set` takes.
    #[arg(value_name = "CATEGORY")]
    pub category: StatusArg,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// What `onetaskgraph task comment` can do.
///
/// A body is read from `--body-file`, or from standard input when that flag is absent, and
/// never from a word of the command line: a comment quoting a command must not pass through
/// a shell to reach the source.
#[derive(Debug, Subcommand)]
pub enum CommentCommand {
    /// Add a comment to a task. The body comes from --body-file, or from standard input.
    Add(CommentAddArgs),
    /// List a task's comments, oldest first.
    List(CommentListArgs),
    /// Replace one comment's body. The body comes from --body-file, or from standard input.
    Edit(CommentEditArgs),
    /// Delete one comment from a task.
    Delete(CommentDeleteArgs),
    /// Add many comments to tasks of one source in one call, each answered on its own.
    ///
    /// Reads `{"schema_version": 1, "comments": [{"item", "body", "if_version"}]}` and answers
    /// `{"schema_version": 1, "results": [{"item", "outcome", "comment", "current_version",
    /// "reason"}]}`, `onetaskgraph schema`'s `CommentBatch` and `CommentsAdded`: `written` with
    /// the comment's id, URL and version, `version-moved` when its task moved past
    /// `if_version`, or `error` naming why; no comment's failure writes or refuses another.
    /// Exits 4 when any is not written.
    AddMany(TaskBatchArgs),
}

/// `onetaskgraph task comment add`.
#[derive(Debug, Args)]
pub struct CommentAddArgs {
    /// The task's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `ShowArgs::id`: a `GlobalId`
    /// here would refuse an unqualified id as a bad invocation under clap's wording, and
    /// `qualified` in `main` converts it immediately with the next action a user needs.
    #[arg(value_name = "ID")]
    pub id: String,

    /// Read the body from this file rather than from standard input, byte for byte.
    #[arg(long = "body-file", value_name = "PATH")]
    pub body_file: Option<std::path::PathBuf>,

    /// Who wrote it. A source that records the author itself refuses this, saying why.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — an author is each source's own
    /// spelling of a person, so there is no narrower type every source agrees on; the
    /// source refuses what it cannot record, naming why, as `NewComment::author` records.
    #[arg(long, value_name = "NAME")]
    pub author: Option<String>,

    #[command(flatten)]
    pub expect: ExpectArgs,

    #[command(flatten)]
    pub held: IfVersionArgs,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// `onetaskgraph task comment list`.
#[derive(Debug, Args)]
pub struct CommentListArgs {
    /// The task's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `CommentAddArgs::id`.
    #[arg(value_name = "ID")]
    pub id: String,

    /// A version of the task the caller already holds, as `task show --pin` takes one.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `ExpectArgs::expect`.
    #[arg(long, value_name = "VERSION")]
    pub pin: Option<String>,
}

/// `onetaskgraph task comment edit`.
#[derive(Debug, Args)]
pub struct CommentEditArgs {
    /// The task's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `CommentAddArgs::id`.
    #[arg(value_name = "ID")]
    pub id: String,

    /// The comment's own id, exactly as `list` or `add` reported it.
    #[arg(value_name = "COMMENT-ID", value_parser = native_id)]
    pub comment_id: NativeId,

    /// Read the new body from this file rather than from standard input, byte for byte.
    #[arg(long = "body-file", value_name = "PATH")]
    pub body_file: Option<std::path::PathBuf>,

    #[command(flatten)]
    pub expect: ExpectArgs,

    #[command(flatten)]
    pub held: IfVersionArgs,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// `onetaskgraph task comment delete`.
#[derive(Debug, Args)]
pub struct CommentDeleteArgs {
    /// The task's qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `CommentAddArgs::id`.
    #[arg(value_name = "ID")]
    pub id: String,

    /// The comment's own id, exactly as `list` or `add` reported it.
    #[arg(value_name = "COMMENT-ID", value_parser = native_id)]
    pub comment_id: NativeId,

    #[command(flatten)]
    pub expect: ExpectArgs,
}

/// A source's own id, as a command line hands one over.
///
/// Never refused: a native id is whatever its source issued, so the one thing this does is
/// give the value the contract's own type where it enters.
fn native_id(value: &str) -> Result<NativeId, std::convert::Infallible> {
    Ok(NativeId::from(value))
}

/// What `onetaskgraph project` can do.
#[derive(Debug, Subcommand)]
pub enum ProjectCommand {
    /// List projects across the selected sources.
    List(ProjectListArgs),
    /// Show one project by its qualified id, `<source>:<native-id>`.
    Show(PinnedShowArgs),
    /// Walk one project's dependency edges.
    Deps(DependencyArgs),
    /// Print one project's tasks and their dependency edges as Mermaid flowchart text, or
    /// as the JSON document that describes the same graph.
    ///
    /// It draws nothing itself: hand the text to whatever renders Mermaid.
    #[command(after_long_help = GRAPH_CONTRACT)]
    Graph(GraphArgs),
    /// Copy one project, and the tasks in it, into another configured source.
    Copy(ProjectCopyArgs),
    /// Set one key of one project's metadata, and nothing else about it.
    Metadata {
        #[command(subcommand)]
        command: MetadataCommand,
    },
    /// Record one attestation on one project, as `task attest` records one on a task.
    Attest(AttestArgs),
    /// Check attestations recorded on one project, or on every task filed under it.
    Attestation {
        #[command(subcommand)]
        command: ProjectAttestationCommand,
    },
    /// Set one project's status, and nothing else about it.
    Status {
        #[command(subcommand)]
        command: ProjectStatusCommand,
    },
    /// Create — or, with --id naming one it holds, replace — a project, its description
    /// rendered from a template or given as it is.
    ///
    /// Rendered from a template, it records where it came from under the reserved
    /// `onetaskgraph.template` metadata key, and a source that keeps an authoring file
    /// (local-md) stores the answers beside it for a later `project render`. Replacing a
    /// project replaces its content, answers and provenance whole, and keeps its metadata,
    /// status, labels and repositories but for what is named here.
    ///
    /// A project template that declares `members` creates a plan graph: the project, then every
    /// member task under it — each rendered from its own task template with its own answers and
    /// recording its provenance as `task create` does — and each member's `depends_on` as a
    /// `blocks` edge, dependencies first. Every member is rendered, and its answers held to its
    /// template, before anything is written.
    Create(ProjectCreateArgs),
    /// Regenerate one project's description from its template in place, and nothing else
    /// about it.
    ///
    /// The answers start from the ones stored beside it when they are in step with its
    /// provenance; --var, --answers and --unset are laid over them.
    Render(RenderArgs),
    /// Print the template answers stored beside one project.
    Answers(AnswersArgs),
}

/// What `onetaskgraph document` can do.
///
/// No `deps`: a document takes part in no dependency graph, so there is nothing for a
/// dependency verb here to walk.
#[derive(Debug, Subcommand)]
pub enum DocumentCommand {
    /// List documents across the selected sources.
    List(DocumentListArgs),
    /// Show one document by its qualified id, `<source>:<native-id>`.
    Show(PinnedShowArgs),
    /// Copy documents into another configured source, by qualified id.
    Copy(DocumentCopyArgs),
    /// Set one key of one document's metadata, and nothing else about it.
    Metadata {
        #[command(subcommand)]
        command: MetadataCommand,
    },
    /// Record one attestation on one document, as `task attest` records one on a task.
    ///
    /// A document has no dependency edges, so its record is keyed on its title, body, template
    /// answers, repositories and caller-owned metadata.
    Attest(AttestArgs),
    /// Check attestations recorded on one document.
    Attestation {
        #[command(subcommand)]
        command: AttestationCommand,
    },
    /// Record, and later revoke, one kind of attestation on exactly the content a person read.
    Approval {
        #[command(subcommand)]
        command: ApprovalCommand,
    },
    /// Create — or, with --id naming one it holds, replace — a project document, its body
    /// rendered from a template or given as it is.
    ///
    /// An image its body references as `![alt](./<name>)` is stored with it from --asset; a
    /// document replaced holds exactly the assets this names.
    Create(DocumentCreateArgs),
    /// Regenerate one document's content from its template in place, and nothing else about
    /// it.
    ///
    /// It keeps every stored image asset the new content still references, --asset replacing
    /// one by name.
    Render(ItemRenderArgs),
    /// Print the template answers stored beside one document.
    Answers(AnswersArgs),
}

/// What `onetaskgraph label` can do.
#[derive(Debug, Subcommand)]
pub enum LabelCommand {
    /// List every label the selected sources know.
    List(LabelListArgs),
}

/// Which sources a query addresses.
#[derive(Debug, Args)]
pub struct SelectionArgs {
    /// Address this source. Repeat for several; omit for the configured selection.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — a `SourceName` here would move
    /// the refusal into clap, which reports it as an invalid *invocation* (exit 2) under
    /// clap's own wording. A name that cannot be a source name and one that names no
    /// configured source are the same typo to the user, and both owe the same next
    /// action; `selection` in `main` converts through `SourceName::new` immediately and
    /// attaches it, at the exit code the documented table gives that mistake.
    #[arg(long = "source", value_name = "S")]
    pub source: Vec<String>,
}

/// The filters the list verbs share.
#[derive(Debug, Args)]
pub struct FilterArgs {
    /// Keep items carrying this label. Repeat to require several at once.
    #[arg(long = "label", value_name = "L")]
    pub label: Vec<String>,

    /// Drop items carrying this label. Repeat for several.
    #[arg(long = "not-label", value_name = "L")]
    pub not_label: Vec<String>,

    /// Keep items in this status category. Repeat for several.
    #[arg(long = "status", value_name = "S")]
    pub status: Vec<StatusArg>,

    /// Keep items matching this text.
    #[arg(long, value_name = "TEXT")]
    pub search: Option<String>,

    /// Which fields --search looks in.
    #[arg(long = "in", value_name = "FIELDS", default_value = "both")]
    pub fields: FieldsArg,
}

/// The filters a document list carries.
///
/// [`FilterArgs`] without `--status`, and its own type rather than a shared one for the
/// reason [`DocumentFilters`](onetaskgraph_core::DocumentFilters) is: a document has no
/// status, so a status flag here could only be accepted and ignored.
#[derive(Debug, Args)]
pub struct DocumentFilterArgs {
    /// Keep documents carrying this label. Repeat to require several at once.
    #[arg(long = "label", value_name = "L")]
    pub label: Vec<String>,

    /// Drop documents carrying this label. Repeat for several.
    #[arg(long = "not-label", value_name = "L")]
    pub not_label: Vec<String>,

    /// Keep documents matching this text.
    #[arg(long, value_name = "TEXT")]
    pub search: Option<String>,

    /// Which fields --search looks in.
    #[arg(long = "in", value_name = "FIELDS", default_value = "both")]
    pub fields: FieldsArg,
}

/// How much of a result set to return, and how much to say about it.
#[derive(Debug, Args)]
pub struct PageArgs {
    /// How many items this page holds. Defaults to the `page_size` setting.
    ///
    /// A `NonZeroU32` rather than a range-checked `u32`: a page of no rows is not a page,
    /// and typing it should be refused where it was typed rather than carried inwards as
    /// a number some later layer has to remember to check.
    #[arg(long, value_name = "N")]
    pub limit: Option<NonZeroU32>,

    /// Resume from a token a previous page reported.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — a `PageToken` here would only
    /// move the *encoding* check to parse time, and a token is refused for three reasons
    /// beyond its encoding — a configuration it cannot address, a query it did not come
    /// from, a stream it does not resume — none of which is decidable before the
    /// configuration is loaded. Splitting one mistake ("I pasted the wrong token") across
    /// clap's exit 2 and the run's exit 1 is what that would buy.
    #[arg(long = "page", value_name = "TOKEN")]
    pub page: Option<String>,

    /// Report what each source was asked and what the engine did itself.
    #[arg(long)]
    pub explain: bool,

    /// Accept an answer some sources could not contribute to, and exit 0.
    #[arg(long = "allow-partial")]
    pub allow_partial: bool,
}

/// `onetaskgraph task list`.
#[derive(Debug, Args)]
pub struct TaskListArgs {
    #[command(flatten)]
    pub selection: SelectionArgs,

    #[command(flatten)]
    pub filters: FilterArgs,

    /// Drop tasks in this status category. Repeat for several; beside --status, a task is kept
    /// when it is at a category --status names and at none this names.
    #[arg(long = "not-status", value_name = "S")]
    pub not_status: Vec<StatusArg>,

    /// Keep tasks in this project, qualified (`work:PROJ-1`) or by native id.
    ///
    /// A qualified id names one project of one source, so it narrows the query to that
    /// source. A bare id is asked of every selected source.
    #[arg(long, value_name = "P", conflicts_with = "no_project")]
    pub project: Option<String>,

    /// Keep only tasks belonging to no project at all.
    #[arg(long = "no-project")]
    pub no_project: bool,

    /// With a qualified --project, read the tasks of every member project it names in
    /// other sources as well, each under its own source.
    #[arg(long = "members", requires = "project")]
    // llmlint: ignore[invalid_states_unrepresentable] A presence-only CLI flag is
    // intrinsically boolean; it maps straight onto `TaskRequest::include_members`.
    pub members: bool,

    /// Keep tasks with this priority. Repeat for several; a task matching any one is kept.
    #[arg(long = "priority", value_name = "PRIORITY")]
    pub priority: Vec<PriorityArg>,

    /// Keep tasks with a comment created or last edited at or after this RFC 3339 instant,
    /// offset included (`2026-09-28T12:00:00Z`). A task with no comments is never kept.
    ///
    /// A source that does not apply this itself has its comments read task by task.
    #[arg(long = "commented-since", value_name = "RFC3339", value_parser = instant)]
    pub commented_since: Option<DateTime<Utc>>,

    /// Keep tasks holding this metadata value: `<KEY>[/<SEGMENT>…]=<VALUE>`. Repeat for
    /// several; a task is kept when it holds every one.
    ///
    /// `/` splits the top-level key — which may contain dots, such as
    /// `orchestrator.follow-up` — from nested object keys under it, and the first `=` splits
    /// that location from the value. The value there must be a JSON string equal to VALUE,
    /// case-sensitively: `--metadata orchestrator.follow-up/root_cause=stale-cache`.
    #[arg(long = "metadata", value_name = "KEY[/SEGMENT...]=VALUE", value_parser = metadata_match)]
    pub metadata: Vec<MetadataMatch>,

    /// Keep tasks whose projected field holds this value now: `<KEY>[/<SEGMENT>…]=<VALUE>`,
    /// the metadata location spelled as `--metadata` spells it. Repeat for several; a task is
    /// kept when every one holds.
    ///
    /// On a source projecting that location onto a field a person can edit — a GitHub board's
    /// `metadata_fields` text field — the field's text now must equal VALUE exactly, a person's
    /// edit of the field included; on a source projecting nothing there, the task's stored
    /// metadata is matched instead, as `--metadata` matches it. A match is defined for a single
    /// value: a location holding an array or an object is refused, naming it.
    #[arg(long = "projected", value_name = "KEY[/SEGMENT...]=VALUE", value_parser = metadata_match)]
    pub projected: Vec<MetadataMatch>,

    /// Keep tasks copied from this item: those whose recorded copy origin is exactly this
    /// qualified id, `<source>:<native-id>`.
    #[arg(long = "origin", value_name = "SOURCE:ID", value_parser = origin)]
    pub origin: Option<GlobalId>,

    /// Follow every page to the last and answer every match at once, with no `next`. A page
    /// answering a token already followed — a source repeating its cursor — is refused as
    /// `repeated-page` rather than walked forever. `--limit` sets how many each page asks for.
    #[arg(long)]
    pub all: bool,

    #[command(flatten)]
    pub paging: PageArgs,
}

/// A metadata match as a command line hands one over: `<KEY>[/<SEGMENT>…]=<VALUE>`.
///
/// The first `=` ends the location, so a value may hold `=` and `/` freely; a key or a
/// segment may hold neither. An empty key or an empty segment names no location, so it is
/// refused rather than read as one.
fn metadata_match(value: &str) -> Result<MetadataMatch, String> {
    let Some((location, wanted)) = value.split_once('=') else {
        return Err("no `=`; expected <KEY>[/<SEGMENT>...]=<VALUE>, such as \
             orchestrator.follow-up/root_cause=stale-cache"
            .to_owned());
    };
    let mut segments = location.split('/').map(str::to_owned);
    let key = segments.next().unwrap_or_default();
    MetadataMatch::new(key, segments.collect(), wanted).map_err(|refused| {
        format!(
            "{refused}; expected <KEY>[/<SEGMENT>...]=<VALUE>, such as \
             orchestrator.follow-up/root_cause=stale-cache"
        )
    })
}

/// A copy origin as a command line hands one over: a qualified id, refused before any
/// source is asked when it is not one.
fn origin(value: &str) -> Result<GlobalId, String> {
    GlobalId::from_str(value).map_err(|error| error.to_string())
}

/// An instant as a command line hands one over: RFC 3339, with its offset.
///
/// An instant with no offset names a different moment in every time zone, so it is refused
/// rather than read as UTC or as local time.
fn instant(value: &str) -> Result<DateTime<Utc>, String> {
    DateTime::parse_from_rfc3339(value)
        .map(|parsed| parsed.with_timezone(&Utc))
        .map_err(|error| {
            format!(
                "{error}; expected an RFC 3339 instant with its offset, such as \
                 2026-09-28T12:00:00Z or 2026-09-28T08:00:00-04:00"
            )
        })
}

/// `onetaskgraph project list`.
#[derive(Debug, Args)]
pub struct ProjectListArgs {
    #[command(flatten)]
    pub selection: SelectionArgs,

    #[command(flatten)]
    pub filters: FilterArgs,

    /// Keep projects copied from this item: those whose recorded copy origin is exactly this
    /// qualified id, `<source>:<native-id>`. Zero, one or several may match.
    ///
    /// Each source is asked for that origin's copies rather than listing every project it
    /// holds, where it can be.
    #[arg(long = "origin", value_name = "SOURCE:ID", value_parser = origin)]
    pub origin: Option<GlobalId>,

    /// Keep projects holding this metadata value, `<KEY>[/<SEGMENT>…]=<VALUE>`, as `task list
    /// --metadata` keeps tasks. Repeat for several; a project is kept when it holds every one.
    ///
    /// Applied by the engine over what each source answers, on every source kind. A copy's
    /// original is found by its link, `--metadata onetaskgraph.copies/<destination>=<copy id>`.
    #[arg(long = "metadata", value_name = "KEY[/SEGMENT...]=VALUE", value_parser = metadata_match)]
    pub metadata: Vec<MetadataMatch>,

    #[command(flatten)]
    pub paging: PageArgs,
}

/// `onetaskgraph document list`.
#[derive(Debug, Args)]
pub struct DocumentListArgs {
    #[command(flatten)]
    pub selection: SelectionArgs,

    #[command(flatten)]
    pub filters: DocumentFilterArgs,

    /// Keep documents in this project, qualified (`work:PROJ-1`) or by native id.
    ///
    /// A qualified id names one project of one source, so it narrows the query to that
    /// source. A bare id is asked of every selected source.
    #[arg(long, value_name = "P", conflicts_with = "no_project")]
    pub project: Option<String>,

    /// Keep only documents belonging to no project at all.
    #[arg(long = "no-project")]
    pub no_project: bool,

    /// Keep documents holding this metadata value, `<KEY>[/<SEGMENT>…]=<VALUE>`, as `task list
    /// --metadata` keeps tasks. Repeat for several; a document is kept when it holds every one:
    /// `--metadata onetaskgraph.template/template=onepipeline:design-doc`.
    ///
    /// Applied by the engine over what each source answers, on every source kind.
    #[arg(long = "metadata", value_name = "KEY[/SEGMENT...]=VALUE", value_parser = metadata_match)]
    pub metadata: Vec<MetadataMatch>,

    #[command(flatten)]
    pub paging: PageArgs,
}

/// `onetaskgraph label list`.
#[derive(Debug, Args)]
pub struct LabelListArgs {
    #[command(flatten)]
    pub selection: SelectionArgs,

    #[command(flatten)]
    pub paging: PageArgs,
}

/// `onetaskgraph task show`, optionally reading only the record.
#[derive(Debug, Args)]
pub struct TaskShowArgs {
    #[command(flatten)]
    pub item: ShowArgs,
    /// Read the record without requesting its comments.
    #[arg(long)]
    pub no_comments: bool,
    /// Answer the task's forward dependency edges beside it, as `depends_on` — every edge
    /// `task deps` answers for it — so the task and its edges are one read where its source
    /// reads them together.
    #[arg(long = "with-deps")]
    pub with_deps: bool,
    /// A version of the task the caller already holds: answered from the source's local
    /// cache, with no request, when it holds the task at that version or a later one — which
    /// may predate a change nobody has read yet — and from the source otherwise.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `ExpectArgs::expect`.
    #[arg(long, value_name = "VERSION")]
    pub pin: Option<String>,
}

/// `onetaskgraph project show` and `onetaskgraph document show`.
#[derive(Debug, Args)]
pub struct PinnedShowArgs {
    #[command(flatten)]
    pub item: ShowArgs,
    /// A version of the item the caller already holds: answered from the source's local
    /// cache, with no request, for every part its change token covers, when it holds the item
    /// at that version or a later one — which may predate a change nobody has read yet — and
    /// from the source otherwise, as `task show --pin` is.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `ExpectArgs::expect`.
    #[arg(long, value_name = "VERSION")]
    pub pin: Option<String>,
}

/// `onetaskgraph task show-many`.
#[derive(Debug, Args)]
pub struct TaskShowManyArgs {
    // llmlint: ignore-block[invalid_states_unrepresentable] As `TaskCopyArgs::id`: a `GlobalId` here would refuse an unqualified id as a bad invocation under clap's wording, and `qualified` in `main` converts each through `GlobalId::from_str` before any source is started, saying what a qualified id is and where to read the configured names.
    /// The qualified ids, `<source>:<native-id>`, in the order their details are reported.
    #[arg(value_name = "ID", required = true)]
    pub ids: Vec<String>,
    // llmlint: ignore-end[invalid_states_unrepresentable]
    /// Read each record without requesting its comments.
    #[arg(long)]
    pub no_comments: bool,
    /// Pin one task's read to a version the caller holds, `<ID>=<VERSION>`, as `task show
    /// --pin` does. Repeat for several.
    // llmlint: ignore-block[invalid_states_unrepresentable] As `ids` above: `main` splits and qualifies each through `GlobalId::from_str` before any source is started, naming the shape it wants, where a clap value parser would report it as a bad invocation without that next action.
    #[arg(long, value_name = "ID=VERSION")]
    pub pin: Vec<String>,
    // llmlint: ignore-end[invalid_states_unrepresentable]
}

/// `onetaskgraph task show` and `onetaskgraph project show`.
#[derive(Debug, Args)]
pub struct ShowArgs {
    /// The qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — a `GlobalId` here would refuse an
    /// unqualified id as a bad invocation, under clap's wording. `qualified` in `main`
    /// converts through `GlobalId::from_str` immediately and says what a qualified id is
    /// and where to read the configured names, which is the answer a user typing `T-1`
    /// needs and the one this repository's failure journeys assert on.
    #[arg(value_name = "ID")]
    pub id: String,

    /// Report what the source was asked.
    #[arg(long)]
    pub explain: bool,

    /// Accept an answer the source could not contribute to, and exit 0.
    #[arg(long = "allow-partial")]
    pub allow_partial: bool,
}

/// `onetaskgraph task deps` and `onetaskgraph project deps`.
#[derive(Debug, Args)]
pub struct DependencyArgs {
    /// The qualified id, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — a `GlobalId` here would refuse an
    /// unqualified id as a bad invocation, under clap's wording. `qualified` in `main`
    /// converts through `GlobalId::from_str` immediately and says what a qualified id is
    /// and where to read the configured names, which is the answer a user typing `T-1`
    /// needs and the one this repository's failure journeys assert on.
    #[arg(value_name = "ID")]
    pub id: String,

    /// Which way to walk. Reverse is emulated for a forward-only source.
    #[arg(long, value_name = "DIRECTION", default_value = "depends-on")]
    pub direction: DirectionArg,

    /// A version of the task or project the caller already holds: its edges in that direction
    /// are answered from the source's local cache, with no request, where its change token
    /// covers them and the cache holds them at that version or a later one — which may predate
    /// a change nobody has read yet — and from the source otherwise, as `task show --pin` is.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `ExpectArgs::expect`.
    #[arg(long, value_name = "VERSION")]
    pub pin: Option<String>,

    #[command(flatten)]
    pub paging: PageArgs,
}

/// `onetaskgraph task deps`: [`DependencyArgs`], and whether the answer has to be complete.
#[derive(Debug, Args)]
pub struct TaskDependencyArgs {
    #[command(flatten)]
    pub dependencies: DependencyArgs,

    /// Count a source declared private that could not be asked what it records of the task as
    /// a source this read lost: it is reported in `errors`, and the run exits 4 as any other
    /// partial answer does.
    #[arg(long, conflicts_with = "allow_partial")]
    pub complete: bool,
}

/// `onetaskgraph project graph`.
#[derive(Debug, Args)]
pub struct GraphArgs {
    /// The project's qualified id, `<source>:<native-id>`.
    #[arg(value_name = "ID")]
    // llmlint: ignore[invalid_states_unrepresentable] As `DependencyArgs::id`: a `GlobalId` here would refuse an unqualified id as a bad invocation, exit 2, in clap's words, where `qualified` in `main` converts it through `GlobalId::from_str` immediately and refuses it as `project show` and `project deps` refuse theirs — and `graph::an_empty_project_a_long_one_and_an_unknown_one` holds the graph's refusal to be `project show`'s, byte for byte.
    pub id: String,

    /// Which form to print.
    #[arg(long, value_name = "FORMAT", default_value = "mermaid")]
    pub format: GraphFormat,

    /// Which way to lay the graph out.
    #[arg(long, value_name = "DIRECTION", default_value = "auto")]
    pub direction: GraphDirectionArg,

    /// Group the project's tasks by the non-empty string each holds under this metadata key.
    #[arg(long = "group-by", value_name = "KEY", value_parser = group_key)]
    pub group_by: Option<onetaskgraph_core::GroupKey>,

    /// Refuse the graph when a source declared private could not be asked what it records of
    /// the project's tasks. Without it, every other edge is drawn, that source is named on
    /// standard error and in the JSON document's `unanswered`, and the command exits 0.
    #[arg(long)]
    pub complete: bool,
}

/// A `--group-by` key, refused when it is empty: an empty key names no metadata at all.
fn group_key(value: &str) -> Result<onetaskgraph_core::GroupKey, String> {
    onetaskgraph_core::GroupKey::new(value)
}

/// The two forms `project graph` prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum GraphFormat {
    /// Mermaid flowchart text, for a renderer.
    Mermaid,
    /// The JSON document describing the same graph, keyed by task id, for a program.
    Json,
}

/// Which way `project graph` lays the graph out, as the command line spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum GraphDirectionArg {
    /// Left to right when the widest rank holds more tasks than there are ranks; top-down
    /// otherwise.
    Auto,
    /// Top-down: `flowchart TD`.
    Td,
    /// Left to right: `flowchart LR`.
    Lr,
}

impl GraphDirectionArg {
    /// The direction asked for, or `None` for `auto`, which the engine resolves.
    #[must_use]
    pub const fn direction(self) -> Option<onetaskgraph_core::GraphDirection> {
        match self {
            Self::Auto => None,
            Self::Td => Some(onetaskgraph_core::GraphDirection::Td),
            Self::Lr => Some(onetaskgraph_core::GraphDirection::Lr),
        }
    }
}

/// What `project graph` prints, stated whole: the contract every consumer of the verb builds
/// against, and its one statement. The README's "Drawing a project's dependency graph"
/// carries this text verbatim, and the journeys in `crates/onetaskgraph-e2e/tests/e2e/graph.rs`
/// hold the binary to it and the README to this text.
const GRAPH_CONTRACT: &str = "\
The graph:
  Every task of the project is drawn, across every page its source answers, with each
  dependency a project task has on another task. A task's rank is 0 when it depends on no
  task of the project, and otherwise one more than the highest rank among its prerequisites
  in the project; tasks outside the project have no rank. The number of ranks is one more
  than the highest rank, or 0 for a project with no tasks, and the widest rank is the most
  project tasks sharing one rank.

Direction:
  auto (the default) lays the graph out left to right (lr) when the widest rank holds more
  tasks than there are ranks, and top-down (td) otherwise; td and lr are taken as given.

Mermaid form (the default), UTF-8, every line ending in a newline:
  1. `flowchart TD` or `flowchart LR`, after auto is resolved.
  2. One line `  n<k>[\"<label>\"]` per task of the project, in topological order: each
     after every task of the project it depends on, ties broken by title and then by
     qualified id, each compared byte by byte. <k> counts from 1 in that order.
  3. One line `  x<k>[\"<label> (<qualified id>)\"]:::external` per task outside the
     project that a project task depends on, ordered by title and then qualified id, <k>
     counting from 1. The qualified id there is escaped as a label is.
  4. One line `  <prerequisite> --> <dependent>` per dependency, so an arrow points from the
     task depended on to the task that depends on it, ordered by the prerequisite's position
     and then the dependent's, every n node before every x node.
  5. Last, only when an x node was printed: `  classDef external stroke-dasharray: 5 5`.
  A project with no tasks prints the first line alone, which auto makes `flowchart TD`.

Grouped (--group-by <KEY>):
  A project task's group is the value its metadata holds under KEY when that is a non-empty
  JSON string. A task without the key, or holding null or \"\" under it, has no group; any
  other value is refused, naming the task's qualified id and the key, with nothing on
  standard output. A task outside the project never has a group. Groups are ordered by the
  position of their first member and numbered g<j> from 1 in that order. Grouping changes
  no rank, no direction, no node number and no edge order. The Mermaid lines are
  rearranged:
  1. The first line, as above.
  2. For each group in order: `  subgraph g<j>[\"<label of the group's value>\"]`; each
     member's node line indented by four spaces, in <k> order; each edge whose two ends are
     both members of this group, indented by four spaces, in edge order; then `  end`.
  3. The node line of each project task with no group, in <k> order.
  4. The x node lines.
  5. Every remaining edge, in edge order.
  6. The classDef line, as above.

Labels:
  A task's label is its title with each line break (\\r\\n, \\n or \\r) written as one space;
  then, in this order, # is written #35;, \" is written #quot;, < is written #lt; and > is
  written #gt;. Nothing else is altered. A group's label is its value escaped the same way,
  and the qualified id in an x line is escaped the same way too.

JSON form (--format json): one document and a newline, describing exactly the graph the
Mermaid form draws, and the form to read when a program has to know which task a node is:
  {
    \"schema_version\": 1,
    \"project\": \"<qualified project id>\",
    \"direction\": \"td\" | \"lr\",
    \"group_by\": \"<the --group-by key>\" | null,
    \"nodes\": [
      {\"key\": \"n1\", \"id\": \"<qualified task id>\", \"title\": \"<the title, unescaped>\",
       \"external\": false, \"group\": \"<the task's group>\" | null,
       \"location\": {\"path\": \"<absolute path>\"} | {\"url\": \"<web address>\"} | null}
    ],
    \"edges\": [
      {\"from\": \"<qualified id of the prerequisite>\", \"to\": \"<qualified id of the dependent>\"}
    ],
    \"unanswered\": [{\"source\": \"<source name>\", \"error\": {...}}]
  }
  direction is the resolved direction, never auto. nodes holds every n node and then every
  x node, in the Mermaid form's order; key is the Mermaid node id, external is true exactly
  for the x nodes, and group is null for a task with no group, for every external task, and
  for every task without --group-by. location is where the task is, exactly as task show
  --json reports it, on every node: null when its source reports none, and for an external
  task whose source could not be asked. edges follows the Mermaid form's edge order.
  unanswered is present only when the graph is incomplete, as below; each entry has the
  shape of an `errors` entry of any other --json answer.

Determinism:
  The output is a function of the project's task titles, their dependency edges, the
  qualified ids of the tasks outside it, the direction and, grouped, the key and each
  task's value under it. Two calls over an unchanged project print the same bytes.

Failure:
  An id naming no project, a source that cannot answer a read, a dependency naming a task
  its source does not hold, and tasks that depend on each other in a cycle each exit
  non-zero with nothing on standard output and the problem on standard error; a graph is
  never printed in part. A source declared private that could not be asked what it records
  of the project's tasks - its credential absent or refused, or it unreachable or
  rate-limited - is not a failed read, because none of the project's tasks lives there: the
  graph is drawn from every source that holds them, that source and why are named in
  unanswered and as a notice on standard error, and the exit is 0. --complete counts it as a
  failed read instead. Anything else such a source answers with - a record that does not
  say what it names, a refusal, a configuration it reports wrong - is a failed read either
  way.
";

/// The arguments every copy verb shares.
///
/// A copy writes into one destination, so there is no paging and no `--explain` here. A task
/// copy asks the destination about every task it plans before its first write, and carries
/// every task past one the destination says it cannot represent — a status, content, a
/// `delivers` list or any other field it cannot hold: that task is answered `failed`, with the
/// destination's own reason, an edge to it is written as one to an item outside the copy, and
/// the command exits 4. Every other refusal takes the whole copy back and exits 1, and a project
/// copy is still one write, its tasks included, whole or not at all. There is no
/// `--allow-partial`: what lands is decided before anything is written, never by a write that
/// stopped part way.
#[derive(Debug, Args)]
pub struct CopyArgs {
    /// The configured source to copy into. A source name, never a qualified id.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — a `SourceName` here would move
    /// the refusal into clap, which reports it as an invalid *invocation* (exit 2) under
    /// clap's own wording, for the reason recorded on `SelectionArgs::source`. A name
    /// that cannot be a source name and one that names no configured source are the same
    /// typo, and both owe the same next action.
    #[arg(long, value_name = "SOURCE")]
    pub to: String,

    /// Re-establish a lost correspondence by matching on `title` or on a metadata key.
    #[arg(long = "match-by", value_name = "KEY")]
    pub match_by: Option<String>,

    /// Create a new destination item when a recorded origin names nothing there.
    #[arg(long)]
    pub recreate: bool,

    /// Perform every read, write nothing, and report what would have happened.
    ///
    /// A dry run keeps no delivered task in step, so its `delivered` list is always empty —
    /// which says nothing about whether any delivered task would have moved.
    #[arg(long = "dry-run")]
    pub dry_run: bool,

    /// Write nothing at all to the source: no `onetaskgraph.copies` link on any item copied.
    ///
    /// The next copy finds each counterpart by the destination's own `onetaskgraph.origin`
    /// instead, and every item reports its link as `skipped`. A copy out of a hosted board
    /// into a folder of Markdown this way leaves the board exactly as it was.
    #[arg(long = "no-link")]
    pub no_link: bool,

    #[command(flatten)]
    pub term_scope: TermScopeArgs,
}

/// How a copy treats the status of an existing destination item.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum StatusPolicyArgs {
    /// Copy the source status.
    Source,
    /// Keep the destination status on updates; creates use the source status.
    PreserveDestination,
}

impl From<StatusPolicyArgs> for onetaskgraph_core::StatusPolicy {
    fn from(value: StatusPolicyArgs) -> Self {
        match value {
            StatusPolicyArgs::Source => Self::Source,
            StatusPolicyArgs::PreserveDestination => Self::PreserveDestination,
        }
    }
}

/// What a status-guarded copy does with a task whose destination status the guard does not
/// name.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum OtherwiseArgs {
    /// Write nothing for it and report it `failed` as `destination-status`; the copy exits 4.
    Refuse,
    /// Copy it as --status-policy preserve-destination does, keeping its status.
    PreserveDestination,
}

impl From<OtherwiseArgs> for onetaskgraph_core::Otherwise {
    fn from(value: OtherwiseArgs) -> Self {
        match value {
            OtherwiseArgs::Refuse => Self::Refuse,
            OtherwiseArgs::PreserveDestination => Self::PreserveDestination,
        }
    }
}

/// `onetaskgraph task copy`.
#[derive(Debug, Args)]
pub struct TaskCopyArgs {
    /// Which status to use for existing destination items. Creates use the source status.
    #[arg(long, value_enum, default_value = "source")]
    pub status_policy: StatusPolicyArgs,

    /// Write an existing destination task's status only while it is at this category; repeat
    /// for several. A task whose destination status is at another is handled by --otherwise.
    ///
    /// Decided on the copy's own read of the destination task, so it adds no request; a create
    /// is unaffected. Refused beside --status-policy preserve-destination, which writes no
    /// status to guard.
    #[arg(long = "when-destination-status", value_name = "CATEGORY")]
    pub when_destination_status: Vec<StatusArg>,

    /// What to do with a task whose destination status --when-destination-status does not
    /// name: `refuse` (the default) writes nothing for it and reports it `failed` as
    /// `destination-status`, exiting 4; `preserve-destination` copies it keeping its status.
    /// Taken only beside --when-destination-status.
    #[arg(long, value_enum, value_name = "WHAT")]
    pub otherwise: Option<OtherwiseArgs>,

    /// Write the source's priority over an existing destination task's only while the
    /// destination task is at this priority; repeat for several. At any other priority the
    /// destination task keeps its own, and every other field is written as without this flag.
    ///
    /// Decided on the copy's own read of the destination task, so it adds no request; a create
    /// takes the source's priority.
    #[arg(long = "when-destination-priority", value_name = "PRIORITY")]
    pub when_destination_priority: Vec<PriorityArg>,

    /// Write the source's assignee over an existing destination task's only while the
    /// destination task is assigned to exactly these people; repeat for each, or name `none`
    /// alone for a task assigned to nobody. Holding any other set, the destination task keeps
    /// its own, and every other field is written as without this flag; without it an existing
    /// task's assignees are never written. Each updated task's outcome carries
    /// `assignee_condition`.
    ///
    /// Decided on the copy's own read of the destination task, so it adds no request; a create
    /// takes the source's assignee. Only for a destination that opted in to assignees.
    // llmlint: ignore[invalid_states_unrepresentable] The task's contract fixes this flag literally as a repeatable `--when-destination-assignees <PERSON|none>`, which both SDKs map to one string list; `destination_assignees` in `main` turns it into the engine's `Option<Vec<String>>` — `none` alone an unassigned set — and refuses `none` beside a person before anything is read, which `a_copy_carries_the_assignee_refuses_an_item_holding_two_and_guards_a_recopy` drives.
    #[arg(long = "when-destination-assignees", value_name = "PERSON|none")]
    pub when_destination_assignees: Vec<String>,

    /// The qualified ids to copy, `<source>:<native-id>` — or none, and the narrowing below
    /// names the tasks instead.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — a `GlobalId` here would refuse an
    /// unqualified id as a bad invocation, under clap's wording, for the reason recorded
    /// on `ShowArgs::id`. `qualified` in `main` converts through `GlobalId::from_str` and
    /// says what a qualified id is and where to read the configured names.
    #[arg(value_name = "ID")]
    pub id: Vec<String>,

    /// Copy what `task list` with the same narrowing returns, in place of ids: these sources,
    /// and every task matching `--commented-since`, every `--metadata` and any `--status`
    /// given. `--status` alone is taken beside ids too.
    #[command(flatten)]
    pub query: CopyQueryArgs,

    /// Keep the destination's copies of each task's comments in step with the source's.
    ///
    /// Adds a copy of each source comment the destination holds none of, edits a copy whose
    /// origin comment changed and deletes one whose origin comment is gone. A comment written
    /// at the destination is never edited or deleted, and a comment that is itself a copy of
    /// one of the destination's own is never sent back. Each copied comment records where it
    /// came from as its `origin`. Without this flag a copy writes no comment, and reads one only
    /// to confirm the matches of a --commented-since query.
    #[arg(long)]
    pub comments: bool,

    /// Create each task at the destination without looking for a counterpart first.
    ///
    /// You assert the destination holds none — typically because you have just asked it
    /// yourself — so the copy sends no origin lookup at all. That is sound because the lookup
    /// is GitHub's search index and board filter, which lag a fresh write by the same amount
    /// whoever asks: repeating your own query here could find nothing yours did not. Refused
    /// beside --match-by and --recreate, which are ways of looking, and for a task whose own
    /// link or origin already names an item at the destination.
    // llmlint: ignore-block[invalid_states_unrepresentable] As `CopyRequest::create`: one enum of the ways a copy finds its target would replace `--match-by` and `--recreate`, which `CopyArgs` shares with `project copy` and `document copy`, so `create` is one more flag beside them, and the one combination it makes possible that means nothing is refused by `Engine::copy` as `EngineError::CreateWith`, naming both flags, before anything is read.
    #[arg(long)]
    pub create: bool,
    // llmlint: ignore-end[invalid_states_unrepresentable]
    /// Update this existing destination task after verifying its origin names the source task.
    #[arg(long, value_name = "QUALIFIED-ID")]
    // llmlint: ignore[invalid_states_unrepresentable] As TaskCopyArgs::id, parse through qualified in main so a malformed target receives the product's exit-1 failure and next action; a GlobalId field here would instead make clap report an exit-2 invocation error. Engine::copy validates the destination and origin before writing.
    pub target_task: Option<String>,
    /// The version of the destination task this copy is bound to that the caller knows, as
    /// `--expect` on every task write: the copy of one task then sends only the fields whose
    /// value differs from that version, and no read of it.
    #[command(flatten)]
    pub expect: ExpectArgs,

    /// Write a task's counterpart only while it is at this version, as a read of it reported
    /// it. Given as `<ID>=<VERSION>`, it holds the task copied from the qualified `<ID>`, and is
    /// repeated for several: a counterpart at another version is written nothing and answered
    /// `failed` as `version-moved`, its `held.version` the version it is at, while every other
    /// task is copied, and the command exits 4. Given as a bare `<VERSION>` beside exactly one
    /// id, the whole copy is refused as `version-moved` instead. A counterpart the copy creates
    /// holds nothing.
    // llmlint: ignore[invalid_states_unrepresentable] — a version is the source's own opaque token, and which id each names is read in `main` against the ids given, refusing one naming none of them before anything is read.
    #[arg(long = "if-version", value_name = "[ID=]VERSION")]
    pub if_version: Vec<String>,
    #[command(flatten)]
    pub copy: CopyArgs,
}

/// `onetaskgraph task locate`.
#[derive(Debug, Args)]
pub struct TaskLocateArgs {
    // llmlint: ignore-block[invalid_states_unrepresentable] As `TaskCopyArgs::id`: a `GlobalId` here would refuse an unqualified id as a bad invocation under clap's wording, and `qualified` in `main` converts each through `GlobalId::from_str` before any source is started, saying what a qualified id is and where to read the configured names.
    /// The qualified task ids, `<source>:<native-id>`, in the order they are answered.
    #[arg(value_name = "ID", required = true)]
    pub ids: Vec<String>,
    /// The configured source a copy would be made into, as `task copy --to` names it.
    #[arg(long, value_name = "SOURCE")]
    pub to: String,
    // llmlint: ignore-end[invalid_states_unrepresentable]
    /// Look no counterpart up: answer the placement and where a create would file the issue,
    /// with no link, origin or origin-query read at the destination.
    #[arg(long = "no-counterpart")]
    // llmlint: ignore[invalid_states_unrepresentable] A presence-only CLI flag is intrinsically boolean; `main` maps it and `--target-native` to one `LocateLookup`, refusing the two together before anything is read.
    pub no_counterpart: bool,
    /// The native id of the item where the task is placed that the caller already knows is its
    /// counterpart — the general mirror of `task copy --target-task`. It is read by id and
    /// verified by its `onetaskgraph.origin` naming the task back; the task's link, its origin
    /// and the origin query are not followed. Taken beside exactly one id.
    #[arg(long = "target-native", value_name = "NATIVE-ID")]
    // llmlint: ignore[invalid_states_unrepresentable] A source's native id is opaque text the engine never parses; `main` wraps it in a `NativeId` and folds it with `--no-counterpart` into one `LocateLookup`.
    pub target_native: Option<String>,
}

/// The narrowing `task copy` takes in place of ids: the `task list` flags that name which
/// tasks a copy carries.
#[derive(Debug, Args)]
pub struct CopyQueryArgs {
    /// Copy tasks of this source. Repeat for several; with another narrowing and no
    /// `--source`, the configured selection.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `SelectionArgs::source`.
    #[arg(long = "source", value_name = "S", conflicts_with = "id")]
    pub source: Vec<String>,

    /// Copy tasks with a comment created or last edited at or after this RFC 3339 instant, as
    /// `task list --commented-since` keeps them.
    ///
    /// Confirmed from the comments the copy reads anyway, so no task's comments are read
    /// twice; a task unchanged since it was last copied with its comments is confirmed from
    /// the destination's copies of them.
    #[arg(
        long = "commented-since",
        value_name = "RFC3339",
        value_parser = instant,
        conflicts_with = "id"
    )]
    pub commented_since: Option<DateTime<Utc>>,

    /// Copy tasks holding this metadata value, `<KEY>[/<SEGMENT>…]=<VALUE>`, as `task list
    /// --metadata` keeps them. Repeat for several.
    #[arg(
        long = "metadata",
        value_name = "KEY[/SEGMENT...]=VALUE",
        value_parser = metadata_match,
        conflicts_with = "id"
    )]
    pub metadata: Vec<MetadataMatch>,

    /// Copy only tasks at this status category, as `task list --status` keeps them; repeat for
    /// several. A task at another category is not read for its comments, not copied and not
    /// named in the answer.
    ///
    /// Also taken beside ids: an id whose task is at another category is read only as far as
    /// its status, and answered `skipped` with that status, without changing the exit code.
    #[arg(long = "status", value_name = "CATEGORY")]
    pub status: Vec<StatusArg>,
}

impl CopyQueryArgs {
    /// Whether any narrowing was given, so the copy names its tasks by a query when it names
    /// no ids.
    #[must_use]
    pub fn given(&self) -> bool {
        !self.source.is_empty()
            || self.commented_since.is_some()
            || !self.metadata.is_empty()
            || !self.status.is_empty()
    }

    /// The status categories `--status` keeps, empty when it was not given.
    #[must_use]
    pub fn statuses(&self) -> Vec<StatusCategory> {
        self.status.iter().map(|status| status.category()).collect()
    }
}

/// `onetaskgraph project copy`.
#[derive(Debug, Args)]
pub struct ProjectCopyArgs {
    /// Which status to use for existing destination items. Creates use the source status.
    #[arg(long, value_enum, default_value = "source")]
    pub status_policy: StatusPolicyArgs,

    /// The qualified id to copy, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `TaskCopyArgs::id`.
    #[arg(value_name = "ID")]
    pub id: String,

    /// Copy the project alone, leaving the tasks in it where they are.
    #[arg(long = "no-tasks")]
    pub no_tasks: bool,

    /// Copy the documents filed under the project too, in the same copy: each is read, put to
    /// the write policy and sized together with the project and its tasks before anything is
    /// written, and lands after them, filed under the project's copy. Without it the documents
    /// are left where they are, for `document copy` to carry.
    // llmlint: ignore[invalid_states_unrepresentable] Clap refuses it beside --member at parse, as it refuses --comments beside --no-tasks; a member copy names exactly the records it carries, and the conversion builds `CopyScope::Projects` with it only when no member is named.
    #[arg(long, conflicts_with = "member")]
    pub documents: bool,

    /// Copy the project and exactly this task of it, `<source>:<native-id>`; repeat it to
    /// name more. A task not named is not read at the destination, not written and not
    /// reported, and nothing is reported orphaned.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `TaskCopyArgs::id`.
    #[arg(long = "member", value_name = "TASK-ID", conflicts_with = "no_tasks")]
    pub member: Vec<String>,

    /// Copy the named members into the project the destination already holds, leaving that
    /// project as it is: it is found by the link or origin it records, or by a lookup of its
    /// origin, and is never read for comparison, written or reported. A project the
    /// destination does not hold yet is refused, naming the `project copy` that creates it.
    // llmlint: ignore[invalid_states_unrepresentable] Clap rejects this flag without a member at parse; the command conversion then constructs MembersOnly with nonempty CopyItems. Keeping the clap argument beside member follows this boundary's existing flag representation.
    #[arg(long = "members-only", requires = "member")]
    pub members_only: bool,

    /// Adopt this existing destination item, `<source>:<native-id>`, as the project's
    /// counterpart, for a destination whose source adopts one — a `linear` source with
    /// `plans: issue`. The item keeps its own title and text, and the project's content is
    /// held beside them; a later copy finds it by the link this one records, with no --into.
    /// Refused, before anything is written, for a source that cannot adopt, an item it cannot
    /// read, and an item already holding the copy of another project.
    #[arg(long, value_name = "QUALIFIED-ID", conflicts_with = "member")]
    // llmlint: ignore[invalid_states_unrepresentable] As `TaskCopyArgs::target_task`: parsed through `qualified` in main so a malformed id receives the product's exit-1 failure and next action. Engine::copy validates the destination, the item and its origin before writing.
    pub into: Option<String>,

    /// Keep the destination's copies of each copied task's comments in step with the
    /// source's, as `task copy --comments` does.
    #[arg(long, conflicts_with = "no_tasks")]
    pub comments: bool,

    /// Which fields to write on every item the copy updates — the project and each task.
    /// `status` writes the status alone, governed by --status-policy; every other field, edge
    /// and metadata key but those --metadata names stays as the destination holds it. Items the
    /// copy creates are written whole.
    #[arg(long = "update-fields", value_enum, value_name = "FIELDS")]
    pub update_fields: Option<UpdateFieldsArg>,

    /// Set one metadata key to one JSON value on every destination item the copy writes,
    /// created or updated, the project included, whatever --update-fields says; `null` removes
    /// the key, one only the destination held included. Repeat for several. A value that is
    /// not JSON, or a key in the reserved `onetaskgraph.` namespace, is refused before
    /// anything is read or written.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `TaskCreateArgs::metadata`: `main`
    /// converts each through `MetadataKey::new` and parses its value as JSON before anything
    /// is built.
    #[arg(long = "metadata", value_name = "KEY=JSON", allow_hyphen_values = true)]
    pub metadata: Vec<String>,

    #[command(flatten)]
    pub copy: CopyArgs,
}

/// The fields `project copy --update-fields` writes on an item it updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum UpdateFieldsArg {
    /// The status alone.
    Status,
}

/// `onetaskgraph document copy`.
#[derive(Debug, Args)]
pub struct DocumentCopyArgs {
    /// The qualified ids to copy, `<source>:<native-id>`.
    ///
    /// llmlint: ignore[invalid_states_unrepresentable] — as `TaskCopyArgs::id`.
    #[arg(value_name = "ID", required = true)]
    pub id: Vec<String>,

    #[command(flatten)]
    pub copy: CopyArgs,
}

/// `onetaskgraph search`.
#[derive(Debug, Args)]
pub struct SearchArgs {
    /// What to look for.
    #[arg(value_name = "TEXT")]
    pub text: String,

    /// Which fields to look in.
    #[arg(long = "in", value_name = "FIELDS", default_value = "both")]
    pub fields: FieldsArg,

    /// Which entities to search.
    #[arg(long, value_name = "KIND", default_value = "both")]
    pub kind: KindArg,

    #[command(flatten)]
    pub selection: SelectionArgs,

    #[command(flatten)]
    pub paging: PageArgs,
}

/// A status category, as the command line spells it.
///
/// A command-line mirror of [`StatusCategory`] rather than that type itself, for the
/// reason [`Format`] carries: deriving clap's `ValueEnum` on a contract type would put
/// clap into the plugin contract's dependencies for the sake of one flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum StatusArg {
    /// Written down but not yet committed to as work.
    Draft,
    /// Known about, not yet accepted as ready to work.
    Backlog,
    /// Accepted and ready to be picked up, and nothing has claimed it.
    Todo,
    /// Claimed by work that will do it, and not yet started.
    Queued,
    /// Being worked on.
    InProgress,
    /// Done and waiting on a reviewer before it is finished.
    InReview,
    /// Finished.
    Done,
    /// Abandoned.
    Cancelled,
    /// The source reported a status this vocabulary cannot place.
    Unknown,
}

impl StatusArg {
    /// The contract's own category.
    #[must_use]
    pub fn category(self) -> StatusCategory {
        match self {
            Self::Draft => StatusCategory::Draft,
            Self::Backlog => StatusCategory::Backlog,
            Self::Todo => StatusCategory::Todo,
            Self::Queued => StatusCategory::Queued,
            Self::InProgress => StatusCategory::InProgress,
            Self::InReview => StatusCategory::InReview,
            Self::Done => StatusCategory::Done,
            Self::Cancelled => StatusCategory::Cancelled,
            Self::Unknown => StatusCategory::Unknown,
        }
    }
}

/// A priority, as the command line spells it.
///
/// A command-line mirror of [`Priority`] rather than that type itself, for the reason
/// [`StatusArg`] is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PriorityArg {
    /// No priority is set.
    None,
    /// Drop everything for it.
    Urgent,
    /// Next, before the rest.
    High,
    /// In its turn.
    Medium,
    /// When there is nothing more pressing.
    Low,
}

impl PriorityArg {
    /// The contract's own priority.
    #[must_use]
    pub fn priority(self) -> Priority {
        match self {
            Self::None => Priority::None,
            Self::Urgent => Priority::Urgent,
            Self::High => Priority::High,
            Self::Medium => Priority::Medium,
            Self::Low => Priority::Low,
        }
    }
}

/// A classification, as the command line spells it.
///
/// A command-line mirror of [`Classification`] rather than that type itself, for the reason
/// [`StatusArg`] is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ClassificationArg {
    /// Anybody who may read the destination may read it.
    Public,
    /// Written only to a source declared private whose backend agrees.
    Private,
}

impl ClassificationArg {
    /// The contract's own classification.
    #[must_use]
    pub fn classification(self) -> Classification {
        match self {
            Self::Public => Classification::Public,
            Self::Private => Classification::Private,
        }
    }
}

/// Which private repositories a writing verb's public-boundary check derives its terms from.
// llmlint: ignore-block[invalid_states_unrepresentable] clap's derive has no one-field spelling for "a list, or explicitly none": `conflicts_with` refuses both flags at once where they are typed (exit 2), and `scope` maps them to the one `Option<Vec<String>>` the engine takes before anything reads them.
#[derive(Debug, Default, Args)]
pub struct TermScopeArgs {
    /// Derive the public-boundary check's private terms only from this repository
    /// (`host/owner/name`). Repeat for several; left out, the check derives them from every
    /// private repository its policy knows of.
    #[arg(long = "term-scope", value_name = "REPOSITORY")]
    pub term_scope: Vec<String>,

    /// Derive no private terms at all.
    #[arg(long = "term-scope-empty", conflicts_with = "term_scope")]
    pub term_scope_empty: bool,
}
// llmlint: ignore-end[invalid_states_unrepresentable]

impl TermScopeArgs {
    /// The scope the engine takes: `None` when neither flag is given, an empty list for
    /// `--term-scope-empty`, and the repositories named otherwise.
    #[must_use]
    pub fn scope(&self) -> Option<Vec<String>> {
        if self.term_scope_empty {
            Some(Vec::new())
        } else if self.term_scope.is_empty() {
            None
        } else {
            Some(self.term_scope.clone())
        }
    }
}

/// Which fields a search covers, as the command line spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum FieldsArg {
    /// Titles only.
    Title,
    /// Bodies only.
    Content,
    /// Either one matching is a match.
    Both,
}

impl FieldsArg {
    /// The contract's own field selector.
    #[must_use]
    pub fn fields(self) -> TextFields {
        match self {
            Self::Title => TextFields::Title,
            Self::Content => TextFields::Content,
            Self::Both => TextFields::TitleOrContent,
        }
    }
}

/// Which way a dependency walk goes, as the command line spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DirectionArg {
    /// What this item depends on.
    DependsOn,
    /// What depends on this item.
    DependedOnBy,
}

impl DirectionArg {
    /// The contract's own direction.
    #[must_use]
    pub fn direction(self) -> Direction {
        match self {
            Self::DependsOn => Direction::DependsOn,
            Self::DependedOnBy => Direction::DependedOnBy,
        }
    }
}

/// Which entities a search covers, as the command line spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum KindArg {
    /// Tasks only.
    Task,
    /// Projects only.
    Project,
    /// Both, interleaved.
    Both,
}

impl KindArg {
    /// The engine's own search scope.
    #[must_use]
    pub fn kind(self) -> SearchKind {
        match self {
            Self::Task => SearchKind::Tasks,
            Self::Project => SearchKind::Projects,
            Self::Both => SearchKind::Both,
        }
    }
}

/// What `onetaskgraph config` can do.
#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Show every setting, with the layer its value came from.
    ///
    /// The layer is named exactly: which document, which environment variable, or
    /// which flag. Rendered as JSON when `output` is `json` — which `--json` sets.
    Show,
}

/// The command-line layer: any setting, at the top of the stack.
#[derive(Debug, Args)]
pub struct Overrides {
    /// Set any setting: --set sources.work.config.root=/tmp/tasks
    ///
    /// The path is the same dotted path a document uses and the same one the
    /// `ONETASKGRAPH_` variables encode, so one name works at all three layers.
    #[arg(long = "set", value_name = "PATH=VALUE", global = true)]
    pub set: Vec<String>,

    /// How many items one page holds.
    ///
    /// Refused at zero here rather than at load: this flag parses on every verb, so a
    /// value only the configuration loader would have caught is one the verbs that do
    /// not load a configuration would accept in silence.
    #[arg(
        long,
        value_name = "N",
        global = true,
        value_parser = clap::value_parser!(u32).range(1..)
    )]
    pub page_size: Option<u32>,

    /// Which sources answer when a command names none.
    #[arg(long, value_name = "NAMES", value_delimiter = ',', global = true)]
    pub default_sources: Option<Vec<String>>,

    /// How output is rendered.
    #[arg(long, value_name = "FORMAT", global = true, conflicts_with = "json")]
    pub output: Option<Format>,

    /// Shorthand for --output json.
    #[arg(long, global = true)]
    pub json: bool,

    // llmlint: ignore-block[invalid_states_unrepresentable] Two presence-only flags, as `json` beside `output` above: clap's derive has no one-field spelling for a pair of opposing switches. Both fields are private, so only clap builds them, `conflicts_with` refuses both at once where they are typed (exit 2), and `layer` maps each to the one `interactive` setting immediately.
    /// Prompt for what a command was not given (the `interactive` setting's default).
    #[arg(long, global = true, conflicts_with = "no_interactive")]
    interactive: bool,

    /// Never prompt: refuse what a command was not given instead. For scripts and automation.
    #[arg(long = "no-interactive", global = true)]
    no_interactive: bool,
    // llmlint: ignore-end[invalid_states_unrepresentable]
    /// Replace a private term with a string in what this invocation writes: TERM=WITH, split
    /// at the first `=`. Repeatable; appended, with --reject, after `write_policy.replacements`,
    /// a later entry winning.
    #[arg(long = "replace", value_name = "TERM=WITH", global = true)]
    pub replace: Vec<String>,

    /// Refuse what this invocation writes when it carries a private term, rather than
    /// replacing it. Repeatable; ordered with --replace as typed.
    #[arg(long = "reject", value_name = "TERM", global = true)]
    pub reject: Vec<String>,

    /// When a write is refused for a term already on its item, write nothing, and answer what
    /// sanitising that item would change and whether the write would then pass.
    // llmlint: ignore[names_match_behavior] The name is the prescribed Contract 5 command name, and the flag previews sanitisation only, so clean items execute ordinary writes.
    #[arg(long = "sanitize-dry-run", global = true)]
    pub sanitize_dry_run: bool,
}

impl Overrides {
    /// These flags as one configuration layer.
    ///
    /// # Errors
    ///
    /// Returns a message naming the flag when a `--set` argument is not
    /// `PATH=VALUE`, or its path addresses nothing.
    pub fn layer(&self) -> Result<Layer, String> {
        let mut settings = Vec::new();

        if let Some(page_size) = self.page_size {
            settings.push(at("page_size", Value::from(page_size), "--page-size"));
        }
        if let Some(names) = &self.default_sources {
            let names: Vec<Value> = names.iter().map(|name| Value::from(name.clone())).collect();
            settings.push(at(
                "default_sources",
                Value::Array(names),
                "--default-sources",
            ));
        }
        if let Some(format) = self.output {
            settings.push(at("output", format.setting(), "--output"));
        }
        if self.json {
            settings.push(at("output", Value::from("json"), "--json"));
        }
        if self.interactive {
            settings.push(at("interactive", Value::Bool(true), "--interactive"));
        }
        if self.no_interactive {
            settings.push(at("interactive", Value::Bool(false), "--no-interactive"));
        }

        // Last, so `--set output=text` beats `--json`: the general form is the more
        // specific instruction, and a caller who spells a path out means it.
        for assignment in &self.set {
            settings.push(assignment_setting(assignment)?);
        }

        Ok(Layer::new(settings))
    }
}

/// How output is rendered, as the command line accepts it.
///
/// A command-line mirror of [`OutputFormat`] rather than that type itself, because
/// deriving clap's `ValueEnum` on it would put clap into the engine's dependencies for
/// the sake of one flag. The two cannot disagree about *spelling*: [`Format::setting`]
/// produces its value by serialising the `OutputFormat` it stands for, so what reaches
/// the configuration is whatever the engine's own type writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    /// For a person reading a terminal.
    Text,
    /// For a program.
    Json,
}

impl Format {
    /// This format as the `output` setting's value.
    #[must_use]
    pub fn setting(self) -> Value {
        let format = match self {
            Self::Text => OutputFormat::Text,
            Self::Json => OutputFormat::Json,
        };
        serde_json::to_value(format).expect("an output format renders as JSON")
    }
}

/// One setting at a path this binary spells itself.
fn at(key: &str, value: Value, flag: &str) -> Setting {
    Setting {
        key: SettingPath::parse(key).expect("a path this binary spells has no empty segment"),
        value,
        origin: Origin::Flag {
            flag: flag.to_owned(),
        },
    }
}

/// One `--set PATH=VALUE` argument.
fn assignment_setting(assignment: &str) -> Result<Setting, String> {
    let Some((path, value)) = assignment.split_once('=') else {
        return Err(format!(
            "--set {assignment}: that is not an assignment\n\
             next: write it as --set PATH=VALUE, for example --set page_size=10."
        ));
    };
    Ok(Setting {
        key: SettingPath::parse(path).map_err(|error| format!("--set {error}"))?,
        value: value_from_text(value),
        origin: Origin::Flag {
            flag: format!("--set {path}"),
        },
    })
}
