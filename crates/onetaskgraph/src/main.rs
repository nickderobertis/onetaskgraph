//! The `onetaskgraph` command.
//!
//! Every user-facing journey is proven by driving this binary as a subprocess and
//! asserting on its exit code, stdout and stderr — see `tests/`. Nothing in here is
//! proven by calling it in-process, because the thing being checked is what a user's
//! shell sees.

mod attest;
mod batch;
mod cli;
mod relations;
mod render;
mod rendered;
mod template;
mod update;

use std::io::{self, Write};
use std::process::ExitCode;
use std::str::FromStr as _;
use std::sync::OnceLock;

use clap::CommandFactory as _;
use clap::ValueEnum as _;
use onetaskgraph_core::config::{self, Layer};
use onetaskgraph_core::{
    CommentWritten, Completeness, CopyAction, CopyItems, CopyReport, CopyRequest, CopyScope,
    Delivered, DeliveryOutcome, DependencyRequest, DocumentFilters, DocumentRequest, Engine,
    Environment, ExpectedWrite, Failure, FailureDocument, Filters, GlobalId, LabelRequest, Loaded,
    LocateLookup, LocateRequest, MatchBy, OutputFormat, PageToken, Paging, ProjectGraphRequest,
    ProjectRequest, ProjectSelector, QueryResponse, ReconcileOutcome, RenderedRecord,
    SearchRequest, SourceFailure, TaskAssetNames, TaskRequest,
};
use onetaskgraph_plugin_api::{
    AssetName, CommentBody, LabelFilter, MetadataKey, MetadataRecord, NativeId, NewComment,
    SharedClock, SourceName, StatusCategory, TextQuery, system_clock,
};
use onetaskgraph_status_options::{
    FieldsReport, GitHubProjectsConfig, SetupMode, StatusOptionsReport, set_usage_verb,
};
use serde::Serialize;

use crate::cli::{
    AssigneeCommand, AttestationCommand, CacheCommand, Cli, Command, CommentCommand, ConfigCommand,
    ContentCommand, CopyArgs, DependencyArgs, DocumentCommand, DocumentFilterArgs, ExpectArgs,
    FilterArgs, GraphFormat, LabelCommand, LinkCommand, MetadataCommand, MetadataSetArgs, PageArgs,
    ParentCommand, PriorityCommand, ProjectAttestationCommand, ProjectCommand,
    ProjectStatusCommand, SelectionArgs, ShowArgs, SourcesCommand, StatusArg, StatusCommand,
    TaskAssetsArgs, TaskCommand,
};

/// Everything asked for was answered, by every source asked. Nothing else exits `0`. A
/// source in a dependency read's `unanswered` was not asked for anything the read answers —
/// the item lives elsewhere — and `--complete` moves it into the read's failures.
const EXIT_OK: u8 = 0;

/// Something went wrong while doing what was asked. Distinct from [`EXIT_USAGE`], so a
/// caller can tell "you typed it wrong" from "it broke".
const EXIT_FAILURE: u8 = 1;

/// The invocation itself was wrong. Clap's own code for that, used here too: a `--set`
/// that is not `PATH=VALUE` is the same kind of mistake as an unknown flag, and a caller
/// that branches on the code cannot be asked to know which of the two spotted it.
const EXIT_USAGE: u8 = 2;

/// The query ran, some sources answered and at least one did not. A distinct code
/// because a caller scripting around this has to be able to tell a partial answer from a
/// complete one without parsing prose — `--allow-partial` is how a caller says it will
/// accept the answer anyway, and then this run exits `EXIT_OK` instead.
///
/// A write that landed and could not keep a task it delivers in step exits this too: what the
/// command was asked to do happened, and part of what follows from it did not.
const EXIT_PARTIAL: u8 = 4;

/// The stack the thread every command runs on is given: 8 MiB, what a Linux host gives a
/// process's main thread. Windows gives a main thread 1 MiB, and an unoptimised build's copy
/// nests the whole engine's futures beneath a GraphQL document being parsed, which overflowed
/// it — so the commands run on a thread of their own, with the same stack on every platform.
const COMMAND_STACK: usize = 8 << 20;

/// One thread is enough: the concurrency the engine needs is several sources waiting on
/// I/O at once, which one thread interleaves, not several sources computing at once. It is
/// not the process's main thread, so that its stack is [`COMMAND_STACK`] wherever it runs.
fn main() -> ExitCode {
    let started = std::thread::Builder::new()
        .name("onetaskgraph".into())
        .stack_size(COMMAND_STACK)
        .spawn(|| {
            match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime.block_on(command()),
                Err(error) => fail(
                    &format!(
                        "could not start the runtime every command runs on: {error}; \
                         check the process may create the timers and sockets it needs"
                    ),
                    EXIT_FAILURE,
                ),
            }
        });
    let commands = match started {
        Ok(commands) => commands,
        Err(error) => {
            return fail(
                &format!(
                    "could not start the thread every command runs on: {error}; \
                     free some memory or raise the process's thread limit and run it again"
                ),
                EXIT_FAILURE,
            );
        }
    };
    // A panic has already been reported by the hook on the thread that panicked; it carries
    // on here, so the process exits as a panicking one does.
    commands
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// The verb `matches` was given, as a person types it: `task status set`.
fn verb(matches: &clap::ArgMatches) -> String {
    std::iter::successors(matches.subcommand(), |(_, inner)| inner.subcommand())
        .map(|(name, _)| name)
        .collect::<Vec<_>>()
        .join(" ")
}

async fn command() -> ExitCode {
    let matches = Cli::command().get_matches();
    let cli = match <Cli as clap::FromArgMatches>::from_arg_matches(&matches) {
        Ok(cli) => cli,
        Err(error) => error.exit(),
    };
    let replacements = match replacements(&cli.overrides, &matches) {
        Ok(replacements) => replacements,
        Err(message) => return fail(&message, EXIT_USAGE),
    };
    let _ = REPLACEMENTS.set(replacements);
    let _ = SANITIZE_DRY_RUN.set(cli.overrides.sanitize_dry_run);
    if let Command::PluginServe { source } = &cli.command {
        let input = io::BufReader::new(io::stdin().lock());
        return match onetaskgraph_core::serve_plugin(input, io::stdout().lock(), *source).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => fail(&error.to_string(), EXIT_FAILURE),
        };
    }
    // Not for the plugin host above, whose requests are each recorded under what it was asked.
    set_usage_verb(verb(&matches));
    // The configuration flags are global — they parse on every verb, because every verb
    // the engine adds will read them — so the layer they make is built before any verb
    // runs. A malformed `--set` is then refused wherever it was written rather than only
    // on the verbs that happen to read the configuration today, and it is refused as the
    // typing mistake it is.
    let flags = match cli.overrides.layer() {
        Ok(flags) => flags,
        Err(message) => return fail(&message, EXIT_USAGE),
    };
    let environment = Environment::from_process();
    // Settled once, before any source is built: every in-process source this run builds paces
    // and backs off on this one clock — the real one unless a test put this process on a
    // simulated clock, which it attaches to here, as the client the variable names.
    match onetaskgraph_core::process_clock(&environment) {
        Ok(clock) => {
            let _ = CLOCK.set(clock);
        }
        Err(message) => return fail(&message, EXIT_FAILURE),
    }
    // Every verb validates the configuration it was handed, including the verbs that do
    // not read it. An unknown field, an unusable value, a plugin this build does not
    // have and a source name that breaks the pattern are mistakes wherever they were
    // written, and a verb that answered anyway would drop them in silence — which is the
    // one outcome this configuration layer is not allowed to have.
    let loaded = match load(&flags, &environment) {
        Ok(loaded)
            if REPLACEMENTS.get().is_some_and(|given| !given.is_empty())
                && loaded
                    .config
                    .write_policy()
                    .and_then(|policy| policy.sanitize_command.as_ref())
                    .is_none() =>
        {
            return fail(
                "--replace and --reject were given, but no write_policy.sanitize_command is \
                 configured to apply them, so no replacement would ever be made\n\
                 next: configure write_policy.sanitize_command — for example \
                 [onevcs, boundary, sanitize, --input, \"-\"] — or leave the flags out.",
                EXIT_USAGE,
            );
        }
        Ok(loaded) => loaded,
        Err(failure) => {
            let asked = config::requested_output(
                std::env::current_dir().ok().as_deref(),
                &environment,
                &flags,
            );
            return failed(&failure, asked);
        }
    };
    match run(&cli.command, &loaded, &mut io::stdout().lock()).await {
        Ok(code) => ExitCode::from(code),
        Err(failure) => failed(&failure, loaded.config.output()),
    }
}

/// Report `message` on stderr and exit with `code`.
///
/// Best effort, never a panic: a standard error that has gone away — the terminal a prompt was
/// on hung up — cannot be told why, and the exit code still says the run failed.
fn fail(message: &str, code: u8) -> ExitCode {
    let _ = writeln!(io::stderr(), "onetaskgraph: {message}");
    ExitCode::from(code)
}

/// Report a failed command, and exit [`EXIT_FAILURE`].
///
/// The stderr line is the same whatever the output format. Under machine output the
/// failure is also written to stdout as the one [`FailureDocument`] a caller branches on —
/// and as nothing else, because stdout is where a caller reads an answer and one document
/// is what it parses. A usage failure never reaches here: it is the invocation that was
/// wrong, and [`fail`] reports it at [`EXIT_USAGE`] with no document.
fn failed(failure: &Failure, output: OutputFormat) -> ExitCode {
    // A sanitisation dry run is an answer, not a failure: what it would change, and whether
    // the write would then pass, with nothing written.
    if failure.kind() == "sanitize-dry-run" {
        let done = sanitization();
        let rendered = match output {
            OutputFormat::Json => json(
                &onetaskgraph_core::boundary::SanitizeDryRun {
                    would_pass: FAILED_WOULD_PASS
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .take()
                        .unwrap_or(false),
                    sanitization: done,
                },
                "the dry run",
            )
            .unwrap_or_default(),
            OutputFormat::Text => render::sanitised(
                failure
                    .message()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_owned(),
                &done,
            ),
        };
        return match emit(&mut io::stdout().lock(), rendered.trim_end(), "the dry run") {
            Ok(()) => ExitCode::from(EXIT_OK),
            Err(failure) => fail(failure.message(), EXIT_FAILURE),
        };
    }
    let code = fail(failure.message(), EXIT_FAILURE);
    if output == OutputFormat::Json {
        let document = FailureDocument {
            failure: failure.clone(),
            expected: FAILED_WRITE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
                .unwrap_or_default(),
            held: FAILED_HELD
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take(),
            predates_write: FAILED_PREDATES.load(std::sync::atomic::Ordering::SeqCst),
            oversize: FAILED_OVERSIZE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
                .unwrap_or_default(),
        };
        // Best effort, and deliberately silent: the stderr line above already said why the
        // command failed, and a reader that has gone away cannot be told anything more.
        if let Ok(rendered) = json(
            &onetaskgraph_core::boundary::WriteAnswer::new(document, sanitization()),
            "the failure",
        ) {
            let _ = emit(&mut io::stdout().lock(), &rendered, "the failure");
        }
    } else {
        let done = sanitization();
        if !done.is_empty() {
            let rendered = render::sanitised(String::new(), &done);
            let _ = emit(
                &mut io::stdout().lock(),
                rendered.trim_start_matches('\n').trim_end(),
                "the sanitization",
            );
        }
    }
    code
}

/// Render what one command answers with and write it to `out`.
///
/// Rendering and writing are separate on purpose, and every verb shares the one write:
/// a closed reader is the same failure whichever verb was writing, and one path is one
/// path to get right.
// Compile the dispatch state machine once, outside the runtime entry point's future.
#[inline(never)]
fn run<'a>(
    command: &'a Command,
    loaded: &'a Loaded,
    out: &'a mut impl Write,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<u8, Failure>> + 'a>> {
    Box::pin(run_inner(command, loaded, out))
}

async fn run_inner(
    command: &Command,
    loaded: &Loaded,
    out: &mut impl Write,
) -> Result<u8, Failure> {
    // One match over every verb rather than a pre-dispatch and a second match: two
    // matches over one enum means one of them owes an answer for arms it never receives,
    // and an arm nothing can reach is an arm nothing checks. The engine is built inside
    // the arms that need one, so `schema` and `config show` still answer on a host where
    // a source cannot be built at all.
    let _ = TERM_SCOPE.set(term_scope(command));
    match command {
        Command::PluginServe { .. } => unreachable!("plugin serving is dispatched before config"),
        Command::Schema => {
            emit(out, schema_bundle()?.trim_end(), "the schema bundle")?;
            Ok(EXIT_OK)
        }

        Command::Cache {
            command: CacheCommand::Clear(args),
        } => {
            let source = args
                .source
                .as_deref()
                .map(|name| {
                    SourceName::new(name.to_owned()).map_err(|error| {
                        Failure::decided(
                            "invalid-source-name",
                            format!(
                                "{name}: {error}\n\
                                 next: name a configured source — `onetaskgraph sources list` \
                                 reports them."
                            ),
                        )
                    })
                })
                .transpose()?;
            if let Some(name) = source.as_ref()
                && loaded.config.incomplete().contains(name)
            {
                return Err(incomplete(name));
            }
            let cleared = onetaskgraph_core::cache::clear(&loaded.config, source.as_ref())
                .map_err(|message| Failure::decided("cache-not-cleared", message))?;
            let rendered = rendering(loaded, &cleared, render::cache_cleared, "the cache")?;
            emit(out, rendered.trim_end(), "the cache")?;
            Ok(EXIT_OK)
        }

        Command::Config {
            command: ConfigCommand::Show,
        } => {
            emit(
                out,
                effective_config(loaded)?.trim_end(),
                "the configuration",
            )?;
            Ok(EXIT_OK)
        }

        Command::Sources {
            command: SourcesCommand::List,
        } => {
            let listings = engine(loaded).listing();
            let rendered = match loaded.config.output() {
                OutputFormat::Text => render::sources(&listings),
                OutputFormat::Json => json(&listings, "the sources")?,
            };
            emit(out, rendered.trim_end(), "the sources")?;
            Ok(EXIT_OK)
        }

        Command::Sources {
            command: SourcesCommand::Sanitize(args),
        } => {
            let Some(source) = usable_source(&args.source, loaded) else {
                return Ok(EXIT_USAGE);
            };
            let engine = engine(loaded);
            let report = match engine
                .sanitize_source(&source, args.dry_run, args.complete)
                .await
            {
                Ok(report) => report,
                // An undecided policy exits 2, its locators already redacted.
                Err(
                    error @ (onetaskgraph_core::EngineError::BoundaryUnavailable { .. }
                    | onetaskgraph_core::EngineError::TermsUndecided { .. }),
                ) => {
                    let failure = Failure::from(&error);
                    let _ = failed(&failure, loaded.config.output());
                    return Ok(2);
                }
                Err(error) => return Err(Failure::from(&error)),
            };
            let rendered = match loaded.config.output() {
                OutputFormat::Text => render::sweep(&report),
                OutputFormat::Json => json(&report, "the sweep")?,
            };
            emit(out, rendered.trim_end(), "the sweep")?;
            Ok(report.exit_code())
        }

        Command::Sources {
            command: SourcesCommand::Migrate(args),
        } => {
            let Some(source) = usable_source(&args.source, loaded) else {
                return Ok(EXIT_USAGE);
            };
            let engine = engine(loaded);
            let report = match &args.document_title {
                Some(title) => {
                    engine
                        .record_document_titles(&source, title, &args.except, args.dry_run)
                        .await
                }
                None => engine.migrate_stored_forms(&source, args.dry_run).await,
            }
            .map_err(|error| Failure::from(&error))?;
            let rendered = match loaded.config.output() {
                OutputFormat::Text => render::migrated(&report),
                OutputFormat::Json => json(&report, "the migration")?,
            };
            emit(out, rendered.trim_end(), "the migration")?;
            Ok(report.exit_code())
        }

        Command::Sources {
            command: SourcesCommand::Quota(args),
        } => {
            let Some(source) = usable_source(&args.source, loaded) else {
                return Ok(EXIT_USAGE);
            };
            let resources = engine(loaded)
                .quota(&source)
                .await
                .map_err(|error| Failure::from(&error))?;
            let answer = onetaskgraph_core::SourceQuota { source, resources };
            let rendered = match loaded.config.output() {
                OutputFormat::Text => render::quota(&answer),
                OutputFormat::Json => json(&answer, "the quota reading")?,
            };
            emit(out, rendered.trim_end(), "the quota reading")?;
            Ok(EXIT_OK)
        }

        Command::Sources {
            command: SourcesCommand::Route(args),
        } => {
            // Configuration alone: no engine is built, so no source is constructed or asked.
            let route = source_route(
                loaded,
                &args.source,
                args.classification.map_or_else(
                    Default::default,
                    crate::cli::ClassificationArg::classification,
                ),
                &args.repository,
            )?;
            let rendered = match loaded.config.output() {
                OutputFormat::Text => render::source_route(&route),
                OutputFormat::Json => json(&route, "the route")?,
            };
            emit(out, rendered.trim_end(), "the route")?;
            Ok(EXIT_OK)
        }

        Command::Sources {
            command: SourcesCommand::StatusOptions(args),
        } => {
            let (name, config) = github_projects_source(loaded, &args.source, "status-options")?;
            let report = onetaskgraph_status_options::reconcile(
                &name,
                config,
                &loaded.secrets,
                setup_mode(args.apply),
            )
            .await
            .map_err(|error| {
                Failure::decided("status-options", format!("source {name}: {error}"))
            })?;
            let rendered = match loaded.config.output() {
                OutputFormat::Json => json(&report, "the status-options report")?,
                OutputFormat::Text => render::status_options(&report),
            };
            emit(out, rendered.trim_end(), "the status-options report")?;
            Ok(EXIT_OK)
        }

        Command::Sources {
            command: SourcesCommand::Fields(args),
        } => {
            if let Some((name, config)) = linear_source(loaded, &args.source)? {
                let report =
                    onetaskgraph_linear::status_names(&name, config, &loaded.secrets, args.apply)
                        .await
                        .map_err(|error| {
                            Failure::decided("fields", format!("source {name}: {error}"))
                        })?;
                let rendered = match loaded.config.output() {
                    OutputFormat::Json => json(&report, "the fields report")?,
                    OutputFormat::Text => render::status_names(&report),
                };
                emit(out, rendered.trim_end(), "the fields report")?;
                if let Some(refused) = &report.refused {
                    let kind = match refused.kind {
                        onetaskgraph_plugin_api::ItemKind::Task => "task",
                        onetaskgraph_plugin_api::ItemKind::Project => "project",
                    };
                    return Err(Failure::decided(
                        "fields",
                        format!(
                            "source {name}: the create of the {kind} status {:?} failed: {}; \
                             every name the report marks created was created before it.\n\
                             next: fix what that names (a key without permission to change \
                             team or workspace settings, say), then run `onetaskgraph sources \
                             fields {name} --apply` again, which creates only what is still \
                             missing.",
                            refused.name.as_str(),
                            refused.message
                        ),
                    ));
                }
                return Ok(EXIT_OK);
            }
            let (name, config) = github_projects_source(loaded, &args.source, "fields")?;
            let report = onetaskgraph_status_options::reconcile_fields(
                &name,
                config,
                &loaded.secrets,
                setup_mode(args.apply),
            )
            .await
            .map_err(|error| Failure::decided("fields", format!("source {name}: {error}")))?;
            let rendered = match loaded.config.output() {
                OutputFormat::Json => json(&report, "the fields report")?,
                OutputFormat::Text => render::fields(&report),
            };
            emit(out, rendered.trim_end(), "the fields report")?;
            Ok(EXIT_OK)
        }

        Command::Task {
            command: TaskCommand::List(args),
        } => {
            let engine = engine(loaded);
            let project = selector(&engine, args.project.as_deref(), args.no_project);
            if args.members && !matches!(project, ProjectSelector::Qualified(_)) {
                return Err(Failure::decided(
                    "members-unqualified",
                    format!(
                        "--members reads the member projects one home names, so --project \
                         has to name that home by its qualified id, and {:?} is not one\n\
                         next: write --project <source>:<project-id>.",
                        args.project.as_deref().unwrap_or_default()
                    ),
                ));
            }
            let mut task_filters = filters(&args.filters)?;
            task_filters.statuses = without_statuses(task_filters.statuses, &args.not_status)?;
            let request = TaskRequest {
                sources: selection(&args.selection)?,
                filters: task_filters,
                project,
                priorities: args
                    .priority
                    .iter()
                    .map(|priority| priority.priority())
                    .collect(),
                commented_since: args.commented_since,
                metadata: args.metadata.clone(),
                origin: args.origin.clone(),
                projected: args.projected.clone(),
                include_members: args.members,
                paging: paging(loaded, &args.paging)?,
            };
            let response = if args.all {
                engine.tasks_all(&request).await
            } else {
                engine.tasks(&request).await
            }
            .map_err(|error| Failure::from(&error))?;
            respond(out, loaded, response, render::tasks, &args.paging, "tasks")
        }

        Command::Task {
            command: TaskCommand::Show(args),
        } => {
            let id = qualified(&args.item.id)?;
            let pin = args.pin.as_deref();
            let engine = engine(loaded);
            let detail = if args.no_comments {
                engine
                    .task_without_comments_pinned(&id, pin)
                    .await
                    .map_err(|error| Failure::from(&error))?
            } else {
                engine
                    .task_detail_pinned(&id, pin)
                    .await
                    .map_err(|error| Failure::from(&error))?
            };
            let detail = if args.with_deps {
                engine
                    .with_task_dependencies(&id, detail)
                    .await
                    .map_err(|error| Failure::from(&error))?
            } else {
                detail
            };
            // The comments ride beside the task in the machine rendering, and after its body
            // in the human one — and not at all for a source whose tasks have none.
            let comments = detail.comments.as_deref();
            let assets = detail.assets.as_deref();
            let depends_on = detail.depends_on.as_deref();
            show_rendered(
                out,
                loaded,
                &detail.response,
                &detail,
                |task| {
                    let mut rendered = render::task_with_comments(task, comments, assets);
                    if let Some(edges) = depends_on {
                        rendered.push_str("\ndepends on:\n");
                        rendered.push_str(&render::edges(edges));
                    }
                    rendered
                },
                &args.item,
                "task",
            )
        }

        Command::Task {
            command: TaskCommand::ShowMany(args),
        } => {
            let ids = args
                .ids
                .iter()
                .map(|id| qualified(id))
                .collect::<Result<Vec<_>, _>>()?;
            let pins = args
                .pin
                .iter()
                .map(|pin| pinned(pin))
                .collect::<Result<Vec<_>, _>>()?;
            let details = engine(loaded)
                .task_details_pinned(&ids, !args.no_comments, &pins)
                .await;
            let rendered = match loaded.config.output() {
                OutputFormat::Json => json(&details, "the tasks")?,
                OutputFormat::Text => render::task_details(&ids, &details),
            };
            emit(out, rendered.trim_end(), "the tasks")?;
            Ok(details_exit(&ids, &details))
        }

        Command::Task {
            command: TaskCommand::Comment { command },
        } => comment(out, loaded, command).await,
        Command::Task {
            command: TaskCommand::Find(args),
        } => batch::find(out, loaded, args).await,
        Command::Task {
            command: TaskCommand::UpdateMany(args),
        } => batch::update_many(out, loaded, args).await,
        Command::Task {
            command:
                TaskCommand::Parent {
                    command: ParentCommand::SetMany(args),
                },
        } => relations::set_many(out, loaded, args).await,
        Command::Task {
            command: TaskCommand::Link { command },
        } => match command {
            LinkCommand::AddMany(args) => {
                relations::links(out, loaded, args, onetaskgraph_core::LinkOp::Add).await
            }
            LinkCommand::RemoveMany(args) => {
                relations::links(out, loaded, args, onetaskgraph_core::LinkOp::Remove).await
            }
        },
        Command::Task {
            command: TaskCommand::Relations(args),
        } => {
            let ids = args
                .ids
                .iter()
                .map(|id| qualified(id))
                .collect::<Result<Vec<_>, _>>()?;
            relations::read(out, loaded, &ids, args.complete).await
        }

        Command::Task {
            command: TaskCommand::Comments(args),
        } => {
            let Some(source) = usable_source(&args.source, loaded) else {
                return Ok(EXIT_USAGE);
            };
            let request = onetaskgraph_core::CommentsSinceRequest {
                source,
                since: args.since,
                metadata: args.metadata.clone(),
                statuses: args.status.iter().map(|status| status.category()).collect(),
                items: args
                    .item
                    .iter()
                    .map(|id| qualified(id))
                    .collect::<Result<_, _>>()?,
                projected: args.projected.clone(),
                page_size: loaded.config.page_size(),
            };
            let listed = engine(loaded)
                .comments_since(&request)
                .await
                .map_err(|error| Failure::from(&error))?;
            let rendered = rendering(loaded, &listed, render::comments_since, "the comments")?;
            emit(out, rendered.trim_end(), "the comments")?;
            Ok(EXIT_OK)
        }

        Command::Task {
            command:
                TaskCommand::Status {
                    command: StatusCommand::Set(args),
                },
        } => {
            let task = qualified(&args.id)?;
            // A duplicate close is `cancelled` and nothing else, refused beside another status
            // before anything is read.
            let survivor = match &args.duplicate_of {
                Some(given) => {
                    let category = args.category.category();
                    if category != onetaskgraph_plugin_api::StatusCategory::Cancelled {
                        return Err(Failure::decided(
                            "invalid-duplicate-close",
                            format!(
                                "--duplicate-of {given} closes {task} as a duplicate, which leaves \
                                 it cancelled, and the status named beside it is {}; next: name \
                                 `cancelled`",
                                serde_json::to_value(category)
                                    .ok()
                                    .and_then(|word| word.as_str().map(str::to_owned))
                                    .unwrap_or_default()
                            ),
                        ));
                    }
                    let survivor = qualified(given)?;
                    Some(onetaskgraph_plugin_api::TaskRef::qualified(
                        &survivor.source,
                        &survivor.native,
                    ))
                }
                None => None,
            };
            let engine = expecting(loaded, &task, &args.expect)?;
            let set = match &survivor {
                Some(survivor) => {
                    held(
                        &engine,
                        &task,
                        &args.held,
                        engine.close_as_duplicate(&task, survivor),
                    )
                    .await
                }
                None => {
                    held(
                        &engine,
                        &task,
                        &args.held,
                        engine.set_task_status(&task, args.category.category()),
                    )
                    .await
                }
            }
            .map_err(|error| write_failed(&engine, &error))?;
            let rendered = rendering(loaded, &set, render::status_set, "the status")?;
            emit(out, rendered.trim_end(), "the status")?;
            Ok(delivery_exit(&set.delivered))
        }

        Command::Task {
            command:
                TaskCommand::Status {
                    command: StatusCommand::Reconcile(args),
                },
        } => {
            let Some(source) = usable_source(&args.source, loaded) else {
                return Ok(EXIT_USAGE);
            };
            let engine = engine(loaded);
            let reconciled = engine
                .reconcile_statuses(&source, args.dry_run)
                .await
                .map_err(|error| Failure::from(&error))?;
            // A source whose status is its closure answers the document with no items.
            let document = reconciled.clone().unwrap_or_default();
            let rendered = rendering(
                loaded,
                &document,
                |_| render::statuses_reconciled(source.as_str(), reconciled.as_ref()),
                "the reconciled statuses",
            )?;
            emit(out, rendered.trim_end(), "the reconciled statuses")?;
            for item in &document.items {
                if let ReconcileOutcome::Failed { error } = &item.outcome {
                    eprintln!(
                        "onetaskgraph: {} was not reconciled: {}",
                        item.source,
                        error.message()
                    );
                }
            }
            Ok(if document.failed() {
                EXIT_PARTIAL
            } else {
                EXIT_OK
            })
        }

        Command::Task {
            command:
                TaskCommand::Status {
                    command: StatusCommand::Complete(args),
                },
        } => {
            let mut only = Vec::with_capacity(args.source.len());
            for name in &args.source {
                let Some(source) = usable_source(name, loaded) else {
                    return Ok(EXIT_USAGE);
                };
                only.push(source);
            }
            let engine = engine(loaded);
            let completed = engine
                .complete_issues(&args.issue, &only, args.dry_run)
                .await
                .map_err(|error| Failure::from(&error))?;
            let rendered = rendering(
                loaded,
                &completed,
                render::issues_completed,
                "the completed issues",
            )?;
            emit(out, rendered.trim_end(), "the completed issues")?;
            for item in &completed.items {
                if let Some(error) = &item.error {
                    eprintln!(
                        "onetaskgraph: {} was not completed in {}: {}",
                        item.issue,
                        item.source,
                        error.message()
                    );
                }
                delivery_exit(&item.delivered);
            }
            Ok(if completed.failed() {
                EXIT_PARTIAL
            } else {
                EXIT_OK
            })
        }

        Command::Task {
            command:
                TaskCommand::Priority {
                    command: PriorityCommand::Set(args),
                },
        } => {
            let task = qualified(&args.id)?;
            let engine = expecting(loaded, &task, &args.expect)?;
            let set = held(
                &engine,
                &task,
                &args.held,
                engine.set_task_priority_when(
                    &task,
                    args.priority.priority(),
                    &args
                        .when_priority
                        .iter()
                        .map(|priority| priority.priority())
                        .collect::<Vec<_>>(),
                ),
            )
            .await
            .map_err(|error| write_failed(&engine, &error))?;
            let rendered = rendering(loaded, &set, render::priority_set, "the priority")?;
            emit(out, rendered.trim_end(), "the priority")?;
            Ok(EXIT_OK)
        }

        Command::Task {
            command:
                TaskCommand::Assignee {
                    command: AssigneeCommand::Set(args),
                },
        } => {
            let task = qualified(&args.id)?;
            let engine = engine(loaded);
            let set = held(
                &engine,
                &task,
                &args.held,
                engine.set_task_assignee(&task, args.person.as_deref()),
            )
            .await
            .map_err(|error| write_failed(&engine, &error))?;
            let rendered = rendering(loaded, &set, render::assignee_set, "the assignee")?;
            emit(out, rendered.trim_end(), "the assignee")?;
            Ok(EXIT_OK)
        }

        Command::Task {
            command:
                TaskCommand::Content {
                    command: ContentCommand::Set(args),
                },
        } => {
            // The file is read, and refused, before anything is built or asked: a content
            // write that could not be read reaches no source.
            let task = qualified(&args.id)?;
            let content = content(&args.file)?;
            let engine = expecting(loaded, &task, &args.expect)?;
            let set = held(
                &engine,
                &task,
                &args.held,
                engine.set_task_content(&task, &content),
            )
            .await
            .map_err(|error| write_failed(&engine, &error))?;
            let rendered = rendering(loaded, &set, render::content_set, "the content")?;
            emit(out, rendered.trim_end(), "the content")?;
            Ok(EXIT_OK)
        }

        Command::Task {
            command:
                TaskCommand::Metadata {
                    command: MetadataCommand::Set(args),
                },
        } => metadata_set(out, loaded, MetadataRecord::Task, args).await,

        Command::Project {
            command:
                ProjectCommand::Metadata {
                    command: MetadataCommand::Set(args),
                },
        } => metadata_set(out, loaded, MetadataRecord::Project, args).await,

        Command::Task {
            command: TaskCommand::Attest(args),
        } => attest::attest(out, loaded, MetadataRecord::Task, args).await,
        Command::Project {
            command: ProjectCommand::Attest(args),
        } => attest::attest(out, loaded, MetadataRecord::Project, args).await,
        Command::Document {
            command: DocumentCommand::Attest(args),
        } => attest::attest(out, loaded, MetadataRecord::Document, args).await,
        Command::Task {
            command:
                TaskCommand::Attestation {
                    command: AttestationCommand::Check(args),
                },
        } => attest::check(out, loaded, MetadataRecord::Task, args).await,
        Command::Task {
            command: TaskCommand::Digest(args),
        } => attest::digest(out, loaded, args).await,
        Command::Document {
            command:
                DocumentCommand::Attestation {
                    command: AttestationCommand::Check(args),
                },
        } => attest::check(out, loaded, MetadataRecord::Document, args).await,
        Command::Project {
            command:
                ProjectCommand::Attestation {
                    command: ProjectAttestationCommand::Check(args),
                },
        } => attest::check_project(out, loaded, args).await,
        Command::Project {
            command:
                ProjectCommand::Attestation {
                    command: ProjectAttestationCommand::CheckAll(args),
                },
        } => attest::check_project_batch(out, loaded, args).await,
        Command::Document {
            command: DocumentCommand::Approval { command },
        } => attest::approval(out, loaded, command).await,

        Command::Task {
            command: TaskCommand::Update(args),
        } => update::update_task(out, loaded, args).await,

        Command::Task {
            command: TaskCommand::Create(args),
        } => rendered::create_task(out, loaded, args).await,
        Command::Task {
            command: TaskCommand::Render(args),
        } => {
            rendered::regenerate(
                out,
                loaded,
                RenderedRecord::Task,
                &args.render,
                &args.assets.asset,
            )
            .await
        }
        Command::Task {
            command: TaskCommand::Answers(args),
        } => rendered::stored(out, loaded, RenderedRecord::Task, args).await,
        Command::Task {
            command: TaskCommand::Assets(args),
        } => task_assets(out, loaded, args).await,
        Command::Task {
            command: TaskCommand::ProjectHuman(args),
        } => project_human(out, loaded, &args.input).await,
        Command::Project {
            command: ProjectCommand::Create(args),
        } => rendered::create_project(out, loaded, args).await,
        Command::Project {
            command: ProjectCommand::Render(args),
        } => rendered::regenerate(out, loaded, RenderedRecord::Project, args, &[]).await,
        Command::Project {
            command: ProjectCommand::Answers(args),
        } => rendered::stored(out, loaded, RenderedRecord::Project, args).await,
        Command::Document {
            command: DocumentCommand::Create(args),
        } => rendered::create_document(out, loaded, args).await,
        Command::Document {
            command: DocumentCommand::Render(args),
        } => {
            rendered::regenerate(
                out,
                loaded,
                RenderedRecord::Document,
                &args.render,
                &args.assets.asset,
            )
            .await
        }
        Command::Document {
            command: DocumentCommand::Answers(args),
        } => rendered::stored(out, loaded, RenderedRecord::Document, args).await,

        Command::Document {
            command:
                DocumentCommand::Metadata {
                    command: MetadataCommand::Set(args),
                },
        } => metadata_set(out, loaded, MetadataRecord::Document, args).await,

        Command::Task {
            command: TaskCommand::Deps(args),
        } => {
            let mut request = dependency_request(loaded, &args.dependencies)?;
            if args.complete {
                request.completeness = Completeness::Required;
            }
            let engine = engine(loaded);
            if let Some(pin) = &args.dependencies.pin {
                engine.pin(&request.id, pin);
            }
            let response = engine
                .task_dependencies(&request)
                .await
                .map_err(|error| Failure::from(&error))?;
            respond(
                out,
                loaded,
                response,
                render::edges,
                &args.dependencies.paging,
                "dependencies",
            )
        }

        Command::Task {
            command: TaskCommand::Copy(args),
        } => {
            let items = if args.id.is_empty() && args.query.given() {
                CopyItems::matching(TaskRequest {
                    sources: selection(&SelectionArgs {
                        source: args.query.source.clone(),
                    })?,
                    filters: Filters::default(),
                    project: ProjectSelector::Any,
                    priorities: Vec::new(),
                    commented_since: args.query.commented_since,
                    metadata: args.query.metadata.clone(),
                    origin: None,
                    projected: Vec::new(),
                    include_members: false,
                    paging: Paging {
                        limit: loaded.config.page_size(),
                        token: None,
                    },
                })
            } else {
                named(args.id.iter().map(String::as_str))?
            };
            let mut request = copy_request(items, CopyScope::Tasks, &args.copy)?;
            request.statuses = args.query.statuses();
            request.create = args.create;
            request.target_task = args.target_task.as_deref().map(qualified).transpose()?;
            request.comments = args.comments;
            request.status_policy = args.status_policy.into();
            request.expect.clone_from(&args.expect.expect);
            request.conditions = onetaskgraph_core::CopyConditions {
                status: args
                    .when_destination_status
                    .iter()
                    .map(|status| status.category())
                    .collect(),
                otherwise: args.otherwise.map(Into::into),
                priority: args
                    .when_destination_priority
                    .iter()
                    .map(|priority| priority.priority())
                    .collect(),
                versions: std::collections::HashMap::new(),
                assignees: destination_assignees(&args.when_destination_assignees)?,
            };
            let held = copy_versions(&request, &args.if_version)?;
            if let CopyHeld::Each(versions) = &held {
                request.conditions.versions.clone_from(versions);
            }
            let whole = match &held {
                CopyHeld::Whole(version) => Some(version.as_str()),
                _ => None,
            };
            copy(out, loaded, &request, whole).await
        }

        Command::Task {
            command: TaskCommand::Locate(args),
        } => locate(out, loaded, args).await,

        Command::Project {
            command: ProjectCommand::Copy(args),
        } => {
            let members = args
                .member
                .iter()
                .map(|member| qualified(member))
                .collect::<Result<Vec<_>, _>>()?;
            let scope = match CopyItems::new(members) {
                Some(members) if args.members_only => CopyScope::MembersOnly(members),
                Some(members) => CopyScope::Members(members),
                None => CopyScope::Projects {
                    tasks: !args.no_tasks,
                    documents: args.documents,
                },
            };
            let writes = onetaskgraph_core::CopyWrites {
                update_fields: match args.update_fields {
                    Some(crate::cli::UpdateFieldsArg::Status) => {
                        onetaskgraph_core::UpdateFields::Status
                    }
                    None => onetaskgraph_core::UpdateFields::All,
                },
                metadata: args
                    .metadata
                    .iter()
                    .map(|entry| rendered::metadata_entry(entry))
                    .collect::<Result<_, _>>()?,
            };
            let mut request =
                copy_request(named(std::iter::once(args.id.as_str()))?, scope, &args.copy)?;
            request.into = args.into.as_deref().map(qualified).transpose()?;
            request.comments = args.comments;
            request.status_policy = args.status_policy.into();
            copy_writing(out, loaded, &request, &writes).await
        }

        Command::Project {
            command:
                ProjectCommand::Status {
                    command: ProjectStatusCommand::Set(args),
                },
        } => {
            let project = qualified(&args.id)?;
            let set = engine(loaded)
                .set_project_status(&project, args.category.category())
                .await
                .map_err(|error| Failure::from(&error))?;
            let rendered = rendering(loaded, &set, render::project_status_set, "the status")?;
            emit(out, rendered.trim_end(), "the status")?;
            Ok(EXIT_OK)
        }

        Command::Project {
            command: ProjectCommand::List(args),
        } => {
            let request = ProjectRequest {
                sources: selection(&args.selection)?,
                filters: filters(&args.filters)?,
                paging: paging(loaded, &args.paging)?,
            };
            let engine = engine(loaded);
            let response = engine
                .projects_holding(&request, args.origin.as_ref(), &args.metadata)
                .await
                .map_err(|error| Failure::from(&error))?;
            respond(
                out,
                loaded,
                response,
                render::projects,
                &args.paging,
                "projects",
            )
        }

        Command::Project {
            command: ProjectCommand::Show(args),
        } => {
            let id = qualified(&args.item.id)?;
            let engine = engine(loaded);
            if let Some(pin) = &args.pin {
                engine.pin_project(&id, pin);
            }
            let response = engine
                .project(&id)
                .await
                .map_err(|error| Failure::from(&error))?;
            show(
                out,
                loaded,
                response,
                render::project_detail,
                &args.item,
                "project",
            )
        }

        Command::Project {
            command: ProjectCommand::Deps(args),
        } => {
            let request = dependency_request(loaded, args)?;
            let engine = engine(loaded);
            if let Some(pin) = &args.pin {
                engine.pin_project(&request.id, pin);
            }
            let response = engine
                .project_dependencies(&request)
                .await
                .map_err(|error| Failure::from(&error))?;
            respond(
                out,
                loaded,
                response,
                render::edges,
                &args.paging,
                "dependencies",
            )
        }

        Command::Project {
            command: ProjectCommand::Graph(args),
        } => {
            let request = ProjectGraphRequest {
                project: qualified(&args.id)?,
                direction: args.direction.direction(),
                group_by: args.group_by.clone(),
                completeness: if args.complete {
                    Completeness::Required
                } else {
                    Completeness::NamingUnasked
                },
            };
            let graph = engine(loaded)
                .project_graph(&request)
                .await
                .map_err(|error| Failure::from(&error))?;
            // The verb's own `--format` decides the form, never the configured output: its
            // Mermaid bytes are a contract a consumer reads, and a configuration setting
            // `output = json` for every other verb must not turn them into something else.
            // Both forms end in exactly one newline, which `emit` writes.
            let rendered = match args.format {
                GraphFormat::Mermaid => {
                    let mut text = graph.mermaid();
                    text.pop();
                    text
                }
                GraphFormat::Json => json(&graph, "the project graph")?,
            };
            emit(out, &rendered, "the project graph")?;
            unanswered(graph.unanswered());
            Ok(EXIT_OK)
        }

        Command::Document {
            command: DocumentCommand::List(args),
        } => {
            let engine = engine(loaded);
            let request = DocumentRequest {
                sources: selection(&args.selection)?,
                filters: document_filters(&args.filters),
                project: selector(&engine, args.project.as_deref(), args.no_project),
                paging: paging(loaded, &args.paging)?,
            };
            let response = engine
                .documents_holding(&request, &args.metadata)
                .await
                .map_err(|error| Failure::from(&error))?;
            respond(
                out,
                loaded,
                response,
                render::documents,
                &args.paging,
                "documents",
            )
        }

        Command::Document {
            command: DocumentCommand::Show(args),
        } => {
            let id = qualified(&args.item.id)?;
            let engine = engine(loaded);
            if let Some(pin) = &args.pin {
                engine.pin_document(&id, pin);
            }
            let detail = engine
                .document_detail(&id)
                .await
                .map_err(|error| Failure::from(&error))?;
            // The assets ride beside the document in the machine rendering, and after its body
            // in the human one.
            let assets = detail.assets.as_deref();
            show_rendered(
                out,
                loaded,
                &detail.response,
                &detail,
                |document| render::document_with_assets(document, assets),
                &args.item,
                "document",
            )
        }

        Command::Document {
            command: DocumentCommand::Copy(args),
        } => {
            let request = copy_request(
                named(args.id.iter().map(String::as_str))?,
                CopyScope::Documents,
                &args.copy,
            )?;
            copy(out, loaded, &request, None).await
        }

        Command::Label {
            command: LabelCommand::List(args),
        } => {
            let request = LabelRequest {
                sources: selection(&args.selection)?,
                paging: paging(loaded, &args.paging)?,
            };
            let response = engine(loaded)
                .labels(&request)
                .await
                .map_err(|error| Failure::from(&error))?;
            respond(
                out,
                loaded,
                response,
                render::labels,
                &args.paging,
                "labels",
            )
        }

        Command::Template { command } => template::run(out, loaded, command),

        Command::Search(args) => {
            let request = SearchRequest {
                sources: selection(&args.selection)?,
                text: TextQuery {
                    terms: args.text.clone(),
                    fields: args.fields.fields(),
                },
                kind: args.kind.kind(),
                paging: paging(loaded, &args.paging)?,
            };
            let response = engine(loaded)
                .search(&request)
                .await
                .map_err(|error| Failure::from(&error))?;
            respond(
                out,
                loaded,
                response,
                render::hits,
                &args.paging,
                "the search",
            )
        }
    }
}

/// The process's one clock, settled in `main` before any source is built.
static CLOCK: OnceLock<SharedClock> = OnceLock::new();

/// The replacement entries `--replace` and `--reject` gave, in the order they were typed.
static REPLACEMENTS: OnceLock<Vec<onetaskgraph_core::boundary::Replacement>> = OnceLock::new();

/// Whether the write that failed was refused for something already on its item before it.
static FAILED_PREDATES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the write a sanitisation dry run stood in for would then have passed.
static FAILED_WOULD_PASS: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);

/// Whether `--sanitize-dry-run` was given.
static SANITIZE_DRY_RUN: OnceLock<bool> = OnceLock::new();

/// What every engine this process built replaced and sanitised, read once a verb answers.
static SANITIZATION: std::sync::Mutex<Vec<onetaskgraph_core::boundary::SanitizationLog>> =
    std::sync::Mutex::new(Vec::new());

/// `--replace` and `--reject`, as one replacement list in the order they were typed.
fn replacements(
    overrides: &cli::Overrides,
    matches: &clap::ArgMatches,
) -> Result<Vec<onetaskgraph_core::boundary::Replacement>, String> {
    use onetaskgraph_core::boundary::Replacement;
    let at = |id: &str| -> Vec<usize> {
        matches
            .indices_of(id)
            .map(Iterator::collect)
            .unwrap_or_default()
    };
    let mut entries = Vec::new();
    for (given, index) in overrides.replace.iter().zip(at("replace")) {
        let Some((term, with)) = given.split_once('=') else {
            return Err(
                "--replace takes TERM=WITH, split at the first `=`, and this has no `=`\n\
                 next: write --replace <term>=<replacement>, or --reject <term> to refuse it."
                    .to_owned(),
            );
        };
        if term.is_empty() {
            return Err("--replace names no term before its `=`\n\
                 next: write --replace <term>=<replacement>."
                .to_owned());
        }
        entries.push((
            index,
            Replacement::Replace {
                term: term.to_owned(),
                with: with.to_owned(),
            },
        ));
    }
    for (term, index) in overrides.reject.iter().zip(at("reject")) {
        if term.is_empty() {
            return Err("--reject names no term\nnext: write --reject <term>.".to_owned());
        }
        entries.push((index, Replacement::Reject { term: term.clone() }));
    }
    entries.sort_by_key(|(index, _)| *index);
    Ok(entries.into_iter().map(|(_, entry)| entry).collect())
}

/// What every engine of this process replaced and sanitised since it was last asked.
fn sanitization() -> onetaskgraph_core::boundary::Sanitization {
    let mut whole = onetaskgraph_core::boundary::Sanitization::default();
    for log in SANITIZATION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
    {
        let taken = log.take();
        whole.replaced = whole.replaced.saturating_add(taken.replaced);
        whole.side_effect.extend(taken.side_effect);
        whole.dry_run |= taken.dry_run;
    }
    whole
}

/// `rendered`, a write's answer as `format` renders it, with what its sanitisation did: the
/// `sanitization` member of a JSON answer, and one `sanitised` line per changed field or
/// comment after a human one. Nothing is added when nothing was replaced or sanitised, so the
/// answer is byte for byte what it was.
pub(crate) fn sanitized(rendered: String, format: OutputFormat) -> Result<String, Failure> {
    let done = sanitization();
    if done.is_empty() {
        return Ok(rendered);
    }
    match format {
        OutputFormat::Json => {
            let value: serde_json::Value = serde_json::from_str(&rendered).map_err(|error| {
                Failure::decided("render", format!("could not render the answer: {error}"))
            })?;
            json(
                &onetaskgraph_core::boundary::WriteAnswer::new(value, done),
                "the answer",
            )
        }
        OutputFormat::Text => Ok(render::sanitised(rendered, &done)),
    }
}

/// The term scope the one writing verb this process runs named, settled before it is
/// dispatched: one command line is one process, so it is that command's, and every engine
/// the command builds checks its writes against it.
static TERM_SCOPE: OnceLock<Option<Vec<String>>> = OnceLock::new();

/// What a write made with `--expect` that then failed came to, for the failure document the
/// command answers with — its parts' outcomes are what a caller acts on, the failure or not.
static FAILED_WRITE: std::sync::Mutex<Option<ExpectedWrite>> = std::sync::Mutex::new(None);

/// What the destination item a copy refused to write held, for the failure document — set
/// only for a refusal made after the copy's read of that item.
static FAILED_HELD: std::sync::Mutex<Option<onetaskgraph_core::WriteResult>> =
    std::sync::Mutex::new(None);

/// Every item a copy refused as `oversize`, for the failure document.
static FAILED_OVERSIZE: std::sync::Mutex<Option<Vec<onetaskgraph_core::Oversized>>> =
    std::sync::Mutex::new(None);

/// The engine a write of `id` runs on, expecting the version `expect` names when it names one.
fn expecting(loaded: &Loaded, id: &GlobalId, expect: &ExpectArgs) -> Result<Engine, Failure> {
    let engine = engine(loaded);
    if let Some(version) = &expect.expect {
        engine
            .expect(id, version)
            .map_err(|error| Failure::from(&error))?;
    }
    Ok(engine)
}

/// `write`, a write of `id`, held to the version `--if-version` names when it names one.
async fn held<T>(
    engine: &Engine,
    id: &GlobalId,
    held: &cli::IfVersionArgs,
    write: impl std::future::Future<Output = Result<T, onetaskgraph_core::EngineError>>,
) -> Result<T, onetaskgraph_core::EngineError> {
    match &held.if_version {
        Some(version) => engine.held_write(id, version, write).await,
        None => write.await,
    }
}

/// The failure an expected write on `engine` came to, keeping what its parts came to for the
/// failure document.
fn write_failed(engine: &Engine, error: &onetaskgraph_core::EngineError) -> Failure {
    if let Some(expected) = engine.take_last_expected() {
        *FAILED_WRITE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(expected);
    }
    *FAILED_HELD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = error.held().cloned();
    FAILED_PREDATES.store(error.predates_write(), std::sync::atomic::Ordering::SeqCst);
    *FAILED_OVERSIZE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(error.oversize().to_vec());
    if let onetaskgraph_core::EngineError::SanitizeDryRun { would_pass, .. } = error {
        *FAILED_WOULD_PASS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(*would_pass);
    }
    Failure::from(error)
}

/// The people `--when-destination-assignees` names: `None` when it was not given, and `none`
/// alone as an unassigned task — refused beside anybody, which no task can be at once.
fn destination_assignees(given: &[String]) -> Result<Option<Vec<String>>, Failure> {
    if given.is_empty() {
        return Ok(None);
    }
    if given.iter().any(|person| person == "none") {
        if given.len() > 1 {
            return Err(Failure::decided(
                "invalid-assignees",
                "--when-destination-assignees named `none` beside a person, and a task cannot \
                 be unassigned and assigned at once\n\
                 next: name `none` alone for an unassigned task, or each person it holds",
            ));
        }
        return Ok(Some(Vec::new()));
    }
    Ok(Some(given.to_vec()))
}

/// `<ID>=<VERSION>`, as `task show-many --pin` takes it.
fn pinned(pin: &str) -> Result<(GlobalId, String), Failure> {
    let Some((id, version)) = pin
        .split_once('=')
        .filter(|(_, version)| !version.is_empty())
    else {
        return Err(Failure::decided(
            "invalid-pin",
            format!(
                "--pin {pin:?} is not `<ID>=<VERSION>`\n\
                 next: give the task's qualified id, `=`, and the version a read of it reported."
            ),
        ));
    };
    Ok((qualified(id)?, version.to_owned()))
}

fn engine(loaded: &Loaded) -> Engine {
    let engine = Engine::build_with_clock(
        &loaded.config,
        &loaded.secrets,
        CLOCK.get_or_init(system_clock),
    )
    .with_term_scope(TERM_SCOPE.get().cloned().flatten())
    .with_replacements(REPLACEMENTS.get().cloned().unwrap_or_default())
    .with_sanitize_dry_run(SANITIZE_DRY_RUN.get().copied().unwrap_or(false));
    SANITIZATION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(engine.sanitization_log());
    engine
}

/// A `--source` this command was given, as a configured source's name — or `None`, having
/// said why on standard error, when it names none: a usage error, refused before any source
/// is built or asked.
fn usable_source(name: &str, loaded: &Loaded) -> Option<SourceName> {
    let configured: Vec<String> = loaded
        .config
        .sources()
        .keys()
        .map(ToString::to_string)
        .collect();
    match SourceName::new(name.to_owned()) {
        Ok(source) if configured.iter().any(|held| held == source.as_str()) => Some(source),
        _ => {
            let _ = writeln!(
                io::stderr(),
                "onetaskgraph: --source {name}: no source named {name:?} is configured\n\
                 next: name one of the configured sources ({}) — `onetaskgraph sources list` \
                 reports them.",
                configured.join(", ")
            );
            None
        }
    }
}

/// The term scope `command` names, when it is a writing verb that takes one.
fn term_scope(command: &Command) -> Option<Vec<String>> {
    let named = match command {
        Command::Task { command } => match command {
            TaskCommand::Copy(args) => &args.copy.term_scope,
            TaskCommand::Status {
                command: StatusCommand::Set(args),
            } => &args.term_scope,
            TaskCommand::Status {
                command: StatusCommand::Reconcile(args),
            } => &args.term_scope,
            TaskCommand::Status {
                command: StatusCommand::Complete(args),
            } => &args.term_scope,
            TaskCommand::Priority {
                command: PriorityCommand::Set(args),
            } => &args.term_scope,
            TaskCommand::Content {
                command: ContentCommand::Set(args),
            } => &args.term_scope,
            TaskCommand::Assignee {
                command: AssigneeCommand::Set(args),
            } => &args.term_scope,
            TaskCommand::Metadata {
                command: MetadataCommand::Set(args),
            } => &args.term_scope,
            TaskCommand::Update(args) => &args.term_scope,
            TaskCommand::UpdateMany(args) => &args.term_scope,
            TaskCommand::Comment {
                command: CommentCommand::AddMany(args),
            } => &args.term_scope,
            TaskCommand::Attest(args) => &args.term_scope,
            TaskCommand::Create(args) => &args.item.term_scope,
            TaskCommand::Render(args) => &args.render.term_scope,
            TaskCommand::Comment {
                command: CommentCommand::Add(args),
            } => &args.term_scope,
            TaskCommand::Comment {
                command: CommentCommand::Edit(args),
            } => &args.term_scope,
            _ => return None,
        },
        Command::Project { command } => match command {
            ProjectCommand::Copy(args) => &args.copy.term_scope,
            ProjectCommand::Metadata {
                command: MetadataCommand::Set(args),
            } => &args.term_scope,
            ProjectCommand::Status {
                command: ProjectStatusCommand::Set(args),
            } => &args.term_scope,
            ProjectCommand::Create(args) => &args.term_scope,
            ProjectCommand::Attest(args) => &args.term_scope,
            ProjectCommand::Render(args) => &args.term_scope,
            _ => return None,
        },
        Command::Document { command } => match command {
            DocumentCommand::Copy(args) => &args.copy.term_scope,
            DocumentCommand::Metadata {
                command: MetadataCommand::Set(args),
            } => &args.term_scope,
            DocumentCommand::Create(args) => &args.item.term_scope,
            DocumentCommand::Attest(args) => &args.term_scope,
            DocumentCommand::Approval {
                command: cli::ApprovalCommand::Record(args),
            } => &args.term_scope,
            DocumentCommand::Approval {
                command: cli::ApprovalCommand::Undo(args),
            } => &args.term_scope,
            DocumentCommand::Render(args) => &args.render.term_scope,
            _ => return None,
        },
        _ => return None,
    };
    named.scope()
}

/// Write one page, report the sources that could not contribute, and say what the run
/// amounts to.
///
/// The failures go to standard error rather than into the rendered rows, so a text
/// answer piped into another program stays rows and nothing else while the person
/// running it still learns that a source was missing.
fn respond<T: Serialize>(
    out: &mut impl Write,
    loaded: &Loaded,
    response: QueryResponse<T>,
    text: impl FnOnce(&[T]) -> String,
    paging: &PageArgs,
    what: &str,
) -> Result<u8, Failure> {
    let rendered = match loaded.config.output() {
        OutputFormat::Text => {
            let mut rendered = text(&response.items);
            if paging.explain {
                rendered.push('\n');
                rendered.push_str(&render::plan(&response.plan));
            }
            // Without this a caller reading a terminal has no way to reach page two: the
            // token is the engine's own encoding and there is nothing else to type.
            if let Some(next) = &response.next {
                rendered.push_str(&format!("\nnext page: --page {next}\n"));
            }
            rendered
        }
        // The plan and the failures are fields of the response itself here, so
        // `--explain` adds nothing a machine reader did not already have.
        OutputFormat::Json => json(&response, what)?,
    };
    emit(out, rendered.trim_end(), what)?;
    unanswered(&response.unanswered);
    Ok(report(&response.errors, paging.allow_partial))
}

/// Name each source declared private that could not be asked what it records, on standard
/// error, as a notice: the answer above is whole for the item it was asked about.
fn unanswered(unasked: &[onetaskgraph_core::Unanswered]) {
    if unasked.is_empty() {
        return;
    }
    for entry in unasked {
        match entry {
            onetaskgraph_core::Unanswered::Source(failure) => eprintln!(
                "onetaskgraph: note: private source {} was not asked what it records: {}",
                failure.source, failure.error
            ),
            onetaskgraph_core::Unanswered::Designator(unresolved) => eprintln!(
                "onetaskgraph: note: a dependency recorded under designator {} was not read: {}",
                unresolved.designator,
                unresolved.reason.as_str()
            ),
        }
    }
    eprintln!(
        "onetaskgraph: note: the answer above leaves out only what the source(s) named above \
         record of it. To include it, give those sources their credential — `onetaskgraph \
         sources list` reports each one's state; to treat their absence as a failure, re-run \
         with --complete."
    );
}

/// Write one item, or say plainly that there is no such item.
fn show<T: Serialize>(
    out: &mut impl Write,
    loaded: &Loaded,
    response: QueryResponse<T>,
    text: impl FnOnce(&T) -> String,
    args: &ShowArgs,
    what: &str,
) -> Result<u8, Failure> {
    show_rendered(out, loaded, &response, &response, text, args, what)
}

/// [`show`], where the machine rendering is a document that carries the response rather than
/// the response itself — `task show`, whose document carries the task's comments beside it.
fn show_rendered<T>(
    out: &mut impl Write,
    loaded: &Loaded,
    response: &QueryResponse<T>,
    machine: &impl Serialize,
    text: impl FnOnce(&T) -> String,
    args: &ShowArgs,
    what: &str,
) -> Result<u8, Failure> {
    match (response.items.first(), response.errors.is_empty()) {
        (None, true) => Err(Failure::decided(
            "no-such-item",
            format!(
                "no {what} with that id\n\
                 next: check the id, or list what is there — `onetaskgraph {what} list` \
                 reports every {what} the configured sources hold."
            ),
        )),
        _ => {
            let rendered = match loaded.config.output() {
                OutputFormat::Text => {
                    let mut rendered = response.items.first().map(text).unwrap_or_default();
                    if args.explain {
                        rendered.push('\n');
                        rendered.push_str(&render::plan(&response.plan));
                    }
                    rendered
                }
                OutputFormat::Json => json(machine, what)?,
            };
            emit(out, rendered.trim_end(), what)?;
            Ok(report(&response.errors, args.allow_partial))
        }
    }
}

/// Where an item with `repositories`, written to the source named `source`, would land.
fn source_route(
    loaded: &Loaded,
    source: &str,
    classification: onetaskgraph_plugin_api::Classification,
    repositories: &[onetaskgraph_plugin_api::Repository],
) -> Result<onetaskgraph_core::config::SourceRoute, Failure> {
    let unknown = || {
        Failure::from(&onetaskgraph_core::EngineError::UnknownSource {
            name: source.to_owned(),
            configured: loaded
                .config
                .sources()
                .keys()
                .map(SourceName::as_str)
                .collect::<Vec<_>>()
                .join(", "),
        })
    };
    let name = SourceName::try_from(source.to_owned()).map_err(|_| unknown())?;
    if loaded.config.incomplete().contains(&name) {
        return Err(incomplete(&name));
    }
    if !loaded.config.sources().contains_key(&name) {
        return Err(unknown());
    }
    let routes = loaded.config.routes();
    Ok(onetaskgraph_core::config::SourceRoute {
        placement: routes.place_classified(&name, classification, repositories),
        reachable: routes.reachable(&name),
        source: name,
    })
}

/// The refusal of a command naming `name`, which some layer refines and none gives a plugin.
fn incomplete(name: &SourceName) -> Failure {
    Failure::from(&onetaskgraph_core::EngineError::IncompleteSource { name: name.clone() })
}

/// The configured `github-projects` source a guarded board setup verb names, and its
/// configuration, refused with `verb` as the failure's kind when there is no such source or it
/// is not a `github-projects` one.
fn github_projects_source(
    loaded: &Loaded,
    source: &str,
    verb: &str,
) -> Result<(SourceName, GitHubProjectsConfig), Failure> {
    // llmlint: ignore-block[changed_behavior_has_e2e] The status-options and fields journeys
    // drive this boundary through unknown and wrong-plugin sources. Invalid source tokens and
    // malformed plugin configuration are the shared configuration boundary's existing
    // validation, while construction errors are exercised by this plugin's configuration tests
    // rather than duplicated for each CLI verb.
    let name = SourceName::try_from(source.to_owned())
        .map_err(|message| Failure::decided("invalid-source", message.to_string()))?;
    if loaded.config.incomplete().contains(&name) {
        return Err(incomplete(&name));
    }
    let configured =
        loaded.config.sources().get(&name).ok_or_else(|| {
            Failure::decided(verb, format!("no configured source is named {name}"))
        })?;
    if configured.plugin() != onetaskgraph_core::PluginKind::GithubProjects {
        // `fields` reads a Linear source too, which `linear_source` took before this.
        let available = if verb == "fields" {
            "github-projects and linear sources"
        } else {
            "github-projects sources"
        };
        return Err(Failure::decided(
            verb,
            format!(
                "source {name} uses plugin {}, not github-projects; {verb} is only available for {available}",
                configured.plugin()
            ),
        ));
    }
    let config: GitHubProjectsConfig = serde_json::from_value(configured.config().clone())
        .map_err(|error| Failure::decided(verb, format!("source {name}: {error}")))?;
    // llmlint: ignore-end[changed_behavior_has_e2e]
    Ok((name, config))
}

/// The configured `linear` source `source` names, with its configuration, or `None` when it
/// names a source of another plugin — which `github_projects_source` then answers for.
fn linear_source(
    loaded: &Loaded,
    source: &str,
) -> Result<Option<(SourceName, onetaskgraph_linear::LinearConfig)>, Failure> {
    let Ok(name) = SourceName::try_from(source.to_owned()) else {
        return Ok(None);
    };
    let Some(configured) = loaded.config.sources().get(&name) else {
        return Ok(None);
    };
    if configured.plugin() != onetaskgraph_core::PluginKind::Linear {
        return Ok(None);
    }
    let config = serde_json::from_value(configured.config().clone())
        .map_err(|error| Failure::decided("fields", format!("source {name}: {error}")))?;
    Ok(Some((name, config)))
}

/// Whether a guarded board setup verb plans or applies, from its `--apply` flag.
fn setup_mode(apply: bool) -> SetupMode {
    if apply {
        SetupMode::Apply
    } else {
        SetupMode::Plan
    }
}

/// Drive one comment verb and write what it answered.
///
/// Each is one call to one source, so there is no partial answer to report: a refusal is
/// the command failing, with the engine's own problem and next action.
async fn comment(
    out: &mut impl Write,
    loaded: &Loaded,
    command: &CommentCommand,
) -> Result<u8, Failure> {
    let rendered = match command {
        CommentCommand::AddMany(args) => return batch::add_many(out, loaded, args).await,
        CommentCommand::Add(args) => {
            // The body is read and refused before anything is built or read, so an empty
            // one never reaches a source.
            let comment = NewComment {
                body: body(args.body_file.as_deref())?,
                author: args.author.clone(),
            };
            let task = qualified(&args.id)?;
            let engine = expecting(loaded, &task, &args.expect)?;
            let added = held(
                &engine,
                &task,
                &args.held,
                engine.add_comment(&task, &comment),
            )
            .await
            .map_err(|error| write_failed(&engine, &error))?;
            let mut added = written_comment(&engine, &task, added);
            added.item = Some(task.clone());
            rendering(loaded, &added, render::comment_written, "the comment")?
        }
        CommentCommand::List(args) => {
            let task = qualified(&args.id)?;
            let listed = engine(loaded)
                .comments_pinned(&task, args.pin.as_deref())
                .await
                .map_err(|error| Failure::from(&error))?;
            rendering(loaded, &listed, render::comments, "the comments")?
        }
        CommentCommand::Edit(args) => {
            let body = body(args.body_file.as_deref())?;
            let task = qualified(&args.id)?;
            let engine = expecting(loaded, &task, &args.expect)?;
            let edited = held(
                &engine,
                &task,
                &args.held,
                engine.edit_comment(&task, &args.comment_id, &body),
            )
            .await
            .map_err(|error| write_failed(&engine, &error))?;
            let edited = written_comment(&engine, &task, edited);
            rendering(loaded, &edited, render::comment_written, "the comment")?
        }
        CommentCommand::Delete(args) => {
            let task = qualified(&args.id)?;
            let engine = expecting(loaded, &task, &args.expect)?;
            let deleted = engine
                .delete_comment(&task, &args.comment_id)
                .await
                .map_err(|error| write_failed(&engine, &error))?;
            rendering(loaded, &deleted, render::deleted, "the deletion")?
        }
    };
    emit(out, rendered.trim_end(), "the comment")?;
    Ok(EXIT_OK)
}

/// A comment a verb wrote, with what an expected write of it came to.
fn written_comment(
    engine: &Engine,
    task: &GlobalId,
    comment: onetaskgraph_plugin_api::Comment,
) -> CommentWritten {
    let (result, fallback, spent) = match engine.take_expected(task) {
        Some(expected) => (expected.result, expected.fallback, expected.spent),
        None => (None, None, None),
    };
    CommentWritten {
        comment,
        item: None,
        result,
        fallback,
        spent,
    }
}

/// One answer, in the format the configuration asks for.
fn rendering<T: Serialize>(
    loaded: &Loaded,
    value: &T,
    text: impl FnOnce(&T) -> String,
    what: &str,
) -> Result<String, Failure> {
    let format = loaded.config.output();
    let rendered = match format {
        OutputFormat::Text => text(value),
        OutputFormat::Json => json(value, what)?,
    };
    sanitized(rendered, format)
}

/// A comment's body, read byte for byte from `path`, or from standard input without one.
///
/// Never trimmed and never normalised: a trailing newline is part of what was written. Text
/// that is not UTF-8 is refused rather than repaired, because a repaired body is not the one
/// the caller wrote.
fn body(path: Option<&std::path::Path>) -> Result<CommentBody, Failure> {
    let (bytes, from) = match path {
        Some(path) => (
            std::fs::read(path).map_err(|error| {
                Failure::decided(
                    "comment-body",
                    format!(
                        "--body-file {}: could not read it: {error}\n\
                        next: name a readable file, or leave --body-file out and pass the body on \
                        standard input.",
                        path.display()
                    ),
                )
            })?,
            format!("--body-file {}", path.display()),
        ),
        None => {
            let mut bytes = Vec::new();
            io::Read::read_to_end(&mut io::stdin().lock(), &mut bytes).map_err(|error| {
                Failure::decided(
                    "comment-body",
                    format!(
                        "could not read the comment body from standard input: {error}\n\
                        next: pass the body with --body-file PATH instead."
                    ),
                )
            })?;
            (bytes, "standard input".to_owned())
        }
    };
    let text = String::from_utf8(bytes).map_err(|error| {
        Failure::decided(
            "comment-body",
            format!(
                "the comment body on {from} is not UTF-8 text: {error}\n\
                next: save the body as UTF-8 and pass it again."
            ),
        )
    })?;
    CommentBody::new(text).map_err(|_| {
        Failure::decided(
            "comment-body",
            format!(
                "the comment body on {from} is empty, and a comment has to say something\n\
                next: write the comment's text to {from} and run the command again."
            ),
        )
    })
}

/// A task's new content, read byte for byte from `path`.
///
/// Never trimmed and never normalised, for the reason a comment body is not: a trailing
/// newline is part of what was written. Text that is not UTF-8 is refused rather than
/// repaired. An empty file is content like any other — it empties the task's body.
fn content(path: &std::path::Path) -> Result<String, Failure> {
    let bytes = std::fs::read(path).map_err(|error| {
        Failure::decided(
            "content-file",
            format!(
                "--file {}: could not read it: {error}\n\
                 next: name a readable file holding the task's new content.",
                path.display()
            ),
        )
    })?;
    String::from_utf8(bytes).map_err(|error| {
        Failure::decided(
            "content-file",
            format!(
                "the content in --file {} is not UTF-8 text: {error}\n\
                 next: save the content as UTF-8 and pass it again.",
                path.display()
            ),
        )
    })
}

/// What `task copy --if-version` holds: nothing, the one task's counterpart to one version, or
/// each named task's counterpart to its own.
enum CopyHeld {
    None,
    Whole(String),
    Each(std::collections::HashMap<GlobalId, String>),
}

/// Read every `--if-version` against the ids a copy names: `<ID>=<VERSION>` for one of those
/// ids, or one bare version beside exactly one id, refused before anything is read otherwise.
fn copy_versions(request: &CopyRequest, given: &[String]) -> Result<CopyHeld, Failure> {
    if given.is_empty() {
        return Ok(CopyHeld::None);
    }
    let ids = request.items.as_slice();
    let mut each = std::collections::HashMap::new();
    for value in given {
        let parsed = value
            .split_once('=')
            .and_then(|(id, version)| Some((id.parse::<GlobalId>().ok()?, version.to_owned())));
        let named = parsed.clone().filter(|(id, _)| ids.contains(id));
        match named {
            Some((id, version)) => {
                each.insert(id, version);
            }
            // A qualified id before the `=` names a task, and it is not one this copy copies.
            None if let Some((id, _)) = parsed => {
                return Err(Failure::decided(
                    "if-version-one-task",
                    format!(
                        "--if-version {value}: {id} is not one of the ids this copy is given\n\
                         next: name one of them before the `=`, or give a bare version beside \
                         exactly one id."
                    ),
                ));
            }
            None if given.len() == 1 && ids.len() == 1 && request.items.query().is_none() => {
                return Ok(CopyHeld::Whole(value.clone()));
            }
            None => {
                return Err(Failure::decided(
                    "if-version-one-task",
                    format!(
                        "--if-version {value}: it names none of the ids this copy is given\n\
                         next: give it as <ID>=<VERSION> for one of the ids copied, once per \
                         id, or as a bare version beside exactly one id."
                    ),
                ));
            }
        }
    }
    Ok(CopyHeld::Each(each))
}

/// Drive the engine's own copy API and write what it did.
///
/// The command line has no copy path of its own: this builds the one public request type
/// and calls the one public method, so a copy typed at a shell and a copy a Rust caller
/// makes cannot answer differently.
async fn copy(
    out: &mut impl Write,
    loaded: &Loaded,
    request: &CopyRequest,
    held: Option<&str>,
) -> Result<u8, Failure> {
    let engine = engine(loaded);
    let report = match held {
        Some(version) => engine.copy_held(request, version).await,
        None => engine.copy(request).await,
    }
    .map_err(|error| write_failed(&engine, &error))?;
    report_copy(out, loaded, &engine, &report)
}

/// [`copy`], writing what `writes` asks beyond what the copy carries — `project copy
/// --update-fields` and `--metadata`.
async fn copy_writing(
    out: &mut impl Write,
    loaded: &Loaded,
    request: &CopyRequest,
    writes: &onetaskgraph_core::CopyWrites,
) -> Result<u8, Failure> {
    let engine = engine(loaded);
    let report = engine
        .copy_with(request, writes)
        .await
        .map_err(|error| write_failed(&engine, &error))?;
    report_copy(out, loaded, &engine, &report)
}

/// Write one copy's report and answer its exit code.
fn report_copy(
    out: &mut impl Write,
    loaded: &Loaded,
    engine: &Engine,
    report: &CopyReport,
) -> Result<u8, Failure> {
    // Each dependency the copy left out because it names something private, said where a
    // person reads it and kept out of the machine output, which is unchanged by it.
    for line in engine.take_withheld_edges() {
        eprintln!("onetaskgraph: {line}");
    }
    let rendered = match loaded.config.output() {
        OutputFormat::Text => render::copied(report),
        OutputFormat::Json => json(report, "the copy")?,
    };
    let rendered = sanitized(rendered, loaded.config.output())?;
    emit(out, rendered.trim_end(), "the copy")?;
    Ok(delivery_exit(&report.delivered).max(failed_exit(report)))
}

/// Say where a copy of each task named would land, through the engine's own locate — which
/// places and looks up through the copy's own path — and write nothing.
///
/// `--target-native` and `--no-counterpart` are two answers to how a counterpart is looked
/// for, so the two together are refused here, before the engine is built and anything read.
async fn locate(
    out: &mut impl Write,
    loaded: &Loaded,
    args: &crate::cli::TaskLocateArgs,
) -> Result<u8, Failure> {
    let lookup = match (&args.target_native, args.no_counterpart) {
        (Some(_), true) => {
            return Err(Failure::decided(
                "target-native-with",
                "--target-native cannot be given with --no-counterpart: --target-native names \
                 the counterpart, and --no-counterpart looks for none\n\
                 next: drop --no-counterpart to locate the item you named, or drop \
                 --target-native to look no counterpart up."
                    .to_owned(),
            ));
        }
        (Some(native), false) => LocateLookup::TargetNative(NativeId::from(native.as_str())),
        (None, true) => LocateLookup::NoCounterpart,
        (None, false) => LocateLookup::Counterpart,
    };
    let items = args
        .ids
        .iter()
        .map(|id| qualified(id))
        .collect::<Result<Vec<_>, _>>()?;
    let destination = SourceName::new(args.to.clone()).map_err(|error| {
        Failure::decided(
            "invalid-source-name",
            format!(
                "--to {}: {error}\n\
                 next: name a configured source — `onetaskgraph sources list` reports them.",
                args.to
            ),
        )
    })?;
    let engine = engine(loaded);
    let report = engine
        .locate(&LocateRequest {
            items,
            destination,
            lookup,
        })
        .await
        .map_err(|error| write_failed(&engine, &error))?;
    let rendered = rendering(loaded, &report, render::locate, "the location")?;
    emit(out, rendered.trim_end(), "the location")?;
    Ok(EXIT_OK)
}

/// Project one human task from the request at `input`, refused before any source is
/// started when the request is not exactly a v1 `HumanTaskProjection`.
async fn project_human(
    out: &mut impl Write,
    loaded: &Loaded,
    input: &std::path::Path,
) -> Result<u8, Failure> {
    let (bytes, from) = if input.as_os_str() == "-" {
        let mut bytes = Vec::new();
        io::Read::read_to_end(&mut io::stdin().lock(), &mut bytes).map_err(|error| {
            Failure::decided(
                "projection-input",
                format!(
                    "could not read the projection request from standard input: {error}\n\
                     next: pass it with --input FILE instead."
                ),
            )
        })?;
        (bytes, "standard input".to_owned())
    } else {
        let bytes = std::fs::read(input).map_err(|error| {
            Failure::decided(
                "projection-input",
                format!(
                    "--input {}: could not read it: {error}\n\
                     next: name a readable file holding the request.",
                    input.display()
                ),
            )
        })?;
        (bytes, format!("--input {}", input.display()))
    };
    let request: onetaskgraph_core::task_projection::HumanTaskProjection =
        serde_json::from_slice(&bytes).map_err(|error| {
            Failure::decided(
                "projection-input",
                format!(
                    "{from} is not a v1 HumanTaskProjection request: {error}\n\
                     next: send exactly the fields `onetaskgraph schema` publishes for \
                     HumanTaskProjection; questions are not projected."
                ),
            )
        })?;
    let host = current_host().ok_or_else(|| {
        Failure::decided(
            "projection-host",
            "this host's name could not be read\n\
             next: set ONETASKGRAPH_HOST to the host a source's task_projection names."
                .to_owned(),
        )
    })?;
    // A host no source names is refused here, from the configuration alone, before any
    // source is started: the comparison is the configured spelling against this one, so it
    // answers alike whatever the platform's own host-name conventions are.
    if !loaded.config.sources().values().any(|source| {
        source
            .task_projection()
            .is_some_and(|projection| projection.host.as_str() == host)
    }) {
        return Err(Failure::decided(
            "projection-host",
            format!(
                "host {host:?} is not the host any source's task_projection names\n\
                 next: run this on the host sources.<name>.task_projection.host names, or set \
                 ONETASKGRAPH_HOST to it."
            ),
        ));
    }
    let engine = engine(loaded);
    let projected = engine
        .project_human(&request, &host)
        .await
        .map_err(|error| write_failed(&engine, &error))?;
    let rendered = rendering(
        loaded,
        &projected,
        |projected| format!("{} {}", projected.task(), projected.url()),
        "the projection",
    )?;
    emit(out, rendered.trim_end(), "the projection")?;
    Ok(EXIT_OK)
}

/// The host this process runs on: `ONETASKGRAPH_HOST`, else what the `hostname` command — the
/// one spelling every platform this ships for answers alike — prints, trimmed.
fn current_host() -> Option<String> {
    if let Some(host) = std::env::var(onetaskgraph_core::config::HOST_VARIABLE)
        .ok()
        .filter(|host| !host.is_empty())
    {
        return Some(host);
    }
    std::process::Command::new("hostname")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|host| host.trim().to_owned())
        .filter(|host| !host.is_empty())
}

/// Name every item a copy left unwritten, and say what the exit code will mean: `4`, the
/// code a copy that landed and could not finish everything exits with, when there is one.
fn failed_exit(report: &CopyReport) -> u8 {
    let mut failed = false;
    for outcome in &report.items {
        if let CopyAction::Failed { error } = &outcome.action {
            failed = true;
            eprintln!(
                "onetaskgraph: {} was not copied: {}",
                outcome.source,
                error.message()
            );
        }
        if let CopyAction::Oversize { size, limit } = &outcome.action {
            failed = true;
            eprintln!(
                "onetaskgraph: {} would not be copied: its body of {size} characters is larger \
                 than the {limit} its destination holds",
                outcome.source,
            );
        }
    }
    if failed { EXIT_PARTIAL } else { EXIT_OK }
}

/// Set one metadata key of one record.
///
/// The id, the key and the value are each refused, with the next action, before the engine is
/// built — so a mistake in any of them reaches no source, a spawned plugin included.
async fn metadata_set(
    out: &mut impl Write,
    loaded: &Loaded,
    record: MetadataRecord,
    args: &MetadataSetArgs,
) -> Result<u8, Failure> {
    let id = qualified(&args.id)?;
    let key = metadata_key(&args.key)?;
    let value = metadata_value(&args.value)?;
    if args.held.if_version.is_some() && record != MetadataRecord::Task {
        return Err(Failure::decided(
            "if-version-one-task",
            "--if-version holds a write to a task's version; a project's or a document's metadata \
             is written without it\n\
             next: leave --if-version out, and hold a document's write with --expect"
                .to_owned(),
        ));
    }
    if args.expect.expect.is_some() && record == MetadataRecord::Project {
        return Err(Failure::decided(
            "expect-one-task",
            "--expect names the version of a task or a document, and a project's metadata is \
             written without one\n\
             next: leave --expect out"
                .to_owned(),
        ));
    }
    // A document's `--expect` is held by a read of the document before the write, so it needs no
    // cache; a task's takes what its write needs from the cache instead.
    let engine = if record == MetadataRecord::Document {
        engine(loaded)
    } else {
        expecting(loaded, &id, &args.expect)?
    };
    let set = match (record, &args.expect.expect) {
        (MetadataRecord::Task, _) => {
            held(
                &engine,
                &id,
                &args.held,
                engine.set_task_metadata(&id, &key, &value),
            )
            .await
        }
        (MetadataRecord::Project, _) => engine.set_project_metadata(&id, &key, &value).await,
        (MetadataRecord::Document, None) => engine.set_document_metadata(&id, &key, &value).await,
        (MetadataRecord::Document, Some(version)) => {
            engine
                .set_document_metadata_at(&id, &key, &value, version)
                .await
        }
    }
    .map_err(|error| write_failed(&engine, &error))?;
    let rendered = rendering(loaded, &set, render::metadata_set, "the metadata key")?;
    emit(out, rendered.trim_end(), "the metadata key")?;
    Ok(EXIT_OK)
}

/// A `metadata set` key, refused by name when it is not a caller's own dotted key.
fn metadata_key(key: &str) -> Result<MetadataKey, Failure> {
    MetadataKey::new(key).map_err(|message| Failure::decided("invalid-metadata-key", message))
}

/// A `metadata set` value, parsed strictly as one JSON value.
fn metadata_value(value: &str) -> Result<serde_json::Value, Failure> {
    serde_json::from_str(value).map_err(|error| {
        Failure::decided(
            "invalid-metadata-value",
            format!(
                "the value {value:?} is not JSON: {error}\n\
                 next: pass exactly one JSON value — quote a string as '\"text\"', and write \
                 true, false, null, a number, an array or an object as JSON spells them."
            ),
        )
    })
}

/// Name every delivered task a write could not keep in step, and say what the exit code will
/// mean.
///
/// The write itself landed, which is why this is [`EXIT_PARTIAL`] rather than a failure: the
/// answer on standard output is the whole of what happened, and standard error says which
/// part of what follows from it did not.
fn delivery_exit(delivered: &[Delivered]) -> u8 {
    let mut failed = false;
    for entry in delivered {
        if let DeliveryOutcome::Failed { failure, .. } = &entry.outcome {
            failed = true;
            eprintln!(
                "onetaskgraph: task {} could not be kept in step with {}: {}",
                entry.ticket,
                entry.deliverer,
                failure.message()
            );
        }
    }
    if !failed {
        return EXIT_OK;
    }
    eprintln!(
        "onetaskgraph: next: the write itself landed; fix what each task above names, then run \
         the same command again — every write of the task re-evaluates what it delivers."
    );
    EXIT_PARTIAL
}

/// The items a copy names by id, refused when it names none.
fn named<'a>(ids: impl Iterator<Item = &'a str>) -> Result<CopyItems, Failure> {
    let items = ids.map(qualified).collect::<Result<Vec<_>, _>>()?;
    CopyItems::new(items).ok_or_else(|| {
        Failure::decided(
            "no-id",
            "no id to copy\n\
             next: name at least one qualified id — `onetaskgraph task list` reports them — or, \
             for `task copy`, the narrowing `task list` takes: --source, --commented-since, \
             --metadata.",
        )
    })
}

/// One copy, as a verb that takes one reads it.
fn copy_request(
    items: CopyItems,
    scope: CopyScope,
    args: &CopyArgs,
) -> Result<CopyRequest, Failure> {
    Ok(CopyRequest {
        items,
        scope,
        destination: SourceName::new(args.to.clone()).map_err(|error| {
            Failure::decided(
                "invalid-source-name",
                format!(
                    "--to {}: {error}\n\
                     next: name a configured source — `onetaskgraph sources list` reports \
                     them.",
                    args.to
                ),
            )
        })?,
        target_task: None,
        into: None,
        match_by: args.match_by.as_deref().map(MatchBy::parse),
        recreate: args.recreate,
        // Only `task copy` takes `--create`; it sets this on the request it builds.
        create: false,
        dry_run: args.dry_run,
        // Only `task copy` and `project copy` take `--comments`; each sets this on the
        // request it builds.
        comments: false,
        no_link: args.no_link,
        expect: None,
        status_policy: onetaskgraph_core::StatusPolicy::Source,
        statuses: Vec::new(),
        conditions: Default::default(),
    })
}

/// Name every source that could not answer, and say what the exit code will mean.
fn report(errors: &[SourceFailure], allow_partial: bool) -> u8 {
    if errors.is_empty() {
        return EXIT_OK;
    }
    for failure in errors {
        eprintln!(
            "onetaskgraph: source {} could not answer: {}",
            failure.source, failure.error
        );
    }
    if allow_partial {
        eprintln!(
            "onetaskgraph: the answer above is partial, and --allow-partial says that is \
             acceptable."
        );
        return EXIT_OK;
    }
    eprintln!(
        "onetaskgraph: next: fix the source(s) named above — `onetaskgraph sources list` \
         reports each one's state — or re-run with --allow-partial to accept an answer \
         without them."
    );
    EXIT_PARTIAL
}

/// The exit status of `task show-many`: success when every detail read cleanly, and the
/// partial answer's status — each failure named on standard error — when any carries an
/// error. There is no `--allow-partial` to accept one, because the status is the one place a
/// caller reads, without parsing the details, whether every id was read.
fn details_exit(ids: &[GlobalId], details: &onetaskgraph_core::TaskDetails) -> u8 {
    let mut failed = false;
    for (id, detail) in ids.iter().zip(&details.details) {
        for failure in &detail.response.errors {
            failed = true;
            eprintln!(
                "onetaskgraph: {id}: source {} could not answer: {}",
                failure.source, failure.error
            );
        }
    }
    if !failed {
        return EXIT_OK;
    }
    eprintln!(
        "onetaskgraph: next: each id above carries its failure in its own detail's `errors`; \
         fix what it names and show that id again — the details of every other id are whole."
    );
    EXIT_PARTIAL
}

/// The sources a request addresses, checked against the pattern a name must match.
fn selection(args: &SelectionArgs) -> Result<Vec<SourceName>, Failure> {
    args.source
        .iter()
        .map(|name| {
            SourceName::new(name.clone()).map_err(|error| {
                Failure::decided(
                    "invalid-source-name",
                    format!(
                        "--source {name}: {error}\n\
                         next: name a configured source — `onetaskgraph sources list` \
                         reports them."
                    ),
                )
            })
        })
        .collect()
}

/// The filters a list verb was given.
fn filters(args: &FilterArgs) -> Result<Filters, Failure> {
    Ok(Filters {
        text: args.search.as_ref().map(|terms| TextQuery {
            terms: terms.clone(),
            fields: args.fields.fields(),
        }),
        labels: LabelFilter {
            // Repeating `--label` narrows rather than widens: a second one is a second
            // requirement, which is what a repeated filter flag means everywhere else.
            all_of: args.label.clone(),
            none_of: args.not_label.clone(),
            any_of: Vec::new(),
        },
        statuses: args.status.iter().map(|status| status.category()).collect(),
    })
}

/// The status categories a task list keeps once `--not-status` has dropped its own: every
/// category `--status` named, or every category there is when it named none, less those.
///
/// Sent to the source as the categories it keeps, so a source applying `--status` natively
/// applies this too, and paging is the source's as it always was. A pair leaving no category
/// at all can match no task, and is refused naming both flags rather than read as no filter.
fn without_statuses(
    statuses: Vec<StatusCategory>,
    not_status: &[StatusArg],
) -> Result<Vec<StatusCategory>, Failure> {
    if not_status.is_empty() {
        return Ok(statuses);
    }
    let dropped: Vec<StatusCategory> = not_status.iter().map(|status| status.category()).collect();
    let base = if statuses.is_empty() {
        StatusArg::value_variants()
            .iter()
            .map(|status| status.category())
            .collect()
    } else {
        statuses
    };
    let kept: Vec<StatusCategory> = base
        .into_iter()
        .filter(|category| !dropped.contains(category))
        .collect();
    if kept.is_empty() {
        return Err(Failure::decided(
            "no-status-left",
            "--status and --not-status leave no status category to keep, so no task could \
             match\nnext: drop a --not-status naming a category --status names."
                .to_owned(),
        ));
    }
    Ok(kept)
}

/// The filters a document list was given.
///
/// No statuses: a document has no status, so there is nothing here for one to compare
/// against and no flag that could set one.
fn document_filters(args: &DocumentFilterArgs) -> DocumentFilters {
    DocumentFilters {
        text: args.search.as_ref().map(|terms| TextQuery {
            terms: terms.clone(),
            fields: args.fields.fields(),
        }),
        labels: LabelFilter {
            // Repeating `--label` narrows rather than widens, exactly as it does for tasks.
            all_of: args.label.clone(),
            none_of: args.not_label.clone(),
            any_of: Vec::new(),
        },
    }
}

/// Which project a `task list` was narrowed to.
///
/// A qualified id names one project of one source and narrows the query to it; anything
/// else is a native id every selected source is asked about. Which of the two a string is
/// depends on whether its prefix names a **configured source**, which is why this needs
/// the engine: `urn:project:1` is a native id full of colons on a host with no source
/// called `urn`, and only a host that has one reads it as qualified.
fn selector(engine: &Engine, project: Option<&str>, orphans: bool) -> ProjectSelector {
    if orphans {
        return ProjectSelector::Orphans;
    }
    let Some(project) = project else {
        return ProjectSelector::Any;
    };
    match GlobalId::from_str(project) {
        Ok(id) if engine.has(&id.source) => ProjectSelector::Qualified(id),
        Ok(_) | Err(_) => ProjectSelector::Native(NativeId::from(project)),
    }
}

/// One qualified id, as a verb that takes one reads it.
fn qualified(id: &str) -> Result<GlobalId, Failure> {
    GlobalId::from_str(id).map_err(|error| {
        Failure::decided(
            "invalid-id",
            format!(
                "{error}\n\
                 next: qualify the id with the source it belongs to — `onetaskgraph sources \
                 list` reports the configured names."
            ),
        )
    })
}

/// Which page a verb was asked for.
fn paging(loaded: &Loaded, args: &PageArgs) -> Result<Paging, Failure> {
    let limit = args.limit.unwrap_or_else(|| loaded.config.page_size());
    let token = args
        .page
        .as_ref()
        .map(|raw| {
            PageToken::parse(raw.clone()).map_err(|error| {
                Failure::decided(
                    "page-token",
                    format!(
                        "--page: {error}\n\
                         next: pass a token exactly as a previous page reported it, or drop \
                         --page to start the walk again."
                    ),
                )
            })
        })
        .transpose()?;
    Ok(Paging { limit, token })
}

/// One dependency walk, as a verb that takes one reads it.
fn dependency_request(
    loaded: &Loaded,
    args: &DependencyArgs,
) -> Result<DependencyRequest, Failure> {
    Ok(DependencyRequest {
        id: qualified(&args.id)?,
        direction: args.direction.direction(),
        completeness: Completeness::NamingUnasked,
        paging: paging(loaded, &args.paging)?,
    })
}

/// `task assets`: every image asset the task holds, written into `--output-dir` under its
/// name, and the names written printed — one a line, or under `--json` as one list.
async fn task_assets(
    out: &mut impl Write,
    loaded: &Loaded,
    args: &TaskAssetsArgs,
) -> Result<u8, Failure> {
    let id = qualified(&args.id)?;
    let held = engine(loaded)
        .task_assets(&id)
        .await
        .map_err(|error| Failure::from(&error))?;
    let unwritten = |path: &std::path::Path, error: io::Error| {
        Failure::decided(
            "write",
            format!(
                "could not write {}: {error}\n\
                 next: name an --output-dir this command can create and write into, then run it \
                 again.",
                path.display()
            ),
        )
    };
    std::fs::create_dir_all(&args.output_dir)
        .map_err(|error| unwritten(&args.output_dir, error))?;
    for asset in &held {
        let path = args.output_dir.join(asset.name.as_str());
        std::fs::write(&path, &asset.bytes).map_err(|error| unwritten(&path, error))?;
    }
    let names = TaskAssetNames(held.into_iter().map(|asset| asset.name).collect());
    match loaded.config.output() {
        OutputFormat::Json => emit(out, &json(&names, "the asset names")?, "the asset names")?,
        OutputFormat::Text if names.0.is_empty() => {}
        OutputFormat::Text => {
            let lines: Vec<&str> = names.0.iter().map(AssetName::as_str).collect();
            emit(out, &lines.join("\n"), "the asset names")?;
        }
    }
    Ok(EXIT_OK)
}

/// One value as pretty-printed JSON.
fn json(value: &impl Serialize, what: &str) -> Result<String, Failure> {
    serde_json::to_string_pretty(value)
        .map_err(|error| Failure::decided("render", format!("could not render {what}: {error}")))
}

fn json_value(value: impl Serialize, what: &str) -> Result<serde_json::Value, Failure> {
    serde_json::to_value(value)
        .map_err(|error| Failure::decided("render", format!("could not render {what}: {error}")))
}

/// The schema bundle as pretty-printed JSON.
fn schema_bundle() -> Result<String, Failure> {
    let mut bundle = onetaskgraph_core::schema_bundle();
    bundle["roots"]["StatusOptionsReport"] = json_value(
        schemars::schema_for!(StatusOptionsReport),
        "the status-options schema",
    )?;
    bundle["roots"]["FieldsReport"] =
        json_value(schemars::schema_for!(FieldsReport), "the fields schema")?;
    // llmlint: ignore-block[code_lands_in_the_domain_that_owns_it] The schema is the Linear plugin's own `StatusNamesReport`, not restated here; what lives here is its registration as the root of what `sources fields` prints for a Linear source, beside the two GitHub Projects reports that verb already registers above. `sources fields` is this binary's verb, the engine crate names no binary output, and a plugin may not depend on the engine (AGENTS.md), so the binary is the one crate that can join a plugin's report to the bundle both SDKs are generated from.
    bundle["roots"]["StatusNamesReport"] = json_value(
        schemars::schema_for!(onetaskgraph_linear::StatusNamesReport),
        "the status names schema",
    )?;
    // llmlint: ignore-end[code_lands_in_the_domain_that_owns_it]
    bundle["commands"] = json_value(public_commands()?, "the command surface")?;
    json(&bundle, "the schema bundle")
}

/// Every public leaf command, derived from the same clap tree that parses invocations.
#[derive(Serialize)]
#[serde(transparent)]
struct PublicCommand(String);

impl PublicCommand {
    fn try_new(path: String) -> Result<Self, Failure> {
        if path.is_empty() || path.split(' ').any(|part| part.is_empty()) {
            return Err(Failure::decided(
                "render",
                format!("invalid public command path {path:?}"),
            ));
        }
        Ok(Self(path))
    }
}

fn public_commands() -> Result<Vec<PublicCommand>, Failure> {
    fn leaves(
        command: &clap::Command,
        prefix: &str,
        commands: &mut Vec<PublicCommand>,
    ) -> Result<(), Failure> {
        let visible: Vec<_> = command
            .get_subcommands()
            .filter(|child| !child.is_hide_set())
            .collect();
        if visible.is_empty() {
            if !prefix.is_empty() {
                commands.push(PublicCommand::try_new(prefix.to_owned())?);
            }
            return Ok(());
        }
        for child in visible {
            let path = if prefix.is_empty() {
                child.get_name().to_owned()
            } else {
                format!("{prefix} {}", child.get_name())
            };
            leaves(child, &path, commands)?;
        }
        Ok(())
    }

    let mut commands = Vec::new();
    leaves(&Cli::command(), "", &mut commands)?;
    Ok(commands)
}

/// The effective configuration, in the format it asks for.
fn effective_config(loaded: &Loaded) -> Result<String, Failure> {
    match loaded.config.output() {
        OutputFormat::Text => Ok(loaded.effective.render_text()),
        OutputFormat::Json => json(&loaded.effective, "the configuration"),
    }
}

/// Load the configuration: documents, then the environment, then these flags.
fn load(flags: &Layer, environment: &Environment) -> Result<Loaded, Failure> {
    let working_directory = std::env::current_dir().map_err(|error| {
        Failure::decided(
            "working-directory",
            format!(
                "could not read the working directory: {error}\n\
                 next: run this from a directory that still exists."
            ),
        )
    })?;
    config::load(&working_directory, environment, flags).map_err(|error| Failure::from(&error))
}

/// Write `rendered` and a newline, reporting a failed write rather than dying at drop.
///
/// The flush is explicit: a user piping into `head` closes the reader early, and a
/// buffered write that fails at drop would exit zero having emitted a truncated
/// document that a generator would then happily consume.
fn emit(out: &mut impl Write, rendered: &str, what: &str) -> Result<(), Failure> {
    let unwritten =
        |error: io::Error| Failure::decided("write", format!("could not write {what}: {error}"));
    writeln!(out, "{rendered}").map_err(unwritten)?;
    out.flush().map_err(unwritten)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The command line's priority vocabulary is the contract's, in its order and spelling.
    ///
    /// `PriorityArg` mirrors `Priority` so clap can derive its parser; its `priority` is a
    /// wildcard-free match, so a variant added here fails to compile until it is mapped, and
    /// this reconciles the two the other way, so a priority the contract gains is one the
    /// command line cannot silently lack.
    #[test]
    fn the_command_lines_priorities_are_the_contracts() {
        use clap::ValueEnum as _;
        use onetaskgraph_plugin_api::Priority;

        let spelled: Vec<(String, Priority)> = crate::cli::PriorityArg::value_variants()
            .iter()
            .map(|arg| {
                (
                    arg.to_possible_value()
                        .expect("every variant is spelled")
                        .get_name()
                        .to_owned(),
                    arg.priority(),
                )
            })
            .collect();
        let contract: Vec<(String, Priority)> = Priority::ALL
            .iter()
            .map(|priority| (priority.as_str().to_owned(), *priority))
            .collect();
        assert_eq!(spelled, contract);
    }

    struct RefusesSerialization;

    impl Serialize for RefusesSerialization {
        fn serialize<S>(&self, _serializer: S) -> Result<S::Ok, S::Error>
        where
            S: serde::Serializer,
        {
            Err(serde::ser::Error::custom("serialization refused"))
        }
    }

    #[test]
    fn a_json_value_reports_a_serialization_failure() {
        let failure =
            json_value(RefusesSerialization, "the test value").expect_err("serialization fails");

        assert_eq!(
            failure.message(),
            "could not render the test value: serialization refused"
        );
    }

    /// Render and write the schema bundle exactly as [`run`] does for that verb.
    ///
    /// The two steps rather than `run` itself, because `run` first loads the
    /// configuration — real documents, the real environment — and these tests are about
    /// the rendering and the write path, not about what happens to be on this machine.
    /// What `run` does with the configuration is proven where it can be proven honestly:
    /// by the journeys in `tests/configuration.rs`, which drive this binary as a
    /// subprocess against a sandboxed host.
    fn write_schema_bundle(out: &mut impl Write) -> Result<(), Failure> {
        emit(out, schema_bundle()?.trim_end(), "the schema bundle")
    }

    include!("../../onetaskgraph-core/tests/support/bundle_digest.rs");

    /// The schema-bundle golden — `PUBLISHED_BUNDLES` and its rows' constants — as the engine's
    /// test holds it.
    const BUNDLE_GOLDEN: &str = include_str!("../../onetaskgraph-core/tests/engine.rs");

    /// The `binary/<root>` entries the golden's row for `version` records, or why it has none.
    ///
    /// Read off the row as the formatter lays it out: `(<version>,`, its
    /// `Published::Whole { .., beside: &<CONST> }`, and that constant's `("binary/…", 0x…)`
    /// lines. A row of another shape answers with the refusal rather than with nothing, so a
    /// golden this cannot read fails here instead of passing.
    fn recorded_binary_roots(version: u32) -> Result<Vec<(String, u64)>, String> {
        let table = BUNDLE_GOLDEN
            .split_once("const PUBLISHED_BUNDLES")
            .ok_or("the golden has no PUBLISHED_BUNDLES")?
            .1;
        let row = table
            .split_once(&format!(
                "(\n        {version},\n        Published::Whole {{"
            ))
            .ok_or(format!("the golden has no whole row for version {version}"))?
            .1;
        let constant = row
            .split_once("beside: &")
            .and_then(|(_, rest)| rest.split_once(','))
            .ok_or(format!("version {version}'s row names no beside constant"))?
            .0
            .trim();
        let body = BUNDLE_GOLDEN
            .split_once(&format!("const {constant}: "))
            .and_then(|(_, rest)| rest.split_once("];"))
            .ok_or(format!("the golden does not define {constant}"))?
            .0;
        body.lines()
            .filter_map(|line| line.trim().strip_prefix("(\"binary/"))
            .map(|entry| {
                let (root, digest) = entry
                    .split_once("\", 0x")
                    .ok_or(format!("an unreadable entry of {constant}: {entry}"))?;
                let digest = u64::from_str_radix(digest.trim_end_matches("),"), 16)
                    .map_err(|error| format!("{constant}: {entry}: {error}"))?;
                Ok((root.to_owned(), digest))
            })
            .collect()
    }

    /// The roots this binary adds over the engine's bundle are what the schema-bundle golden's
    /// row for the current version records as `binary/<root>`, digest for digest — the half of
    /// that row the engine's own test cannot see. So a root added here, or one whose schema
    /// moved, fails until the golden records it, and the version moves with it.
    #[test]
    fn the_roots_this_binary_adds_are_the_ones_the_bundle_golden_records() {
        let mut out = Vec::new();
        write_schema_bundle(&mut out).expect("the bundle renders");
        let bundle: serde_json::Value =
            serde_json::from_slice(&out).expect("the bundle is valid JSON");
        let engine = onetaskgraph_core::schema_bundle();
        let engine_roots = engine["roots"].as_object().expect("roots");
        let mut added: Vec<(String, u64)> = bundle["roots"]
            .as_object()
            .expect("roots")
            .iter()
            .filter(|(root, _)| !engine_roots.contains_key(*root))
            .map(|(root, schema)| (root.clone(), digest(schema)))
            .collect();
        added.sort_unstable();
        let mut recorded = recorded_binary_roots(onetaskgraph_core::SCHEMA_BUNDLE_VERSION)
            .unwrap_or_else(|why| panic!("{why}"));
        recorded.sort_unstable();
        let rows: Vec<String> = added
            .iter()
            .map(|(root, digest)| format!("    (\"binary/{root}\", {digest:#018x}),"))
            .collect();
        assert_eq!(
            added,
            recorded,
            "the roots this binary adds are not what version {} of the schema bundle records. \
             If this change is deliberate, append a row to PUBLISHED_BUNDLES in \
             crates/onetaskgraph-core/tests/engine.rs and bump SCHEMA_BUNDLE_VERSION to match; \
             its binary entries are:\n{}",
            onetaskgraph_core::SCHEMA_BUNDLE_VERSION,
            rows.join("\n")
        );
        assert!(
            !added.is_empty(),
            "the binary adds its reports to the bundle"
        );
        assert_eq!(bundle["plugin_config"], engine["plugin_config"]);
        assert_eq!(bundle["version"], onetaskgraph_core::SCHEMA_BUNDLE_VERSION);
    }

    /// The row reader refuses a version the golden has no whole row for rather than answering
    /// an empty list, which would compare equal to a binary adding nothing.
    #[test]
    fn the_golden_reader_refuses_a_version_it_has_no_whole_row_for() {
        assert!(recorded_binary_roots(34).is_err());
        assert!(recorded_binary_roots(9_999).is_err());
        assert!(!recorded_binary_roots(35).unwrap().is_empty());
    }

    #[test]
    fn the_schema_verb_writes_a_bundle_with_every_contract_root() {
        let mut out = Vec::new();
        write_schema_bundle(&mut out).expect("the bundle renders");

        let bundle: serde_json::Value =
            serde_json::from_slice(&out).expect("the bundle is valid JSON");
        assert!(bundle["roots"]["Task"].is_object());
        assert!(bundle["roots"]["StatusOptionsReport"].is_object());
        assert!(bundle["roots"]["FieldsReport"].is_object());
        assert!(bundle["plugin_config"]["in-memory"].is_object());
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
    }

    /// A sink that refuses the write when `fail_on_write` is set and the flush
    /// otherwise, standing in for a reader that went away mid-write and for one that
    /// went away between the write and the flush — the two ways
    /// `onetaskgraph <verb> | head -1` ends. Every verb writes through the one `emit`
    /// below, so driving it for one verb covers the path all of them take.
    struct Failing {
        fail_on_write: bool,
    }

    impl Write for Failing {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.fail_on_write {
                Err(io::Error::other("the pipe is closed"))
            } else {
                Ok(buf.len())
            }
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("the pipe closed before the flush"))
        }
    }

    #[test]
    fn a_verb_reports_a_failed_write_rather_than_panicking() {
        let mut sink = Failing {
            fail_on_write: true,
        };
        let failure = write_schema_bundle(&mut sink).expect_err("writes refused");
        let message = failure.message();
        assert!(
            message.contains("could not write the schema bundle"),
            "{message}"
        );
    }

    #[test]
    fn a_verb_reports_a_failed_flush_rather_than_exiting_zero_on_a_truncated_document() {
        // The dangerous case: the write is buffered and "succeeds", so without an
        // explicit flush the process would exit zero having emitted nothing.
        let mut sink = Failing {
            fail_on_write: false,
        };
        let failure = write_schema_bundle(&mut sink).expect_err("flushes refused");
        let message = failure.message();
        assert!(
            message.contains("could not write the schema bundle"),
            "{message}"
        );
    }
}
