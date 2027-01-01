import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import Ajv2020 from "ajv/dist/2020.js";
import { binaryCommands } from "./generated/commands.ts";
import type {
  AttestationCheck,
  AttestationState,
  Attested,
  CacheCleared,
  Classification,
  CommentBatch,
  CommentList,
  CommentsAdded,
  CommentsSince,
  CommentWritten,
  CopyReport,
  DeletedComment,
  DocumentApproval,
  DocumentApprovalRequest,
  DocumentDetail,
  EffectiveConfig,
  FailureDocument,
  FieldsReport,
  FindRequest,
  FoundTasks,
  HumanTaskProjected,
  IssuesCompleted,
  LinkBatch,
  LinksWritten,
  LocateReport,
  MetadataSet,
  NativeId,
  ParentBatch,
  ParentsSet,
  PlannedProject,
  Priority,
  ProjectAttestationBatch,
  ProjectAttestationCheck,
  ProjectGraph,
  ProjectStatusSet,
  QueryResponseOfQualifiedDocument,
  QueryResponseOfQualifiedEdge,
  QueryResponseOfQualifiedLabel,
  QueryResponseOfQualifiedProject,
  QueryResponseOfQualifiedTask,
  QueryResponseOfSearchHit,
  Regenerated,
  RenderedTemplate,
  SanitizeDryRun,
  SourceListings,
  SourceQuota,
  SourceRoute,
  StatusCategory,
  StatusesReconciled,
  StatusNamesReport,
  StatusOptionsReport,
  StoredFormsMigrated,
  SweepReport,
  TaskAssetNames,
  TaskAssigneeSet,
  TaskContentDigest,
  TaskContentSet,
  TaskDetail,
  TaskDetails,
  TaskPrioritySet,
  TaskRelations,
  TaskStatusSet,
  TasksUpdated,
  TaskUpdated,
  TemplateAnswers,
  TemplateValidation,
  TemplateVariables,
  UpdateBatch,
} from "./generated/models.ts";
import { SCHEMA_BUNDLE_VERSION } from "./generated/models.ts";
import { runtimeSchemas } from "./generated/schemas.ts";

export type QueryOptions = {
  sources?: string[];
  limit?: number;
  page?: string;
  allowPartial?: boolean;
};
export type DependencyOptions = Omit<QueryOptions, "sources"> & {
  direction?: "depends-on" | "depended-on-by";
};
// `project graph` lays the graph out `auto`matically unless told which way, and groups its tasks
// only when given the metadata key to group them by. The directions are the binary's own
// `--direction` vocabulary, which tests/client.test.ts reads back from its `--help`.
export const projectGraphDirections = ["auto", "td", "lr"] as const;
export type ProjectGraphOptions = {
  direction?: (typeof projectGraphDirections)[number];
  groupBy?: string;
  // Refuse the graph when a source declared private could not be asked what it records of the
  // project's tasks, rather than answering every other edge and naming it in `unanswered`.
  complete?: boolean;
};
export type FilterOptions = QueryOptions & {
  labels?: string[];
  excludeLabels?: string[];
  statuses?: string[];
  search?: string;
  fields?: "title" | "content" | "both";
};
// A document has no status, so a document list has no status filter — and this type is
// what stops a caller writing one down for a verb the binary would refuse it on.
export type DocumentFilterOptions = Omit<FilterOptions, "statuses">;
// Which private repositories a write's public-boundary check derives terms from: the
// repositories named, none at all for `[]`, and every one the store's policy knows of when left
// out. Every verb that writes takes it, and passes it to the binary unchanged.
export type WriteOptions = {
  termScope?: string[];
  replace?: string[];
  reject?: string[];
  sanitizeDryRun?: boolean;
};
// An attestation's optional parts: caller keys its digest leaves out, a note, and the version
// the item must be at for it to be recorded.
export type AttestOptions = WriteOptions & {
  exclude?: string[];
  note?: string;
  ifVersion?: string;
};
// The bar a check holds a record to; left out, the bar is not checked.
export type AttestationCheckOptions = { bar?: string };
// What `projectAttestationCheck` with `tasks` narrows its tasks by: the status categories to keep
// (`statuses`) and to leave out (`notStatuses`), and the check states to keep (`states`). Every
// one must hold. The answer still resolves only when every task listed is `valid`.
export type ProjectAttestationTaskFilters = {
  statuses?: StatusCategory[];
  notStatuses?: StatusCategory[];
  states?: AttestationState[];
};
// The fields a project copy writes on an item it updates; an item it creates is written whole.
export const updateFieldChoices = ["status"] as const;
export type UpdateFields = (typeof updateFieldChoices)[number];
// What a project copy takes beside `CopyOptions`: `updateFields` writes only the status of every
// item it updates, and each `metadata` entry, `<KEY>=<JSON>`, sets that key on every item it
// writes — created or updated, the project included — a JSON `null` removing it. `into` names
// an existing destination item, `<source>:<id>`, the project adopts as its counterpart.
export type ProjectCopyOptions = CopyOptions &
  StatusCopyOptions & {
    into?: string;
    noTasks?: boolean;
    documents?: boolean;
    members?: string[];
    membersOnly?: boolean;
    updateFields?: UpdateFields;
    metadata?: string[];
  };
// The version of the task a write says it knows, as a read of it reported: the write takes the
// task's ids and current values from the source's local cache instead of reading it. Not a
// precondition — see `docs/plugin-protocol.md`.
export type ExpectOptions = { expect?: string };
// The version of the task a write is held to: at any other it is refused as `version-moved`,
// writing nothing.
export type HeldOptions = { ifVersion?: string };
/** Status ownership on copy updates. Creates always carry the source status. */
export const statusPolicies = ["source", "preserve-destination"] as const;
export type StatusPolicy = (typeof statusPolicies)[number];
export type StatusCopyOptions = { statusPolicy?: StatusPolicy };
export type CopyOptions = WriteOptions & {
  matchBy?: string;
  recreate?: boolean;
  dryRun?: boolean;
  // Write nothing at all to the source: no `onetaskgraph.copies` link on anything copied, every
  // item's `link` reported `skipped`. The next copy finds each counterpart by its own origin.
  noLink?: boolean;
  // Keep the destination's copies of each task's comments in step with the source's: add, edit
  // and delete copies, never touching a comment written at the destination. A task or project
  // copy only.
  comments?: boolean;
};
// What `task copy` takes in place of ids: the narrowing `task list` takes. Every task these
// sources hold that matches the comment-activity instant and every metadata match is copied.
export type CopyQueryOptions = {
  sources?: string[];
  // An RFC 3339 instant with its offset.
  commentedSince?: string;
  // `<KEY>[/<SEGMENT>...]=<VALUE>`, as `taskList` takes it.
  metadata?: string[];
  // The status categories to keep, as `taskList` takes them. Beside ids, a task at another
  // category is answered `skipped` and neither copied nor read for its comments.
  statuses?: StatusCategory[];
};
// `create` asserts the destination holds no counterpart of any task named, so each is created
// without the correspondence lookup. Only `task copy` takes it, and the query narrowing.
/** What a status-guarded copy does with a task whose destination status the guard does not name. */
export const otherwiseChoices = ["refuse", "preserve-destination"] as const;
export type Otherwise = (typeof otherwiseChoices)[number];
// Conditions on the counterpart each task updates, decided on the copy's own read of it:
// `whenDestinationStatus` writes over a counterpart only at those categories — `otherwise` says
// what happens at another, refusing it as `destination-status` (the copy exits 4 with the report)
// or keeping its status — and `whenDestinationPriority` writes the source's priority only over
// those priorities, keeping any other. `whenDestinationAssignees` writes the source's assignee
// over a counterpart only while it holds exactly those people — `["none"]` for nobody — keeping
// its own otherwise. A create is never conditioned.
export type CopyConditionOptions = {
  whenDestinationStatus?: StatusCategory[];
  otherwise?: Otherwise;
  whenDestinationPriority?: Priority[];
  whenDestinationAssignees?: string[];
};
export type TaskCopyOptions = StatusCopyOptions &
  CopyOptions &
  CopyQueryOptions &
  CopyConditionOptions &
  ExpectOptions &
  // `ifVersion` holds the one counterpart of a one-id copy to a bare version, or each
  // counterpart to its own version as `<ID>=<VERSION>`, one entry per id held.
  Omit<HeldOptions, "ifVersion"> & {
    create?: boolean;
    targetTask?: string;
    ifVersion?: string | string[];
  };
// A comment's body, given as text the client writes to the binary's standard input or as a
// file the binary reads byte for byte — never as a word of the command line.
export type CommentBodyOptions = ({ body: string } | { bodyFile: string }) &
  WriteOptions &
  ExpectOptions;
export type CommentAddOptions = CommentBodyOptions & { author?: string };
// Where `extends`, `include` and `import` names resolve: these directories, in order, and never
// the working directory unless it is one of them.
export type TemplateOptions = { searchPath?: string[] };
// A template's answers: a mapping the client writes to the binary's standard input, and
// `vars` as `--var NAME=VALUE`, which outrank it — literal text for a `string` or `text`
// variable, YAML for any other.
export type TemplateRenderOptions = TemplateOptions & {
  answers?: Record<string, JsonValue>;
  vars?: Record<string, string>;
  // A loader document's path, naming the template in place of `file`.
  templateLoader?: string;
};
// What `templateValidate` takes beside `templateRender`'s: `partial` holds only the answers
// given, leaving a required variable unanswered without refusing it.
export type TemplateValidateOptions = TemplateRenderOptions & { partial?: boolean };
// Which template a create or a render uses: a file (with its search path), or a loader
// document's path — the JSON a caller states its own resolved template with.
export type TemplateSourceOptions = TemplateOptions & {
  template?: string;
  templateLoader?: string;
  answers?: Record<string, JsonValue>;
  vars?: Record<string, string>;
};
// What every create names about the item besides its title and project. `body` is written to
// the binary's standard input and `bodyFile` read by it; neither beside a template, and never
// a `body` beside `answers`, which would share that one standard input.
export type CreateOptions = TemplateSourceOptions &
  WriteOptions & {
    body?: string;
    bodyFile?: string;
    labels?: string[];
    repositories?: string[];
    metadata?: Record<string, JsonValue>;
    // Who may read it. Its repositories tighten it, and so does a document's project; a task's
    // project never does, and nothing loosens it.
    classification?: Classification;
  };
// The image files a create or a render stores with a task or a document, each under its base
// name, which the content references as `![alt](./<name>)`.
export type AssetOptions = { assets?: string[] };
export type TaskCreateOptions = CreateOptions &
  AssetOptions & {
    status?: StatusCategory;
    dependsOn?: string[];
    delivers?: string[];
    // The one person it is assigned to, for a source that opted in to assignees.
    assignee?: string;
  };
export type DocumentCreateOptions = CreateOptions & AssetOptions & { id?: string };
// A project is filed under no project, so it names none; its `id` is required instead, and a
// project the source holds under it is replaced — its status, labels, repositories and every
// metadata key not named here kept.
// `dryRun` renders the project and every member its template declares, and answers the plan
// rather than writing it.
export type ProjectCreateOptions = CreateOptions & { status?: StatusCategory; dryRun?: boolean };
// A targeted update: every field named is written, and nothing else. `bodyFile` is read by the
// binary byte for byte and replaces the content; `statusName` is the status's own word, for a
// source that keeps one. A list given replaces that list, `[]` included — which is how a list is
// cleared — and one left out is not named.
export type TaskUpdateOptions = WriteOptions &
  ExpectOptions &
  HeldOptions & {
    title?: string;
    bodyFile?: string;
    status?: StatusCategory;
    statusName?: string;
    priority?: Priority;
    metadata?: Record<string, JsonValue>;
    removeMetadata?: string[];
    delivers?: string[];
    dependsOn?: string[];
    // The repository origins the task names, replacing its list; `[]` clears it.
    repositories?: string[];
    // Write only while the task holds one of these priorities — `none` for one with none; at
    // any other nothing is written and the answer's `guard` says `held`.
    whenPriority?: Priority[];
    // Close it as a duplicate of this task, the survivor, qualified: `cancelled`, natively a
    // duplicate where the backend can say so, with the typed `duplicate` link at both ends.
    duplicateOf?: string;
  };
// A regenerate: the template to use in place of the recorded one, answers laid over the stored
// base, `unset` names whose answer is dropped, and `dryRun` to write nothing.
export type RenderOptions = TemplateSourceOptions &
  WriteOptions & { unset?: string[]; dryRun?: boolean };
// A regenerate of a task or a document, which may store image assets with it.
export type ItemRenderOptions = RenderOptions & AssetOptions;
// A value JSON can carry, and so a value an answers document can hold.
export type JsonValue =
  | string
  | number
  | boolean
  | null
  | JsonValue[]
  | { [key: string]: JsonValue };
export type ClientOptions = {
  binaryPath?: string;
  cwd?: string;
  env?: NodeJS.ProcessEnv;
};

export class OnetaskgraphExecutionError extends Error {
  // `failure` is the failure document the binary wrote under `--json` when it refused the
  // command, so a caller branches on its `kind` rather than on the wording of `stderr`; absent
  // when the process wrote none.
  constructor(
    readonly exitCode: number | null,
    readonly stderr = "",
    readonly failure?: FailureDocument["failure"],
  ) {
    const diagnostic = stderr.trim();
    super(
      `onetaskgraph execution failed (exit ${exitCode ?? "signal"})` +
        (diagnostic.length > 0 ? `: ${diagnostic}` : ""),
    );
    this.name = "OnetaskgraphExecutionError";
  }
}

export class OnetaskgraphValidationError extends Error {
  constructor(
    readonly command: string,
    readonly validationErrors: unknown,
  ) {
    super(`onetaskgraph emitted an invalid response for '${command}'`);
    this.name = "OnetaskgraphValidationError";
  }
}

// Which schema root each command's machine output is, validated on every call against what the
// binary really wrote. Exported so the table can be reconciled with the Python generator's own,
// which is checked against the binary on every generation: see tests/generator.test.ts.
export const commandResponseRoots: Readonly<Record<string, keyof typeof runtimeSchemas>> = {
  "config show": "EffectiveConfig",
  // What emptying the local cache of one source, or of every source, emptied.
  "cache clear": "CacheCleared",
  "sources list": "SourceListings",
  "sources status-options": "StatusOptionsReport",
  "sources fields": "FieldsReport",
  "sources route": "SourceRoute",
  "sources sanitize": "SweepReport",
  // What rewriting one source's items still held in a superseded stored form rewrote.
  "sources migrate": "StoredFormsMigrated",
  // What one source's backend says is left of each rate-limit window, as it reported it.
  "sources quota": "SourceQuota",
  "task list": "QueryResponseOfQualifiedTask",
  "task show": "TaskDetail",
  // One `TaskDetail` per id, in request order.
  "task show-many": "TaskDetails",
  "task deps": "QueryResponseOfQualifiedEdge",
  "task copy": "CopyReport",
  // Where a copy would land each task, what it would update and where it would file an issue.
  "task locate": "LocateReport",
  "task comment add": "CommentWritten",
  "task comment list": "CommentList",
  "task comment edit": "CommentWritten",
  "task comment delete": "DeletedComment",
  // Every comment made or edited since an instant, and the watermark to read from next.
  "task comments": "CommentsSince",
  "task status set": "TaskStatusSet",
  // Every card of one source brought in line with its issue's closure, or none for a source
  // whose status is its closure.
  "task status reconcile": "StatusesReconciled",
  // The items the configured sources hold for the issues a landing closed, moved to `done`.
  "task status complete": "IssuesCompleted",
  "task priority set": "TaskPrioritySet",
  // The one person a task is assigned to after the write, or none.
  "task assignee set": "TaskAssigneeSet",
  "task content set": "TaskContentSet",
  "task metadata set": "MetadataSet",
  // The attestation record written, and one kind of attestation checked.
  "task attest": "Attested",
  "task attestation check": "AttestationCheck",
  // The digest an attestation records for a task's content, read on its own.
  "task digest": "TaskContentDigest",
  "task update": "TaskUpdated",
  // Many narrowed searches of one source, each answered under its own key across every page.
  "task find": "FoundTasks",
  // Many held updates and many comments of one source, each answered on its own.
  "task update-many": "TasksUpdated",
  "task comment add-many": "CommentsAdded",
  // Many parents and many typed links, each answered on its own, and the relations of tasks.
  "task parent set-many": "ParentsSet",
  "task link add-many": "LinksWritten",
  "task link remove-many": "LinksWritten",
  "task relations": "TaskRelations",
  "project list": "QueryResponseOfQualifiedProject",
  "project show": "QueryResponseOfQualifiedProject",
  "project deps": "QueryResponseOfQualifiedEdge",
  // The JSON form of `project graph`: one project's tasks and edges, keyed by qualified id.
  "project graph": "ProjectGraph",
  "project copy": "CopyReport",
  "project metadata set": "MetadataSet",
  // The attestation record written, and one kind of attestation checked.
  "project attest": "Attested",
  "project attestation check": "AttestationCheck",
  "project attestation check-all": "ProjectAttestationBatch",
  // One project's status set on its own, as its source reads it back.
  "project status set": "ProjectStatusSet",
  // A created project as `project show` answers with it.
  "project create": "QueryResponseOfQualifiedProject",
  "project render": "Regenerated",
  "project answers": "TemplateAnswers",
  "document list": "QueryResponseOfQualifiedDocument",
  "document show": "DocumentDetail",
  "document copy": "CopyReport",
  "document metadata set": "MetadataSet",
  // The attestation record written, and one kind of attestation checked.
  "document attest": "Attested",
  "document attestation check": "AttestationCheck",
  // The document an approval names and the key its content, kind and bar make.
  "document approval snapshot": "DocumentApproval",
  "document approval record": "DocumentApproval",
  "document approval undo": "DocumentApproval",
  "label list": "QueryResponseOfQualifiedLabel",
  search: "QueryResponseOfSearchHit",
  "template variables": "TemplateVariables",
  "template render": "RenderedTemplate",
  // Whether answers conform to a template's declared variables, and why not as data.
  "template validate": "TemplateValidation",
  // A created task as `task show` answers with it, and a created document as `document show`.
  "task create": "TaskDetail",
  "task render": "Regenerated",
  "task answers": "TemplateAnswers",
  "task assets": "TaskAssetNames",
  // One human task projected idempotently: its task, canonical URL, project and source.
  "task project-human": "HumanTaskProjected",
  "document create": "DocumentDetail",
  "document render": "Regenerated",
  "document answers": "TemplateAnswers",
};

// Commands that answer in more than one shape, by the plugin of the source they are asked about:
// each command's `commandResponseRoots` entry is one shape, and these are the others. `sources
// fields` answers a `FieldsReport` for a GitHub Projects board and a `StatusNamesReport` for a
// Linear source. A response is valid when it validates against any of them; the Python generator
// keeps the same table, which tests/generator.test.ts holds this one to.
export const commandAlternateRoots: Readonly<
  Record<string, readonly (keyof typeof runtimeSchemas)[]>
> = {
  "sources fields": ["StatusNamesReport"],
  // `--tasks` answers one entry per task of the project.
  "project attestation check": ["ProjectAttestationCheck"],
  // `--dry-run` answers the project and every member it would create.
  "project create": ["PlannedProject"],
};

// Exit 4 is a whole answer with part of it missing: a read some sources could not answer, or a
// write — a copy, or `task status set` — that landed and could not keep a task it delivers in
// step, or a copy that left a task unwritten because it kept changing while it was read, which
// its response names. A comment verb is one call to one source and neither reads
// several nor keeps anything in step, so exit 4 is not a code it can produce and not one this
// client accepts from it. A `metadata set` is the same: one write to one source, and metadata is
// not status, so it keeps no delivered task in step — and so are `priority set` and `content
// set`, for the same reason. `task project-human` writes one item to one source and keeps
// nothing in step. `sources fields` sets up one board and answers for it whole, or
// fails, and `sources route` reads configuration alone. `project graph` prints a graph or
// nothing, and a graph lacking a private source it could not ask names it in `unanswered` and
// exits 0, so it never exits 4. `task assets` reads one task from one source and
// writes its assets whole or fails. A template verb reads no source at all. A batch —
// `task comment add-many`, `task update-many`, `task parent set-many`, `task link add-many` and
// `task link remove-many` — answers each item on its own and exits 4 when any was not written,
// and `task find` exits 4 when a search's pages were cut short; `task relations` reads and
// answers whole or fails. Of the verbs that create and regenerate from
// one, `task create` alone keeps what it delivers in step, so it alone can exit 4.
const partialResponseCommands = new Set(
  Object.keys(commandResponseRoots).filter(
    (command) =>
      command !== "config show" &&
      command !== "cache clear" &&
      command !== "sources list" &&
      command !== "sources fields" &&
      command !== "sources route" &&
      command !== "sources sanitize" &&
      command !== "sources migrate" &&
      command !== "sources quota" &&
      command !== "project graph" &&
      (!command.startsWith("task comment ") || command === "task comment add-many") &&
      !command.endsWith(" metadata set") &&
      !command.endsWith(" priority set") &&
      command !== "task assignee set" &&
      !command.endsWith(" content set") &&
      !command.startsWith("template ") &&
      !command.endsWith(" render") &&
      !command.endsWith(" answers") &&
      command !== "task assets" &&
      command !== "task relations" &&
      command !== "task project-human" &&
      !command.endsWith(" attest") &&
      !command.endsWith(" attestation check") &&
      command !== "project attestation check-all" &&
      !command.startsWith("document approval ") &&
      command !== "task digest" &&
      command !== "project create" &&
      command !== "document create",
  ),
);

function bodyArguments(options: CommentBodyOptions): { args: string[]; input?: string } {
  return "bodyFile" in options
    ? { args: ["--body-file", options.bodyFile] }
    : { args: [], input: options.body };
}

export const clientCommands: readonly string[] = binaryCommands;

function packagedBinary(): string {
  const require = createRequire(import.meta.url);
  try {
    const manifest = require.resolve("@onetaskgraph/cli/package.json");
    const suffix = process.platform === "win32" ? "onetaskgraph.exe" : "onetaskgraph";
    return resolve(dirname(manifest), "bin", suffix);
  } catch {
    return "onetaskgraph";
  }
}

function requireBinaryPath(binaryPath: string): string {
  if (binaryPath.trim() === "") {
    throw new TypeError("binaryPath must be a non-empty executable path");
  }
  return binaryPath;
}

function addQuery(args: string[], options: QueryOptions): void {
  for (const source of options.sources ?? []) args.push("--source", source);
  addPage(args, options);
}

function addPage(args: string[], options: Omit<QueryOptions, "sources">): void {
  if (options.limit !== undefined) args.push("--limit", String(options.limit));
  if (options.page !== undefined) args.push("--page", options.page);
  if (options.allowPartial) args.push("--allow-partial");
}

function addFilters(args: string[], options: FilterOptions): void {
  addQuery(args, options);
  for (const label of options.labels ?? []) args.push("--label", label);
  for (const label of options.excludeLabels ?? []) args.push("--not-label", label);
  for (const status of options.statuses ?? []) args.push("--status", status);
  if (options.search !== undefined) args.push("--search", options.search);
  if (options.fields !== undefined) args.push("--in", options.fields);
}

function searchPathFlags(options: TemplateOptions): string[] {
  // Absent options are the default `{}`. Anything but a plain object is refused: a primitive
  // or `null` would fail on the property read below naming neither the argument nor what to
  // pass, and an array or a class instance would be read as no options at all.
  const prototype =
    options !== null && typeof options === "object" ? Object.getPrototypeOf(options) : 0;
  if (prototype !== Object.prototype && prototype !== null) {
    throw new TypeError(
      "templateVariables/templateRender: options is not a plain object; next: pass an " +
        "options object, or omit it",
    );
  }
  // Absent means none; an explicit `null` is not a list and is refused below with the rest.
  const searchPath = options.searchPath === undefined ? [] : options.searchPath;
  if (!Array.isArray(searchPath)) {
    throw new TypeError(
      "templateVariables/templateRender: searchPath is not an array; next: pass a list of " +
        "directory path strings",
    );
  }
  const flags: string[] = [];
  // By index rather than by entry, so a hole in a sparse array is read as the `undefined` it
  // is and refused, rather than skipped and the search path quietly shortened.
  for (let index = 0; index < searchPath.length; index += 1) {
    const directory: unknown = searchPath[index];
    // Checked rather than passed on whatever it is: a process argument has to be text, and
    // anything else would reach the binary as its string form or fail the spawn.
    if (typeof directory !== "string") {
      throw new TypeError(
        `templateVariables/templateRender: searchPath[${index}] is not a string; next: pass ` +
          "each search directory as a path string",
      );
    }
    flags.push("--search-path", directory);
  }
  return flags;
}

function safeParse(text: string): Record<string, unknown> | undefined {
  try {
    const value: unknown = JSON.parse(text);
    return isPlainObject(value) ? value : undefined;
  } catch {
    return undefined;
  }
}

// Refuse anything but a list of strings for one repeated flag, by index so a sparse array's
// hole is refused rather than skipped, and with no key but its entries, which is all that is
// sent.
function stringList(method: string, name: string, values: unknown): string[] {
  const list = values === undefined ? [] : values;
  if (!Array.isArray(list)) {
    throw new TypeError(`${method}: ${name} is not an array; next: pass a list of strings`);
  }
  refuseUncarriedKey(list, name, "entry", method);
  const checked: string[] = [];
  for (let index = 0; index < list.length; index += 1) {
    const value: unknown = list[index];
    if (typeof value !== "string") {
      throw new TypeError(
        `${method}: ${name}[${index}] is not a string; next: pass each entry as a string`,
      );
    }
    checked.push(value);
  }
  return checked;
}

// Whether `value` is a mapping written as a plain object — not an array, a class instance or a
// primitive, any of which would have its entries read as something they are not.
function isPlainObject(value: unknown): value is Record<string, unknown> {
  if (value === null || typeof value !== "object") return false;
  const prototype = Object.getPrototypeOf(value);
  return prototype === Object.prototype || prototype === null;
}

// `vars` as `--var NAME=VALUE` flags, each value refused unless it is the text a command line
// would take.
function varFlags(method: string, given: unknown): string[] {
  // Absent means none; an explicit `null` is not a mapping and is refused below.
  const vars = given === undefined ? {} : given;
  if (!isPlainObject(vars)) {
    throw new TypeError(
      `${method}: vars is not a plain object; next: pass a mapping of variable name to text`,
    );
  }
  refuseUncarriedKey(vars, "vars", "var", method);
  const flags: string[] = [];
  for (const [name, value] of Object.entries(vars)) {
    // Checked rather than interpolated whatever it is: a number or an object would reach the
    // binary as its string form, which is not the value the caller passed.
    if (typeof value !== "string") {
      throw new TypeError(
        `${method}: vars.${name} is not a string; next: pass the text the command line ` +
          "would take, or give a typed value in answers",
      );
    }
    flags.push("--var", `${name}=${value}`);
  }
  return flags;
}

// A path option, refused unless it is one, for `templateFile`'s reasons — and never `-`, which
// would hand the binary's one standard input to a file the client does not write there.
function pathOption(method: string, name: string, value: unknown): string {
  if (typeof value !== "string" || value.length === 0 || value.startsWith("-")) {
    throw new TypeError(
      `${method}: ${name} is not a path; next: pass it as a non-empty string, spelling one ` +
        "that starts with `-` as `./-…`",
    );
  }
  return value;
}

// Every member `TaskUpdateOptions` has, and the one flag each is sent as. `delivers` and
// `dependsOn` are sent as their `--no-…` twin when empty, which is how a list is cleared. Exported
// so tests/client.test.ts can reconcile it against the flags `task update --help` reports.
export const taskUpdateOptionFlags: Readonly<Record<keyof TaskUpdateOptions, string>> = {
  title: "--title",
  bodyFile: "--body-file",
  status: "--status",
  statusName: "--status-name",
  priority: "--priority",
  metadata: "--metadata",
  removeMetadata: "--remove-metadata",
  delivers: "--delivers",
  dependsOn: "--depends-on",
  // `[]` is sent as `--term-scope-empty`, which is how an empty scope is spelled.
  termScope: "--term-scope",
  replace: "--replace",
  reject: "--reject",
  sanitizeDryRun: "--sanitize-dry-run",
  expect: "--expect",
  ifVersion: "--if-version",
  whenPriority: "--when-priority",
  duplicateOf: "--duplicate-of",
  // `[]` is sent as `--no-repositories`, which is how the list is cleared.
  repositories: "--repository",
};

// A string option, refused unless it is one: anything else would reach the binary as its string
// form, which is not the value the caller wrote.
function stringOption(method: string, name: string, value: unknown): string {
  if (typeof value !== "string") {
    throw new TypeError(`${method}: ${name} is not a string; next: pass it as a string`);
  }
  return value;
}

// The flags one targeted update is sent as, every member checked before the binary is started.
export function taskUpdateFlags(options: unknown): string[] {
  const method = "taskUpdate";
  if (!isPlainObject(options)) {
    throw new TypeError(
      `${method}: options is not an object; next: pass the fields to write as a plain object`,
    );
  }
  refuseUncarriedKey(options, "options", "option", method);
  // Its own members only: `in` would also accept `toString` and `constructor`, which the table
  // inherits, and such an option would then be dropped in silence.
  const unknown = Object.keys(options).find((key) => !Object.hasOwn(taskUpdateOptionFlags, key));
  if (unknown !== undefined) {
    throw new TypeError(
      `${method}: options has the member ${unknown}, which names no field; next: name only ` +
        Object.keys(taskUpdateOptionFlags).join(", "),
    );
  }
  const args: string[] = [];
  const scalars: readonly (
    | "title"
    | "status"
    | "statusName"
    | "priority"
    | "expect"
    | "ifVersion"
    | "duplicateOf"
  )[] = ["title", "status", "statusName", "priority", "expect", "ifVersion", "duplicateOf"];
  for (const name of scalars) {
    if (options[name] !== undefined) {
      args.push(taskUpdateOptionFlags[name], stringOption(method, name, options[name]));
    }
  }
  if (options.bodyFile !== undefined) {
    args.push("--body-file", pathOption(method, "bodyFile", options.bodyFile));
  }
  if (options.metadata !== undefined) {
    // Validated as one document before any flag is pushed, so a value JSON cannot carry
    // refuses the call here rather than leaving a half-built argument list.
    const checked: Record<string, JsonValue> = JSON.parse(
      jsonDocument(options.metadata, method, "metadata"),
    );
    for (const [key, value] of Object.entries(checked)) {
      args.push("--metadata", `${key}=${JSON.stringify(value)}`);
    }
  }
  for (const key of stringList(method, "removeMetadata", options.removeMetadata)) {
    args.push("--remove-metadata", key);
  }
  const lists: readonly ("delivers" | "dependsOn")[] = ["delivers", "dependsOn"];
  for (const name of lists) {
    if (options[name] === undefined) continue;
    const flag = taskUpdateOptionFlags[name];
    const ids = stringList(method, name, options[name]);
    if (ids.length === 0) args.push(flag.replace("--", "--no-"));
    for (const id of ids) args.push(flag, id);
  }
  if (options.repositories !== undefined) {
    const origins = stringList(method, "repositories", options.repositories);
    if (origins.length === 0) args.push("--no-repositories");
    for (const origin of origins) args.push("--repository", origin);
  }
  for (const priority of stringList(method, "whenPriority", options.whenPriority)) {
    args.push("--when-priority", priority);
  }
  args.push(...writePolicyFlags(method, options));
  return args;
}

// The flags naming a create's or a render's template and its answers, and what goes to
// standard input: the answers as JSON, or a create's plain `body` — never both.
function templateSourceArguments(
  method: string,
  options: TemplateSourceOptions & { body?: string },
): { args: string[]; input: string | undefined } {
  // Every create and render reads its options through here first, so this is where one that is
  // not an options object is refused, rather than having its values silently not read.
  if (!isPlainObject(options)) {
    throw new TypeError(`${method}: options is not a plain object; next: pass an options object`);
  }
  const args: string[] = [];
  if (options.template !== undefined) {
    args.push("--template", pathOption(method, "template", options.template));
  }
  if (options.templateLoader !== undefined) {
    args.push("--template-loader", pathOption(method, "templateLoader", options.templateLoader));
  }
  if (options.body !== undefined && typeof options.body !== "string") {
    throw new TypeError(`${method}: body is not a string; next: pass the body as text`);
  }
  for (const directory of stringList(method, "searchPath", options.searchPath)) {
    args.push("--search-path", directory);
  }
  args.push(...varFlags(method, options.vars));
  if (options.answers !== undefined && options.body !== undefined) {
    throw new TypeError(
      `${method}: body and answers both go to standard input; next: pass a body without a ` +
        "template, or answers with one",
    );
  }
  if (options.answers !== undefined) {
    args.push("--answers", "-");
    return { args, input: jsonDocument(options.answers, method, "answers") };
  }
  return { args, input: options.body };
}

// Every flag a create shares, and what goes to standard input. `named` is what files the item:
// a task's or a document's project and title, or a project's own id and title.
function createArguments(
  method: string,
  named: readonly string[],
  options: CreateOptions,
): { args: string[]; input: string | undefined } {
  const { args, input } = templateSourceArguments(method, options);
  args.push(...named);
  if (options.bodyFile !== undefined) {
    args.push("--body-file", pathOption(method, "bodyFile", options.bodyFile));
  }
  // The binary reads a body from standard input only when nothing else names one, so a body
  // beside a template, a loader document or a body file would be dropped in silence.
  if (
    options.body !== undefined &&
    (options.template !== undefined ||
      options.templateLoader !== undefined ||
      options.bodyFile !== undefined)
  ) {
    throw new TypeError(
      `${method}: body is read only when no template, templateLoader or bodyFile names the ` +
        "body; next: pass one of them, not both",
    );
  }
  for (const label of stringList(method, "labels", options.labels)) args.push("--label", label);
  for (const repository of stringList(method, "repositories", options.repositories)) {
    args.push("--repository", repository);
  }
  if (options.metadata !== undefined) {
    // Checked as a whole first, for the reasons an answers document is: a value JSON cannot
    // carry would otherwise be dropped or changed on its way to the binary.
    const checked: Record<string, JsonValue> = JSON.parse(
      jsonDocument(options.metadata, method, "metadata"),
    );
    for (const [key, value] of Object.entries(checked)) {
      args.push("--metadata", `${key}=${JSON.stringify(value)}`);
    }
  }
  if (options.classification !== undefined) {
    if (options.classification !== "public" && options.classification !== "private") {
      throw new TypeError(`${method}: classification is "public" or "private"`);
    }
    args.push("--classification", options.classification);
  }
  args.push(...writePolicyFlags(method, options));
  return { args, input };
}

// The template path, refused unless it is one: anything but a string would reach the binary as
// its string form, an empty one names no file, and one opening with `-` would be read as an
// option rather than as the file the caller named.
function templateFile(method: string, file: unknown): string {
  if (typeof file !== "string" || file.length === 0 || file.startsWith("-")) {
    throw new TypeError(
      `${method}: file is not a template path; next: pass the template's path as a non-empty ` +
        "string, spelling one that starts with `-` as `./-…`",
    );
  }
  return file;
}

// Refuse a key of `value` that what is sent would not carry: for an array anything but its
// indices below `length` and `length` itself, such as its own `toJSON` or a key spelled like
// an index past the largest an array has; for a mapping a symbol or a non-enumerable key,
// which `Object.entries` skips. Either would otherwise be dropped in silence, and the binary
// sent less than was handed over.
function refuseUncarriedKey(
  value: object,
  path: string,
  entry: string,
  method = "templateRender",
): void {
  const array = Array.isArray(value) ? value : undefined;
  const uncarried = Reflect.ownKeys(value).find((key) => {
    if (typeof key === "symbol") return true;
    if (array !== undefined) {
      return key !== "length" && !(/^(0|[1-9][0-9]*)$/.test(key) && Number(key) < array.length);
    }
    return !Object.prototype.propertyIsEnumerable.call(value, key);
  });
  if (uncarried !== undefined) {
    throw new TypeError(
      `${method}: ${path} has the key ${String(uncarried)}, which is not sent; next: ` +
        `give every ${entry} an enumerable string key, and an array nothing but its entries`,
    );
  }
}

// The answers as the JSON document the binary reads on standard input, refused here when a
// value is not one JSON can carry: `JSON.stringify` would otherwise drop an `undefined` or a
// function without a word, write a non-finite number or an array's hole as `null`, and throw
// on a cycle or a bigint, so the binary would validate answers other than the ones the caller
// passed. What is serialised is a copy built from the values just checked, never the caller's
// own objects, so nothing the check did not read — a `toJSON` of an array's own, say — can
// change what is sent.
function answersDocument(answers: Record<string, JsonValue>): string {
  return jsonDocument(answers, "templateRender", "answers");
}

// `value` as one JSON document, refused by `method` naming `name` when it is not a mapping of
// JSON values — for the reasons `answersDocument` states.
function jsonDocument(document: unknown, method: string, name: string): string {
  const entry = name === "answers" ? "answer" : "entry";
  const within = new Set<object>();
  const copy = (value: unknown, path: string): JsonValue => {
    if (value === null || typeof value === "string" || typeof value === "boolean") return value;
    if (typeof value === "number" && Number.isFinite(value)) return value;
    if (typeof value === "object") {
      const prototype = Object.getPrototypeOf(value);
      const plain = Array.isArray(value) || prototype === Object.prototype || prototype === null;
      if (plain && !within.has(value)) {
        within.add(value);
        refuseUncarriedKey(value, `${name}${path}`, entry, method);
        let copied: JsonValue;
        if (Array.isArray(value)) {
          // By index rather than by entry, so a hole in a sparse array is read as the
          // `undefined` it is and refused, rather than skipped and later written as `null`.
          copied = Array.from({ length: value.length }, (_, index) =>
            copy(value[index], `${path}[${index}]`),
          );
        } else {
          copied = Object.fromEntries(
            Object.entries(value).map(([key, item]) => [key, copy(item, `${path}.${key}`)]),
          );
        }
        within.delete(value);
        return copied;
      }
    }
    throw new TypeError(
      `${method}: ${name}${path} is not a JSON value; next: pass strings, finite ` +
        "numbers, booleans, null, arrays and plain objects, with no cycle",
    );
  };
  // An answers document is a mapping: an array would pass the element checks below and reach
  // the binary as a document it refuses for its shape rather than for what is in it.
  const prototype =
    document !== null && typeof document === "object" ? Object.getPrototypeOf(document) : undefined;
  if (prototype !== Object.prototype && prototype !== null) {
    throw new TypeError(
      `${method}: ${name} is not a plain object; next: pass a mapping of name to value`,
    );
  }
  return JSON.stringify(copy(document, ""));
}

// A `template` verb's file operand, left out when a loader document names the template instead.
function templateOperand(
  method: string,
  file: unknown,
  options: { templateLoader?: string },
): string[] {
  if (file === undefined && options.templateLoader !== undefined) return [];
  return [templateFile(method, file)];
}

function loaderFlags(method: string, options: { templateLoader?: string }): string[] {
  return options.templateLoader === undefined
    ? []
    : ["--template-loader", pathOption(method, "templateLoader", options.templateLoader)];
}

// Answered as exactly the three arguments `run` takes, so every regenerate method passes them
// through unchanged and cannot assemble the same invocation two ways.
function renderInvocation(
  command: string,
  method: string,
  id: string,
  options: RenderOptions,
): [string, string[], string | undefined] {
  // A render reads no body: the binary renders one, so a `body` that reached here untyped would
  // be written to standard input and never read.
  if (isPlainObject(options) && (options as { body?: unknown }).body !== undefined) {
    throw new TypeError(
      `${method}: body is not an option of a render; next: pass answers or vars, which the ` +
        "template renders the body from",
    );
  }
  const { args, input } = templateSourceArguments(method, options);
  for (const name of stringList(method, "unset", options.unset)) args.push("--unset", name);
  if (options.dryRun !== undefined && typeof options.dryRun !== "boolean") {
    throw new TypeError(`${method}: dryRun is not a boolean; next: pass true or false`);
  }
  if (options.dryRun === true) args.push("--dry-run");
  args.push(...writePolicyFlags(method, options));
  return [command, [id, ...args], input];
}

// One `--asset` per image file `assets` names, each refused unless it is a path.
function assetFlags(method: string, options: AssetOptions): string[] {
  return stringList(method, "assets", options.assets).flatMap((path) => [
    "--asset",
    pathOption(method, "assets", path),
  ]);
}

// `--term-scope` once per repository, `--term-scope-empty` for an empty scope, and nothing when
// none is given, so the binary's check reads exactly the scope the caller passed. Its member is
// read as `unknown` and checked here, so an options object not yet narrowed to `WriteOptions`
// is refused member by member rather than trusted.
// The failure document a refused command wrote to standard output, when it wrote one that the
// binary's own schema describes.
function failureOf(stdout: string): FailureDocument["failure"] | undefined {
  let value: unknown;
  try {
    value = JSON.parse(stdout);
  } catch {
    return undefined;
  }
  const validate = new Ajv2020({ strict: false }).compile(runtimeSchemas.FailureDocument);
  return validate(value) ? (value as FailureDocument).failure : undefined;
}

function writePolicyFlags(method: string, options: WriteOptions): string[] {
  const args: string[] = [];
  if (options.termScope !== undefined) {
    const scope = stringList(method, "termScope", options.termScope);
    args.push(
      ...(scope.length === 0
        ? ["--term-scope-empty"]
        : scope.flatMap((repository) => ["--term-scope", repository])),
    );
  }
  for (const entry of stringList(method, "replace", options.replace)) args.push("--replace", entry);
  for (const term of stringList(method, "reject", options.reject)) args.push("--reject", term);
  if (options.sanitizeDryRun !== undefined && typeof options.sanitizeDryRun !== "boolean") {
    throw new TypeError(`${method}: sanitizeDryRun must be a boolean`);
  }
  if (options.sanitizeDryRun) args.push("--sanitize-dry-run");
  return args;
}

function attestFlags(
  method: string,
  kind: string,
  by: string,
  bar: string,
  options: AttestOptions,
): string[] {
  if (!isPlainObject(options)) {
    throw new TypeError(`${method}: options is not an object; next: pass them as a plain object`);
  }
  const args = [
    "--kind",
    stringOption(method, "kind", kind),
    "--by",
    stringOption(method, "by", by),
    "--bar",
    stringOption(method, "bar", bar),
  ];
  for (const key of stringList(method, "exclude", options.exclude)) args.push("--exclude", key);
  if (options.note !== undefined) args.push("--note", stringOption(method, "note", options.note));
  if (options.ifVersion !== undefined) {
    args.push("--if-version", stringOption(method, "ifVersion", options.ifVersion));
  }
  return [...args, ...writePolicyFlags(method, options)];
}

function checkFlags(method: string, kind: string, options: AttestationCheckOptions): string[] {
  if (!isPlainObject(options)) {
    throw new TypeError(`${method}: options is not an object; next: pass them as a plain object`);
  }
  const args = ["--kind", stringOption(method, "kind", kind)];
  if (options.bar !== undefined) args.push("--bar", stringOption(method, "bar", options.bar));
  return args;
}

// A flag a caller asked for by `true`: refused, rather than read as `false`, when it is anything
// but a boolean, so a requested dry run is never a write.
function flagOption(method: string, name: string, value: unknown): boolean {
  if (value !== undefined && typeof value !== "boolean") {
    throw new TypeError(`${method}: ${name} is not a boolean; next: pass true or false`);
  }
  return value === true;
}

function expectFlags(method: string, options: { expect?: unknown }): string[] {
  if (options.expect === undefined) return [];
  return ["--expect", stringOption(method, "expect", options.expect)];
}

function pinFlags(method: string, pin: unknown): string[] {
  if (pin === undefined) return [];
  return ["--pin", stringOption(method, "pin", pin)];
}

// What `taskComments` narrows by: the narrowing `task list` takes.
export type TaskCommentsOptions = {
  // `<KEY>[/<SEGMENT>...]=<VALUE>`, as `taskList` takes it.
  metadata?: string[];
  // `<KEY>[/<SEGMENT>...]=<VALUE>`, as `taskList` takes `projected`.
  projected?: string[];
  statuses?: StatusCategory[];
  // Qualified ids, each of the source listed.
  items?: string[];
};

// Every option `TaskCommentsOptions` has, and the one flag each is sent as. Exported so
// tests/client.test.ts can reconcile it against the flags `task comments --help` reports.
export const taskCommentsOptionFlags: Readonly<Record<keyof TaskCommentsOptions, string>> = {
  metadata: "--metadata",
  projected: "--projected",
  statuses: "--status",
  items: "--item",
};

// The flags `taskComments` sends, beside the source: `--since` and each narrowing.
export function taskCommentsFlags(since: string, options: unknown): string[] {
  const method = "taskComments";
  if (!isPlainObject(options)) {
    throw new TypeError(
      `${method}: options is not an object; next: pass the narrowing as a plain object`,
    );
  }
  // Its own members only, each one it carries: a misspelled narrowing would otherwise be
  // dropped in silence and widen the listing past what the caller asked for.
  const unknown = Object.keys(options).find((key) => !Object.hasOwn(taskCommentsOptionFlags, key));
  if (unknown !== undefined) {
    throw new TypeError(
      `${method}: options has the member ${unknown}, which narrows nothing; next: name only ` +
        Object.keys(taskCommentsOptionFlags).join(", "),
    );
  }
  const args = ["--since", stringOption(method, "since", since)];
  const names: readonly (keyof TaskCommentsOptions)[] = [
    "metadata",
    "projected",
    "statuses",
    "items",
  ];
  for (const name of names) {
    for (const value of stringList(method, name, options[name])) {
      args.push(taskCommentsOptionFlags[name], value);
    }
  }
  return args;
}

// The flags `taskCopy` sends for `options`, beside the ids and `--to`: exported so the tests can
// reconcile them against the binary's own `task copy --help`.
export function taskCopyFlags(options: TaskCopyOptions): string[] {
  if (options.create !== undefined && typeof options.create !== "boolean") {
    throw new TypeError("taskCopy: create must be a boolean");
  }
  const conditions: string[] = [];
  for (const status of stringList(
    "taskCopy",
    "whenDestinationStatus",
    options.whenDestinationStatus,
  )) {
    conditions.push("--when-destination-status", status);
  }
  if (options.otherwise !== undefined) {
    if (!otherwiseChoices.some((choice) => choice === options.otherwise)) {
      throw new TypeError(`taskCopy: otherwise must be ${otherwiseChoices.join(" or ")}`);
    }
    conditions.push("--otherwise", options.otherwise);
  }
  for (const priority of stringList(
    "taskCopy",
    "whenDestinationPriority",
    options.whenDestinationPriority,
  )) {
    conditions.push("--when-destination-priority", priority);
  }
  for (const person of stringList(
    "taskCopy",
    "whenDestinationAssignees",
    options.whenDestinationAssignees,
  )) {
    conditions.push("--when-destination-assignees", person);
  }
  return [
    ...copyFlags("taskCopy", options),
    ...conditions,
    ...(options.create ? ["--create"] : []),
    ...(options.targetTask === undefined
      ? []
      : ["--target-task", stringOption("taskCopy", "targetTask", options.targetTask)]),
    ...expectFlags("taskCopy", options),
    ...(typeof options.ifVersion === "string"
      ? ["--if-version", options.ifVersion]
      : stringList("taskCopy", "ifVersion", options.ifVersion).flatMap((held) => [
          "--if-version",
          held,
        ])),
  ];
}

export function projectCopyFlags(options: ProjectCopyOptions): string[] {
  // `copyFlags` sends each `metadata` entry as `--metadata`, which a project copy reads as an
  // override rather than as the narrowing a task copy reads it as.
  const args = copyFlags("projectCopy", options);
  if (options.updateFields !== undefined) {
    if (!updateFieldChoices.some((choice) => choice === options.updateFields)) {
      throw new TypeError(`projectCopy: updateFields must be ${updateFieldChoices.join(" or ")}`);
    }
    args.push("--update-fields", options.updateFields);
  }
  if (options.noTasks) args.push("--no-tasks");
  if (options.documents !== undefined && typeof options.documents !== "boolean") {
    throw new TypeError("projectCopy: documents must be a boolean");
  }
  if (options.documents === true) args.push("--documents");
  for (const member of options.members ?? []) args.push("--member", member);
  if (options.membersOnly !== undefined && typeof options.membersOnly !== "boolean") {
    throw new TypeError("projectCopy: membersOnly must be a boolean");
  }
  if (options.membersOnly === true) args.push("--members-only");
  if (options.into !== undefined) {
    args.push("--into", stringOption("projectCopy", "into", options.into));
  }
  return args;
}

function copyFlags(
  method: string,
  options: CopyOptions & CopyQueryOptions & StatusCopyOptions,
): string[] {
  const args: string[] = [...writePolicyFlags(method, options)];
  for (const flag of ["noLink", "comments"] as const) {
    if (options[flag] !== undefined && typeof options[flag] !== "boolean") {
      throw new TypeError(`${method}: ${flag} must be a boolean`);
    }
  }
  if (options.statusPolicy !== undefined) {
    if (!statusPolicies.some((policy) => policy === options.statusPolicy)) {
      throw new TypeError(`${method}: statusPolicy must be ${statusPolicies.join(" or ")}`);
    }
    args.push("--status-policy", options.statusPolicy);
  }
  if (options.matchBy !== undefined) args.push("--match-by", options.matchBy);
  if (options.recreate) args.push("--recreate");
  if (options.dryRun) args.push("--dry-run");
  if (options.noLink) args.push("--no-link");
  if (options.comments) args.push("--comments");
  for (const source of stringList(method, "sources", options.sources)) {
    args.push("--source", source);
  }
  if (options.commentedSince !== undefined) {
    args.push("--commented-since", stringOption(method, "commentedSince", options.commentedSince));
  }
  for (const match of stringList(method, "metadata", options.metadata)) {
    args.push("--metadata", match);
  }
  for (const status of stringList(method, "statuses", options.statuses)) {
    args.push("--status", status);
  }
  return args;
}

export class OnetaskgraphClient {
  readonly binaryPath: string;
  readonly cwd: string | undefined;
  readonly env: NodeJS.ProcessEnv;

  constructor(options: ClientOptions = {}) {
    this.binaryPath = requireBinaryPath(
      options.binaryPath ??
        options.env?.ONETASKGRAPH_BIN ??
        process.env.ONETASKGRAPH_BIN ??
        packagedBinary(),
    );
    this.cwd = options.cwd;
    this.env = { ...process.env, ...options.env };
    delete this.env.ONETASKGRAPH_BIN;
  }

  schema(): Promise<unknown> {
    return this.run("schema", []);
  }
  configShow(): Promise<EffectiveConfig> {
    return this.run("config show", []);
  }
  // Empty the local cache of `source`, or of every source configured with one.
  cacheClear(source?: string): Promise<CacheCleared> {
    return this.run(
      "cache clear",
      source === undefined ? [] : [stringOption("cacheClear", "source", source)],
    );
  }
  sourcesList(): Promise<SourceListings> {
    return this.run("sources list", []);
  }
  sourcesStatusOptions(
    source: string,
    options: { apply?: boolean } = {},
  ): Promise<StatusOptionsReport> {
    return this.run("sources status-options", [source, ...(options.apply ? ["--apply"] : [])]);
  }
  // A board answers with its fields, and a Linear source with the status names its
  // `status_mapping` gives each kind — created first where the source lacks them, with `apply`.
  sourcesFields(
    source: string,
    options: { apply?: boolean } = {},
  ): Promise<FieldsReport | StatusNamesReport> {
    return this.run("sources fields", [source, ...(options.apply ? ["--apply"] : [])]);
  }
  // Where an item with these repositories, written to `source`, would land — from configuration
  // alone, never from a source.
  sourcesRoute(
    source: string,
    options: { repositories?: string[]; classification?: Classification } = {},
  ): Promise<SourceRoute> {
    const args = [source];
    for (const repository of stringList("sourcesRoute", "repositories", options.repositories)) {
      args.push("--repository", repository);
    }
    if (options.classification !== undefined) {
      args.push("--classification", options.classification);
    }
    return this.run("sources route", args);
  }
  // Rewrite every item of `source` still held in a stored form its plugin no longer writes;
  // `dryRun` reports what would be rewritten and writes nothing. With `documentTitle` it records
  // as a document each item that template's text goes round the title of instead, leaving alone
  // the qualified ids `except` names. A report naming a failed item comes back too, on exit 1.
  sourcesMigrate(
    source: string,
    options: { dryRun?: boolean; documentTitle?: string; except?: string[] } = {},
  ): Promise<StoredFormsMigrated> {
    if (typeof source !== "string") {
      throw new TypeError("sourcesMigrate: source is not a string; next: name a configured source");
    }
    if (!isPlainObject(options)) {
      throw new TypeError(
        "sourcesMigrate: options is not a plain object; next: pass an options object",
      );
    }
    if (options.dryRun !== undefined && typeof options.dryRun !== "boolean") {
      throw new TypeError("sourcesMigrate: dryRun is not a boolean; next: pass true or false");
    }
    if (options.documentTitle !== undefined && typeof options.documentTitle !== "string") {
      throw new TypeError(
        "sourcesMigrate: documentTitle is not a string; next: pass a title template",
      );
    }
    const args = [source];
    if (options.documentTitle !== undefined) args.push("--document-title", options.documentTitle);
    for (const id of stringList("sourcesMigrate", "except", options.except)) {
      args.push("--except", id);
    }
    if (options.dryRun) args.push("--dry-run");
    return this.run("sources migrate", args);
  }
  // What `source`'s backend says is left of each rate-limit window it meters the source's
  // credential by, one reading per window as the backend reported it; a source with nothing to
  // report answers none. What the reading means is the caller's to decide.
  sourcesQuota(source: string): Promise<SourceQuota> {
    if (typeof source !== "string") {
      throw new TypeError("sourcesQuota: source is not a string; next: name a configured source");
    }
    return this.run("sources quota", [source]);
  }
  // Find the items of `source` already carrying a declared private term and rewrite what the
  // policy's replacements fix; `complete` reads the source whole, `dryRun` writes nothing.
  sourcesSanitize(
    source: string,
    options: Omit<WriteOptions, "sanitizeDryRun" | "termScope"> & {
      dryRun?: boolean;
      complete?: boolean;
    } = {},
  ): Promise<SweepReport> {
    if (typeof source !== "string") {
      throw new TypeError(
        "sourcesSanitize: source is not a string; next: name a configured source",
      );
    }
    if (!isPlainObject(options)) {
      throw new TypeError(
        "sourcesSanitize: options is not a plain object; next: pass an options object",
      );
    }
    if ("sanitizeDryRun" in options) {
      throw new TypeError("sourcesSanitize: use dryRun to preview a sweep");
    }
    if ("termScope" in options) {
      throw new TypeError("sourcesSanitize: scope is derived from the source");
    }
    // `as const` keeps each name the literal it is, for the message below.
    for (const [name, value] of [
      ["dryRun", options.dryRun],
      ["complete", options.complete],
    ] as const) {
      if (value !== undefined && typeof value !== "boolean") {
        throw new TypeError(`sourcesSanitize: ${name} is not a boolean; next: pass true or false`);
      }
    }
    return this.run("sources sanitize", [
      source,
      ...(options.dryRun ? ["--dry-run"] : []),
      ...(options.complete ? ["--complete"] : []),
      ...writePolicyFlags("sourcesSanitize", options),
    ]);
  }
  taskList(
    options: FilterOptions & {
      project?: string;
      noProject?: boolean;
      priorities?: Priority[];
      // An RFC 3339 instant with its offset: keep tasks with a comment created or last edited
      // at or after it.
      commentedSince?: string;
      // `<KEY>[/<SEGMENT>...]=<VALUE>`: keep tasks holding that string at that metadata key and
      // nested path. Every one must hold.
      metadata?: string[];
      // `<KEY>[/<SEGMENT>...]=<VALUE>`: keep tasks whose projected field — a GitHub board's
      // `metadata_fields` text field — holds that value now; on a source projecting nothing
      // there, the stored metadata is matched, as `metadata` matches it. Every one must hold.
      projected?: string[];
      // A qualified id, `<source>:<id>`: keep tasks copied from exactly that item.
      origin?: string;
      // With a qualified `project`, read every member project it names beside it.
      members?: boolean;
      // The status categories to leave out, as `statuses` names those to keep.
      notStatuses?: StatusCategory[];
    } = {},
  ): Promise<QueryResponseOfQualifiedTask> {
    if (options.members !== undefined && typeof options.members !== "boolean") {
      throw new TypeError("taskList: members must be a boolean");
    }
    const args: string[] = [];
    addFilters(args, options);
    if (options.project !== undefined) args.push("--project", options.project);
    if (options.noProject) args.push("--no-project");
    if (options.members) args.push("--members");
    for (const status of stringList("taskList", "notStatuses", options.notStatuses)) {
      args.push("--not-status", status);
    }
    for (const priority of options.priorities ?? []) args.push("--priority", priority);
    if (options.commentedSince !== undefined) {
      args.push("--commented-since", options.commentedSince);
    }
    for (const match of stringList("taskList", "metadata", options.metadata)) {
      args.push("--metadata", match);
    }
    for (const match of stringList("taskList", "projected", options.projected)) {
      args.push("--projected", match);
    }
    if (options.origin !== undefined) {
      args.push("--origin", stringOption("taskList", "origin", options.origin));
    }
    return this.run("task list", args);
  }
  // `pin` is a version of the task the caller holds: a source keeping a local cache answers
  // from it, with no request, when it holds the task at that version or a later one.
  taskShow(
    id: string,
    options: Pick<QueryOptions, "allowPartial"> & { noComments?: boolean; pin?: string } = {},
  ): Promise<TaskDetail> {
    if (options.noComments !== undefined && typeof options.noComments !== "boolean") {
      throw new TypeError("taskShow: noComments must be a boolean");
    }
    return this.run("task show", [
      id,
      ...(options.allowPartial ? ["--allow-partial"] : []),
      ...(options.noComments ? ["--no-comments"] : []),
      ...pinFlags("taskShow", options.pin),
    ]);
  }
  // Several tasks at once, each as `taskShow` answers it, in the order given. An id that
  // cannot be read carries why in its own detail's `errors`, which the binary reports with
  // exit 4 — a whole answer with part of it missing — so this resolves rather than throws.
  // `pins` maps a task's qualified id to a version of it the caller holds, as `taskShow`'s
  // `pin` does for one.
  taskShowMany(
    ids: string[],
    options: { noComments?: boolean; pins?: Record<string, string> } = {},
  ): Promise<TaskDetails> {
    if (options.noComments !== undefined && typeof options.noComments !== "boolean") {
      throw new TypeError("taskShowMany: noComments must be a boolean");
    }
    if (options.pins !== undefined && !isPlainObject(options.pins)) {
      throw new TypeError(
        "taskShowMany: pins is not an object; next: pass a plain object of id to version",
      );
    }
    const pins: string[] = [];
    for (const [id, version] of Object.entries(options.pins ?? {})) {
      pins.push("--pin", `${id}=${stringOption("taskShowMany", "pins", version)}`);
    }
    return this.run("task show-many", [
      ...ids,
      ...(options.noComments ? ["--no-comments"] : []),
      ...pins,
    ]);
  }
  taskCommentAdd(
    id: string,
    options: CommentAddOptions & { sanitizeDryRun?: false },
  ): Promise<CommentWritten>;
  taskCommentAdd(id: string, options: CommentAddOptions): Promise<CommentWritten | SanitizeDryRun>;
  taskCommentAdd(id: string, options: CommentAddOptions): Promise<CommentWritten | SanitizeDryRun> {
    const { args, input } = bodyArguments(options);
    if (options.author !== undefined) args.push("--author", options.author);
    args.push(...writePolicyFlags("taskCommentAdd", options));
    args.push(...expectFlags("taskCommentAdd", options));
    return this.run("task comment add", [id, ...args], input, options.sanitizeDryRun === true);
  }
  // Every comment `source`'s tasks hold that was made or edited at or after `since`, narrowed
  // as `taskList` narrows, with the watermark the next read starts from.
  taskComments(
    source: string,
    since: string,
    options: TaskCommentsOptions = {},
  ): Promise<CommentsSince> {
    return this.run("task comments", [source, ...taskCommentsFlags(since, options)]);
  }
  taskCommentList(id: string, options: { pin?: string } = {}): Promise<CommentList> {
    return this.run("task comment list", [id, ...pinFlags("taskCommentList", options.pin)]);
  }
  taskCommentEdit(
    id: string,
    commentId: string,
    options: CommentBodyOptions & { sanitizeDryRun?: false },
  ): Promise<CommentWritten>;
  taskCommentEdit(
    id: string,
    commentId: string,
    options: CommentBodyOptions,
  ): Promise<CommentWritten | SanitizeDryRun>;
  taskCommentEdit(
    id: string,
    commentId: string,
    options: CommentBodyOptions,
  ): Promise<CommentWritten | SanitizeDryRun> {
    const { args, input } = bodyArguments(options);
    args.push(...writePolicyFlags("taskCommentEdit", options));
    args.push(...expectFlags("taskCommentEdit", options));
    return this.run(
      "task comment edit",
      [id, commentId, ...args],
      input,
      options.sanitizeDryRun === true,
    );
  }
  taskCommentDelete(
    id: string,
    commentId: string,
    options: ExpectOptions = {},
  ): Promise<DeletedComment> {
    return this.run("task comment delete", [
      id,
      commentId,
      ...expectFlags("taskCommentDelete", options),
    ]);
  }
  // `duplicateOf` closes the task as a duplicate of that task, the survivor — only beside
  // `cancelled`, which the binary refuses any other category with.
  taskStatusSet(
    id: string,
    category: StatusCategory,
    options?: (WriteOptions & ExpectOptions & { duplicateOf?: string }) & {
      sanitizeDryRun?: false;
    },
  ): Promise<TaskStatusSet>;
  taskStatusSet(
    id: string,
    category: StatusCategory,
    options?: WriteOptions & ExpectOptions & { duplicateOf?: string },
  ): Promise<TaskStatusSet | SanitizeDryRun>;
  taskStatusSet(
    id: string,
    category: StatusCategory,
    options: WriteOptions & ExpectOptions & { duplicateOf?: string } = {},
  ): Promise<TaskStatusSet | SanitizeDryRun> {
    const duplicateOf =
      options.duplicateOf === undefined
        ? []
        : ["--duplicate-of", stringOption("taskStatusSet", "duplicateOf", options.duplicateOf)];
    return this.run(
      "task status set",
      [
        id,
        category,
        ...duplicateOf,
        ...writePolicyFlags("taskStatusSet", options),
        ...expectFlags("taskStatusSet", options),
      ],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  // Bring every card of `source` in line with its issue's closure, writing only the card; a
  // source whose status is its closure answers no items and is sent no request.
  taskStatusReconcile(
    source: string,
    options?: (WriteOptions & { dryRun?: boolean }) & { sanitizeDryRun?: false },
  ): Promise<StatusesReconciled>;
  taskStatusReconcile(
    source: string,
    options?: WriteOptions & { dryRun?: boolean },
  ): Promise<StatusesReconciled | SanitizeDryRun>;
  taskStatusReconcile(
    source: string,
    options: WriteOptions & { dryRun?: boolean } = {},
  ): Promise<StatusesReconciled | SanitizeDryRun> {
    const args = ["--source", stringOption("taskStatusReconcile", "source", source)];
    if (options.dryRun !== undefined && typeof options.dryRun !== "boolean") {
      throw new TypeError("taskStatusReconcile: dryRun must be a boolean");
    }
    if (options.dryRun) args.push("--dry-run");
    return this.run(
      "task status reconcile",
      [...args, ...writePolicyFlags("taskStatusReconcile", options)],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  // Move to `done` every item the configured sources hold for `issues`, each `owner/name#N`.
  // Every configured source is asked unless `sources` narrows them.
  taskStatusComplete(
    issues: string[],
    options?: (WriteOptions & { sources?: string[]; dryRun?: boolean }) & {
      sanitizeDryRun?: false;
    },
  ): Promise<IssuesCompleted>;
  taskStatusComplete(
    issues: string[],
    options?: WriteOptions & { sources?: string[]; dryRun?: boolean },
  ): Promise<IssuesCompleted | SanitizeDryRun>;
  taskStatusComplete(
    issues: string[],
    options: WriteOptions & { sources?: string[]; dryRun?: boolean } = {},
  ): Promise<IssuesCompleted | SanitizeDryRun> {
    const args: string[] = [];
    for (const issue of stringList("taskStatusComplete", "issues", issues)) {
      args.push("--issue", issue);
    }
    for (const source of stringList("taskStatusComplete", "sources", options.sources)) {
      args.push("--source", source);
    }
    if (options.dryRun !== undefined && typeof options.dryRun !== "boolean") {
      throw new TypeError("taskStatusComplete: dryRun must be a boolean");
    }
    if (options.dryRun) args.push("--dry-run");
    return this.run(
      "task status complete",
      [...args, ...writePolicyFlags("taskStatusComplete", options)],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  taskPrioritySet(
    id: string,
    priority: Priority,
    options?: (WriteOptions & ExpectOptions) & { sanitizeDryRun?: false },
  ): Promise<TaskPrioritySet>;
  taskPrioritySet(
    id: string,
    priority: Priority,
    options?: WriteOptions & ExpectOptions,
  ): Promise<TaskPrioritySet | SanitizeDryRun>;
  taskPrioritySet(
    id: string,
    priority: Priority,
    options: WriteOptions & ExpectOptions = {},
  ): Promise<TaskPrioritySet | SanitizeDryRun> {
    return this.run(
      "task priority set",
      [
        id,
        priority,
        ...writePolicyFlags("taskPrioritySet", options),
        ...expectFlags("taskPrioritySet", options),
      ],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  // `file` is read by the binary byte for byte, and its bytes replace the task's content.
  taskContentSet(
    id: string,
    file: string,
    options?: (WriteOptions & ExpectOptions) & { sanitizeDryRun?: false },
  ): Promise<TaskContentSet>;
  taskContentSet(
    id: string,
    file: string,
    options?: WriteOptions & ExpectOptions,
  ): Promise<TaskContentSet | SanitizeDryRun>;
  taskContentSet(
    id: string,
    file: string,
    options: WriteOptions & ExpectOptions = {},
  ): Promise<TaskContentSet | SanitizeDryRun> {
    return this.run(
      "task content set",
      [
        id,
        "--file",
        file,
        ...writePolicyFlags("taskContentSet", options),
        ...expectFlags("taskContentSet", options),
      ],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  // `value` is the JSON text the binary parses strictly, exactly the word the command line takes.
  taskMetadataSet(
    id: string,
    key: string,
    value: string,
    options?: (WriteOptions & ExpectOptions) & { sanitizeDryRun?: false },
  ): Promise<MetadataSet>;
  taskMetadataSet(
    id: string,
    key: string,
    value: string,
    options?: WriteOptions & ExpectOptions,
  ): Promise<MetadataSet | SanitizeDryRun>;
  taskMetadataSet(
    id: string,
    key: string,
    value: string,
    options: WriteOptions & ExpectOptions = {},
  ): Promise<MetadataSet | SanitizeDryRun> {
    return this.run(
      "task metadata set",
      [
        id,
        key,
        value,
        ...writePolicyFlags("taskMetadataSet", options),
        ...expectFlags("taskMetadataSet", options),
      ],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  // One targeted update of one task: at least one field has to be named.
  // Assign one task to `person`, replacing every person it held — or, with none, to nobody —
  // on a source whose configuration sets `assignees: true`.
  taskAssigneeSet(
    id: string,
    person?: string,
    options?: WriteOptions & HeldOptions & { sanitizeDryRun?: false },
  ): Promise<TaskAssigneeSet>;
  taskAssigneeSet(
    id: string,
    person?: string,
    options?: WriteOptions & HeldOptions,
  ): Promise<TaskAssigneeSet | SanitizeDryRun>;
  taskAssigneeSet(
    id: string,
    person?: string,
    options: WriteOptions & HeldOptions = {},
  ): Promise<TaskAssigneeSet | SanitizeDryRun> {
    return this.run(
      "task assignee set",
      [
        id,
        ...(person === undefined ? [] : [stringOption("taskAssigneeSet", "person", person)]),
        ...(options.ifVersion === undefined
          ? []
          : ["--if-version", stringOption("taskAssigneeSet", "ifVersion", options.ifVersion)]),
        ...writePolicyFlags("taskAssigneeSet", options),
      ],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  taskUpdate(
    id: string,
    options: TaskUpdateOptions & { sanitizeDryRun?: false },
  ): Promise<TaskUpdated>;
  taskUpdate(id: string, options: TaskUpdateOptions): Promise<TaskUpdated | SanitizeDryRun>;
  taskUpdate(id: string, options: TaskUpdateOptions): Promise<TaskUpdated | SanitizeDryRun> {
    return this.run(
      "task update",
      [id, ...taskUpdateFlags(options)],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  taskDeps(id: string, options: DependencyOptions = {}): Promise<QueryResponseOfQualifiedEdge> {
    const args = [id];
    addPage(args, options);
    if (options.direction) args.push("--direction", options.direction);
    return this.run("task deps", args);
  }
  taskCopy(
    ids: string[],
    to: string,
    options?: TaskCopyOptions & { sanitizeDryRun?: false },
  ): Promise<CopyReport>;
  taskCopy(
    ids: string[],
    to: string,
    options?: TaskCopyOptions,
  ): Promise<CopyReport | SanitizeDryRun>;
  taskCopy(
    ids: string[],
    to: string,
    options: TaskCopyOptions = {},
  ): Promise<CopyReport | SanitizeDryRun> {
    return this.run(
      "task copy",
      [...ids, "--to", to, ...taskCopyFlags(options)],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  // Where `task copy --to <to>` would land each task, writing nothing: `noCounterpart` looks no
  // counterpart up, and `targetNative` names the one task's counterpart by its native id where
  // it is placed. The binary refuses the two together, and `targetNative` beside several ids.
  taskLocate(
    ids: string[],
    options: { to: string; noCounterpart?: boolean; targetNative?: string },
  ): Promise<LocateReport> {
    if (options.noCounterpart !== undefined && typeof options.noCounterpart !== "boolean") {
      throw new TypeError("taskLocate: noCounterpart must be a boolean");
    }
    return this.run("task locate", [
      ...ids,
      "--to",
      stringOption("taskLocate", "to", options.to),
      ...(options.noCounterpart ? ["--no-counterpart"] : []),
      ...(options.targetNative === undefined
        ? []
        : ["--target-native", stringOption("taskLocate", "targetNative", options.targetNative)]),
    ]);
  }
  projectList(
    options: FilterOptions & {
      // `<KEY>[/<SEGMENT>...]=<VALUE>`, as `taskList` takes it: keep projects holding that
      // string at that metadata key and nested path. Every one must hold.
      metadata?: string[];
    } = {},
  ): Promise<QueryResponseOfQualifiedProject> {
    const args: string[] = [];
    addFilters(args, options);
    for (const match of stringList("projectList", "metadata", options.metadata)) {
      args.push("--metadata", match);
    }
    return this.run("project list", args);
  }
  // `pin` is a version of the project the caller holds, as `taskShow`'s is of a task.
  projectShow(
    id: string,
    options: Pick<QueryOptions, "allowPartial"> & { pin?: string } = {},
  ): Promise<QueryResponseOfQualifiedProject> {
    return this.run("project show", [
      id,
      ...(options.allowPartial ? ["--allow-partial"] : []),
      ...pinFlags("projectShow", options.pin),
    ]);
  }
  projectDeps(id: string, options: DependencyOptions = {}): Promise<QueryResponseOfQualifiedEdge> {
    const args = [id];
    addPage(args, options);
    if (options.direction) args.push("--direction", options.direction);
    return this.run("project deps", args);
  }
  // The JSON form, always: the Mermaid text is for a renderer, and what a program reads is the
  // document that says which task each node is.
  projectGraph(id: string, options: ProjectGraphOptions = {}): Promise<ProjectGraph> {
    const args = [id, "--format", "json"];
    if (options.direction !== undefined) args.push("--direction", options.direction);
    if (options.groupBy !== undefined) {
      if (typeof options.groupBy !== "string" || options.groupBy.length === 0) {
        throw new TypeError("projectGraph: groupBy must be a non-empty metadata key");
      }
      args.push("--group-by", options.groupBy);
    }
    if (options.complete) args.push("--complete");
    return this.run("project graph", args);
  }
  projectCopy(
    id: string,
    to: string,
    options?: ProjectCopyOptions & {
      sanitizeDryRun?: false;
    },
  ): Promise<CopyReport>;
  projectCopy(
    id: string,
    to: string,
    options?: ProjectCopyOptions,
  ): Promise<CopyReport | SanitizeDryRun>;
  projectCopy(
    id: string,
    to: string,
    // `membersOnly` copies the named `members` into the project the destination already holds,
    // leaving that project unread and unwritten; it is refused without a member. `documents`
    // copies the documents filed under the project too, in the same copy.
    options: ProjectCopyOptions = {},
  ): Promise<CopyReport | SanitizeDryRun> {
    const args = [id, "--to", to, ...projectCopyFlags(options)];
    return this.run("project copy", args, undefined, options.sanitizeDryRun === true);
  }
  projectMetadataSet(
    id: string,
    key: string,
    value: string,
    options?: WriteOptions & { sanitizeDryRun?: false },
  ): Promise<MetadataSet>;
  projectMetadataSet(
    id: string,
    key: string,
    value: string,
    options?: WriteOptions,
  ): Promise<MetadataSet | SanitizeDryRun>;
  projectMetadataSet(
    id: string,
    key: string,
    value: string,
    options: WriteOptions = {},
  ): Promise<MetadataSet | SanitizeDryRun> {
    return this.run(
      "project metadata set",
      [id, key, value, ...writePolicyFlags("projectMetadataSet", options)],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  // Set one project's status and nothing else about it; a project delivers no task, so nothing
  // is kept in step after it.
  projectStatusSet(
    id: string,
    category: StatusCategory,
    options?: WriteOptions & { sanitizeDryRun?: false },
  ): Promise<ProjectStatusSet>;
  projectStatusSet(
    id: string,
    category: StatusCategory,
    options?: WriteOptions,
  ): Promise<ProjectStatusSet | SanitizeDryRun>;
  projectStatusSet(
    id: string,
    category: StatusCategory,
    options: WriteOptions = {},
  ): Promise<ProjectStatusSet | SanitizeDryRun> {
    return this.run(
      "project status set",
      [id, category, ...writePolicyFlags("projectStatusSet", options)],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  documentList(
    options: DocumentFilterOptions & {
      project?: string;
      noProject?: boolean;
      // `<KEY>[/<SEGMENT>...]=<VALUE>`, as `taskList` takes it: keep documents holding that
      // string at that metadata key and nested path. Every one must hold.
      metadata?: string[];
    } = {},
  ): Promise<QueryResponseOfQualifiedDocument> {
    const args: string[] = [];
    addFilters(args, options);
    if (options.project !== undefined) args.push("--project", options.project);
    if (options.noProject) args.push("--no-project");
    for (const match of stringList("documentList", "metadata", options.metadata)) {
      args.push("--metadata", match);
    }
    return this.run("document list", args);
  }
  // `pin` is a version of the document the caller holds, as `taskShow`'s is of a task.
  documentShow(
    id: string,
    options: Pick<QueryOptions, "allowPartial"> & { pin?: string } = {},
  ): Promise<DocumentDetail> {
    return this.run("document show", [
      id,
      ...(options.allowPartial ? ["--allow-partial"] : []),
      ...pinFlags("documentShow", options.pin),
    ]);
  }
  // A document has no comments, so a document copy carries none.
  documentCopy(
    ids: string[],
    to: string,
    options?: Omit<CopyOptions, "comments"> & { sanitizeDryRun?: false },
  ): Promise<CopyReport>;
  documentCopy(
    ids: string[],
    to: string,
    options?: Omit<CopyOptions, "comments">,
  ): Promise<CopyReport | SanitizeDryRun>;
  documentCopy(
    ids: string[],
    to: string,
    options: Omit<CopyOptions, "comments"> = {},
  ): Promise<CopyReport | SanitizeDryRun> {
    return this.run(
      "document copy",
      [...ids, "--to", to, ...copyFlags("documentCopy", options)],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  documentMetadataSet(
    id: string,
    key: string,
    value: string,
    options?: WriteOptions & { sanitizeDryRun?: false },
  ): Promise<MetadataSet>;
  documentMetadataSet(
    id: string,
    key: string,
    value: string,
    options?: WriteOptions,
  ): Promise<MetadataSet | SanitizeDryRun>;
  documentMetadataSet(
    id: string,
    key: string,
    value: string,
    options: WriteOptions = {},
  ): Promise<MetadataSet | SanitizeDryRun> {
    return this.run(
      "document metadata set",
      [id, key, value, ...writePolicyFlags("documentMetadataSet", options)],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  // Record one attestation on one task, replacing the record of its kind.
  taskAttest(
    id: string,
    kind: string,
    by: string,
    bar: string,
    options?: AttestOptions & { sanitizeDryRun?: false },
  ): Promise<Attested>;
  taskAttest(
    id: string,
    kind: string,
    by: string,
    bar: string,
    options?: AttestOptions,
  ): Promise<Attested | SanitizeDryRun>;
  taskAttest(
    id: string,
    kind: string,
    by: string,
    bar: string,
    options: AttestOptions = {},
  ): Promise<Attested | SanitizeDryRun> {
    return this.run(
      "task attest",
      [id, ...attestFlags("taskAttest", kind, by, bar, options)],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  // Record one attestation on one project, replacing the record of its kind.
  projectAttest(
    id: string,
    kind: string,
    by: string,
    bar: string,
    options?: AttestOptions & { sanitizeDryRun?: false },
  ): Promise<Attested>;
  projectAttest(
    id: string,
    kind: string,
    by: string,
    bar: string,
    options?: AttestOptions,
  ): Promise<Attested | SanitizeDryRun>;
  projectAttest(
    id: string,
    kind: string,
    by: string,
    bar: string,
    options: AttestOptions = {},
  ): Promise<Attested | SanitizeDryRun> {
    return this.run(
      "project attest",
      [id, ...attestFlags("projectAttest", kind, by, bar, options)],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  // Record one attestation on one document, replacing the record of its kind.
  documentAttest(
    id: string,
    kind: string,
    by: string,
    bar: string,
    options?: AttestOptions & { sanitizeDryRun?: false },
  ): Promise<Attested>;
  documentAttest(
    id: string,
    kind: string,
    by: string,
    bar: string,
    options?: AttestOptions,
  ): Promise<Attested | SanitizeDryRun>;
  documentAttest(
    id: string,
    kind: string,
    by: string,
    bar: string,
    options: AttestOptions = {},
  ): Promise<Attested | SanitizeDryRun> {
    return this.run(
      "document attest",
      [id, ...attestFlags("documentAttest", kind, by, bar, options)],
      undefined,
      options.sanitizeDryRun === true,
    );
  }
  // Check one kind of attestation on one task: resolves with the check whether it is valid or
  // not, and `state` says which.
  taskAttestationCheck(
    id: string,
    kind: string,
    options: AttestationCheckOptions = {},
  ): Promise<AttestationCheck> {
    return this.run("task attestation check", [
      id,
      ...checkFlags("taskAttestationCheck", kind, options),
    ]);
  }
  // The version-1 digest of one task's authored content: the `content_digest` a `digest_version`
  // 1 attestation records for the same content and the same `exclude` keys, the same bytes in
  // every release; a record this release writes is version 2. Reads, writes nothing.
  taskDigest(id: string, options: { exclude?: string[] } = {}): Promise<TaskContentDigest> {
    if (!isPlainObject(options)) {
      throw new TypeError(
        "taskDigest: options is not an object; next: pass them as a plain object",
      );
    }
    const args = [stringOption("taskDigest", "id", id)];
    for (const key of stringList("taskDigest", "exclude", options.exclude)) {
      args.push("--exclude", key);
    }
    return this.run("task digest", args);
  }
  documentAttestationCheck(
    id: string,
    kind: string,
    options: AttestationCheckOptions = {},
  ): Promise<AttestationCheck> {
    return this.run("document attestation check", [
      id,
      ...checkFlags("documentAttestationCheck", kind, options),
    ]);
  }
  // The key `kind` and `bar` make of the document's content as it reads now; writes nothing.
  // With `contentDigest`, a document this host holds at that digest is asked about nowhere.
  documentApprovalSnapshot(
    id: string,
    kind: string,
    bar: string,
    options: { contentDigest?: string } = {},
  ): Promise<DocumentApproval> {
    const method = "documentApprovalSnapshot";
    return this.run("document approval snapshot", [
      id,
      "--kind",
      stringOption(method, "kind", kind),
      "--bar",
      stringOption(method, "bar", bar),
      ...(options.contentDigest === undefined
        ? []
        : ["--content-digest", stringOption(method, "contentDigest", options.contentDigest)]),
    ]);
  }
  // Record `kind`'s attestation when the request's key is still the document's: resolves with
  // that key once it is written, and with the document's current key, nothing written, when
  // the content or the bar has moved.
  documentApprovalRecord(
    request: DocumentApprovalRequest,
    kind: string,
    bar: string,
    options: Pick<WriteOptions, "termScope"> = {},
  ): Promise<DocumentApproval> {
    const method = "documentApprovalRecord";
    return this.run(
      "document approval record",
      [
        "--kind",
        stringOption(method, "kind", kind),
        "--bar",
        stringOption(method, "bar", bar),
        "--input",
        "-",
        ...writePolicyFlags(method, options),
      ],
      jsonDocument(request, method, "request"),
    );
  }
  // Remove the `kind` attestation the request's key made, or confirm none is there; one a
  // different key made is refused and left.
  documentApprovalUndo(
    request: DocumentApprovalRequest,
    kind: string,
    options: Pick<WriteOptions, "termScope"> = {},
  ): Promise<DocumentApproval> {
    const method = "documentApprovalUndo";
    return this.run(
      "document approval undo",
      [
        "--kind",
        stringOption(method, "kind", kind),
        "--input",
        "-",
        ...writePolicyFlags(method, options),
      ],
      jsonDocument(request, method, "request"),
    );
  }
  // The project's own record, or with `tasks: true` one entry per task of the project.
  projectAttestationCheck(
    id: string,
    kind: string,
    options: AttestationCheckOptions & ProjectAttestationTaskFilters & { tasks?: boolean } = {},
  ): Promise<AttestationCheck | ProjectAttestationCheck> {
    const method = "projectAttestationCheck";
    const args = [id, ...checkFlags(method, kind, options)];
    if (flagOption(method, "tasks", options.tasks)) args.push("--tasks");
    for (const status of stringList(method, "statuses", options.statuses)) {
      args.push("--status", status);
    }
    for (const status of stringList(method, "notStatuses", options.notStatuses)) {
      args.push("--not-status", status);
    }
    for (const state of stringList(method, "states", options.states)) args.push("--state", state);
    return this.run("project attestation check", args);
  }
  projectAttestationCheckAll(
    id: string,
    requirements: string[],
    options: ProjectAttestationTaskFilters & { metadata?: string[] } = {},
  ): Promise<ProjectAttestationBatch> {
    const method = "projectAttestationCheckAll";
    const args = [stringOption(method, "id", id)];
    for (const requirement of stringList(method, "requirements", requirements))
      args.push("--require", requirement);
    for (const status of stringList(method, "statuses", options.statuses))
      args.push("--status", status);
    for (const status of stringList(method, "notStatuses", options.notStatuses))
      args.push("--not-status", status);
    for (const state of stringList(method, "states", options.states)) args.push("--state", state);
    for (const metadata of stringList(method, "metadata", options.metadata))
      args.push("--metadata", metadata);
    return this.run("project attestation check-all", args);
  }
  labelList(options: QueryOptions = {}): Promise<QueryResponseOfQualifiedLabel> {
    const args: string[] = [];
    addQuery(args, options);
    return this.run("label list", args);
  }
  search(
    text: string,
    options: QueryOptions & {
      fields?: "title" | "content" | "both";
      kind?: "task" | "project" | "both";
    } = {},
  ): Promise<QueryResponseOfSearchHit> {
    const args = [text];
    addQuery(args, options);
    if (options.fields) args.push("--in", options.fields);
    if (options.kind) args.push("--kind", options.kind);
    return this.run("search", args);
  }

  // `file` may be left out when `templateLoader` names the template in its place.
  async templateVariables(
    file?: string,
    options: TemplateOptions & { templateLoader?: string } = {},
  ): Promise<TemplateVariables> {
    return this.run("template variables", [
      ...templateOperand("templateVariables", file, options),
      ...searchPathFlags(options),
      ...loaderFlags("templateVariables", options),
    ]);
  }
  // The answers go over standard input as JSON, which is YAML, so no file is written for them.
  async templateRender(
    file?: string,
    options: TemplateRenderOptions = {},
  ): Promise<RenderedTemplate> {
    const args = [
      ...templateOperand("templateRender", file, options),
      ...searchPathFlags(options),
      ...loaderFlags("templateRender", options),
      ...varFlags("templateRender", options.vars),
    ];
    if (options.answers === undefined) return this.run("template render", args);
    const document = answersDocument(options.answers);
    args.push("--answers", "-");
    return this.run("template render", args, document);
  }
  // Hold answers to a template's declared variables without rendering it. Answers the binary
  // refuses resolve too, `valid: false` with the refusal's kind, variable and pointer; a
  // template that cannot be loaded rejects.
  async templateValidate(
    file?: string,
    options: TemplateValidateOptions = {},
  ): Promise<TemplateValidation> {
    const args = [
      ...templateOperand("templateValidate", file, options),
      ...searchPathFlags(options),
      ...loaderFlags("templateValidate", options),
      ...varFlags("templateValidate", options.vars),
    ];
    if (options.partial !== undefined && typeof options.partial !== "boolean") {
      throw new TypeError("templateValidate: partial must be a boolean");
    }
    if (options.partial) args.push("--partial");
    if (options.answers === undefined) return this.run("template validate", args);
    const document = answersDocument(options.answers);
    args.push("--answers", "-");
    return this.run("template validate", args, document);
  }

  // Create a task from a template, a loader document, `bodyFile` or `body`; it answers as
  // `taskShow` does, and records `onetaskgraph.template` provenance when rendered.
  taskCreate(
    source: string,
    project: string,
    title: string,
    options?: TaskCreateOptions & { sanitizeDryRun?: false },
  ): Promise<TaskDetail>;
  taskCreate(
    source: string,
    project: string,
    title: string,
    options?: TaskCreateOptions,
  ): Promise<TaskDetail | SanitizeDryRun>;
  async taskCreate(
    source: string,
    project: string,
    title: string,
    options: TaskCreateOptions = {},
  ): Promise<TaskDetail | SanitizeDryRun> {
    const { args, input } = createArguments(
      "taskCreate",
      ["--project", project, "--title", title],
      options,
    );
    if (options.status !== undefined) args.push("--status", options.status);
    for (const id of stringList("taskCreate", "dependsOn", options.dependsOn)) {
      args.push("--depends-on", id);
    }
    for (const id of stringList("taskCreate", "delivers", options.delivers)) {
      args.push("--delivers", id);
    }
    if (options.assignee !== undefined) {
      args.push("--assignee", stringOption("taskCreate", "assignee", options.assignee));
    }
    args.push(...assetFlags("taskCreate", options));
    return this.run("task create", [source, ...args], input, options.sanitizeDryRun === true);
  }
  // Regenerate one task in place from its template, over its stored answers, keeping every
  // stored image asset its new content still references and storing `assets` with it.
  taskRender(
    id: string,
    options?: ItemRenderOptions & { sanitizeDryRun?: false },
  ): Promise<Regenerated>;
  taskRender(id: string, options?: ItemRenderOptions): Promise<Regenerated | SanitizeDryRun>;
  async taskRender(
    id: string,
    options: ItemRenderOptions = {},
  ): Promise<Regenerated | SanitizeDryRun> {
    const [command, args, input] = renderInvocation("task render", "taskRender", id, options);
    return this.run(
      command,
      [...args, ...assetFlags("taskRender", options)],
      input,
      options.sanitizeDryRun === true,
    );
  }
  taskAnswers(id: string): Promise<TemplateAnswers> {
    return this.run("task answers", [id]);
  }
  // Write every image asset one task holds into `outputDir`, each under the name its content
  // references it by, and answer with the names written.
  taskAssets(id: string, outputDir: string): Promise<TaskAssetNames> {
    return this.run("task assets", [id, "--output-dir", outputDir]);
  }
  // Many narrowed searches of `source` in one call, each answered under its own key with every
  // matching task across every page. The request is written to the binary's standard input.
  taskFind(source: string, request: FindRequest): Promise<FoundTasks> {
    return this.run(
      "task find",
      [source, "--queries", "-"],
      jsonDocument(request, "taskFind", "request"),
    );
  }
  // Many held updates of `source`'s tasks in one call, each answered on its own.
  taskUpdateMany(
    source: string,
    batch: UpdateBatch,
    options: WriteOptions & { sanitizeDryRun?: false } = {},
  ): Promise<TasksUpdated> {
    return this.run(
      "task update-many",
      [source, "--input", "-", ...writePolicyFlags("taskUpdateMany", options)],
      jsonDocument(batch, "taskUpdateMany", "batch"),
    );
  }
  // Many comments on `source`'s tasks in one call, each answered on its own.
  taskCommentAddMany(
    source: string,
    batch: CommentBatch,
    options: WriteOptions & { sanitizeDryRun?: false } = {},
  ): Promise<CommentsAdded> {
    return this.run(
      "task comment add-many",
      [source, "--input", "-", ...writePolicyFlags("taskCommentAddMany", options)],
      jsonDocument(batch, "taskCommentAddMany", "batch"),
    );
  }
  // Many parents set or removed in one call, each edge answered on its own.
  taskParentSetMany(batch: ParentBatch): Promise<ParentsSet> {
    return this.run(
      "task parent set-many",
      ["--input", "-"],
      jsonDocument(batch, "taskParentSetMany", "batch"),
    );
  }
  // Many typed links added in one call, each answered on its own.
  taskLinkAddMany(batch: LinkBatch): Promise<LinksWritten> {
    return this.run(
      "task link add-many",
      ["--input", "-"],
      jsonDocument(batch, "taskLinkAddMany", "batch"),
    );
  }
  // Many typed links removed in one call, each answered on its own.
  taskLinkRemoveMany(batch: LinkBatch): Promise<LinksWritten> {
    return this.run(
      "task link remove-many",
      ["--input", "-"],
      jsonDocument(batch, "taskLinkRemoveMany", "batch"),
    );
  }
  // The parent, children and links of each task `ids` names; `complete` refuses an answer
  // whose children were not read whole.
  taskRelations(ids: string[], options: { complete?: boolean } = {}): Promise<TaskRelations> {
    return this.run("task relations", [
      ...ids.map((id) => stringOption("taskRelations", "ids", id)),
      ...(flagOption("taskRelations", "complete", options.complete) ? ["--complete"] : []),
    ]);
  }
  // Project one human task from the `HumanTaskProjection` request at `input`, a file path or
  // `-` for standard input: created once by its `item_id`, and settled once at a terminal state.
  taskProjectHuman(input: string): Promise<HumanTaskProjected> {
    return this.run("task project-human", [
      "--input",
      stringOption("taskProjectHuman", "input", input),
    ]);
  }
  // Create — or, with `id` naming one the source holds, replace — a project, its description
  // rendered from a template or given as it is; it answers as `projectShow` does. A template
  // declaring `members` creates every member task too; `dryRun` answers the plan instead.
  projectCreate(
    source: string,
    id: NativeId,
    title: string,
    options: ProjectCreateOptions & { dryRun: true; sanitizeDryRun?: false },
  ): Promise<PlannedProject>;
  projectCreate(
    source: string,
    id: NativeId,
    title: string,
    options?: ProjectCreateOptions & { dryRun?: false; sanitizeDryRun?: false },
  ): Promise<QueryResponseOfQualifiedProject>;
  projectCreate(
    source: string,
    id: NativeId,
    title: string,
    options?: ProjectCreateOptions,
  ): Promise<QueryResponseOfQualifiedProject | PlannedProject | SanitizeDryRun>;
  async projectCreate(
    source: string,
    id: NativeId,
    title: string,
    options: ProjectCreateOptions = {},
  ): Promise<QueryResponseOfQualifiedProject | PlannedProject | SanitizeDryRun> {
    const { args, input } = createArguments(
      "projectCreate",
      ["--id", id, "--title", title],
      options,
    );
    if (options.status !== undefined) args.push("--status", options.status);
    if (flagOption("projectCreate", "dryRun", options.dryRun)) args.push("--dry-run");
    return this.run("project create", [source, ...args], input, options.sanitizeDryRun === true);
  }
  // Regenerate one project's description in place from its template, over its stored answers.
  projectRender(
    id: string,
    options?: RenderOptions & { sanitizeDryRun?: false },
  ): Promise<Regenerated>;
  projectRender(id: string, options?: RenderOptions): Promise<Regenerated | SanitizeDryRun>;
  async projectRender(
    id: string,
    options: RenderOptions = {},
  ): Promise<Regenerated | SanitizeDryRun> {
    const [command, args, input] = renderInvocation("project render", "projectRender", id, options);
    return this.run(command, args, input, options.sanitizeDryRun === true);
  }
  projectAnswers(id: string): Promise<TemplateAnswers> {
    return this.run("project answers", [id]);
  }
  // Create — or, with `id` naming one the source holds, replace — a project document.
  documentCreate(
    source: string,
    project: string,
    title: string,
    options?: DocumentCreateOptions & { sanitizeDryRun?: false },
  ): Promise<DocumentDetail>;
  documentCreate(
    source: string,
    project: string,
    title: string,
    options?: DocumentCreateOptions,
  ): Promise<DocumentDetail | SanitizeDryRun>;
  async documentCreate(
    source: string,
    project: string,
    title: string,
    options: DocumentCreateOptions = {},
  ): Promise<DocumentDetail | SanitizeDryRun> {
    const { args, input } = createArguments(
      "documentCreate",
      ["--project", project, "--title", title],
      options,
    );
    if (options.id !== undefined) args.push("--id", options.id);
    args.push(...assetFlags("documentCreate", options));
    return this.run("document create", [source, ...args], input, options.sanitizeDryRun === true);
  }
  documentRender(
    id: string,
    options?: ItemRenderOptions & { sanitizeDryRun?: false },
  ): Promise<Regenerated>;
  documentRender(id: string, options?: ItemRenderOptions): Promise<Regenerated | SanitizeDryRun>;
  async documentRender(
    id: string,
    options: ItemRenderOptions = {},
  ): Promise<Regenerated | SanitizeDryRun> {
    const [command, args, input] = renderInvocation(
      "document render",
      "documentRender",
      id,
      options,
    );
    return this.run(
      command,
      [...args, ...assetFlags("documentRender", options)],
      input,
      options.sanitizeDryRun === true,
    );
  }
  documentAnswers(id: string): Promise<TemplateAnswers> {
    return this.run("document answers", [id]);
  }

  private run<T>(
    command: string,
    args: string[],
    input?: string,
    allowSanitization = false,
  ): Promise<T> {
    // Every call is non-interactive: a library caller has no terminal to be asked on, and a
    // command that would prompt refuses what it was not given instead of waiting.
    const commandArgs = [...command.split(" "), ...args, "--json", "--no-interactive"];
    return new Promise((resolvePromise, reject) => {
      // Standard input is always a pipe, written with the body when there is one and closed
      // at once either way: a command that reads a body there must never wait on this
      // process's own input, and one given none reads an empty body and says so.
      const child = spawn(this.binaryPath, commandArgs, {
        cwd: this.cwd,
        env: this.env,
        stdio: ["pipe", "pipe", "pipe"],
      });
      child.stdin.on("error", () => {});
      child.stdin.end(input ?? "");
      let stdout = "";
      let stderr = "";
      child.stdout.setEncoding("utf8").on("data", (chunk: string) => {
        stdout += chunk;
      });
      child.stderr.setEncoding("utf8").on("data", (chunk: string) => {
        stderr += chunk;
      });
      child.on("error", () => reject(new OnetaskgraphExecutionError(null)));
      child.on("close", (code) => {
        // An exit this command does not answer with is an execution failure whatever
        // stdout holds: under `--json` a failed command also writes its failure document
        // there, which is not the response this command's schema describes.
        // A sweep answers its report on exit 1 (left unfixable or in conflict) and 3
        // (coverage incomplete); its refusals write a failure document, which has no
        // `coverage` and is refused below as the failure it is.
        // A check answers its record on exit 3 when it is not valid — void or absent.
        const reporting =
          ((command === "sources sanitize" && (code === 1 || code === 3)) ||
            (command === "sources migrate" && code === 1) ||
            ((command.endsWith(" attestation check") ||
              command === "project attestation check-all") &&
              code === 3) ||
            // A validation answers its refusal on exit 2, when the answers do not conform.
            (command === "template validate" && code === 2)) &&
          !("failure" in (safeParse(stdout) ?? { failure: true }));
        if (
          stdout.length === 0 ||
          (code !== 0 && !reporting && (code !== 4 || !partialResponseCommands.has(command)))
        ) {
          reject(new OnetaskgraphExecutionError(code, stderr, failureOf(stdout)));
          return;
        }
        let value: unknown;
        try {
          value = JSON.parse(stdout);
        } catch {
          reject(new OnetaskgraphValidationError(command, "invalid JSON"));
          return;
        }
        if (command === "schema") {
          if (
            typeof value !== "object" ||
            value === null ||
            !("version" in value) ||
            value.version !== SCHEMA_BUNDLE_VERSION ||
            !("roots" in value) ||
            typeof value.roots !== "object" ||
            value.roots === null ||
            Array.isArray(value.roots) ||
            Object.values(value.roots).some(
              (schema) =>
                typeof schema !== "object" ||
                schema === null ||
                !("$schema" in schema) ||
                typeof schema.$schema !== "string",
            ) ||
            !("commands" in value) ||
            !Array.isArray(value.commands) ||
            value.commands.length !== binaryCommands.length ||
            value.commands.some((entry, index) => entry !== binaryCommands[index])
          ) {
            reject(new OnetaskgraphValidationError(command, "invalid bundle"));
            return;
          }
        } else {
          const root = commandResponseRoots[command];
          if (root === undefined) {
            reject(new OnetaskgraphValidationError(command, "command has no response schema"));
            return;
          }
          const ajv = new Ajv2020({ strict: false });
          const validate = ajv.compile(runtimeSchemas[root]);
          const alternates = [...(commandAlternateRoots[command] ?? [])];
          if (allowSanitization) alternates.push("SanitizeDryRun");
          if (
            !validate(value) &&
            !alternates.some((alternate) => ajv.compile(runtimeSchemas[alternate])(value))
          ) {
            reject(new OnetaskgraphValidationError(command, validate.errors));
            return;
          }
        }
        // The command-specific runtime schema has established T before this boundary returns it.
        resolvePromise(value as T);
      });
    });
  }
}

export function assertCompleteCommandSurface(): void {
  const missing = binaryCommands.filter((command) => {
    const method = command.replace(/[ -]([a-z])/g, (_, letter: string) => letter.toUpperCase());
    // The emitted runtime contract supplies a dynamic string, so the assertion is the
    // boundary that permits reflective lookup while this check verifies the method exists.
    return typeof OnetaskgraphClient.prototype[method as keyof OnetaskgraphClient] !== "function";
  });
  if (missing.length > 0)
    throw new Error(`client has no method for binary command '${missing[0]}'`);
}
