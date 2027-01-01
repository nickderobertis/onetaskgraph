#!/usr/bin/env bash
# Reconcile docs/plugin-protocol.md against the traits it mirrors.
#
# That document is normative — someone writes a plugin in another language from it alone,
# with no compiler between them and the trait — so every name it states is a restatement of
# Rust, and drift in either direction reaches that author as a protocol this engine does not
# speak. Both directions therefore fail here: names Rust has and the document lacks, and
# names the document has and Rust no longer declares.
#
# Its tables have rows to read back. Its prose does not, so the document's own markup stands
# in for them: a backticked JSON string is a serialized value, and a backticked snake_case
# word in the `Capabilities` section is a field. A value one section borrows from another is
# recorded below with the enum that declares it, rather than the reverse direction being
# widened to accept it.
#
# Every check is scoped to the section that *specifies* the thing, never to the whole
# document: a name occurring in an unrelated paragraph is not a specification of it, and a
# check satisfied that way passes over the drift it exists to catch. The sections are named
# below, so a renamed or deleted one fails loudly instead of quietly widening the search.
set -euo pipefail

readonly ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

DOCUMENT="$ROOT/docs/plugin-protocol.md" \
API_SRC="$ROOT/crates/onetaskgraph-plugin-api/src" \
TRANSPORT="$ROOT/crates/onetaskgraph-core/src/subprocess/connection.rs" \
DEADLINE_SOURCE="$ROOT/crates/onetaskgraph-core/src/subprocess/source.rs" \
SUBPROCESS_CONFIG="$ROOT/crates/onetaskgraph-core/src/subprocess/plugin.rs" \
WIRE="$ROOT/crates/onetaskgraph-core/src/subprocess/wire.rs" \
python3 <<'PY'
import json
import os
import re
import sys


def refuse(problem, next_action):
    print(f"check-protocol-contract: {problem}", file=sys.stderr)
    print(f"check-protocol-contract: {next_action}", file=sys.stderr)
    raise SystemExit(1)


def read(path, what):
    """One input file, reported by name rather than as a traceback if it will not open."""
    try:
        return open(path, encoding="utf-8").read()
    except (OSError, UnicodeDecodeError) as problem:
        refuse(
            f"could not read {path}: {problem}.",
            f"restore {what} as readable UTF-8 text, or point this check at where it "
            "moved to.",
        )


def api(module):
    """One module of `onetaskgraph-plugin-api`."""
    return read(os.path.join(os.environ["API_SRC"], module), f"the api crate's `{module}`")


document = read(os.environ["DOCUMENT"], "the protocol document")
source_rs = api("source.rs")
error_rs = api("error.rs")
contract_rs = (
    error_rs
    + api("capability.rs")
    + api("query.rs")
    + api("work.rs")
    + api("write.rs")
    + api("metering.rs")
    + api("issue.rs")
)

# Why the template operations are exempt: the protocol does not carry them at all, the engine
# refuses each for a hosted source before sending anything, and the paragraph after §4's method
# table says so. Carrying them would add seven rows and seven sections here, and delete
# these entries.
NOT_CARRIED_REASON = (
    "not carried: the paragraph after §4's method table says the engine refuses it for a "
    "hosted source before sending anything"
)

CACHE_ONLY_REASON = (
    "not carried: §4.13e says a plugin says it to the store's local cache through "
    "`TaskSource` and never over this protocol, and the engine keeps no cache of a "
    "subprocess-hosted source"
)

# Trait methods the protocol deliberately does not carry as methods of its own, each with
# the reason. A method missing from BOTH this map and the document's table is drift.
DOCUMENT_COMMENTS_REASON = (
    "not carried: the paragraph after §4's method table says the engine answers "
    "`keeps_document_comments` itself, false, and so never sends a document comment call"
)

NOT_METHODS = {
    "kind": "settled by the handshake response's `kind` field",
    "keeps_document_comments": DOCUMENT_COMMENTS_REASON,
    "document_comments": DOCUMENT_COMMENTS_REASON,
    "batches_document_comments": DOCUMENT_COMMENTS_REASON,
    "document_comments_many": DOCUMENT_COMMENTS_REASON,
    "add_document_comment": DOCUMENT_COMMENTS_REASON,
    "add_document_comment_seen": DOCUMENT_COMMENTS_REASON,
    "edit_document_comment": DOCUMENT_COMMENTS_REASON,
    "delete_document_comment": DOCUMENT_COMMENTS_REASON,
    "capabilities": "settled by the handshake response's `capabilities` field",
    "writes": "settled by the handshake response's `writes` field, which §3.3 specifies",
    "drops_link_titles": (
        "settled by the handshake response's `drops_link_titles` field, which §3.19 specifies"
    ),
    "titles_documents": (
        "settled by the handshake response's `titles_documents` field, which §3.20 specifies"
    ),
    "get_task_details": (
        "not a message: §4.4 says the engine answers it for a hosted source from `get_task` "
        "and `task_comments`, which carry everything it reads"
    ),
    "query_task_details": (
        "not a message: §4.4 says a hosted source uses the default, delegating to "
        "`query_tasks` without comments and refusing when comments are requested"
    ),
    "order_versions": (
        "not carried: §4.13d says the protocol carries no ordering method, so a hosted "
        "plugin's tokens are compared for equality alone"
    ),
    "copy_version_coverage": (
        "not carried: §4.13d says what a copy's skip may take a token as vouching for is "
        "read in process, so a hosted plugin declares no part and none of its tasks is skipped"
    ),
    "get_task_details_for_copy": (
        "not a message: §4.4 says the engine answers it for a hosted source exactly as "
        "`get_task_details`, which crosses as `get_task_detail` or `get_task` and "
        "`task_comments`"
    ),
    "query_projects_by_origin": (
        "not a message: §4.4 says the engine answers it for a hosted source as "
        "`query_projects` with no filter, every page walked and narrowed to that origin"
    ),
    "query_documents_by_origin": (
        "not a message: §4.4 says the engine answers it for a hosted source as "
        "`query_documents` with no filter, every page walked and narrowed to that origin"
    ),
    "read_ahead_for_copy": (
        "not a message: §4.4 says the engine reads nothing ahead for a hosted source, so "
        "each counterpart crosses as its own `get_task`, `get_project` or `get_document`"
    ),
    "read_ahead_records_for_copy": (
        "not a message: §4.4 says the engine reads nothing ahead for a hosted source, so "
        "each counterpart crosses as its own `get_task`, `get_project` or `get_document`"
    ),
    "read_whole_project": (
        "not a message: §4.4 says the engine answers it for a hosted source by the trait's "
        "default, none, so a project crosses as its own `get_project`, `query_tasks`, "
        "`query_documents` and dependency reads"
    ),
    "query_tasks_batch": (
        "not a message: §4.5 says the engine answers it for a hosted source by the trait's "
        "default, one `query_tasks` per query"
    ),
    "records_created_together": (
        "not a message: §4.9 says the engine answers it for a hosted source by the trait's "
        "default, false, and never asks it `write_tasks`"
    ),
    "add_comments": (
        "not a message: §4.16 says the engine answers it for a hosted source by the trait's "
        "default, one `add_comment` per comment"
    ),
    "read_relations": (
        "not a message: §4.21 says the engine answers it for a hosted source by the trait's "
        "default, a refusal: a hosted source holds no relations"
    ),
    "set_parents": (
        "not a message: §4.21 says the engine answers it for a hosted source by the trait's "
        "default, a refusal: a hosted source holds no relations"
    ),
    "add_native_links": (
        "not a message: §4.21 says the engine answers it for a hosted source by the trait's "
        "default, a refusal: a hosted source holds no relations"
    ),
    "remove_native_links": (
        "not a message: §4.21 says the engine answers it for a hosted source by the trait's "
        "default, a refusal: a hosted source holds no relations"
    ),
    "link_types": (
        "not a message: §4.21 says the engine answers it for a hosted source by the trait's "
        "default, no type mirrored"
    ),
    "projected_locations": (
        "not a message: §4.5 says the engine answers it for a hosted source by the trait's "
        "default, no location, and matches a projected location against stored metadata"
    ),
    "projected_fields": (
        "not a message: §4.5 says the engine answers it for a hosted source by the trait's "
        "default, no value"
    ),
    "update_tasks": (
        "not a message: §4.21 says the engine answers it for a hosted source by the trait's "
        "default, one `update_task` per update"
    ),
    "read_ahead_origins_for_copy": (
        "not a message: §4.4 says the engine reads nothing ahead for a hosted source, so "
        "each origin query crosses as its own `query_tasks`, `query_projects` or "
        "`query_documents`"
    ),
    "member_classifications": (
        "not a message: §4.4 says the engine answers it for a hosted source by its default, "
        "none, so a project's members cross as its own `query_tasks` and `query_documents`"
    ),
    "create_batch_limit": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, one, so every task crosses as its own `write_task`"
    ),
    "write_tasks": (
        "not a message: §4.9 says the engine never asks it of a hosted source, whose "
        "`create_batch_limit` is one, so every task crosses as its own `write_task`"
    ),
    "begin_deferred_writes": (
        "not a message: §4.9 says a hosted source holds nothing back, so every `write_task` "
        "and `write_project` lands whole before it answers"
    ),
    "finish_writes": (
        "not a message: §4.9 says a hosted source holds nothing back, so there is nothing "
        "for it to send"
    ),
    "status_as_written": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, with the status it would write"
    ),
    "written_location": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, knowing no location, and reads the item where it needs one"
    ),
    "creation_repository": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does"
    ),
    "creates_projects": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, from the handshake's `projects` capability"
    ),
    "placement_context": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, keeping no placement between processes"
    ),
    "prime_placement": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, taking nothing, so every create crosses as its own `write_task`"
    ),
    "written_context": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, keeping nothing of a task it wrote"
    ),
    "prime_written": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, taking nothing, so every update crosses as its own `update_task`"
    ),
    "created_with_key": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, finding nothing, so a retried copy creates as it always did"
    ),
    "adopts_into": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, `false`, so `--into` is refused before anything is read"
    ),
    "stores_file_assets": (
        "not a message: §4.9a says the engine answers it for a hosted source as the trait's "
        "default does, `false`, so a write carrying a file is refused before it is sent"
    ),
    "create_key_lags": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, `false`, so a retry waits for nothing"
    ),
    "creation_refusal": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, refusing nothing"
    ),
    "hold_item": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, offering no hold, so its intents are advisory"
    ),
    "release_item": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, releasing nothing"
    ),
    "item_snapshot": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, keeping no snapshot"
    ),
    "restore_item": (
        "not a message: §4.9 says it is never asked of a hosted source, which keeps no "
        "snapshot"
    ),
    "remove_record_metadata": (
        "not a message: §4.9 says it crosses for a task as `update_task` and is refused for a "
        "project or a document, which the engine writes back whole"
    ),
    "written_task": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, knowing nothing of a write"
    ),
    "written_version": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, so a write's `result` carries a `null` `version`"
    ),
    "check_status_write": (
        "not a message: §4.9 says the engine answers it for a hosted source as the trait's "
        "default does, and the plugin's own write refuses a status it has no name for"
    ),
    "maps_status": (
        "not a message: §3.5 says the engine answers it for a hosted source from the "
        "`statuses` its handshake lists, sending nothing"
    ),
    "set_task_status_reading": (
        "not a message: §4.17 says the engine answers it for a hosted source from `get_task` "
        "and `set_task_status`, which carry everything it reads and writes"
    ),
    "keeps_template_answers": NOT_CARRIED_REASON,
    "task_template_answers": NOT_CARRIED_REASON,
    "document_template_answers": NOT_CARRIED_REASON,
    "project_template_answers": NOT_CARRIED_REASON,
    "write_task_rendered": NOT_CARRIED_REASON,
    "write_document_rendered": NOT_CARRIED_REASON,
    "write_project_rendered": NOT_CARRIED_REASON,
    "set_task_rendering": NOT_CARRIED_REASON,
    "set_document_rendering": NOT_CARRIED_REASON,
    "set_project_rendering": NOT_CARRIED_REASON,
    "set_task_rendering_with_assets": NOT_CARRIED_REASON,
    "set_document_rendering_with_assets": NOT_CARRIED_REASON,
    "set_document_rendering_titled": NOT_CARRIED_REASON,
    "write_task_with_assets": (
        "not a message of its own: the paragraph after §4's method table says it crosses as "
        "`write_task` carrying the `assets` member §4.9a specifies"
    ),
    "write_document_with_assets": (
        "not a message of its own: the paragraph after §4's method table says it crosses as "
        "`write_document` carrying the `assets` member §4.9a specifies"
    ),
    "upload_task_assets": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "uploads nothing ahead of a create"
    ),
    "upload_document_assets": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "uploads nothing ahead of a create"
    ),
    "task_assets": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "reports every record as holding no asset"
    ),
    "document_assets": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "reports every record as holding no asset"
    ),
    "task_asset": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "reports every record as holding no asset"
    ),
    "document_asset": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "reports every record as holding no asset"
    ),
    "visibility_with_project": (
        "not a message: §4.9 says a hosted source uses visibility unchanged through the "
        "trait's default, so a predicted project cannot make unknown visibility private"
    ),
    "declare_visibility": (
        "not a message: §4.9 says a hosted source ignores the declaration through the "
        "trait's default, so configuration never changes its placement"
    ),
    "scope_visibility": (
        "not a message: §4.9 says a hosted source executes the operation unchanged "
        "through the trait's default, without holding visibility reads"
    ),
    "hold_visibility": (
        "not a message: §4.9 says a hosted source begins no visibility hold through the "
        "trait's default, since its visibility is always unknown"
    ),
    "release_visibility": (
        "not a message: §4.9 says a hosted source ends no visibility hold through the "
        "trait's default, since it holds no visibility reads"
    ),
    "visibility": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "answers `unknown`, which is never private"
    ),
    "designator": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "answers none, so only its configuration's `public_alias` designates it"
    ),
    "addressed_records": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "answers it as the trait's default does, by listing its records"
    ),
    "migrate_stored_forms": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "holds nothing to migrate, so `sources migrate` sends it nothing"
    ),
    "record_document_titles": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "has nothing recorded, and is refused by name when it declares `titles_documents`"
    ),
    "stored_content": (
        "not a message: the paragraph after §4's method table says it crosses as the "
        "`stored_content` member of a content write's result, which §4.9 specifies"
    ),
    "stored_headings": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "answers none, so a copy into one carries a section link's fragment unchanged"
    ),
    "attach_body_markup": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "ignores it, so the engine writes no anchor markup into its bodies"
    ),
    "task_body_size": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "answers none, so a copy into one sizes none of its items before writing"
    ),
    "project_body_size": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "answers none, so a copy into one sizes none of its items before writing"
    ),
    "document_body_size": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "answers none, so a copy into one sizes none of its items before writing"
    ),
    "holds_versions": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "answers false, so the engine reads a task before a write held to its version"
    ),
    "comment_author_kind": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "is answered by the name convention the trait's default applies"
    ),
    "comment_consistency_window": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "answers no window, as the trait's default does"
    ),
    "served_at": (
        "not carried: the paragraph after §4's method table says a source over this protocol "
        "states no time, so a watermark is set back from the engine's own clock"
    ),
    "version_coverage": CACHE_ONLY_REASON,
    "project_version_coverage": CACHE_ONLY_REASON,
    "document_version_coverage": CACHE_ONLY_REASON,
    "attach_cache": CACHE_ONLY_REASON,
    "forward_edges_version": CACHE_ONLY_REASON,
    "edges_version": CACHE_ONLY_REASON,
    "reverse_edges_coverage": CACHE_ONLY_REASON,
    "write_context": CACHE_ONLY_REASON,
    "board_context": CACHE_ONLY_REASON,
    "prime_write": CACHE_ONLY_REASON,
    "unprime": CACHE_ONLY_REASON,
    "begin_journal": CACHE_ONLY_REASON,
    "end_journal": CACHE_ONLY_REASON,
}

# The one protocol method with no trait method behind it: it stands for building the
# source and reading what it can do, which the method table's own row says.
HANDSHAKE_METHOD = "initialize"

# Protocol methods that carry a batched trait method one item at a time, each with the trait
# method it stands for. The method table's own row names that trait method, and the trait
# method itself is carried in NOT_METHODS with the section saying how it crosses.
PER_ITEM_METHODS = {
    "get_task_detail": "get_task_details",
}

# Where each thing is specified. Every one-way check below reads one of these sections
# rather than the whole document, so an incidental mention elsewhere cannot stand in for a
# specification. A heading that moves fails here by name.
CAPABILITIES_SECTION = "### 4.2 `Capabilities`"

METHOD_SECTIONS = {
    "health": "### 4.3 `health`",
    "get_task": "### 4.4 `get_task` and `get_project`",
    "get_project": "### 4.4 `get_task` and `get_project`",
    "query_tasks": "### 4.5 `query_tasks`",
    "query_projects": "### 4.6 `query_projects`",
    "labels": "### 4.7 `labels`",
    "task_dependencies": "### 4.8 `task_dependencies` and `project_dependencies`",
    "project_dependencies": "### 4.8 `task_dependencies` and `project_dependencies`",
    "write_task": "### 4.9 `write_task` and `write_project`",
    "write_project": "### 4.9 `write_task` and `write_project`",
    "check_task_write": "### 4.9b `check_task_write`",
    "delete_task": "### 4.10 `delete_task` and `delete_project`",
    "delete_project": "### 4.10 `delete_task` and `delete_project`",
    "get_document": "### 4.11 `get_document` and `query_documents`",
    "query_documents": "### 4.11 `get_document` and `query_documents`",
    "write_document": "### 4.12 `write_document` and `delete_document`",
    "delete_document": "### 4.12 `write_document` and `delete_document`",
    "metering": "### 4.14 `metering`",
    "task_comments": "### 4.15 `task_comments`",
    "add_comment": "### 4.16 `add_comment`, `edit_comment` and `delete_comment`",
    "edit_comment": "### 4.16 `add_comment`, `edit_comment` and `delete_comment`",
    "delete_comment": "### 4.16 `add_comment`, `edit_comment` and `delete_comment`",
    "write_comment_copy": "### 4.16a `write_comment_copy`",
    "set_task_status": "### 4.17 `set_task_status` and `set_delivered_by`",
    "set_delivered_by": "### 4.17 `set_task_status` and `set_delivered_by`",
    "set_project_status": "### 4.17a `set_project_status`",
    "set_task_metadata": (
        "### 4.18 `set_task_metadata`, `set_project_metadata` and `set_document_metadata`"
    ),
    "set_project_metadata": (
        "### 4.18 `set_task_metadata`, `set_project_metadata` and `set_document_metadata`"
    ),
    "set_document_metadata": (
        "### 4.18 `set_task_metadata`, `set_project_metadata` and `set_document_metadata`"
    ),
    "set_task_priority": "### 4.19 `set_task_priority`",
    "set_task_content": "### 4.20 `set_task_content`",
    "update_task": "### 4.21 `update_task`",
    "end_command": "### 4.22 `end_command`",
    "status_contradictions": "### 4.23 `status_contradictions`",
    "issue_holdings": "### 4.24 `issue_holdings`",
    "stored_status": "### 4.25 `stored_status`",
    "quota": "### 4.26 `quota`",
}

ENUM_SECTIONS = {
    "WriteSupport": "### 3.3 `writes`",
    "Support": CAPABILITIES_SECTION,
    "DependencySupport": CAPABILITIES_SECTION,
    "StatusCategory": "### 4.5 `query_tasks`",
    "TextFields": "### 4.5 `query_tasks`",
    "ProjectFilter": "### 4.5 `query_tasks`",
    "DependencyKind": "### 4.8 `task_dependencies` and `project_dependencies`",
    "ItemKind": "### 4.8 `task_dependencies` and `project_dependencies`",
    "Direction": "### 4.8 `task_dependencies` and `project_dependencies`",
    "Location": "### 4.13 `Location`",
    "Priority": "### 4.13b A task's `priority`",
    "Classification": "### 4.13c A record's `classification`",
    "ClosedAs": "### 4.23 `status_contradictions`",
    "ContradictedItem": "### 4.23 `status_contradictions`",
}

# Values a section spells although the enum declaring them is specified elsewhere, each with
# that enum. §4.8 cannot say what a forward-only plugin is asked for without naming the two
# `DependencySupport` values §4.2 specifies. Recorded here rather than the reverse check
# accepting any value declared anywhere, so a value no enum declares any more still fails.
ENUM_VALUE_CROSS_REFERENCES = {
    "### 4.8 `task_dependencies` and `project_dependencies`": {
        "both-directions": "DependencySupport",
        "forward-only": "DependencySupport",
    },
    # §4.23 says which plugin is sent the method by the `Support` value it declares (§4.2).
    "### 4.23 `status_contradictions`": {"native": "Support"},
}

# `SourceError` is the one kebab-case enum with no entry above, because §5 specifies it as a
# table and the table is already compared BOTH ways — a stronger check than any one-way scan
# of the same section would be. Every other kebab-case enum must be placed, so a new one
# cannot arrive unchecked.
ENUMS_CHECKED_BY_A_TABLE = {"SourceError"}

failures = []



def section(heading):
    """The text under `heading`, up to the next heading of the same or higher level.

    The heading is an anchor for the same reason a table's header line is: a section that
    was renamed or removed fails here, rather than silently widening a check back to the
    whole document.
    """
    lines = document.splitlines()
    start = next((index for index, line in enumerate(lines) if line == heading), None)
    if start is None:
        refuse(
            f"could not find the section headed `{heading}` in docs/plugin-protocol.md.",
            "restore that section, or update the anchors in this script if the document "
            "was deliberately reshaped.",
        )
    level = len(heading) - len(heading.lstrip("#"))
    end = len(lines)
    for index in range(start + 1, len(lines)):
        line = lines[index]
        if line.startswith("#") and len(line) - len(line.lstrip("#")) <= level:
            end = index
            break
    return "\n".join(lines[start:end])


def first_column(header, after=()):
    """The backticked name in the first column of every row under `header`.

    The header line is the anchor, so a reshaped or deleted table fails loudly here
    rather than silently reducing the set this check compares to nothing. Where one header
    heads more than one table, `after` names the lines, in order, that the table follows.
    """
    lines = document.splitlines()
    try:
        start = 0
        for anchor in after:
            start = lines.index(anchor, start)
        start = lines.index(header, start)
    except ValueError:
        refuse(
            f"could not find the table headed `{header}` in docs/plugin-protocol.md.",
            "restore that table, or update the anchors in this script if the document "
            "was deliberately reshaped.",
        )

    names = set()
    for line in lines[start + 2 :]:
        if not line.startswith("|"):
            break
        cell = line.split("|")[1].strip()
        if found := re.fullmatch(r"`([a-z][a-z_-]*)`", cell):
            names.add(found.group(1))
    if not names:
        refuse(
            f"the table headed `{header}` has no rows naming anything.",
            "restore its rows, or teach this script the shape it has now.",
        )
    return names


def compare(what, declared, documented, exceptions, where):
    for name in sorted(declared - documented - set(exceptions)):
        failures.append(
            f"{what} `{name}` is declared in {where} but docs/plugin-protocol.md does not "
            f"specify it. Specify it there, or record why it is absent in this script."
        )
    for name in sorted(documented - declared - set(exceptions)):
        failures.append(
            f"{what} `{name}` is specified by docs/plugin-protocol.md but {where} does not "
            f"declare it. Declare it, or correct the document."
        )
    for name in sorted(set(exceptions) & documented):
        failures.append(
            f"{what} `{name}` is now a row of docs/plugin-protocol.md's table but is still "
            f"carried as an exception here. Drop its entry if that was deliberate."
        )
    for name in sorted(set(exceptions) - declared):
        failures.append(
            f"{what} `{name}` is carried as an exception here but {where} no longer "
            f"declares it. Drop its entry."
        )


# The protocol version is one number written in two places — the constant the engine speaks
# and the version the normative document specifies — and a peer is refused unless the two
# match exactly. So a bump made in one place and not the other refuses every plugin written
# from the document, which is the one drift no test above the handshake can see.
wire = read(os.environ["WIRE"], "the subprocess wire types")
declared = re.search(r"const PROTOCOL_VERSION: u32 = (\d+);", wire)
if declared is None:
    refuse(
        "could not read `PROTOCOL_VERSION` from "
        "crates/onetaskgraph-core/src/subprocess/wire.rs.",
        "restore the constant, or teach this script the shape it has now.",
    )
specified = re.search(
    r"This document specifies version \*\*(\d+)\*\*\.", section("## 6. Versions")
)
if specified is None:
    refuse(
        "docs/plugin-protocol.md's `## 6. Versions` no longer states which version it "
        "specifies.",
        "restore the sentence \"This document specifies version **N**.\", or teach this "
        "script the shape it has now.",
    )
if declared.group(1) != specified.group(1):
    failures.append(
        f"the engine speaks protocol version {declared.group(1)} and "
        f"docs/plugin-protocol.md specifies version {specified.group(1)}. The handshake "
        "matches versions exactly, so a plugin written from that document would be refused "
        "by this engine. Bump both, in the same change."
    )

# The handshake response's members, both ways. `InitializeResult` is the engine's reading of
# them, so it lives beside the wire rather than in the api crate: a member it reads that the
# table omits — `writes`, `meters` — is one no plugin written from the document would send,
# and a member the table names that it does not read is one such a plugin sends for nothing.
# The request's table has the same header, so the response's is the one after its heading.
initialize = re.search(r"pub\(crate\) struct InitializeResult \{(.*?)\n\}", wire, re.DOTALL)
if initialize is None:
    refuse(
        "could not read `InitializeResult` from "
        "crates/onetaskgraph-core/src/subprocess/wire.rs.",
        "restore it, or teach this script the shape it has now.",
    )
answered = set(re.findall(r"^    pub\(crate\) (\w+):", initialize.group(1), re.MULTILINE))
if not answered:
    refuse(
        "read no members from `InitializeResult`.",
        "restore its fields, or teach this script the shape they have now.",
    )
compare(
    "handshake response member",
    answered,
    first_column("| Field | Type | Meaning |", after=("## 3. The handshake", "**Response.**")),
    {},
    "`InitializeResult`",
)

# The handshake request's members, both ways, on the same terms. `InitializeParams` is what the
# engine sends and what the reference host reads, so a member it carries that the table omits
# — `document_dir` — is one no plugin written from the document knows to read, and a member
# the table names that it does not carry is one such a plugin waits for in vain.
requested = re.search(r"pub\(crate\) struct InitializeParams \{(.*?)\n\}", wire, re.DOTALL)
if requested is None:
    refuse(
        "could not read `InitializeParams` from "
        "crates/onetaskgraph-core/src/subprocess/wire.rs.",
        "restore it, or teach this script the shape it has now.",
    )
sent = set(re.findall(r"^    pub\(crate\) (\w+):", requested.group(1), re.MULTILINE))
if not sent:
    refuse(
        "read no members from `InitializeParams`.",
        "restore its fields, or teach this script the shape they have now.",
    )
compare(
    "handshake request member",
    sent,
    first_column("| Field | Type | Meaning |", after=("## 3. The handshake", "**Request.**")),
    {
        # The table specifies this object by its two members, `engine.name` and
        # `engine.version`, rather than by a row of its own.
        "engine": "specified as `engine.name` and `engine.version`",
    },
    "`InitializeParams`",
)

# The trait methods the protocol does not carry, both ways against the list §4 gives of
# them: a method exempted here and missing from that list is one a plugin author is never
# told not to expect, and one the list names that is not exempted is prose about a method
# that is either carried or gone.
NOT_CARRIED_LEAD = "The template operations are not carried."
carried_lead = document.find(NOT_CARRIED_LEAD)
if carried_lead < 0:
    refuse(
        f"docs/plugin-protocol.md no longer says \"{NOT_CARRIED_LEAD}\", which is where the "
        "methods NOT_CARRIED_REASON exempts are listed.",
        "restore that paragraph and its list after §4's method table, or update this check.",
    )
paragraphs = document[carried_lead:].split("\n\n", 2)
if len(paragraphs) < 2:
    refuse(
        f"docs/plugin-protocol.md has no list after \"{NOT_CARRIED_LEAD}\", which is where the "
        "methods NOT_CARRIED_REASON exempts are listed.",
        "restore that list, one `- ` item per line, after a blank line following the paragraph.",
    )
listed_lines = []
for line in paragraphs[1].splitlines():
    if line.startswith("- ") or (listed_lines and line.startswith("  ")):
        listed_lines.append(line)
listed = set(re.findall(r"`([a-z_]+)`", " ".join(listed_lines)))
compare(
    "template operation not carried",
    {name for name, why in NOT_METHODS.items() if why is NOT_CARRIED_REASON},
    listed,
    {},
    "`NOT_METHODS`",
)

# The trait methods only the local cache calls, both ways against the list §4.13e gives of
# them: each item's lead — the backticked names before its dash — names what it specifies.
# `remote_identity` leads an item too, and is a `SourcePlugin` method rather than one of the
# trait's, so it is set aside here by name.
CACHE_LEAD = "What a plugin says to the cache, through `TaskSource` and never over this protocol"
CACHE_PLUGIN_METHODS = {"remote_identity"}
cache_section = section("### 4.13e The store's local cache")
cache_lead = cache_section.find(CACHE_LEAD)
if cache_lead < 0:
    refuse(
        f"§4.13e of docs/plugin-protocol.md no longer says \"{CACHE_LEAD}\", which is where "
        "the methods CACHE_ONLY_REASON exempts are listed.",
        "restore that paragraph and its list, or update this check.",
    )
cache_paragraphs = cache_section[cache_lead:].split("\n\n", 2)
if len(cache_paragraphs) < 2:
    refuse(
        f"§4.13e of docs/plugin-protocol.md has no list after \"{CACHE_LEAD}\", which is "
        "where the methods CACHE_ONLY_REASON exempts are listed.",
        "restore that list, one `- ` item per method, after a blank line following the "
        "paragraph.",
    )
cache_items = cache_paragraphs[1]
cache_listed = set()
for line in cache_items.splitlines():
    if line.startswith("- "):
        cache_listed |= set(re.findall(r"`([a-z_]+)`", line.split(" — ", 1)[0]))
for name in sorted(CACHE_PLUGIN_METHODS - cache_listed):
    failures.append(
        f"§4.13e of docs/plugin-protocol.md no longer leads an item with `{name}`. Restore "
        f"it, or drop it from CACHE_PLUGIN_METHODS."
    )
compare(
    "cache method not carried",
    {name for name, why in NOT_METHODS.items() if why is CACHE_ONLY_REASON},
    cache_listed - CACHE_PLUGIN_METHODS,
    {},
    "`NOT_METHODS`",
)

trait = re.search(r"pub trait TaskSource: Send \+ Sync \{(.*?)\n\}", source_rs, re.DOTALL)
if trait is None:
    refuse(
        "could not read the `TaskSource` trait from "
        "crates/onetaskgraph-plugin-api/src/source.rs — an empty set would make this "
        "check pass on anything.",
        "restore the trait, or teach this script the shape it has now.",
    )

methods = set(re.findall(r"^\s+(?:async )?fn ([a-z_]+)(?:<[^>]*>)?\(", trait.group(1), re.MULTILINE))
if not methods:
    refuse(
        "read no methods from the `TaskSource` trait.",
        "restore its methods, or teach this script the shape they have now.",
    )

compare(
    "trait method",
    methods,
    first_column("| Method | Trait method |") - {HANDSHAKE_METHOD} - set(PER_ITEM_METHODS),
    NOT_METHODS,
    "`TaskSource`",
)

for message, batched in sorted(PER_ITEM_METHODS.items()):
    if batched not in methods or batched not in NOT_METHODS:
        failures.append(
            f"`{message}` is carried here as `TaskSource::{batched}` one item at a time, but "
            f"that trait method is no longer declared, or no longer recorded in NOT_METHODS. "
            f"Drop the entry, or restore the trait method and its reason."
        )
    if f"| `{message}` | `TaskSource::{batched}`" not in document:
        failures.append(
            f"docs/plugin-protocol.md's method table no longer maps `{message}` to "
            f"`TaskSource::{batched}`. Restore that row, or drop the entry here."
        )



# A reason that cites a section ("§4.9 says …") is a claim about the document, so it is held
# to it: that section has to name the method. Otherwise the paragraph a reason stands on could
# be deleted or moved and this check would go on exempting the method on its word alone.
for method, why in sorted(NOT_METHODS.items()):
    cited = re.search(r"§(\d+\.\d+[a-z]?) says", why)
    if cited is None:
        continue
    headings = [line for line in document.splitlines() if line.startswith(f"### {cited.group(1)} ")]
    if len(headings) != 1:
        failures.append(
            f"NOT_METHODS exempts `TaskSource::{method}` because §{cited.group(1)} says how it "
            f"crosses, but docs/plugin-protocol.md has {len(headings)} sections numbered "
            f"{cited.group(1)}. Cite the section that says it, or restore that section."
        )
        continue
    if f"`TaskSource::{method}`" not in section(headings[0]) and f"`{method}`" not in section(
        headings[0]
    ):
        failures.append(
            f"NOT_METHODS exempts `TaskSource::{method}` because {headings[0].lstrip('# ')!r} "
            f"says how it crosses, but that section never names it. Say there how a hosted "
            f"source answers it, or cite the section that does."
        )


def signature(method):
    """One method's parameter names and the type its `Result` carries."""
    found = re.search(
        rf"\n    (?:async )?fn {method}\(\s*&self,?(.*?)\)\s*->\s*Result<(.+?), SourceError>",
        trait.group(1),
        re.DOTALL,
    )
    if found is None:
        refuse(
            f"could not read the signature of `TaskSource::{method}`.",
            "restore it, or teach this script the shape it has now.",
        )
    parameters = re.findall(r"(\w+)\s*:", found.group(1))
    carried = " ".join(found.group(2).split())
    # The document specifies what a lookup returns, not that Rust wraps it in an `Option`:
    # "a `Task`, or `null`" is the wire's way of saying `Option<Task>`.
    inner = re.fullmatch(r"Option<(.+)>", carried)
    return parameters, inner.group(1) if inner else carried


def spelled(name, text):
    """Whether `text` spells `name` as the wire spells it, or as the document marks a type."""
    return f'"{name}"' in text or f"`{name}`" in text


for method in sorted(methods - set(NOT_METHODS)):
    if method not in METHOD_SECTIONS:
        refuse(
            f"`TaskSource::{method}` has no section named in METHOD_SECTIONS, so its "
            "parameters and result would go unchecked.",
            "add the section of docs/plugin-protocol.md that specifies it.",
        )
    where = section(METHOD_SECTIONS[method])
    parameters, carried = signature(method)
    for parameter in parameters:
        if not spelled(parameter, where):
            failures.append(
                f"`TaskSource::{method}` takes `{parameter}`, but "
                f"\"{METHOD_SECTIONS[method]}\" never names it. Specify it there — a plugin "
                f"author writing from that section alone would never read it."
            )
    if not spelled(carried, where):
        failures.append(
            f"`TaskSource::{method}` returns `{carried}`, but "
            f"\"{METHOD_SECTIONS[method]}\" never names that type. Say what `result` "
            f"carries there."
        )

# Variant names as they serialize: `#[serde(rename_all = "kebab-case")]` over the enum.
variants = {
    re.sub(r"(?<!^)(?=[A-Z])", "-", name).lower()
    for name in re.findall(r"^    ([A-Z][A-Za-z]*) \{$", error_rs, re.MULTILINE)
}
if not variants:
    refuse(
        "read no `SourceError` variants from "
        "crates/onetaskgraph-plugin-api/src/error.rs.",
        "the enum's variants are struct variants; restore that shape, or teach this "
        "script the shape they have now.",
    )

ERROR_TABLE = "| `kind` | Other members | Meaning |"

compare(
    "SourceError kind",
    variants,
    first_column(ERROR_TABLE),
    {},
    "`SourceError`",
)


def documented_members():
    """Each error kind's members, read from the second column of the error table.

    A member is a backticked name followed by its type in brackets — `message` (string).
    That shape is what distinguishes a member from the other backticked words a cell
    carries, `null` among them.
    """
    lines = document.splitlines()
    start = lines.index(ERROR_TABLE)
    members = {}
    for line in lines[start + 2 :]:
        if not line.startswith("|"):
            break
        cells = line.split("|")
        kind = re.fullmatch(r"`([a-z][a-z_-]*)`", cells[1].strip())
        if kind:
            members[kind.group(1)] = set(re.findall(r"`(\w+)` \(", cells[2]))
    return members


# The members each variant really carries. The table's second column is structure, so it
# is read back the same way its first column is: a variant that gains or loses a field
# without the table following is drift a name-only comparison cannot see.
declared_members = {
    kebab_name: set(re.findall(r"^        (\w+):", body, re.MULTILINE))
    for kebab_name, body in (
        (re.sub(r"(?<!^)(?=[A-Z])", "-", name).lower(), body)
        for name, body in re.findall(
            r"^    ([A-Z][A-Za-z]*) \{(.*?)^    \},", error_rs, re.DOTALL | re.MULTILINE
        )
    )
}
if declared_members.keys() != variants:
    refuse(
        "read a different set of `SourceError` variants when reading their fields than "
        "when reading their names, so one of the two patterns no longer fits the enum.",
        "teach this script the shape `SourceError` has now.",
    )

documented = documented_members()
for kind in sorted(variants & documented.keys()):
    for member in sorted(declared_members[kind] - documented[kind]):
        failures.append(
            f"`SourceError::{kind}` carries the member `{member}` but the error table's "
            f"row for it does not list it. Add it — a plugin author writing that envelope "
            f"from the table alone would omit it."
        )
    for member in sorted(documented[kind] - declared_members[kind]):
        failures.append(
            f"the error table's `{kind}` row lists the member `{member}` but "
            f"`SourceError::{kind}` does not carry it. Correct the table, or declare it."
        )


def kebab(name):
    """A variant name as `#[serde(rename_all = "kebab-case")]` writes it."""
    return re.sub(r"(?<!^)(?=[A-Z])", "-", name).lower()




# Every kebab-case enum the contract crate declares, so a new one is covered the day it
# lands rather than the day somebody remembers to list it here.
enums = re.findall(
    r'#\[serde\(rename_all = "kebab-case"\)\]\s*pub enum (\w+) \{(.*?)\n\}',
    contract_rs,
    re.DOTALL,
)
if not enums:
    refuse(
        "found no kebab-case enums in the api crate — an empty set would make this "
        "check pass on anything.",
        "restore them, or teach this script the shape they have now.",
    )

variants_of = {}
for name, body in enums:
    declared = [kebab(variant) for variant in re.findall(r"^    ([A-Z]\w*)[,({]", body, re.MULTILINE)]
    if not declared:
        refuse(
            f"read no variants from the `{name}` enum of the api crate.",
            "restore its variants, or teach this script the shape they have now.",
        )
    variants_of[name] = set(declared)
    if name in ENUMS_CHECKED_BY_A_TABLE:
        continue
    if name not in ENUM_SECTIONS:
        refuse(
            f"the kebab-case enum `{name}` has no section named in ENUM_SECTIONS, so its "
            "variants would go unchecked.",
            "add the section of docs/plugin-protocol.md that specifies it, or record it as "
            "one the tables already cover.",
        )
    where = section(ENUM_SECTIONS[name])
    for variant in declared:
        if f'"{variant}"' not in where:
            failures.append(
                f"`{name}` serializes the value \"{variant}\" but "
                f"\"{ENUM_SECTIONS[name]}\" never spells it. Specify it there — a plugin "
                f"author writing from that section alone would never emit or accept it."
            )

# The other direction, once per section rather than once per enum, because several enums
# share a section and a value spelled there belongs to whichever of them declares it.
for heading in sorted(set(ENUM_SECTIONS.values())):
    specified = {name for name, where in ENUM_SECTIONS.items() if where == heading}
    borrowed = ENUM_VALUE_CROSS_REFERENCES.get(heading, {})
    declared_here = set().union(*(variants_of[name] for name in specified))
    for value, owner in sorted(borrowed.items()):
        if owner not in variants_of:
            refuse(
                f"\"{heading}\" is recorded as borrowing \"{value}\" from `{owner}`, which "
                "the api crate does not declare as a kebab-case enum.",
                "correct the enum named in ENUM_VALUE_CROSS_REFERENCES, or drop the entry.",
            )
        if value not in variants_of[owner]:
            failures.append(
                f"\"{heading}\" is recorded as borrowing the value \"{value}\" from "
                f"`{owner}`, which no longer declares it. Drop that entry, and correct the "
                "section if it still spells the value."
            )
        elif value in declared_here:
            failures.append(
                f"\"{heading}\" is recorded as borrowing the value \"{value}\", but an enum "
                f"that section specifies declares it. Drop that entry."
            )
    # A backticked JSON string is how this document spells a serialized value; anything
    # else backticked in these sections is a field or a type, which the checks above cover.
    for value in sorted(set(re.findall(r'`"([a-z0-9-]+)"`', section(heading)))):
        if value not in declared_here and value not in borrowed:
            failures.append(
                f"\"{heading}\" spells the value \"{value}\", but no enum that section "
                f"specifies declares it. Correct the section, or record where the value "
                "comes from in ENUM_VALUE_CROSS_REFERENCES — a plugin author writing from "
                "it would emit a value this engine does not accept."
            )

capabilities = re.search(r"pub struct Capabilities \{(.*?)\n\}", contract_rs, re.DOTALL)
if capabilities is None:
    refuse(
        "could not read the `Capabilities` struct from the api crate.",
        "restore it, or teach this script the shape it has now.",
    )
fields = re.findall(r"^    pub (\w+):", capabilities.group(1), re.MULTILINE)
if not fields:
    refuse(
        "read no fields from the `Capabilities` struct of the api crate.",
        "restore its fields, or teach this script the shape they have now.",
    )
handshake = section(CAPABILITIES_SECTION)
for field in fields:
    if not spelled(field, handshake):
        failures.append(
            f"`Capabilities` carries the field \"{field}\" but "
            f"\"{CAPABILITIES_SECTION}\" never names it. Specify it there — the handshake "
            f"is where a plugin author learns what to declare."
        )
# The other direction. That section specifies one struct, so a backticked snake_case word in
# it is a field of that struct — a serialized value is quoted, and a type is capitalized.
for named in sorted(set(re.findall(r"`([a-z][a-z0-9_]*)`", handshake))):
    if named not in fields:
        failures.append(
            f"\"{CAPABILITIES_SECTION}\" names \"{named}\" as a field of `Capabilities`, "
            f"which does not carry it. Correct the section, or declare the field — a plugin "
            f"author writing from it would declare something the engine never reads."
        )

# The wire structs, member by member.
#
# The checks above reconcile the NAMES a plugin author reads — methods, parameters, results,
# enum values, `Capabilities` fields — but a struct's members are structure, and a field Rust
# gains without the document following is drift no name comparison sees. It reaches that
# author as a field the engine sends or expects and their plugin never handles.
#
# Forward only, and deliberately: these sections carry method names, cross-referenced fields
# and JSON keys of the envelope around the payload, so "every backticked word here is a
# member of this struct" is not true of them the way it is of §4.2, which specifies one
# struct and nothing else. The direction dropped is the weaker one — a member the document
# invents is visible to the author writing from it, while one it omits is not.
STRUCT_SECTIONS = {
    "PageRequest": "### 4.1 Common parameter shapes",
    "Page": "### 4.1 Common parameter shapes",
    "Health": "### 4.3 `health`",
    "TaskQuery": "### 4.5 `query_tasks`",
    "TextQuery": "### 4.5 `query_tasks`",
    "LabelFilter": "### 4.5 `query_tasks`",
    "MetadataMatch": "### 4.5 `query_tasks`",
    "ProjectQuery": "### 4.6 `query_projects`",
    "DependencyEdge": "### 4.8 `task_dependencies` and `project_dependencies`",
    "DependencyEndpoint": "### 4.8 `task_dependencies` and `project_dependencies`",
    "ItemWrite": "### 4.9 `write_task` and `write_project`",
    "DocumentQuery": "### 4.11 `get_document` and `query_documents`",
    "Document": "### 4.11 `get_document` and `query_documents`",
    "Metering": "### 4.14 `metering`",
    "Metered": "### 4.14 `metering`",
}

# A member specified in a section of its own, rather than as part of a struct the map
# above reconciles whole. `Task` cannot go in STRUCT_SECTIONS: no section enumerates a
# task's members — §4.13 and §4.13a each explain one — so a struct-level entry would demand
# a section naming every member, which is a different document rather than a drift check.
#
# Each entry is reconciled against both sides: the Rust field exists, is an `Option` and
# carries its serde default as recorded, and the section's body names the member and says
# the recorded words — so neither side can drift from what §6 rests on while the other
# still reads correctly.
MEMBER_SECTIONS = {
    ("Task", "priority"): {
        "heading": "### 4.13b A task's `priority`",
        "type": "Priority",
        "defaulted": True,
        "states": (
            "The member is **optional** and an absent one means `\"none\"`",
            "a plugin written before this member omits it",
        ),
    },
    ("Task", "key"): {
        "heading": "### 4.13a A task's `key`",
        # The whole declared type, not only its `Option`: a peer may omit the member, which
        # is why it needed no protocol bump, and the section's JSON example has to carry it
        # as the wire type of what is inside.
        "type": "Option<String>",
        # `#[serde(default)]`: an omitted member reads as absent rather than refusing.
        "defaulted": True,
        # The sentences the section has to say, whole, because a word can survive a rewrite
        # that reverses what it meant. Compared with runs of whitespace folded to one space.
        "states": (
            "The member is **optional** and an absent one means `null`",
            "one that has none sends nothing rather than a copy of the `id`",
        ),
    },
}


# The JSON type a declared Rust type is sent as, for the types MEMBER_SECTIONS names.
WIRE_TYPES = {"String": str, "bool": bool, "u64": int, "u32": int, "Priority": str}


def wire_members(struct):
    """The members a hand-written `Serialize` puts on the wire, which no field scan sees.

    A struct that serialises itself keeps its own shape private and writes a local `Wire`
    struct instead — `DependencyEndpoint` does, because its id is one of two variants and
    the wire is one string. Reading only `pub` fields would reconcile the half of such a
    type that happens to be public and silently ignore the rest, which is the drift this
    gate exists to catch rather than an exception to it.
    """
    impl = re.search(
        r"impl Serialize for %s \{(.*?)\n\}" % re.escape(struct),
        source_rs + contract_rs,
        re.DOTALL,
    )
    if impl is None:
        return []
    wire = re.search(r"struct Wire(?:<[^>]*>)? \{(.*?)\n\s*\}", impl.group(1), re.DOTALL)
    if wire is None:
        refuse(
            f"`{struct}` writes its own `Serialize`, but this script cannot find the "
            f"`Wire` struct that says what it puts on the wire.",
            "restore it, or teach this script the shape it has now — otherwise the "
            "serialized members of this type go unreconciled while the check still passes.",
        )
    return re.findall(r"^\s*(\w+):", wire.group(1), re.MULTILINE)


for struct, heading in STRUCT_SECTIONS.items():
    # Across both, because `Health` is declared beside the trait that returns it while
    # the rest are in the contract modules.
    declaration = re.search(
        r"pub struct %s(?:<[^>]*>)? \{(.*?)\n\}" % re.escape(struct),
        source_rs + contract_rs,
        re.DOTALL,
    )
    if declaration is None:
        refuse(
            f"could not read the `{struct}` struct from the api crate.",
            "restore it, or teach this script the shape it has now — a struct this "
            "document specifies cannot go unreconciled.",
        )
    # Private fields as well as public ones: a struct that keeps its members private behind a
    # validating constructor — `MetadataMatch` does, so no empty location can be built — still
    # derives `Serialize`, and its private fields are exactly what it puts on the wire.
    members = re.findall(r"^    (?:pub )?(\w+):", declaration.group(1), re.MULTILINE)
    members += wire_members(struct)
    if not members:
        refuse(
            f"read no fields from the `{struct}` struct of the api crate.",
            "restore its fields, or teach this script the shape they have now.",
        )
    specified = section(heading)
    for member in members:
        if not spelled(member, specified):
            failures.append(
                f"`{struct}` carries the field \"{member}\" but \"{heading}\" never "
                f"names it. Specify it there — a plugin author writing from that section "
                f"would never handle it."
            )

for (struct, member), specified in MEMBER_SECTIONS.items():
    heading = specified["heading"]
    declaration = re.search(
        r"pub struct %s(?:<[^>]*>)? \{(.*?)\n\}" % re.escape(struct),
        source_rs + contract_rs,
        re.DOTALL,
    )
    if declaration is None:
        refuse(
            f"could not read the `{struct}` struct from the api crate.",
            "restore it, or teach this script the shape it has now — a struct whose "
            "members this document specifies cannot go unreconciled.",
        )
    # The field and everything attached to it: the attributes between the previous member
    # and this one are this member's own, which is where `#[serde(...)]` sits.
    field = re.search(
        r"\n((?:    #\[[^\n]*\]\n|    ///[^\n]*\n)*)    pub %s: ([^\n,]+),"
        % re.escape(member),
        declaration.group(1),
    )
    if field is None:
        failures.append(
            f'"{heading}" specifies the member "{member}", but `{struct}` no longer '
            f"carries it. Restore the field, or remove that section — a plugin author "
            f"implementing from it would send a member the engine has nowhere to put."
        )
    else:
        attributes, rust_type = field.group(1), field.group(2).strip()
        if rust_type != specified["type"]:
            failures.append(
                f'`{struct}::{member}` is declared `{rust_type}`, but MEMBER_SECTIONS records '
                f'`{specified["type"]}` as the type "{heading}" specifies. Whether a peer may '
                f"omit the member and what it sends when present are both part of its wire "
                f"form. Make the declaration, the table and that section say one thing."
            )
        if ("#[serde(default" in attributes) != specified["defaulted"]:
            failures.append(
                f'`{struct}::{member}` disagrees with MEMBER_SECTIONS about its serde '
                f'default. "{heading}" specifies what an omitted member means, and the '
                f"default is what makes that true of the type — a peer written before this "
                f"member existed omits it, and §6 rests on that being read rather than "
                f"refused. Restore `#[serde(default)]` on that field; if the member is "
                f"deliberately no longer defaulted, set `\"defaulted\": False` in "
                f"MEMBER_SECTIONS and say in that section what a peer omitting it now gets."
            )
    # The section BODY, not the heading: a heading that names the member — this one does —
    # would satisfy `spelled` on its own, and a section reduced to its title would pass a
    # check that was supposed to notice exactly that. HTML comments are not the section
    # either: a lint directive inside it names the member too, and a reader never sees it.
    whole = section(heading)
    body = re.sub(r"<!--.*?-->", "", whole.split("\n", 1)[1] if "\n" in whole else "", flags=re.DOTALL)
    if not spelled(member, body):
        failures.append(
            f'`{struct}` carries the field "{member}" but "{heading}", which is the '
            f"section that specifies it, never names it. Name it there — this section is "
            f"the only place the wire form of that member is written down."
        )
    prose = " ".join(body.split())
    for sentence in specified["states"]:
        if sentence not in prose:
            failures.append(
                f'"{heading}" no longer says "{sentence}" about `{struct}::{member}`. A '
                f"plugin author reads that section to learn whether they may leave the member "
                f"out and what leaving it out means, and MEMBER_SECTIONS records this sentence "
                f"as what it says. Put it back; if the wire form really changed, change the "
                f"Rust declaration and the `states` entry in MEMBER_SECTIONS in the same edit."
            )
    inner = specified["type"].removeprefix("Option<").removesuffix(">")
    if inner not in WIRE_TYPES:
        refuse(
            f"MEMBER_SECTIONS declares `{struct}::{member}` as `{specified['type']}`, whose "
            f"wire type this script does not know.",
            "add it to WIRE_TYPES, so the section's JSON example can be held to it.",
        )
    examples = []
    for block in re.findall(r"```json\n(.*?)\n```", body, re.DOTALL):
        try:
            examples.append(json.loads(block))
        except ValueError as error:
            failures.append(
                f'"{heading}" has a JSON example that is not JSON ({error}):\n{block}\n'
                f"Make that block parse as JSON — use a quoted placeholder member such as "
                f'"…": "…" for what the example leaves out — or mark it as another language.'
            )
    sent = [example[member] for example in examples if isinstance(example, dict) and member in example]
    if not sent:
        failures.append(
            f'"{heading}" has no JSON example carrying "{member}". Show the member as a peer '
            f"sends it, so its wire type is written down where it is specified."
        )
    for value in sent:
        if not isinstance(value, WIRE_TYPES[inner]):
            failures.append(
                f'"{heading}" shows "{member}" as {json.dumps(value)}, but `{struct}::{member}` '
                f"is `{specified['type']}`, which a peer sends as a JSON "
                f"{WIRE_TYPES[inner].__name__}. Make the example and the declaration agree."
            )

# The payloads a section shows as JSON, both ways against the structs that read and write
# them. The scans above see a method's parameters and a contract struct's fields one way only —
# a field the section never names — so a member an example still sends after the struct
# dropped it, or a member the struct gained that the example and its prose never mention,
# reached a plugin author as a payload this engine does not speak. Each entry names the
# section, the method its example line is the request of, the path to the object inside that
# request or its answer, and the struct that object is: every key of the example object has
# to be a field of the struct, and every field of the struct has to be named in the section,
# where an optional member the example leaves out is still specified in prose. A path step
# that is a number indexes a list — the first entry of a list stands for every entry — and a
# struct declared in the api crate is named with the module that declares it.


def struct_fields(struct, text, visibility):
    """The fields of `struct` as declared in `text`, refusing a struct that cannot be read."""
    declaration = re.search(
        r"pub(?:\(crate\))? struct %s(?:<[^>]*>)? \{(.*?)\n\}" % re.escape(struct), text, re.DOTALL
    )
    if declaration is None:
        refuse(
            f"could not read the `{struct}` struct whose payload docs/plugin-protocol.md shows.",
            "restore it, or teach PAYLOAD_EXAMPLES in this script where it lives now.",
        )
    fields = set()
    # A `#[serde(flatten)]` field is not a member of the wire object: what crosses is the
    # member its externally tagged enum names, one per variant (`task` or `project` for a
    # contradiction's `item`). So the field stands for those variant names, read from the
    # enum's own declaration — never for its Rust name, which no peer ever sends.
    for attributes, name, kind in re.findall(
        r"((?:^    #\[[^\n]*\n)*)^    %s (\w+): ([^\n]*?),?$" % visibility,
        declaration.group(1),
        re.MULTILINE,
    ):
        if "#[serde(flatten)]" not in attributes:
            fields.add(name)
            continue
        enum = re.search(r"pub enum %s \{(.*?)\n\}" % re.escape(kind), text, re.DOTALL)
        variants = re.findall(r"^    ([A-Z]\w*)\(", enum.group(1), re.MULTILINE) if enum else []
        if not variants:
            refuse(
                f"could not read the variants of `{kind}`, which `{struct}::{name}` flattens "
                f"into its wire object.",
                "declare the enum beside the struct, or teach this script the shape it has.",
            )
        fields.update(re.sub(r"(?<!^)(?=[A-Z])", "-", variant).lower() for variant in variants)
    if not fields:
        refuse(
            f"read no fields from `{struct}`.",
            "restore its fields, or teach this script the shape they have now.",
        )
    return fields


PAYLOAD_EXAMPLES = (
    # (section, method, "params" or "result", path inside it, struct, where it is declared:
    # "wire", or the api crate's module)
    ("### 4.4a `get_task_detail`", "get_task_detail", "params", (), "TaskDetailParams", "wire"),
    ("### 4.4a `get_task_detail`", "get_task_detail", "result", (), "TaskDetailResult", "wire"),
    (
        "### 4.16a `write_comment_copy`",
        "write_comment_copy",
        "params",
        (),
        "CommentCopyParams",
        "wire",
    ),
    (
        "### 4.16a `write_comment_copy`",
        "write_comment_copy",
        "params",
        ("copy",),
        "CommentCopy",
        "comment.rs",
    ),
    (
        "### 4.16a `write_comment_copy`",
        "write_comment_copy",
        "params",
        ("copy", "origin"),
        "CommentOrigin",
        "comment.rs",
    ),
    ("### 4.9b `check_task_write`", "check_task_write", "params", (), "CheckWriteParams", "wire"),
    (
        "### 4.25 `stored_status`",
        "stored_status",
        "params",
        (),
        "StoredStatusParams",
        "wire",
    ),
    (
        "### 4.25 `stored_status`",
        "stored_status",
        "result",
        (),
        "StoredStatusResult",
        "wire",
    ),
    (
        "### 4.25 `stored_status`",
        "stored_status",
        "params",
        ("status",),
        "Status",
        "work.rs",
    ),
    (
        "### 4.23 `status_contradictions`",
        "status_contradictions",
        "result",
        (),
        "ContradictionsResult",
        "wire",
    ),
    (
        "### 4.23 `status_contradictions`",
        "status_contradictions",
        "result",
        ("items", 0),
        "StatusContradiction",
        "issue.rs",
    ),
    ("### 4.26 `quota`", "quota", "result", (), "QuotaResult", "wire"),
    ("### 4.26 `quota`", "quota", "result", ("readings", 0), "QuotaReading", "quota.rs"),
    ("### 4.24 `issue_holdings`", "issue_holdings", "params", (), "HoldingsParams", "wire"),
    ("### 4.24 `issue_holdings`", "issue_holdings", "result", (), "HoldingsResult", "wire"),
    (
        "### 4.24 `issue_holdings`",
        "issue_holdings",
        "result",
        ("holdings", 0, "task"),
        "HeldTask",
        "issue.rs",
    ),
)


def example_lines(heading):
    """Every line of the section's JSON blocks, each read as the one message it is."""
    messages = []
    for block in re.findall(r"```json\n(.*?)\n```", section(heading), re.DOTALL):
        for line in block.splitlines():
            try:
                message = json.loads(line)
            except ValueError as error:
                message, problem = None, f"is not JSON ({error})"
            else:
                problem = "is not a JSON object"
            if isinstance(message, dict):
                messages.append(message)
            else:
                failures.append(
                    f'"{heading}" has a JSON example line that {problem}:\n{line}\nWrite '
                    f"each message of an exchange as one object on a line of its own, as it "
                    f"crosses the wire."
                )
    return messages


for heading, method, half, path, struct, declared_in in PAYLOAD_EXAMPLES:
    if declared_in == "wire":
        fields = struct_fields(struct, wire, r"pub\(crate\)")
    else:
        fields = struct_fields(struct, api(declared_in), "pub")
    messages = example_lines(heading)
    request = next((m for m in messages if m.get("method") == method), None)
    if request is None:
        refuse(
            f'"{heading}" has no JSON example of a `{method}` request.',
            "restore it — it is the payload this check holds to the struct that reads it.",
        )
    if half == "params":
        shown = request.get("params")
    else:
        shown = next(
            (m.get("result") for m in messages if m.get("id") == request.get("id") and "result" in m),
            None,
        )
    for step in path:
        if isinstance(step, int):
            shown = shown[step] if isinstance(shown, list) and len(shown) > step else None
        else:
            shown = shown.get(step) if isinstance(shown, dict) else None
    where = ".".join((half,) + tuple(str(step) for step in path))
    if not isinstance(shown, dict):
        failures.append(
            f'"{heading}" shows no `{where}` object in its `{method}` example, which is the '
            f"payload `{struct}` reads. Show it as a peer sends it."
        )
        continue
    for key in sorted(set(shown) - fields):
        failures.append(
            f'"{heading}" shows `{where}.{key}`, but `{struct}` has no such field, so the '
            f"engine never reads or writes it. Remove it from the example, or declare it."
        )
    specified = re.sub(r"<!--.*?-->", "", section(heading), flags=re.DOTALL)
    for field in sorted(fields):
        if not spelled(field, specified):
            failures.append(
                f'`{struct}` carries the field "{field}" but "{heading}", which shows its '
                f"payload, never names it. Specify it there — in the example, or in prose "
                f"for a member the example leaves out."
            )

# A comment's members, both ways against the table §4.15 gives of them, and the origin's
# against the section that describes it: a reader written from that section alone parses
# every comment it is ever sent.
COMMENTS_SECTION = "### 4.15 `task_comments`"
compare(
    "comment member",
    struct_fields("Comment", api("comment.rs"), "pub"),
    first_column("| Member | Type | Meaning |", after=(COMMENTS_SECTION,)),
    {},
    "`Comment`",
)
for field in sorted(struct_fields("CommentOrigin", api("comment.rs"), "pub")):
    if not spelled(field, section(COMMENTS_SECTION)):
        failures.append(
            f'`CommentOrigin` carries the field "{field}" but "{COMMENTS_SECTION}", which '
            f"specifies a comment's `origin`, never names it. Specify it there."
        )

# The framing limit is a number rather than a name, so neither of the two scans above
# would ever notice it drifting. It is normative — a plugin author reads it and sizes their
# writes by it — and it is also a constant this engine enforces, so the two have to be one
# value. Read both and compare.
FRAMING_SECTION = "## 1. Framing"

transport = read(os.environ["TRANSPORT"], "the transport that enforces the framing limit")
declared = re.search(r"pub const MAX_LINE: u64 = (\d+) \* 1024 \* 1024;", transport)
if declared is None:
    refuse(
        "could not read `MAX_LINE` from the transport.",
        "restore it as `pub const MAX_LINE: u64 = <n> * 1024 * 1024;`, or teach this "
        "script the shape it has now — the document states this number and the two "
        "cannot be allowed to drift.",
    )
stated = re.search(r"\*\*(\d+) MiB\*\*", section(FRAMING_SECTION))
if stated is None:
    refuse(
        f'"{FRAMING_SECTION}" no longer states a maximum line length in **<n> MiB**.',
        "restore it — a plugin author sizes their writes by that number, and this check "
        "is what keeps it the one this engine actually enforces.",
    )
if declared.group(1) != stated.group(1):
    failures.append(
        f'"{FRAMING_SECTION}" states a maximum line length of {stated.group(1)} MiB but '
        f"`MAX_LINE` enforces {declared.group(1)} MiB. Make them one value: a plugin "
        f"written to the document would have its connection closed for obeying it."
    )

# The configured request deadline is another normative number shared by the engine and
# an author implementing from this document. Keep its one Rust declaration and prose in
# step for the same reason as the framing ceiling above.
deadline_source = read(os.environ["DEADLINE_SOURCE"], "the subprocess deadline declaration")
deadline_config = read(os.environ["SUBPROCESS_CONFIG"], "the subprocess configuration")
declared_deadline = re.search(
    r"pub const DEFAULT: Self = Self\(NonZeroU64::new\(([\d_]+)\)", deadline_source
)
stated_deadline = re.search(r"when omitted it is (\d+) milliseconds", section(FRAMING_SECTION))
if declared_deadline is None or stated_deadline is None:
    refuse(
        "could not reconcile the default subprocess deadline between Rust and §1.",
        "keep `RequestDeadline::DEFAULT` and the `when omitted it is <n> milliseconds` "
        "sentence in their checked forms, or update this check with both shapes.",
    )
if declared_deadline.group(1).replace("_", "") != stated_deadline.group(1):
    failures.append(
        f"§1 states a {stated_deadline.group(1)} millisecond default deadline but "
        f"RequestDeadline::DEFAULT is {declared_deadline.group(1)} milliseconds. Update "
        "the Rust default or the documented default so they agree."
    )

declared_field = re.search(r"pub (deadline_ms): NonZeroU64,", deadline_config)
documented_field = re.search(r"positive integer `(deadline_ms)`", section(FRAMING_SECTION))
if declared_field is None or documented_field is None:
    refuse(
        "could not reconcile the positive `deadline_ms` configuration field with §1.",
        "keep `SubprocessConfig.deadline_ms: NonZeroU64` and §1's positive-integer "
        "wording aligned, or update this check with both shapes.",
    )
if declared_field.group(1) != documented_field.group(1):
    failures.append(
        f"§1 documents `{documented_field.group(1)}` but SubprocessConfig declares "
        f"`{declared_field.group(1)}`. Rename one so the configuration contract agrees."
    )

# `Completion` is internally tagged, so it is not one of the kebab-case enums above: its
# variants are the values of one member and each carries members of its own, which §4.24 lists
# one bullet per variant — "- `due`, with `task` and `to`". Both halves are read back both ways,
# because a variant gaining a member, or a bullet losing one, is a holding a plugin author
# writing from the section alone would answer the engine refuses.
COMPLETION_SECTION = "### 4.24 `issue_holdings`"
completion = re.search(
    r'#\[serde\(tag = "(\w+)", rename_all = "kebab-case"\)\]\s*pub enum Completion \{(.*?)\n\}',
    contract_rs,
    re.DOTALL,
)
if completion is None:
    refuse(
        "could not read the internally tagged `Completion` enum from the api crate's issue.rs.",
        "restore its `#[serde(tag = ..., rename_all = \"kebab-case\")]` shape, or teach this "
        "script the shape it has now.",
    )
completion_tag, completion_body = completion.groups()
declared_completions = {
    kebab(variant): set(re.findall(r"^        (\w+):", members, re.MULTILINE))
    for variant, members in re.findall(
        r"^    ([A-Z]\w*)(?: \{(.*?)^    \})?,", completion_body, re.DOTALL | re.MULTILINE
    )
}
if not declared_completions:
    refuse(
        "read no variants from the `Completion` enum of the api crate.",
        "restore its variants, or teach this script the shape they have now.",
    )
holdings_section = section(COMPLETION_SECTION)
if f"`{completion_tag}`" not in holdings_section:
    failures.append(
        f"`Completion` is tagged by the member `{completion_tag}`, but "
        f"\"{COMPLETION_SECTION}\" never names it. Say which member a holding's variant is in."
    )
documented_completions = {
    variant: set(re.findall(r"`(\w+)`", members or ""))
    for variant, members in re.findall(
        r"^- `([a-z][a-z-]*)`(?:, with ((?:`\w+`(?:, | and )?)+))?",
        holdings_section,
        re.MULTILINE,
    )
}
compare(
    "completion",
    set(declared_completions),
    set(documented_completions),
    {},
    "`Completion`",
)
for variant in sorted(set(declared_completions) & set(documented_completions)):
    for member in sorted(declared_completions[variant] - documented_completions[variant]):
        failures.append(
            f"`Completion::{variant}` carries the member `{member}` but "
            f"\"{COMPLETION_SECTION}\"'s `{variant}` bullet does not list it. Add it — a plugin "
            "author answering from that list alone would omit it."
        )
    for member in sorted(documented_completions[variant] - declared_completions[variant]):
        failures.append(
            f"\"{COMPLETION_SECTION}\"'s `{variant}` bullet lists the member `{member}` but "
            f"`Completion::{variant}` does not carry it. Correct the bullet, or declare it."
        )

if failures:
    for failure in failures:
        print(f"check-protocol-contract: {failure}", file=sys.stderr)
    raise SystemExit(1)
PY
