"""Generate the Python contract and client surface from the running binary."""

from __future__ import annotations

import argparse
import importlib.util
import inspect
import json
import keyword
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import NamedTuple, TypedDict

from pydantic import BaseModel, JsonValue, RootModel, TypeAdapter, ValidationError

ROOT = Path(__file__).parent
GENERATED = ROOT / "src" / "onetaskgraph_sdk" / "_generated"
RESPONSE_ROOTS = {
    "task_list": "QueryResponseOfQualifiedTask",
    # The task response with the task's comments beside it, for a source that has them.
    "task_show": "TaskDetail",
    # One `TaskDetail` per id, in request order: `task show` for several tasks at once.
    "task_show_many": "TaskDetails",
    "task_deps": "QueryResponseOfQualifiedEdge",
    "task_copy": "CopyReport",
    # Where a copy would land each task, what it would update and where it would file an issue.
    "task_locate": "LocateReport",
    # The comment as written, with what a write made with `expect` came to beside it.
    "task_comment_add": "CommentWritten",
    "task_comment_list": "CommentList",
    "task_comment_edit": "CommentWritten",
    "task_comment_delete": "DeletedComment",
    # Every comment made or edited since an instant, and the watermark to read from next.
    "task_comments": "CommentsSince",
    "task_status_set": "TaskStatusSet",
    # Every card of one source brought in line with its issue's closure, or none for a source
    # whose status is its closure.
    "task_status_reconcile": "StatusesReconciled",
    # The items the configured sources hold for the issues a landing closed, moved to `done`.
    "task_status_complete": "IssuesCompleted",
    "task_priority_set": "TaskPrioritySet",
    # The one person a task is assigned to after the write, or none.
    "task_assignee_set": "TaskAssigneeSet",
    "task_content_set": "TaskContentSet",
    "task_metadata_set": "MetadataSet",
    # The attestation record written, on the item it was written to.
    "task_attest": "Attested",
    # One kind of attestation on one item: valid, void with a reason, or absent.
    "task_attestation_check": "AttestationCheck",
    # The digest an attestation records for a task's content, read on its own.
    "task_digest": "TaskContentDigest",
    "task_update": "TaskUpdated",
    # Many narrowed searches of one source, each answered under its own key across every page.
    "task_find": "FoundTasks",
    # Many held updates and many comments of one source, each answered on its own.
    "task_update_many": "TasksUpdated",
    "task_comment_add_many": "CommentsAdded",
    # Many parents and many typed links, each answered on its own, and the relations of tasks.
    "task_parent_set_many": "ParentsSet",
    "task_link_add_many": "LinksWritten",
    "task_link_remove_many": "LinksWritten",
    "task_relations": "TaskRelations",
    "project_list": "QueryResponseOfQualifiedProject",
    "project_show": "QueryResponseOfQualifiedProject",
    "project_deps": "QueryResponseOfQualifiedEdge",
    # One project's tasks and edges as the JSON form of `project graph` describes them.
    "project_graph": "ProjectGraph",
    "project_copy": "CopyReport",
    "project_metadata_set": "MetadataSet",
    "project_attest": "Attested",
    # The project's own record — or, with `tasks=True`, one entry per task of the project, the
    # alternate shape below.
    "project_attestation_check": "AttestationCheck",
    "project_attestation_check_all": "ProjectAttestationBatch",
    # One project's status set on its own, as its source reads it back.
    "project_status_set": "ProjectStatusSet",
    "document_list": "QueryResponseOfQualifiedDocument",
    # The document response with the image assets it holds beside it.
    "document_show": "DocumentDetail",
    "document_copy": "CopyReport",
    "document_metadata_set": "MetadataSet",
    "document_attest": "Attested",
    "document_attestation_check": "AttestationCheck",
    # The document an approval names and the key its content, kind and bar make.
    "document_approval_snapshot": "DocumentApproval",
    "document_approval_record": "DocumentApproval",
    "document_approval_undo": "DocumentApproval",
    "label_list": "QueryResponseOfQualifiedLabel",
    "search": "QueryResponseOfSearchHit",
    "sources_list": "SourceListing",
    "sources_status_options": "StatusOptionsReport",
    "sources_fields": "FieldsReport",
    # Where an item written to a source would land, read from configuration alone.
    "sources_route": "SourceRoute",
    # What one sweep of a source for declared private terms found, rewrote and could not.
    "sources_sanitize": "SweepReport",
    # What one migration of a source's superseded stored forms rewrote, and could not.
    "sources_migrate": "StoredFormsMigrated",
    # What one source's backend says is left of each rate-limit window, as it reported it.
    "sources_quota": "SourceQuota",
    "config_show": "EffectiveConfig",
    # What emptying the local cache of one source, or of every source, emptied.
    "cache_clear": "CacheCleared",
    "template_variables": "TemplateVariables",
    "template_render": "RenderedTemplate",
    # Whether answers conform to a template's declared variables, and why not as data.
    "template_validate": "TemplateValidation",
    # A created task as `task show` answers with it, and a created document as `document show`.
    "task_create": "TaskDetail",
    "task_render": "Regenerated",
    "task_answers": "TemplateAnswers",
    "task_assets": "TaskAssetNames",
    # One human task projected idempotently: its task, canonical URL, project and source.
    "task_project_human": "HumanTaskProjected",
    # A created project as `project show` answers with it.
    "project_create": "QueryResponseOfQualifiedProject",
    "project_render": "Regenerated",
    "project_answers": "TemplateAnswers",
    "document_create": "DocumentDetail",
    "document_render": "Regenerated",
    "document_answers": "TemplateAnswers",
}
# Roots no command returns directly, which the package generates and exports anyway.
#
# Each is reachable inside a response and is named here so a consumer has it under its own
# name rather than only as a nested definition. `Location` is the one a caller most needs
# named: a document read answers with one, and acting on it means switching on which of its
# two keys is present. `DocumentQuery` and `PageOfDocument` are the plugin-facing halves of
# the same contract, which the SDK owes a caller a model for whether or not a verb returns
# one directly. `FailureDocument` is what any verb writes to stdout when it exits 1 under
# `--json`, which no verb's response root describes. `Delivered` and `DeliveryOutcome` are
# what a write reports about each task it kept in step with its deliverers, inside both a
# `CopyReport` and a `TaskStatusSet`; `TaskRef` is the entry of a task's `delivers` and
# `delivered_by`. `TemplateVariable`, `VariableType` and `ItemType` are one entry of what
# `template variables` answers and the two vocabularies it types a variable with.
# `TemplateProvenance` is the `onetaskgraph.template` entry a rendered item's metadata holds,
# which a caller checking for a hand edit or a changed template reads by name. `UpdatedField` is
# the vocabulary `task update` reports what it wrote in, which a caller branches on by name.
# `LinearConfig` is a `linear` source's configuration — its `status_mapping` and its `project` —
# which a caller writing one models by name. `StatusMapping` is that `status_mapping`'s one
# grammar, which a `github-projects` source's configuration reaches too, and which a caller
# writing either models by name. `NativeId` is a source's own id for one item, which `project
# create --id` takes by name.
CONTRACT_ROOTS = {
    "FailureDocument",
    # Who wrote a comment a `task comments` read answers: `person`, `bot` or `unknown`.
    "AuthorKind",
    # The item models a caller holds by name rather than reaching into a response's module
    # for: a task and its qualified form, a comment and one of a `task comments` answer, one
    # task a locate placed, and each of a copy's outcomes with the vocabularies it reports in.
    "Task",
    "QualifiedTask",
    "Comment",
    "CommentActivity",
    "Located",
    "CopyOutcome",
    "CopyAction",
    "CopyLink",
    "CopyVia",
    "SourceFailure",
    "QueryPlan",
    "GlobalId",
    "StatusCategory",
    "Priority",
    "SourceName",
    "NativeId",
    "Document",
    "DocumentQuery",
    "Location",
    "PageOfDocument",
    "Delivered",
    "DeliveryOutcome",
    "TaskRef",
    "TemplateVariable",
    "VariableType",
    "ItemType",
    "TemplateProvenance",
    "UpdatedField",
    "LinearConfig",
    "StatusMapping",
    # The public boundary's shapes, so a caller configuring a store or implementing a policy
    # models each by name, exactly as the TypeScript SDK and the Rust engine do.
    "Classification",
    "SourceVisibility",
    "WritePolicyConfig",
    "RepositoryVisibility",
    "PublicWriteInput",
    "WriteVerdict",
    "SanitizeDryRun",
    # The map a private destination project records from each canonical task to its public
    # projection, which a caller reading a coordination project models by name.
    "PublicProjections",
    # The local cache of a remote source: a source's `cache` setting, how a read used the
    # cache, and what a write made with `expect` came to — named, because a caller branches on
    # each.
    "SourceCacheConfig",
    "CacheUse",
    "ExpectedWrite",
    # An attestation record as an item's metadata holds it, and the two vocabularies a check
    # answers in, which a caller gating on one branches on by name.
    "Attestation",
    "AttestationState",
    "VoidReason",
    # The request `document approval record` and `undo` read, which their generated methods
    # take typed, and what the record keeps in its note, which a reader of it parses by name.
    "DocumentApprovalRequest",
    "ApprovalNote",
    # One member of a project template's plan graph, which a caller writing a project template
    # models by name.
    "MemberDeclaration",
    # The v1 request `task project-human` reads from its input file, which a producer builds
    # by name from the one declaration the engine exports.
    "HumanTaskProjection",
    # The request documents `task find`, `task update-many` and `task comment add-many` read,
    # which their generated methods take typed, and the vocabulary each batch answers per item
    # in, which a caller branches on by name.
    "FindRequest",
    "UpdateBatch",
    "CommentBatch",
    "BatchOutcome",
    # The request documents `task parent set-many` and `task link add-many`/`remove-many` read,
    # and the outcome vocabularies they and `task relations` answer in.
    "ParentBatch",
    "LinkBatch",
    "ParentOutcome",
    "LinkOutcome",
    "OtherEnd",
}
# Commands that answer in more than one shape, by the plugin of the source they are asked
# about: each command's RESPONSE_ROOTS entry is one shape, and these are the others. `sources
# fields` answers a `FieldsReport` for a GitHub Projects board and a `StatusNamesReport` for a
# Linear source. The generated method returns the union and validates against it.
ALTERNATE_ROOTS: dict[str, tuple[str, ...]] = {
    "sources_fields": ("StatusNamesReport",),
    # `project attestation check --tasks` answers one entry per task of the project.
    "project_attestation_check": ("ProjectAttestationCheck",),
    # `project create --dry-run` answers the project and every member it would create.
    "project_create": ("PlannedProject",),
}


def response_roots() -> set[str]:
    """Every root a command answers with: the primary one of each, and every alternate."""
    return set(RESPONSE_ROOTS.values()) | {
        root for alternates in ALTERNATE_ROOTS.values() for root in alternates
    }


RETURN_TYPES = {"sources_list": "list[SourceListing]"}
OPTION_TYPES = {
    "apply": "bool",
    "allow_partial": "bool",
    # `template validate` holds only the answers given, leaving required ones unanswered.
    "partial": "bool",
    "complete": "bool",
    "no_comments": "bool",
    "comments": "bool",
    "documents": "bool",
    "no_link": "bool",
    "no_counterpart": "bool",
    "answers": "answers",
    "asset": "list[str] | tuple[str, ...]",
    "author": "str",
    # Who attests, and the fingerprint of the bar an attestation clears content against.
    "by": "str",
    "bar": "str",
    "body_file": "str",
    # The digest a document approval is asked at, as `--content-digest` takes it.
    "content_digest": "str",
    "classification": "choices",
    "commented_since": "str",
    "origin": "GlobalId | str",
    "target_task": "GlobalId | str",
    # The existing destination item a project copy adopts, qualified.
    "into": "GlobalId | str",
    # The survivor a duplicate close names, qualified.
    "duplicate_of": "GlobalId | str",
    # A source's own id for the item a `task locate` names as the one task's counterpart.
    "target_native": "str",
    "dry_run": "bool",
    # Caller-owned metadata keys an attestation's digest leaves out.
    "exclude": "list[str] | tuple[str, ...]",
    "note": "str",
    # Check every task of a project rather than the project itself.
    "tasks": "bool",
    "default_sources": "list[str] | tuple[str, ...]",
    "delivers": "list[GlobalId | str] | tuple[GlobalId | str, ...]",
    "depends_on": "list[GlobalId | str] | tuple[GlobalId | str, ...]",
    "direction": "choices",
    "explain": "bool",
    # The version of a task a write says it knows, as a read of it reported.
    "expect": "VersionToken",
    "file": "str",
    "group_by": "str",
    "id": "str",
    "in_": "choices",
    # The file holding a `HumanTaskProjection` request, or `-` for standard input.
    "input": "str",
    # The issue references a landing closed, each `owner/name#N`.
    "issue": "list[str] | tuple[str, ...]",
    "kind": "choices",
    "label": "list[str] | tuple[str, ...]",
    "limit": "int",
    "match_by": "str",
    "member": "list[GlobalId | str] | tuple[GlobalId | str, ...]",
    "members": "bool",
    "members_only": "bool",
    "metadata": "list[str] | tuple[str, ...]",
    "no_delivers": "bool",
    "no_depends_on": "bool",
    "no_project": "bool",
    "no_tasks": "bool",
    "not_label": "list[str] | tuple[str, ...]",
    "page": "str",
    "output_dir": "str",
    "page_size": "int",
    # A version of the task a read is pinned to, as a read of it reported.
    "pin": "VersionToken",
    "priority": "choice_list",
    "project": "str",
    # A projected field's value to keep, `KEY[/SEGMENT...]=VALUE`, as `metadata` spells one.
    "projected": "list[str] | tuple[str, ...]",
    "recreate": "bool",
    "create": "bool",
    "remove_metadata": "list[str] | tuple[str, ...]",
    "repository": "list[str] | tuple[str, ...]",
    "search": "str",
    "search_path": "list[str] | tuple[str, ...]",
    "set": "list[str] | tuple[str, ...]",
    # The caller's replacement layer for one invocation: `TERM=WITH` entries and terms to
    # refuse, appended after the store's own `write_policy.replacements`.
    "replace": "list[str] | tuple[str, ...]",
    "reject": "list[str] | tuple[str, ...]",
    "sanitize_dry_run": "bool",
    "source": "list[str] | tuple[str, ...]",
    "status": "choice_list",
    # The status categories a task list drops.
    "not_status": "choice_list",
    # The check states `project attestation check --tasks` keeps.
    "state": "choice_list",
    # The fields a project copy writes on an item it updates.
    "update_fields": "choices",
    "status_name": "str",
    "status_policy": "choices",
    "template": "str",
    "template_loader": "str",
    # The repositories a write's public-boundary check derives private terms from: a list
    # names them, an empty list names none — `--term-scope-empty` — and `None` leaves the check
    # its policy's every one. See `Client._invoke`.
    "term_scope": "list[str] | tuple[str, ...]",
    "title": "str",
    "to": "str",
    "unset": "list[str] | tuple[str, ...]",
    "var": "list[str] | tuple[str, ...]",
    # The categories and priorities a copy writes over at its destination, and what it does
    # with a task at another category.
    "when_destination_status": "choice_list",
    "otherwise": "choices",
    "when_destination_priority": "choice_list",
    # The people a copy writes an assignee over at its destination — `none` alone for nobody —
    # and the one person a created task is assigned to.
    "when_destination_assignees": "list[str] | tuple[str, ...]",
    "assignee": "str",
    # The version of the item a write (an attestation's included) is held to: refused as
    # `version-moved` at any other.
    "if_version": "VersionToken",
    # The priorities a `task priority set` writes over; at any other it answers `held`.
    "when_priority": "choice_list",
    "no_repositories": "bool",
    # The instant a comments listing starts from, RFC 3339 with its offset.
    "since": "str",
    # The tasks a comments listing keeps, each qualified.
    "item": "list[GlobalId | str] | tuple[GlobalId | str, ...]",
    # Every page of a listing at once.
    "all": "bool",
    # The file a batch command reads its document from; generated methods take the document
    # itself and pass `-` (see `DOCUMENT_COMMANDS`), so neither is ever a keyword.
    "queries": "str",
    # A task read with its forward dependency edges beside it.
    "with_deps": "bool",
}
OPTION_PLACEHOLDERS = {
    "apply": None,
    "allow_partial": None,
    "partial": None,
    "complete": None,
    "no_comments": None,
    "comments": None,
    "documents": None,
    "no_link": None,
    "no_counterpart": None,
    "answers": "FILE",
    "input": "FILE",
    "asset": "PATH",
    "author": "NAME",
    "by": "LABEL",
    "bar": "FINGERPRINT",
    "body_file": "PATH",
    "content_digest": "DIGEST",
    "classification": "CLASSIFICATION",
    "commented_since": "RFC3339",
    "origin": "SOURCE:ID",
    "target_task": "QUALIFIED-ID",
    "into": "QUALIFIED-ID",
    "duplicate_of": "ID",
    "target_native": "NATIVE-ID",
    "dry_run": None,
    "exclude": "KEY",
    "note": "TEXT",
    "tasks": None,
    "default_sources": "NAMES",
    "delivers": "ID",
    "depends_on": "ID",
    "direction": "DIRECTION",
    "explain": None,
    "expect": "VERSION",
    "file": "PATH",
    "group_by": "KEY",
    "id": "DOC",
    "in_": "FIELDS",
    "issue": "REF",
    "kind": "KIND",
    "label": "L",
    "limit": "N",
    "match_by": "KEY",
    "member": "TASK-ID",
    "members": None,
    "members_only": None,
    "metadata": "KEY=JSON",
    "no_delivers": None,
    "no_depends_on": None,
    "no_project": None,
    "no_tasks": None,
    "projected": "KEY[/SEGMENT...]=VALUE",
    "not_label": "L",
    "page": "TOKEN",
    "output_dir": "DIR",
    "page_size": "N",
    "pin": "VERSION",
    "priority": "PRIORITY",
    "project": "P",
    "recreate": None,
    "create": None,
    "remove_metadata": "KEY",
    "repository": "R",
    "search": "TEXT",
    "search_path": "DIR",
    "set": "PATH=VALUE",
    "replace": "TERM=WITH",
    "reject": "TERM",
    "sanitize_dry_run": None,
    "source": "S",
    "status": "S",
    "not_status": "S",
    "state": "STATE",
    "update_fields": "FIELDS",
    "status_name": "NAME",
    "status_policy": "STATUS_POLICY",
    "template": "FILE",
    "template_loader": "FILE",
    "term_scope": "REPOSITORY",
    "title": "TITLE",
    "to": "SOURCE",
    "unset": "NAME",
    "var": "NAME=VALUE",
    "when_destination_status": "CATEGORY",
    "otherwise": "WHAT",
    "when_destination_priority": "PRIORITY",
    "when_destination_assignees": "PERSON|none",
    "assignee": "PERSON",
    "if_version": "VERSION",
    "when_priority": "PRIORITY",
    "no_repositories": None,
    "since": "RFC3339",
    "item": "ID",
    "all": None,
    "with_deps": None,
    "queries": "FILE",
}


class OptionShape(NamedTuple):
    """How one command's help spells an option: the type generated for it, and its placeholder."""

    type: str
    placeholder: str | None


# Options one command spells differently from every other that shares their name, by command.
# `task create` takes one `--status`, the category the task is created in, where every list verb
# takes several to filter by.
COMMAND_OPTIONS: dict[tuple[str, ...], dict[str, OptionShape]] = {
    ("task", "create"): {"status": OptionShape(type="choices", placeholder="CATEGORY")},
    # `project create` names the id it writes under, which is required and is a project's own
    # native id rather than a document's, and a status.
    ("project", "create"): {
        "id": OptionShape(type="NativeId | str", placeholder="NATIVE-ID"),
        "status": OptionShape(type="choices", placeholder="CATEGORY"),
    },
    # `task list` keeps the tasks holding a metadata string at a key and nested path, where every
    # write verb sets a key to a JSON value.
    ("task", "list"): {
        "metadata": OptionShape(
            type="list[str] | tuple[str, ...]", placeholder="KEY[/SEGMENT...]=VALUE"
        )
    },
    # `task copy` names the tasks it copies by `task list`'s narrowing when it names no ids, so it
    # keeps the tasks holding a metadata string exactly as `task list` does.
    ("task", "copy"): {
        "metadata": OptionShape(
            type="list[str] | tuple[str, ...]", placeholder="KEY[/SEGMENT...]=VALUE"
        ),
        # The status categories a copy keeps, beside ids or a query, named as a category.
        "status": OptionShape(type="choice_list", placeholder="CATEGORY"),
        # Each counterpart held to its own version, `<ID>=<VERSION>` repeated — or the one
        # counterpart of a one-id copy to a bare `<VERSION>`, one string as before.
        "if_version": OptionShape(
            type="VersionToken | list[str] | tuple[str, ...]", placeholder="[ID=]VERSION"
        ),
    },
    # `project list` and `document list` keep the items holding a metadata string exactly as
    # `task list` does.
    **{
        (noun, "list"): {
            "metadata": OptionShape(
                type="list[str] | tuple[str, ...]", placeholder="KEY[/SEGMENT...]=VALUE"
            )
        }
        for noun in ("project", "document")
    },
    # `task comments` keeps the tasks holding a metadata string exactly as `task list` does.
    ("task", "comments"): {
        "metadata": OptionShape(
            type="list[str] | tuple[str, ...]", placeholder="KEY[/SEGMENT...]=VALUE"
        )
    },
    # `task show-many` pins each of several tasks, `<ID>=<VERSION>`, where `task show` pins one.
    ("task", "show-many"): {
        "pin": OptionShape(type="list[str] | tuple[str, ...]", placeholder="ID=VERSION")
    },
    # `task status reconcile` brings one source's cards in line, and names it once.
    ("sources", "migrate"): {
        "document_title": OptionShape(type="str", placeholder="TITLE_TEMPLATE"),
        "except_": OptionShape(type="list[str] | tuple[str, ...]", placeholder="ID"),
    },
    ("task", "status", "reconcile"): {"source": OptionShape(type="str", placeholder="SOURCE")},
    # `task status complete` narrows the sources it asks, each by name.
    ("task", "status", "complete"): {
        "source": OptionShape(type="list[str] | tuple[str, ...]", placeholder="SOURCE")
    },
    # An attestation's kind is the caller's own word, where `search --kind` is a vocabulary.
    **{
        (noun, *verb): {"kind": OptionShape(type="str", placeholder="KIND")}
        for noun in ("task", "project", "document")
        for verb in (("attest",), ("attestation", "check"))
    },
    **{
        ("document", "approval", verb): {"kind": OptionShape(type="str", placeholder="KIND")}
        for verb in ("snapshot", "undo")
    },
    # `document approval record --label` is the one line of text a hosted approval comment
    # shows, where `task list --label` filters by labels.
    ("document", "approval", "record"): {
        "kind": OptionShape(type="str", placeholder="KIND"),
        "label": OptionShape(type="str", placeholder="TEXT"),
    },
    # `project attestation check --tasks` narrows its tasks by the categories each names.
    ("project", "attestation", "check"): {
        "kind": OptionShape(type="str", placeholder="KIND"),
        "status": OptionShape(type="choice_list", placeholder="CATEGORY"),
        "not_status": OptionShape(type="choice_list", placeholder="CATEGORY"),
    },
    ("project", "attestation", "check-all"): {
        "require": OptionShape(type="list[str] | tuple[str, ...]", placeholder="KIND[=BAR]"),
        "metadata": OptionShape(
            type="list[str] | tuple[str, ...]", placeholder="KEY[/SEGMENT...]=VALUE"
        ),
        "status": OptionShape(type="choice_list", placeholder="CATEGORY"),
        "not_status": OptionShape(type="choice_list", placeholder="CATEGORY"),
    },
    # `task update` names one status and one priority, the ones it writes.
    ("task", "update"): {
        "status": OptionShape(type="choices", placeholder="CATEGORY"),
        "priority": OptionShape(type="choices", placeholder="PRIORITY"),
        # The repositories list it replaces, each an origin.
        "repository": OptionShape(type="list[str] | tuple[str, ...]", placeholder="ORIGIN"),
    },
}


# Options one command always passes with one value, which its generated method therefore does
# not take: `project graph` prints Mermaid text unless `--format json` is asked for, and a
# generated method answers with the JSON document the schema describes, never with text.
FIXED_OPTIONS: dict[tuple[str, ...], dict[str, str]] = {("project", "graph"): {"format": "json"}}


# Global flags no generated method takes: `--json` and `--output`, because the client always
# asks for machine output, and `--interactive` / `--no-interactive`, because the client always
# passes `--no-interactive` — a library call must never wait on a prompt nobody can answer.
# `--term-scope-empty` is `term_scope=[]`: one keyword says a list, an empty list or none, so a
# caller cannot pass both spellings of a scope at once.
UNEXPOSED_OPTIONS = {"help", "json", "output", "interactive", "no_interactive", "term_scope_empty"}


class SchemaBundle(TypedDict):
    """The validated portion of the emitted bundle generation consumes."""

    roots: dict[str, JsonValue]


BINARY = (
    ROOT.parent.parent
    / "target"
    / "debug"
    / ("onetaskgraph.exe" if sys.platform == "win32" else "onetaskgraph")
)
"""The executable `onetaskgraph:build` produces, which is the artifact under generation.

Nothing here builds it: scripts/check-workspace-config.sh says why a spawner never does.
"""


# llmlint: ignore-block[async_typed_clients_at_boundaries] This is a build-time generator, not
# a client: one ordered pass that drives the built binary as a subprocess and consumes its
# stdout as the schema bundle the next step reads. There is no concurrent work to overlap and
# no service on the other end, and nothing in this file ships in the wheel. The async typed
# boundary this rule asks of this package is `src/onetaskgraph_sdk/client.py`, which is
# exactly that.
def run_workspace_binary(*args: str) -> str:
    """Run the workspace binary that `onetaskgraph:build` produced.

    A failure reports what the subprocess said. `check=True` raises with the command line
    alone, and the output this captures — stdout because it IS the answer, stderr with it —
    goes into that exception rather than to the terminal, so the whole diagnosis is lost.
    """
    if not BINARY.is_file():
        raise SystemExit(
            f"{BINARY} is missing; run `scripts/nx.sh run onetaskgraph:build` from the "
            "workspace root, which is what every Nx target that spawns it depends on"
        )
    command = [str(BINARY), *args]
    # Every verb validates the configuration it is handed, `schema` and `help` included, so a
    # caller's own `ONETASKGRAPH_` settings would decide whether the contract can be emitted
    # at all: a host exporting a source its plugin refuses makes the binary refuse. What is
    # generated is the build's contract and nothing of any configuration, so none of it
    # reaches the binary.
    environment = {
        name: value
        for name, value in os.environ.items()
        if not name.upper().startswith("ONETASKGRAPH_")
    }
    # The binary writes UTF-8 whatever the platform, and its schema descriptions carry
    # characters outside ASCII: decoding in the platform's code page, which `text=True` alone
    # does on the Windows runner, would hand every later step a mangled description.
    result = subprocess.run(
        command,
        cwd=ROOT.parent.parent,
        env=environment,
        check=False,
        text=True,
        encoding="utf-8",
        capture_output=True,
    )
    if result.returncode != 0:
        rendered = " ".join(command)
        raise SystemExit(
            f"`{rendered}` exited {result.returncode}\n"
            f"--- its stderr ---\n{result.stderr}"
            f"--- its stdout ---\n{result.stdout}"
        )
    return result.stdout


# llmlint: ignore-end[async_typed_clients_at_boundaries]


def leaves(prefix: tuple[str, ...] = ()) -> list[tuple[str, ...]]:
    """Discover public command leaves recursively from clap's emitted help."""
    help_text = run_workspace_binary(*prefix, "--help")
    in_commands = False
    commands: list[str] = []
    for line in help_text.splitlines():
        if line == "Commands:":
            in_commands = True
            continue
        if in_commands and line and not line.startswith(" "):
            break
        if in_commands and line.startswith("  "):
            name = line.strip().split()[0]
            if name not in {"help", "schema"}:
                commands.append(name)
    found: list[tuple[str, ...]] = []
    for command in commands:
        child = (*prefix, command)
        child_help = run_workspace_binary(*child, "--help")
        if "Commands:\n" in child_help:
            found.extend(leaves(child))
        else:
            found.append(child)
    return found


def option_names(command: tuple[str, ...]) -> list[str]:
    """Derive keyword names from clap's help for one discovered leaf command."""
    discovered = re.findall(
        r"^\s+--([a-z][a-z-]*)(?: <([^>]+)>)?",
        run_workspace_binary(*command, "--help"),
        re.MULTILINE,
    )
    names = [name for name, _ in discovered]
    fixed = set(FIXED_OPTIONS.get(command, {}))
    normalized = {name.replace("-", "_") for name in names} - UNEXPOSED_OPTIONS - fixed
    result = sorted(f"{name}_" if keyword.iskeyword(name) else name for name in normalized)
    placeholders = {
        (
            f"{name.replace('-', '_')}_"
            if keyword.iskeyword(name.replace("-", "_"))
            else name.replace("-", "_")
        ): (placeholder or None)
        for name, placeholder in discovered
        if name.replace("-", "_") not in UNEXPOSED_OPTIONS | fixed
    }
    validate_option_placeholders(placeholders, result, command)
    return result


def validate_option_placeholders(
    placeholders: dict[str, str | None], names: list[str], command: tuple[str, ...] = ()
) -> None:
    """Reject help whose option value shapes drifted from generated typing."""
    overrides = COMMAND_OPTIONS.get(command, {})
    for name in names:
        expected = overrides[name].placeholder if name in overrides else OPTION_PLACEHOLDERS[name]
        if placeholders[name] != expected:
            raise SystemExit(
                f"binary changed the value shape for option --{name.replace('_', '-')}"
            )


def option_type(command: tuple[str, ...], name: str) -> str:
    """Derive finite option domains from clap help and scalar shapes from placeholders."""
    overrides = COMMAND_OPTIONS.get(command, {})
    configured = overrides[name].type if name in overrides else OPTION_TYPES[name]
    if configured not in {"choices", "choice_list"}:
        return configured
    cli_name = name.removesuffix("_").replace("_", "-")
    help_text = run_workspace_binary(*command, "--help")
    choices = choice_values(help_text, cli_name)
    literal = "Literal[" + ", ".join(repr(choice) for choice in choices) + "]"
    return f"list[{literal}] | tuple[{literal}, ...]" if configured == "choice_list" else literal


def choice_values(help_text: str, cli_name: str) -> list[str]:
    """Read one finite option vocabulary from clap's emitted help."""
    _, separator, block = help_text.partition(f"--{cli_name} ")
    if not separator:
        raise SystemExit(f"binary did not report option --{cli_name} in command help")
    block = re.split(r"\n\s+(?:--|-h, --)", block, maxsplit=1)[0]
    choices = re.findall(r"^\s+- ([a-z0-9-]+):", block, re.MULTILINE)
    if not choices:
        raise SystemExit(f"binary did not report possible values for option --{cli_name}")
    return choices


def documented_minimum(schema: JsonValue, field: str) -> int:
    """Derive a numeric lower bound from the binary's schema description."""
    description = schema.get("description") if isinstance(schema, dict) else None
    match = re.search(r"At least (\d+)", description) if isinstance(description, str) else None
    if match is None:
        raise SystemExit(f"{field} schema did not document its minimum")
    return int(match.group(1))


def generate_models(bundle: SchemaBundle, destination: Path) -> None:
    """Generate Pydantic models directly from every response schema in the bundle."""
    destination.mkdir(parents=True, exist_ok=True)
    exports: dict[str, tuple[str, str]] = {}
    roots = sorted(response_roots() | CONTRACT_ROOTS)
    for root in roots:
        schema = bundle["roots"][root]
        add_variant_titles(schema, root)
        rename_qualified_definitions(schema)
        if root == "SourceListing":
            definitions = schema.get("$defs") if isinstance(schema, dict) else None
            capabilities = (
                definitions.get("Capabilities") if isinstance(definitions, dict) else None
            )
            properties = capabilities.get("properties") if isinstance(capabilities, dict) else None
            page_size = properties.get("max_page_size") if isinstance(properties, dict) else None
            minimum = documented_minimum(page_size, "SourceListing.max_page_size")
            assert isinstance(page_size, dict)
            page_size["minimum"] = minimum
        module = camel_to_snake(root)
        source = destination / f"{module}.py"
        with tempfile.TemporaryDirectory() as temporary:
            schema_path = Path(temporary) / f"{module}.json"
            schema_path.write_text(json.dumps(schema), encoding="utf-8")
            subprocess.run(
                [
                    "datamodel-codegen",
                    "--input",
                    str(schema_path),
                    "--input-file-type",
                    "jsonschema",
                    "--output",
                    str(source),
                    "--output-model-type",
                    "pydantic_v2.BaseModel",
                    "--target-python-version",
                    "3.13",
                    "--use-standard-collections",
                    "--use-union-operator",
                    "--use-annotated",
                    "--use-title-as-name",
                    # A member the schema gives a default and no `null` type is generated as
                    # its own type with that default, rather than `T | None`: the wire lets it
                    # be omitted, never written as `null`. A member whose schema admits `null`
                    # (an `Option` on the Rust side) stays optional. [`nullability_disagreements`]
                    # holds the result to the schema.
                    "--strict-nullable",
                    "--disable-timestamp",
                    # Named rather than left to the tool's default, because this module is
                    # read back below as UTF-8 and compared byte for byte by `--check`.
                    "--encoding",
                    "utf-8",
                ],
                check=True,
            )
        generated = source.read_text(encoding="utf-8").splitlines()
        if len(generated) > 1 and generated[1].startswith("#   filename:"):
            generated[1] = f"#   schema root: {root}"
        if root == "EffectiveConfig":
            generated = [
                line.replace(
                    "    value: Annotated[Any",
                    "    # A setting is arbitrary JSON by the emitted wire contract.\n"
                    "    value: Annotated[Any",
                )
                for line in generated
            ]
        if root == "LinearConfig":
            generated = root_model_default(generated, "status_mapping", "StatusMapping")
        if root == "MetadataSet":
            generated = any_json_value(
                generated,
                "    # A metadata value is arbitrary JSON by the emitted wire contract: the key's\n"
                "    # value as the source reads it back, of whatever JSON type the caller set.",
            )
        if root in {"TemplateVariable", "TemplateVariables"}:
            generated = any_json_value(
                generated,
                "    # A default is arbitrary JSON by the emitted wire contract: a value of the\n"
                "    # variable's own `type`, which the declaration beside it names.",
                field="default",
            )
        if any("dict[str, Any]" in line for line in generated):
            generated = [
                line.replace("from pydantic import ", "from pydantic import JsonValue, ").replace(
                    "dict[str, Any]", "dict[str, JsonValue]"
                )
                for line in generated
            ]
        source.write_text(
            "# ruff: noqa: E501  # Generated descriptions preserve the schema's text.\n"
            + "\n".join(generated)
            + "\n",
            encoding="utf-8",
        )
        generated_name = root
        for generic, titled in (
            ("QueryResponseOf", "QueryResponse"),
            ("PageOf", "Page"),
            ("QualifiedTask", "Qualified"),
        ):
            if root.startswith(generic):
                generated_name = titled
        exports[root] = (module, generated_name)
    (destination / "models.py").write_text(lazy_models(exports), encoding="utf-8")


def lazy_models(exports: dict[str, tuple[str, str]]) -> str:
    """The `models` module: every root, imported from its own module only when first used.

    Importing all of them eagerly built about 700 classes whichever few a caller touched,
    which was most of a short-lived process's start-up and much of its exit. So a type
    checker reads each root through an import it alone sees, and the interpreter resolves
    a root through `__getattr__` on first access, importing that root's module and no
    other, and binds it here so every later access is the same class at the cost of a
    dictionary read. `__getattr__` is hidden from the checker too: a module that declares
    one tells a checker every name exists, which would accept an import of a name this
    package never exported.
    """
    return (
        '"""Every schema root, each imported from its generated module when first used."""\n'
        "\n"
        "# ruff: noqa: F401, I001  # Generated public re-exports are used by consumers.\n"
        "import importlib\n"
        "from typing import TYPE_CHECKING\n"
        "\n"
        "if TYPE_CHECKING:\n"
        + "".join(
            f"    from .{module} import {name} as {root}\n"
            for root, (module, name) in exports.items()
        )
        + "\n"
        + "# Every root is named here rather than left to the `import X as X` form alone: a\n"
        + "# root whose generated class carries another name — every `QueryResponseOf…`, and\n"
        + "# `PageOfDocument` — is aliased, and a strict type checker reads an aliased name as\n"
        + "# private to this module rather than as a re-export. This list is what makes the\n"
        + "# whole set public to one, here and through the package root's own `__all__`.\n"
        + "__all__ = [\n"
        + "".join(f'    "{root}",\n' for root in exports)
        + "]\n"
        + "\n"
        + "_MODULES: dict[str, tuple[str, str]] = {\n"
        + "".join(
            f'    "{root}": ("{module}", "{name}"),\n' for root, (module, name) in exports.items()
        )
        + "}\n"
        + '"""Each root\'s module, and its class\'s name there, by its published name."""\n'
        + "\n"
        + "if not TYPE_CHECKING:\n"
        + "\n"
        + "    def __getattr__(name: str) -> object:\n"
        + '        """Import the module defining `name`, alone, and bind the root here."""\n'
        + "        try:\n"
        + "            module, attribute = _MODULES[name]\n"
        + "        except KeyError:\n"
        + '            message = f"module {__name__!r} has no attribute {name!r}"\n'
        + "            raise AttributeError(message) from None\n"
        + '        value = getattr(importlib.import_module(f".{module}", __package__), attribute)\n'
        + "        globals()[name] = value\n"
        + "        return value\n"
        + "\n"
        + "    def __dir__() -> list[str]:\n"
        + '        """Every name bound here and every root, imported or not."""\n'
        + "        return sorted({*globals(), *__all__})\n"
    )


def add_variant_titles(value: JsonValue, hint: str) -> None:
    """Give anonymous schema variants stable domain names before model generation."""
    match value:
        case list(items):
            for item in items:
                add_variant_titles(item, hint)
            return
        case dict(mapping):
            value = mapping
        case _:
            return
    variants = value.get("oneOf")
    if isinstance(variants, list):
        for variant in variants:
            if not isinstance(variant, dict) or "title" in variant:
                continue
            discriminant = variant.get("const")
            properties = variant.get("properties")
            if discriminant is None and isinstance(properties, dict):
                for property_schema in properties.values():
                    if isinstance(property_schema, dict) and "const" in property_schema:
                        discriminant = property_schema["const"]
                        break
            if isinstance(discriminant, str):
                words = "".join(part.title() for part in discriminant.split("-"))
                # The wire contract deliberately uses `created` for a real create and a
                # dry run that would create. Keep the generated model's name truthful
                # without changing the serialized action Rust and CLI consumers read.
                if hint == "CopyOutcome" and discriminant == "created":
                    words = "CreatedOrWouldCreate"
                variant["title"] = f"{hint}{words}"
    for key, child in value.items():
        bare = key.removeprefix("$")
        child_hint = bare if any(char.isupper() for char in bare) else bare.title()
        add_variant_titles(child, child_hint or hint)


def rename_qualified_definitions(value: JsonValue) -> None:
    """Name generic qualified definitions after the task or project they contain."""
    if not isinstance(value, dict):
        return
    definitions = value.get("$defs")
    if not isinstance(definitions, dict):
        return
    renames: dict[str, str] = {}
    for name, definition in definitions.items():
        if not name.startswith("Qualified") or not isinstance(definition, dict):
            continue
        properties = definition.get("properties")
        item = properties.get("item") if isinstance(properties, dict) else None
        reference = item.get("$ref") if isinstance(item, dict) else None
        if isinstance(reference, str):
            renames[name] = f"Qualified{reference.rsplit('/', 1)[-1]}"
    for old, new in renames.items():
        definitions[new] = definitions.pop(old)
    replace_references(value, renames)


def any_json_value(lines: list[str], reason: str, field: str = "value") -> list[str]:
    """Put `reason` above a `field` the code generator typed `Any`, saying why it is.

    A schema that constrains nothing accepts any JSON value, and `Any` is the only annotation
    that says so; the comment is what tells a reader the escape is the contract rather than a
    gap in it.
    """
    annotated: list[str] = []
    for index, line in enumerate(lines):
        following = lines[index + 1].strip() if index + 1 < len(lines) else ""
        if line.startswith(f"    {field}: Annotated[Any") or (
            line == f"    {field}: Annotated[" and following.startswith("Any")
        ):
            annotated.append(reason)
        annotated.append(line)
    return annotated


def replace_references(value: JsonValue, renames: dict[str, str]) -> None:
    """Update local references after a generated-definition rename."""
    match value:
        case list(items):
            for item in items:
                replace_references(item, renames)
        case dict(mapping):
            reference = mapping.get("$ref")
            if isinstance(reference, str):
                tail = reference.rsplit("/", 1)[-1]
                if tail in renames:
                    mapping["$ref"] = reference.rsplit("/", 1)[0] + "/" + renames[tail]
            for child in mapping.values():
                replace_references(child, renames)
        case _:
            return


def camel_to_snake(value: str) -> str:
    """Convert a schema root name into a stable module name."""
    chars: list[str] = []
    for index, char in enumerate(value):
        if char.isupper() and index and not value[index - 1].isupper():
            chars.append("_")
        chars.append(char.lower())
    return "".join(chars)


def operands(command: tuple[str, ...]) -> tuple[str, ...]:
    """Name the positionals one command takes ahead of its options, in the order it takes them."""
    match command:
        case ("search",):
            return ("text",)
        case ("sources", "status-options" | "fields" | "route" | "sanitize" | "migrate" | "quota"):
            return ("source",)
        case ("task" | "document", "copy") | ("task", "show-many" | "locate" | "relations"):
            return ("ids",)
        case ("task", "comment", "add" | "list"):
            return ("id",)
        case ("task", "comment", "edit" | "delete"):
            return ("id", "comment_id")
        case ("task" | "project", "status", "set"):
            return ("id", "category")
        case ("task", "priority", "set"):
            return ("id", "priority")
        case ("task", "assignee", "set"):
            return ("id", "person")
        case ("task", "content", "set"):
            return ("id",)
        case ("task", "update"):
            return ("id",)
        case ("task" | "project" | "document", "metadata", "set"):
            return ("id", "key", "value")
        case ("task" | "project" | "document", "attest"):
            return ("id",)
        case ("task" | "project" | "document", "attestation", "check") | (
            "project",
            "attestation",
            "check-all",
        ):
            return ("id",)
        case ("task", "digest"):
            return ("id",)
        case ("document", "approval", "snapshot"):
            return ("id",)
        case ("task" | "project" | "document", "show" | "deps" | "copy"):
            return ("id",)
        case ("project", "graph"):
            return ("id",)
        case ("template", "variables" | "render" | "validate"):
            return ("file",)
        case ("cache", "clear"):
            return ("source",)
        case ("task" | "project" | "document", "create") | ("task", "comments"):
            return ("source",)
        case ("task", "find" | "update-many") | ("task", "comment", "add-many"):
            return ("source",)
        case ("task" | "project" | "document", "render" | "answers"):
            return ("id",)
        case ("task", "assets"):
            return ("id",)
        case _:
            return ()


# Options a command cannot run without, which its generated method takes as required
# parameters beside its operands rather than as optional keywords: `task content set` has
# nothing to write without `--file`, a create nothing to file without `--project` and
# `--title`, and a project create nothing to write under without `--id` and `--title`. Each
# is still passed to the binary as the flag it is, so it is not an operand and is not in the
# table `operands` answers.
REQUIRED_OPTIONS: dict[tuple[str, ...], tuple[str, ...]] = {
    ("project", "attestation", "check-all"): ("require",),
    ("task", "content", "set"): ("file",),
    ("task", "create"): ("project", "title"),
    ("document", "create"): ("project", "title"),
    ("project", "create"): ("id", "title"),
    # A reconcile has no source to bring in line without `--source`.
    ("task", "status", "reconcile"): ("source",),
    ("task", "assets"): ("output_dir",),
    # A locate answers where a copy into one source would land, so it names that source.
    ("task", "locate"): ("to",),
    # A projection has nothing to project without its request.
    ("task", "project-human"): ("input",),
    # An attestation names its kind, who attests and the bar; a check names the kind.
    **{(noun, "attest"): ("kind", "by", "bar") for noun in ("task", "project", "document")},
    **{(noun, "attestation", "check"): ("kind",) for noun in ("task", "project", "document")},
    # An approval's key binds a kind and a bar; an undo matches the bar its record holds.
    ("document", "approval", "snapshot"): ("kind", "bar"),
    ("document", "approval", "record"): ("kind", "bar"),
    ("document", "approval", "undo"): ("kind",),
    # A comments listing has no instant to read from without `--since`.
    ("task", "comments"): ("since",),
}

# Commands whose required options are keyword-only: named at every call rather than taken by
# position after the operands, as the agreed `task_locate(ids, *, to, ...)` contract spells it.
KEYWORD_ONLY_REQUIRED = {("task", "locate")}

# The commands that read a body from standard input when `--body-file` is absent, which
# generated methods expose as a `body` the client writes there — a body is never a word of
# the command line, so a caller holding text needs no file to pass it.
BODY_COMMANDS = {
    ("task", "comment", "add"),
    ("task", "comment", "edit"),
    ("task", "create"),
    ("project", "create"),
    ("document", "create"),
}

# The commands whose `--answers` generated methods take as a mapping rather than a path: the
# client writes it to the binary's standard input as JSON — which is YAML — and passes
# `--answers -`, so a caller holding answers needs no file to hand them over. A create is in
# both tables, and its method refuses a `body` and `answers` together: standard input holds
# one document.
ANSWERS_COMMANDS = {
    ("template", "render"),
    ("template", "validate"),
    ("task", "create"),
    ("task", "render"),
    ("project", "create"),
    ("project", "render"),
    ("document", "create"),
    ("document", "render"),
}


class DocumentCommand(NamedTuple):
    """A command reading its whole request as one JSON document from a file or `-`."""

    option: str
    """The option naming that file, which the generated method always passes as `-`."""
    parameter: str
    """The generated method's parameter holding the document."""
    model: str
    """The schema root the document is, which the method takes it as and validates it to."""


# The commands that read one request document, which generated methods take as that document —
# typed, or a mapping validated to it — and write to the binary's standard input, passing `-`
# for the option that names the file. A caller holding a batch needs no file to hand it over.
DOCUMENT_COMMANDS: dict[tuple[str, ...], DocumentCommand] = {
    ("task", "find"): DocumentCommand(option="queries", parameter="request", model="FindRequest"),
    ("task", "update-many"): DocumentCommand(
        option="input", parameter="batch", model="UpdateBatch"
    ),
    ("task", "comment", "add-many"): DocumentCommand(
        option="input", parameter="batch", model="CommentBatch"
    ),
    ("task", "parent", "set-many"): DocumentCommand(
        option="input", parameter="batch", model="ParentBatch"
    ),
    ("task", "link", "add-many"): DocumentCommand(
        option="input", parameter="batch", model="LinkBatch"
    ),
    ("task", "link", "remove-many"): DocumentCommand(
        option="input", parameter="batch", model="LinkBatch"
    ),
    ("document", "approval", "record"): DocumentCommand(
        option="input", parameter="request", model="DocumentApprovalRequest"
    ),
    ("document", "approval", "undo"): DocumentCommand(
        option="input", parameter="request", model="DocumentApprovalRequest"
    ),
}

# The options of one command that take either one string or a list of them: `task copy
# --if-version`, one bare version for a one-id copy or `<ID>=<VERSION>` per counterpart.
STRING_OR_LIST_OPTIONS = {("task", "copy"): {"if_version"}}

# The commands whose `file` operand names a template, which generated methods check before the
# binary is started: see `_template_file` below. It is optional, because `--template-loader`
# names the template in its place.
TEMPLATE_FILE_COMMANDS = {
    ("template", "variables"),
    ("template", "render"),
    ("template", "validate"),
}

# The commands whose one operand may be left out, which generated methods default to `None`:
# a template's file, which `--template-loader` stands in for, and the source `cache clear`
# empties, which is every source's cache when left out.
OPTIONAL_OPERAND_COMMANDS = TEMPLATE_FILE_COMMANDS | {("cache", "clear")}

# The one operand of a command that may be left out while the ones before it are required:
# `task assignee set` names no person to unassign the task.
OPTIONAL_TRAILING_OPERANDS = {("task", "assignee", "set"): "person"}

# The repeated options generated methods check are strings before the binary is started: see
# `_strings` below.
TEMPLATE_STRING_LISTS = {
    "search_path",
    "var",
    "unset",
    "metadata",
    "projected",
    "repository",
    "remove_metadata",
    "term_scope",
    "when_destination_assignees",
}


def null_unsets(bundle: SchemaBundle) -> dict[str, list[str]]:
    """Each model's members whose `null` the binary reads as a value, not as absent.

    The schema marks one with `x-null-unsets` — an update's `assignee`, whose `null` unassigns
    while leaving it out leaves the task's assignees as they are — so a caller who sets it to
    `None` explicitly is written `null` rather than having the member left out.
    """
    found: dict[str, set[str]] = {}

    def visit(name: str, schema: object) -> None:
        if not isinstance(schema, dict):
            return
        properties = schema.get("properties")
        if isinstance(properties, dict):
            for key, member in properties.items():
                if isinstance(member, dict) and member.get("x-null-unsets") is True:
                    found.setdefault(name, set()).add(key)
        definitions = schema.get("$defs")
        if isinstance(definitions, dict):
            for inner, definition in definitions.items():
                visit(inner, definition)

    for root, schema in bundle["roots"].items():
        visit(root, schema)
    return {name: sorted(keys) for name, keys in sorted(found.items())}


def generate_client(
    commands: list[tuple[str, ...]],
    destination: Path,
    unsets: dict[str, list[str]] | None = None,
) -> None:
    """Generate one typed method per discovered public command."""
    names = {"_".join(command).replace("-", "_"): command for command in commands}
    missing = sorted(set(names) - set(RESPONSE_ROOTS))
    if missing:
        raise SystemExit(
            "client has no method for command: "
            + ", ".join(name.replace("_", " ") for name in missing)
        )
    positionals = {command: operands(command) for command in commands if operands(command)}
    lines = [
        '"""Generated typed client methods. Do not edit."""',
        "from __future__ import annotations",
        "",
        "import json",
        "from collections.abc import Mapping",
        "from functools import cache",
        "from typing import TYPE_CHECKING, Literal, overload",
        "",
        "from pydantic import BaseModel, JsonValue, RootModel, TypeAdapter, ValidationError",
        "",
        # The models are read through `models` when a method runs, so importing this module
        # imports none of them: each is built when the first method answering with it is
        # called. The names below exist for the annotations alone, which are never evaluated.
        "from . import models as _models",
        "",
        "if TYPE_CHECKING:",
        "    from .models import (",
        *[
            f"        {root},"
            for root in sorted(
                response_roots()
                | {
                    "GlobalId",
                    "NativeId",
                    "Priority",
                    "SourceName",
                    "StatusCategory",
                    "SanitizeDryRun",
                    *(document.model for document in DOCUMENT_COMMANDS.values()),
                }
            )
        ],
        "    )",
        "",
        "POSITIONALS: dict[tuple[str, ...], tuple[str, ...]] = {",
        *[
            f"    {command!r}: {positional!r},"
            for command, positional in sorted(positionals.items())
        ],
        "}",
        '"""The operands each command takes ahead of its options, in order, by command.',
        "",
        "The runtime client builds the argument vector from this rather than from a second",
        "table of its own: a verb whose operand was named in one place and forgotten in the",
        "other generates a method that cannot do what it is named for, and nothing would say",
        "so until the binary refused the invocation.",
        '"""',
        "",
        "type VersionToken = str",
        '"""A task\'s change token, its `version`, exactly as a read of it reported it.',
        "",
        "Opaque: only the source that spelled one reads inside it. A read pinned to one, and a",
        "write expecting one, hand it back to the binary as it came.",
        '"""',
        "",
        "",
        "@cache",
        "def _answers() -> TypeAdapter[dict[str, JsonValue]]:",
        '    """The validator of an answers mapping, built the first time a call passes one."""',
        "    return TypeAdapter(dict[str, JsonValue])",
        "",
        "",
        "def _answers_document(method: str, answers: Mapping[str, JsonValue]) -> str:",
        '    """The answers as the JSON document the binary reads on standard input.',
        "",
        "    Validated strictly first, so a key that is not a string or a value JSON cannot carry",
        "    is refused here rather than coerced into something the caller did not pass; and",
        "    serialised with `allow_nan=False`, because `json.dumps` would otherwise write a",
        "    non-finite float as a bare `NaN` that the binary reads as text.",
        '    """',
        "    if not isinstance(answers, Mapping):",
        "        kind = type(answers).__name__",
        '        message = f"{method}: answers are a {kind}, not a mapping"',
        "        raise TypeError(message)",
        "    try:",
        "        checked = _answers().validate_python(dict(answers), strict=True)",
        "        return json.dumps(checked, allow_nan=False)",
        "    except ValueError as error:",
        '        message = f"{method}: answers are not a JSON mapping: {error}"',
        "        raise TypeError(message) from error",
        "",
        "",
        "def _document(method: str, model: type[BaseModel], document: object) -> str:",
        '    """A batch command\'s request as the JSON document the binary reads on stdin.',
        "",
        "    Taken as its model, or as a mapping validated to it here, so a malformed member is",
        "    refused before the binary is started, naming the member; written by its wire names,",
        "    leaving out every member that is `None`, which the binary reads as absent — but for a",
        "    member it requires, which it reads as `null`.",
        '    """',
        "    match document:",
        "        case BaseModel() if isinstance(document, model):",
        "            checked = document",
        "        case Mapping():",
        "            try:",
        "                checked = model.model_validate(dict(document))",
        "            except ValidationError as error:",
        '                message = f"{method}: the request is not a {model.__name__}: {error}"',
        "                raise TypeError(message) from error",
        "        case _:",
        "            kind = type(document).__name__",
        "            message = (",
        '                f"{method}: the request is a {kind}; next: pass a {model.__name__} or "',
        '                "a mapping of its members"',
        "            )",
        "            raise TypeError(message)",
        '    dumped = checked.model_dump(mode="json", by_alias=True, exclude_none=True)',
        "    written = _required_nulls(checked, dumped)",
        '    compact = (",", ":")',
        "    return json.dumps(written, allow_nan=False, ensure_ascii=False, separators=compact)",
        "",
        "",
        "# Each model's members whose `null` the binary reads as a value: written `null` when the",
        "# caller set them to `None`, rather than left out, which the binary reads as absent.",
        "_NULL_UNSETS: dict[str, frozenset[str]] = {"
        + ", ".join(f"{name!r}: frozenset({keys!r})" for name, keys in (unsets or {}).items())
        + "}",
        "",
        "",
        "def _required_nulls(value: object, dumped: object) -> object:",
        '    """`dumped`, with every required member of `value` that is `None` written as `null`.',
        "",
        "    `exclude_none` leaves out every `None`, which the binary reads as absent; a member it",
        "    requires and reads `null` in — a parent edge's `parent`, whose `null` removes the",
        "    parent — would then be refused as missing rather than read as what it says. So is a",
        "    member `_NULL_UNSETS` names that the caller set to `None`: its `null` is a value.",
        '    """',
        "    match value, dumped:",
        "        case RootModel() as root, _:",
        "            return _required_nulls(root.root, dumped)",
        "        case BaseModel() as model, dict() as out:",
        "            for name, field in type(model).model_fields.items():",
        "                key = field.serialization_alias or field.alias or name",
        "                member = getattr(model, name)",
        "                if member is None:",
        "                    unsets = _NULL_UNSETS.get(type(model).__name__, frozenset())",
        "                    explicit = key in unsets and name in model.model_fields_set",
        "                    if field.is_required() or explicit:",
        "                        out[key] = None",
        "                elif key in out:",
        "                    out[key] = _required_nulls(member, out[key])",
        "            return out",
        "        case list() | tuple() as items, list() as out if len(items) == len(out):",
        "            pairs = zip(items, out, strict=True)",
        "            return [_required_nulls(item, written) for item, written in pairs]",
        "        case Mapping() as mapping, dict() as out:",
        "            for key, item in mapping.items():",
        "                if isinstance(key, str) and key in out:",
        "                    out[key] = _required_nulls(item, out[key])",
        "            return out",
        "        case _:",
        "            return dumped",
        "",
        "",
        "def _string_or_strings(",
        "    method: str, option: str, values: object",
        ") -> str | list[str] | tuple[str, ...] | None:",
        '    """One string, or a repeated option\'s values checked as `_strings` checks them."""',
        "    if isinstance(values, str):",
        "        return values",
        "    return _strings(method, option, values)",
        "",
        "",
        "def _template_file(method: str, file: object) -> str | None:",
        '    """The template path, refused unless it is one — or `None`, for a loader document.',
        "",
        "    Anything but a string would reach the binary as its string form, an empty one names",
        "    no file, and one opening with `-` would be read as an option rather than as the file",
        "    the caller named.",
        '    """',
        "    if file is None:",
        "        return None",
        '    if not isinstance(file, str) or not file or file.startswith("-"):',
        "        message = (",
        '            f"{method}: file is not a template path; next: pass the template\'s "',
        '            "path as a non-empty string, spelling one that starts with `-` as `./-…`"',
        "        )",
        "        raise TypeError(message)",
        "    return file",
        "",
        "",
        "def _strings(",
        "    method: str, option: str, values: object",
        ") -> list[str] | tuple[str, ...] | None:",
        '    """The values of a repeated option, refused unless a list or tuple of strings.',
        "",
        "    Checked rather than passed on whatever they are: each becomes one process argument,",
        "    and anything but a string would reach the binary as its string form — a bare string",
        "    as one argument per character.",
        '    """',
        "    if values is None:",
        "        return None",
        "    if not isinstance(values, (list, tuple)):",
        "        kind = type(values).__name__",
        "        message = (",
        '            f"{method}: {option} is a {kind}, not a list; next: pass a list of "',
        '            "strings"',
        "        )",
        "        raise TypeError(message)",
        "    for index, value in enumerate(values):",
        "        if not isinstance(value, str):",
        "            kind = type(value).__name__",
        "            message = (",
        '                f"{method}: {option}[{index}] is a {kind}, not a string; next: pass "',
        '                "each entry as a string"',
        "            )",
        "            raise TypeError(message)",
        "    return values",
        "",
        "",
        "def _stdin(",
        "    method: str,",
        "    body: str | None,",
        "    answers: Mapping[str, JsonValue] | None,",
        "    named: bool = False,",
        ") -> str | None:",
        '    """What a create or a render writes to the binary\'s standard input.',
        "",
        "    The answers as JSON, or a create's plain body — never both, because standard input",
        "    holds one document; and never a body beside a template, a loader document or a body",
        "    file (`named`), which the binary reads instead of it.",
        '    """',
        "    if body is not None and answers is not None:",
        "        message = (",
        '            f"{method}: body and answers both go to standard input; next: pass a body "',
        '            "without a template, or answers with one"',
        "        )",
        "        raise TypeError(message)",
        "    if body is not None and named:",
        "        message = (",
        '            f"{method}: body is read only when no template, template_loader or "',
        '            "body_file names the body; next: pass one of them, not both"',
        "        )",
        "        raise TypeError(message)",
        "    if body is not None and not isinstance(body, str):",
        "        kind = type(body).__name__",
        '        message = f"{method}: body is a {kind}, not a string"',
        "        raise TypeError(message)",
        "    if answers is not None:",
        "        return _answers_document(method, answers)",
        "    return body",
        "",
        "",
        "class GeneratedClient:",
        '    """Methods generated from the binary command surface."""',
        "",
        "    async def _invoke[T](",
        "        self,",
        "        command: list[str],",
        "        model: object,",
        "        *,",
        "        stdin: str | None = None,",
        "        **options: object,",
        "    ) -> T:",
        "        raise NotImplementedError",
        "",
    ]
    positional_types = {
        "id": "GlobalId | str",
        # `task copy`, `document copy`, `task show-many`, `task locate` and `task relations` take
        # one or more ids, the variadic positionals the command surface has; the client passes
        # each through.
        "ids": "list[GlobalId | str] | tuple[GlobalId | str, ...]",
        # `task status set` takes the category it sets as its second operand, spelled as the
        # binary's status vocabulary spells it — which is exactly the generated enum's values.
        "category": "StatusCategory | str",
        # `task priority set` takes the priority it sets as its second operand, spelled as the
        # binary spells it — which is exactly the generated enum's values.
        "priority": "Priority | str",
        # `task content set` reads the task's new content from this file, byte for byte.
        "file": "str",
        "source": "SourceName | str",
        # `metadata set` takes its key as a string, and its value as the JSON text the binary
        # parses strictly — exactly the word the command line takes, so what a caller writes
        # is what the binary reads, and a value is never re-encoded on its way there.
        "key": "str",
        "value": "str",
    }
    for name, command in sorted(names.items()):
        root = RESPONSE_ROOTS[name]
        return_type = RETURN_TYPES.get(name, " | ".join((root, *ALTERNATE_ROOTS.get(name, ()))))
        taken = positionals.get(command, ())
        required = REQUIRED_OPTIONS.get(command, ())
        document = DOCUMENT_COMMANDS.get(command)
        keywords = [
            item
            for item in option_names(command)
            if item not in taken
            and item not in required
            and not (command in ANSWERS_COMMANDS and item == "answers")
            and not (document is not None and item == document.option)
        ]
        body = ["body: str | None = None"] if command in BODY_COMMANDS else []
        if command in ANSWERS_COMMANDS:
            body = [*body, "answers: Mapping[str, JsonValue] | None = None"]
        optional = command in OPTIONAL_OPERAND_COMMANDS
        parameters = (
            [
                f"{positional}: {positional_types.get(positional, 'str')}"
                + (
                    " | None = None"
                    if optional or OPTIONAL_TRAILING_OPERANDS.get(command) == positional
                    else ""
                )
                for positional in taken
            ]
            + (
                []
                if document is None
                else [
                    f"{document.parameter}: {document.model} | Mapping[str, JsonValue]",
                ]
            )
            # A required option is typed as the operand of its name is, unless its command
            # shapes it otherwise: `project create --id` is a native id, not a qualified one. It
            # follows the `*` for a command whose required options are keyword-only.
            + (["*"] if command in KEYWORD_ONLY_REQUIRED else [])
            + [
                f"{option}: {option_type(command, option)}"
                if option in COMMAND_OPTIONS.get(command, {})
                else f"{option}: {positional_types.get(option, 'str')}"
                for option in required
            ]
            + ([] if command in KEYWORD_ONLY_REQUIRED else ["*"])
            + [f"{item}: {option_type(command, item)} | None = None" for item in keywords]
            + body
        )
        if parameters[-1] == "*":
            parameters.pop()
        passed = [f"{item}={item}" for item in [*taken, *required, *keywords]]
        if command in TEMPLATE_FILE_COMMANDS:
            passed[0] = f"file=_template_file({name!r}, file)"
        passed = [
            f"{item}=_strings({name!r}, {item!r}, {item})"
            if item in TEMPLATE_STRING_LISTS
            else f"{item}=_string_or_strings({name!r}, {item!r}, {item})"
            if item in STRING_OR_LIST_OPTIONS.get(command, set())
            else entry
            for item, entry in zip([*taken, *required, *keywords], passed, strict=True)
        ]
        if document is not None:
            passed.extend(
                [
                    f'{document.option}="-"',
                    f"stdin=_document({name!r}, _models.{document.model}, {document.parameter})",
                ]
            )
        passed.extend(
            f"{option}={value!r}" for option, value in FIXED_OPTIONS.get(command, {}).items()
        )
        if command in ANSWERS_COMMANDS:
            passed.append('answers=None if answers is None else "-"')
            if command in BODY_COMMANDS:
                named = (
                    "template is not None or template_loader is not None or body_file is not None"
                )
                passed.append(f"stdin=_stdin({name!r}, body, answers, {named})")
            else:
                passed.append(f"stdin=_stdin({name!r}, None, answers)")
        elif body:
            passed.append("stdin=body")
        if "sanitize_dry_run" in keywords:
            ordinary = [
                parameter.replace(
                    "sanitize_dry_run: bool | None = None",
                    "sanitize_dry_run: Literal[False] | None = None",
                )
                for parameter in parameters
            ]
            preview = [
                parameter.replace(
                    "sanitize_dry_run: bool | None = None", "sanitize_dry_run: Literal[True]"
                )
                for parameter in parameters
            ]
            lines.extend(
                [
                    "    @overload",
                    f"    async def {name}(self, {', '.join(ordinary)}) -> {return_type}: ...",
                    "",
                    "    @overload",
                    f"    async def {name}(self, {', '.join(preview)})"
                    f" -> {return_type} | SanitizeDryRun: ...",
                    "",
                    "    @overload",
                    f"    async def {name}(self, {', '.join(parameters)})"
                    f" -> {return_type} | SanitizeDryRun: ...",
                    "",
                ]
            )
            return_type = f"{return_type} | SanitizeDryRun"
        lines.extend(
            [
                f"    async def {name}(self, {', '.join(parameters)}) -> {return_type}:",
                f'        """Run ``onetaskgraph {" ".join(command)}``."""',
                "        return await self._invoke("
                f"{list(command)!r}, {lazy_type(return_type)}, {', '.join(passed)})",
                "",
            ]
        )
    (destination / "client.py").write_text("\n".join(lines), encoding="utf-8")
    (destination / "__init__.py").write_text(
        '"""The generated client and models; each model is imported when first used."""\n'
        "\n"
        "from typing import TYPE_CHECKING\n"
        "\n"
        "from . import models as _models\n"
        "from . import client as client\n"
        "from .client import GeneratedClient as GeneratedClient\n"
        "\n"
        "if TYPE_CHECKING:\n"
        "    from .models import *  # noqa: F403  # Schema roots define the public set.\n"
        "\n"
        # Not `import *` at run time: it reads every name `__all__` lists, which would build
        # every model the lazy `models` module exists to leave unbuilt.
        '__all__ = ["GeneratedClient", "client"]\n'
        "__all__ += _models.__all__\n"
        "\n"
        "if not TYPE_CHECKING:\n"
        "\n"
        "    def __getattr__(name: str) -> object:\n"
        '        """Resolve a schema root through `models`, which imports its module alone."""\n'
        "        try:\n"
        "            value = getattr(_models, name)\n"
        "        except AttributeError:\n"
        '            message = f"module {__name__!r} has no attribute {name!r}"\n'
        "            raise AttributeError(message) from None\n"
        "        globals()[name] = value\n"
        "        return value\n"
        "\n"
        "    def __dir__() -> list[str]:\n"
        '        """Every name bound here and every root, imported or not."""\n'
        "        return sorted({*globals(), *__all__})\n",
        encoding="utf-8",
    )


def lazy_type(annotation: str) -> str:
    """A method's return type as the run-time expression `_invoke` validates against.

    Every root in it is read through `_models`, so the module defining it is imported when
    the method is first called rather than when the client is.
    """
    return re.sub(r"\b([A-Z]\w*)", r"_models.\1", annotation)


def enum_defaults(lines: list[str]) -> list[str]:
    """Render a defaulted enum field as its member rather than as the raw schema value.

    The code generator writes a schema `default` back as the JSON literal it was, so a
    field annotated with a generated `StrEnum` is assigned a bare string — which the type
    checker rejects, because a `str` is not that enum. The bundle carries one such field
    today (`Capabilities.documents`, `"unsupported"` when a plugin omits it) and will carry
    more the day another optional enum member lands, so this rewrites by rule rather than
    by name.

    A default this cannot place is left exactly as it was. That is deliberate: the type
    check is what caught this one, and it is what should catch the next one rather than a
    silent rewrite here that guesses wrong.
    """
    members: dict[str, dict[str, str]] = {}
    enum_name: str | None = None
    for line in lines:
        if declared := re.fullmatch(r"class (\w+)\(StrEnum\):", line):
            enum_name = declared.group(1)
            members[enum_name] = {}
        elif enum_name is not None:
            if member := re.fullmatch(r"    (\w+) = \"(.*)\"", line):
                members[enum_name][member.group(2)] = member.group(1)
            elif line.strip():
                enum_name = None

    rewritten: list[str] = []
    annotated: str | None = None
    for line in lines:
        # A field the formatter fits on one line — `FindQuery.in_` — carries its type and its
        # default together.
        if one_line := re.fullmatch(
            r"(    \w+: Annotated\[(\w+)(?: \| None)?, .*\] = )\"(.*)\"", line
        ):
            member = members.get(one_line.group(2), {}).get(one_line.group(3))
            if member is not None:
                line = f"{one_line.group(1)}{one_line.group(2)}.{member}"
            annotated = None
        elif re.fullmatch(r"    \w+: Annotated\[", line):
            annotated = ""
        elif annotated == "" and (typed := re.fullmatch(r"        (\w+)(?: \| None)?,", line)):
            annotated = typed.group(1)
        elif assigned := re.fullmatch(r"    \] = \"(.*)\"", line):
            member = members.get(annotated or "", {}).get(assigned.group(1))
            if member is not None:
                line = f"    ] = {annotated}.{member}"
            annotated = None
        rewritten.append(line)
    return rewritten


def format_generated(destination: Path) -> None:
    """Apply the package's locked formatter to deterministic generated output."""
    subprocess.run(["ruff", "format", str(destination)], check=True, capture_output=True)
    subprocess.run(
        # `I001` alongside `F401` because the package's own lint enforces import order and
        # the code generator does not: it emits imports in the order it happens to need
        # them, so a root that gains a type can reorder them into something `ruff check`
        # then refuses. Sorting here keeps generated output passing the same lint every
        # hand-written module passes.
        ["ruff", "check", "--fix", "--select", "F401,I001", str(destination)],
        check=True,
    )
    # After formatting rather than before it: [`enum_defaults`] reads each field in the shape
    # the formatter writes it, which is what lets it be one rule rather than a guess at what
    # the code generator happened to emit on one line or several.
    for module in sorted(destination.glob("*.py")):
        lines = module.read_text(encoding="utf-8").splitlines()
        rewritten = enum_defaults(lines)
        if rewritten != lines:
            module.write_text("\n".join(rewritten) + "\n", encoding="utf-8")
    subprocess.run(["ruff", "format", str(destination)], check=True, capture_output=True)


def check_generated(expected_dir: Path, actual_dir: Path) -> None:
    """Reject a generated directory that differs from the expected output."""
    expected = {
        path.name: path.read_text(encoding="utf-8")
        for path in expected_dir.iterdir()
        if path.is_file()
    }
    actual = {
        path.name: path.read_text(encoding="utf-8")
        for path in actual_dir.iterdir()
        if path.is_file()
    }
    changed = sorted(
        set(expected) ^ set(actual)
        | {name for name in expected.keys() & actual.keys() if expected[name] != actual[name]}
    )
    if changed:
        raise SystemExit(
            "generated Python SDK is stale: "
            + ", ".join(changed)
            + "; run `uv run python generate.py` from sdks/python to regenerate"
        )


# One object's members, each keyed by its wire name, as a schema declares them or a model reads
# them; and every such object of one root, keyed by its members so the two sides can be paired
# without depending on the names the generator chose.
Members = dict[str, JsonValue]
Nullability = dict[frozenset[str], set[frozenset[str]]]


def admits_null(schema: JsonValue, root: JsonValue, seen: frozenset[str] = frozenset()) -> bool:
    """Whether JSON `null` validates against `schema`, following local references.

    A schema is the conjunction of its keywords, so `null` validates only where every keyword
    that can refuse it accepts it; a keyword that constrains another type — `properties`,
    `items`, `format`, `minimum` — accepts `null` by JSON Schema's own rule. A keyword this
    reads in a shape JSON Schema does not define is refused rather than guessed at.
    """
    if isinstance(schema, bool):
        return schema
    if not isinstance(schema, dict):
        raise SystemExit(
            f"binary emitted {json.dumps(schema)} where a schema belongs; next: emit every "
            "member as a JSON Schema object or boolean"
        )
    declared = schema.get("type", "null")
    if not (
        isinstance(declared, str)
        or (isinstance(declared, list) and all(isinstance(kind, str) for kind in declared))
    ):
        raise SystemExit(f"binary emitted a schema `type` of {json.dumps(declared)}")
    enumerated = schema.get("enum", [None])
    if not isinstance(enumerated, list):
        raise SystemExit(f"binary emitted a schema `enum` of {json.dumps(enumerated)}")
    reference = schema.get("$ref")
    if reference is not None and not isinstance(reference, str):
        raise SystemExit(f"binary emitted a schema `$ref` of {json.dumps(reference)}")
    refusals = [
        "null" not in ([declared] if isinstance(declared, str) else declared),
        "const" in schema and schema["const"] is not None,
        None not in enumerated,
        any(not admits_null(v, root, seen) for v in schema_variants(schema, "allOf")),
        "anyOf" in schema
        and not any(admits_null(v, root, seen) for v in schema_variants(schema, "anyOf")),
        "oneOf" in schema
        and sum(admits_null(v, root, seen) for v in schema_variants(schema, "oneOf")) != 1,
        "not" in schema and admits_null(schema["not"], root, seen),
        reference is not None
        and reference not in seen
        and not admits_null(resolve_reference(reference, root), root, seen | {reference}),
    ]
    return not any(refusals)


def schema_variants(schema: dict[str, JsonValue], combinator: str) -> list[JsonValue]:
    """The variants `schema` lists under `combinator`, refusing any that is not a schema.

    A variant that is a schema but carries no members of its own is still a variant, and is
    returned; one that is neither an object nor a boolean is no schema at all.
    """
    variants = schema.get(combinator, [])
    if not isinstance(variants, list):
        raise SystemExit(
            f"binary emitted a schema whose `{combinator}` is not a list; next: emit every "
            "combinator as an array of schemas, as JSON Schema defines it"
        )
    for variant in variants:
        if not isinstance(variant, dict | bool):
            raise SystemExit(
                f"binary emitted {json.dumps(variant)} as a `{combinator}` variant; next: emit "
                "every variant as a JSON Schema object or boolean"
            )
    return variants


def root_model_default(generated: list[str], field: str, model: str) -> list[str]:
    """`generated` with `field`'s default spelled as an instance of the root model it is typed by.

    A configuration member the schema types by reference to a root of its own, and defaults to
    an empty object, is generated as that root model with the default `{}`: a dict literal a
    type checker refuses for a `RootModel`, although the model validates it into one. Spelled
    `Model({})`, it is the same default, typed. Refused rather than skipped when the member is
    not generated that way, so a generator change cannot leave the default as it was quietly.
    """
    start = next(
        (at for at, line in enumerate(generated) if line == f"    {field}: Annotated["), None
    )
    end = next(
        (
            at
            for at, line in enumerate(generated)
            if start is not None and at > start and line.startswith("    ] = ")
        ),
        None,
    )
    if start is None or end is None or generated[start + 1].strip() != f"{model},":
        raise SystemExit(
            f"the generated `{field}` is no longer a `{model}` with a default; next: drop the "
            "root_model_default call for it, or emit the member the way it expects"
        )
    if generated[end] != "    ] = {}":
        raise SystemExit(
            f"the generated `{field}` defaults to {generated[end].removeprefix('    ] = ')!r}, "
            "not an empty object; next: update root_model_default to spell that default"
        )
    return [*generated[:end], f"    ] = {model}({{}})", *generated[end + 1 :]]


def resolve_reference(reference: str, root: JsonValue) -> JsonValue:
    """The local definition `reference` names, refusing one the root does not define.

    Refused rather than read as an empty schema, which admits anything: a reference the guard
    cannot follow is a member whose nullability it cannot vouch for.
    """
    definitions = root.get("$defs") if isinstance(root, dict) else None
    name = reference.removeprefix("#/$defs/")
    found = definitions.get(name) if isinstance(definitions, dict) else None
    if name == reference or found is None:
        raise SystemExit(
            f"binary emitted a schema reference {reference!r} that is not a definition of its "
            "own root; next: emit every root with its definitions under `$defs`"
        )
    return found


def schema_objects(value: JsonValue, root: JsonValue, inherited: Members) -> list[Members]:
    """Every object schema under `value` that the generator renders as one model's members.

    An object's own members join those of a definition it references beside them, and an
    object whose `oneOf` or `anyOf` variants carry members of their own is rendered once per
    variant, holding the object's members and that variant's together — which is the shape
    the generator gives an internally tagged enum with fields beside the tag.
    """
    if isinstance(value, list):
        return [found for item in value for found in schema_objects(item, root, {})]
    if not isinstance(value, dict):
        return []
    properties = value.get("properties")
    if "properties" not in value:
        return [found for child in value.values() for found in schema_objects(child, root, {})]
    if not isinstance(properties, dict):
        raise SystemExit(
            f"binary emitted a schema `properties` of {json.dumps(properties)}; next: emit an "
            "object's members as a map from each name to its schema"
        )
    members = dict(inherited)
    reference = value.get("$ref")
    if reference is not None and not isinstance(reference, str):
        raise SystemExit(f"binary emitted a schema `$ref` of {json.dumps(reference)}")
    if reference is not None:
        referenced = resolve_reference(reference, root)
        beside = referenced.get("properties") if isinstance(referenced, dict) else None
        members |= beside if isinstance(beside, dict) else {}
    members |= properties
    found: list[Members] = []
    variants = [
        variant
        for combinator in ("oneOf", "anyOf")
        for variant in schema_variants(value, combinator)
        if isinstance(variant, dict) and isinstance(variant.get("properties"), dict)
    ]
    for variant in variants:
        found += schema_objects(variant, root, members)
    if not variants:
        found.append(members)
    for key, child in value.items():
        if key not in {"oneOf", "anyOf", "properties"}:
            found += schema_objects(child, root, {})
    for child in properties.values():
        found += schema_objects(child, root, {})
    return found


def schema_nullability(schema: JsonValue) -> Nullability:
    """Which members of every object one root declares accept `null`, by the schema."""
    declared: Nullability = {}
    for members in schema_objects(schema, schema, {}):
        nullable = frozenset(
            name for name, member in members.items() if admits_null(member, schema)
        )
        declared.setdefault(frozenset(members), set()).add(nullable)
    return declared


def model_nullability(module: Path) -> Nullability:
    """Which fields of every generated model in `module` accept `None`, by decoding one.

    Decoding rather than reading the annotation's text is the point: it is what a consumer's
    `model_validate` does with an explicit `null`, whatever spelling the generator chose.
    """
    name = f"_nullability_{module.stem}"
    spec = importlib.util.spec_from_file_location(name, module)
    if spec is None or spec.loader is None:
        raise SystemExit(f"cannot load the generated module {module}")
    loaded = importlib.util.module_from_spec(spec)
    # Registered while it runs, because its postponed annotations resolve through it.
    sys.modules[name] = loaded
    try:
        spec.loader.exec_module(loaded)
        generated: Nullability = {}
        for model in vars(loaded).values():
            if not (
                inspect.isclass(model)
                and issubclass(model, BaseModel)
                and not issubclass(model, RootModel)
                and model.__module__ == name
                and model.model_fields
            ):
                continue
            fields = {field.alias or key: field for key, field in model.model_fields.items()}
            nullable = frozenset(wire for wire in fields if accepts_none(model, wire))
            generated.setdefault(frozenset(fields), set()).add(nullable)
        return generated
    finally:
        del sys.modules[name]


def accepts_none(model: type[BaseModel], wire: str) -> bool:
    """Whether `model` decodes a document carrying an explicit `null` for its member `wire`.

    The document holds that member alone, so the members it leaves out may be refused as
    missing; only a refusal located at `wire` itself says the `null` was refused.
    """
    try:
        model.model_validate({wire: None})
    except ValidationError as refused:
        return not any(error["loc"][:1] == (wire,) for error in refused.errors())
    return True


def nullability_disagreements(bundle: SchemaBundle, destination: Path) -> list[str]:
    """Every object whose members accept `null` in the generated models but not the schema.

    Or the other way round, over every root generated into `destination`. A schema object with
    no model holding exactly its members is a disagreement too: a pairing this cannot make is
    a member this cannot vouch for.

    Objects are paired by the names of their members, not by the model names the generator
    chose, so two objects of one root holding the same member names are compared as one set of
    nullability patterns: a pattern present on one side and absent on the other is reported,
    and two such objects trading patterns with each other is not.
    """
    disagreements: list[str] = []
    for root in sorted(response_roots() | CONTRACT_ROOTS):
        declared = schema_nullability(bundle["roots"][root])
        generated = model_nullability(destination / f"{camel_to_snake(root)}.py")
        for members in sorted(declared.keys() | generated.keys(), key=sorted):
            schema_side = sorted(sorted(nullable) for nullable in declared.get(members, set()))
            model_side = sorted(sorted(nullable) for nullable in generated.get(members, set()))
            if schema_side != model_side:
                disagreements.append(
                    f"{root} object {{{', '.join(sorted(members))}}}: the schema admits null "
                    f"for {schema_side or 'no such object'}, the models for "
                    f"{model_side or 'no such model'}"
                )
    return disagreements


def validate_schema_bundle(parsed: JsonValue) -> SchemaBundle:
    """Validate the binary's schema output before generation consumes a root."""
    if not isinstance(parsed, dict) or not isinstance(parsed.get("roots"), dict):
        raise SystemExit("binary emitted an invalid schema bundle: expected an object with roots")
    bundle = TypeAdapter(SchemaBundle).validate_python(parsed)
    required = response_roots() | CONTRACT_ROOTS
    missing = sorted(required - bundle["roots"].keys())
    malformed = sorted(
        name
        for name in required & bundle["roots"].keys()
        if not isinstance(bundle["roots"][name], dict)
    )
    if missing or malformed:
        details = [f"missing roots: {', '.join(missing)}"] if missing else []
        details += [f"non-object roots: {', '.join(malformed)}"] if malformed else []
        raise SystemExit("binary emitted an invalid schema bundle: " + "; ".join(details))
    return bundle


def generate(bundle: SchemaBundle, *, check: bool, destination: Path = GENERATED) -> None:
    """Write or check generated output for one validated bundle."""
    commands = leaves()
    with tempfile.TemporaryDirectory() as temporary:
        target = Path(temporary) if check else destination
        generate_models(bundle, target)
        generate_client(commands, target, null_unsets(bundle))
        format_generated(target)
        if disagreements := nullability_disagreements(bundle, target):
            raise SystemExit(
                "the generated models and the schema disagree about which members accept "
                "`null`:\n  "
                + "\n  ".join(disagreements)
                + "\nnext: make the schema say what the wire accepts at its Rust source, or "
                "the generator's options generate what the schema says; never edit the "
                "generated text"
            )
        if check:
            check_generated(target, destination)


def main() -> None:
    """Regenerate, or compare regeneration with the committed package."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    parsed = json.loads(run_workspace_binary("schema"))
    generate(validate_schema_bundle(parsed), check=args.check)


if __name__ == "__main__":
    main()
