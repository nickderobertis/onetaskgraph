"""Installed-wheel journey."""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path
from typing import TYPE_CHECKING

import pydantic

if TYPE_CHECKING:
    from pydantic import JsonValue


# llmlint: ignore-block[test_tiers_split_by_project_not_by_marker] This is the sdk-python
# project's own installed-wheel journey: it builds this package's wheel and installs it into
# a scratch environment, in seconds, from the project's own lockfile. A project of its own
# would carry exactly this project's inputs and so be selected in exactly the same cases;
# the split would add an Nx project and buy no edge.
def test_wheel_installs_and_queries_through_public_import(tmp_path: Path, binary: Path) -> None:
    """Install a wheel cleanly and drive a real configured query through it."""
    package = Path(__file__).parents[1]
    subprocess.run(["uv", "build", "--wheel", "--out-dir", str(tmp_path)], cwd=package, check=True)
    venv = tmp_path / "venv"
    subprocess.run(["uv", "venv", "--python", sys.executable, str(venv)], check=True)
    python = venv / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
    wheel = next(tmp_path.glob("onetaskgraph_sdk-*.whl"))
    requirements = tmp_path / "requirements.txt"
    subprocess.run(
        [
            "uv",
            "export",
            "--frozen",
            "--no-dev",
            "--no-emit-project",
            "--output-file",
            str(requirements),
        ],
        cwd=package,
        check=True,
    )
    # The requirements carry the workspace's onetaskgraph-cli, whose install builds the binary
    # in release. Built for the host triple, under the lock the distribution journey's wheel
    # build holds, it reuses the units that build and the Linux release recipe's CD journey
    # left in the shared build directory instead of compiling the release graph a third time.
    root = package.parents[1]
    host = subprocess.run(
        ["rustc", "-vV"], check=True, capture_output=True, text=True, encoding="utf-8"
    ).stdout
    triple = next(line.split(": ", 1)[1] for line in host.splitlines() if line.startswith("host: "))
    install_environment = dict(os.environ)
    install_environment["CARGO_BUILD_TARGET"] = triple
    subprocess.run(
        [
            sys.executable,
            str(root / "scripts" / "cli_wheel_lock.py"),
            "uv",
            "pip",
            "install",
            "--python",
            str(python),
            "--requirement",
            str(requirements),
        ],
        env=install_environment,
        check=True,
    )
    subprocess.run(
        [
            "uv",
            "pip",
            "install",
            "--offline",
            "--no-deps",
            "--python",
            str(python),
            str(wheel),
        ],
        check=True,
    )
    config = tmp_path / "query"
    config.mkdir()
    (config / "onetaskgraph.yaml").write_text(
        '{"sources":{"work":{"plugin":"in-memory","config":{"tasks":['
        '{"id":"T-1","title":"Installed","status":{"category":"todo","name":"Todo"},'
        '"labels":[]}]}}}}',
        encoding="utf-8",
    )
    script = (
        "import asyncio; from onetaskgraph_sdk import Client; "
        f"r=asyncio.run(Client(cwd={str(config)!r}).task_list()); "
        "assert r.items[0].item.title == 'Installed'"
    )
    child_environment = dict(os.environ)
    child_environment["ONETASKGRAPH_SDK_BINARY"] = str(binary)
    subprocess.run([str(python), "-c", script], env=child_environment, check=True)


# llmlint: ignore-end[test_tiers_split_by_project_not_by_marker]


def test_the_generated_package_carries_every_type_of_the_documents_contract() -> None:
    """The SDK owes a caller a model per contract type, verb or no verb.

    No command returns a document, so nothing in `RESPONSE_ROOTS` would reach these four.
    They are generated from the bundle deliberately: a generated surface that waited for a
    verb would leave this SDK describing a different contract from the TypeScript one and
    from the schema both are generated against.
    """
    from onetaskgraph_sdk._generated.models import (
        Document,
        DocumentQuery,
        Location,
        PageOfDocument,
    )

    # A document is not work: no status, and no dependency key.
    assert "status" not in Document.model_fields
    assert "depends_on" not in Document.model_fields
    for field in ("id", "title", "content", "project", "labels", "url", "location"):
        assert field in Document.model_fields, field

    # A `DocumentQuery` carries no statuses, for the same reason.
    assert "statuses" not in DocumentQuery.model_fields
    for field in ("text", "labels", "project"):
        assert field in DocumentQuery.model_fields, field

    filed = {
        "id": "D-1",
        "title": "Why the store holds a document",
        "content": "A person cannot review a plan node by node.",
        "project": "P-1",
        "labels": [{"id": "L-1", "name": "design", "color": None}],
        "url": "https://example.invalid/D-1",
        "location": {"path": "/home/someone/notes/design.md"},
        "created_at": None,
        "updated_at": None,
    }
    document = Document.model_validate(filed)
    assert document.model_dump(mode="json", exclude_none=True)["location"] == {
        "path": "/home/someone/notes/design.md"
    }
    # Round trip, so the location survives being written back out and read again.
    assert Document.model_validate(document.model_dump(mode="json")) == document

    # A consumer tells the two location variants apart by which key is present.
    linked = Location.model_validate({"url": "https://example.invalid/D-1"})
    assert linked.model_dump(mode="json") == {"url": "https://example.invalid/D-1"}
    on_disk = Location.model_validate({"path": "/home/someone/notes/design.md"})
    assert on_disk.model_dump(mode="json") == {"path": "/home/someone/notes/design.md"}

    page = PageOfDocument.model_validate({"items": [filed], "next": "b2Zmc2V0PTE"})
    # `id` is a `NativeId`, which is a root model over the source's own opaque string.
    assert [item.id.root for item in page.items] == ["D-1"]
    assert page.next is not None


def test_the_reference_figures_round_trip_absent_zero_and_nonzero() -> None:
    """The three figures are additive, and this is what that has to mean to a caller.

    The binary omits a figure of zero rather than writing a nought, so the document a copy
    that recognised nothing emits is byte-for-byte what one emitted before these figures
    existed. This model has to read that as zeroes rather than as nulls, put a figure back
    on the wire the way the binary would, and carry a figure that has something to say.
    """
    from onetaskgraph_sdk._generated.models import CopyReport

    # Absent reads back as zero, which is what the schema's `"default": 0` buys a generated
    # consumer: without it this field would model as null and a caller would branch on it.
    absent = CopyReport.model_validate(
        {"items": [{"source": "work:D-1", "action": "created", "destination": "notes:D-1"}]}
    )
    assert (
        absent.references_rewritten,
        absent.references_unresolved,
        absent.references_ambiguous,
    ) == (0, 0, 0)

    assert absent.model_dump(mode="json", exclude_defaults=True) == {
        "items": [{"source": "work:D-1", "action": "created", "destination": "notes:D-1"}]
    }

    # A figure with something to say survives both directions, the ambiguous one being a
    # sub-count of the unresolved one rather than a second total.
    reported = CopyReport.model_validate(
        {
            "items": [],
            "references_rewritten": 3,
            "references_unresolved": 2,
            "references_ambiguous": 1,
        }
    )
    assert reported.references_ambiguous is not None
    assert reported.references_unresolved is not None
    assert reported.references_ambiguous <= reported.references_unresolved
    dumped = reported.model_dump(mode="json", exclude_defaults=True)
    assert dumped == {
        "items": [],
        "references_rewritten": 3,
        "references_unresolved": 2,
        "references_ambiguous": 1,
    }
    assert CopyReport.model_validate(dumped) == reported

    partial = CopyReport.model_validate({"items": [], "references_rewritten": 2})
    assert (partial.references_unresolved, partial.references_ambiguous) == (0, 0)
    assert partial.model_dump(mode="json", exclude_defaults=True) == {
        "items": [],
        "references_rewritten": 2,
    }


def test_an_omitted_location_and_an_omitted_documents_capability_read_as_their_defaults() -> None:
    """Both members this contract added are optional, and both defaults are documented.

    `location` absent means *the source did not say where this is* — not that it is
    nowhere. `documents` absent means the plugin predates documents and is read as the
    document-free source it is. Neither may become a decode failure, because that is what
    would make this addition a breaking one.
    """
    from onetaskgraph_sdk._generated.models import Document, SourceListing

    bare = Document.model_validate(
        {
            "id": "D-2",
            "title": "A source that did not say",
            "content": None,
            "project": None,
            "labels": [],
            "url": None,
            "created_at": None,
            "updated_at": None,
        }
    )
    assert bare.location is None

    # A handshake written before there were documents omits the member entirely.
    listing = SourceListing.model_validate(
        {
            "kind": "in-memory",
            "source": "work",
            "state": "available",
            "capabilities": {
                "projects": "native",
                "orphan_tasks": "native",
                "filter_by_label": "native",
                "filter_by_status": "native",
                "search_title": "native",
                "search_content": "native",
                "task_dependencies": "both-directions",
                "project_dependencies": "both-directions",
                "max_page_size": 50,
            },
        }
    )
    # `SourceListing` is a root model over the available/unavailable pair.
    assert listing.root.state == "available"
    assert listing.root.capabilities.documents == "unsupported"


# llmlint: ignore-block[async_typed_clients_at_boundaries] The one call here reads the schema
# bundle the binary emits, exactly as generate.py does under its own directive: a build-time
# artifact read once, with no service on the other end and nothing to overlap. The async typed
# client this rule asks for is the package's own `Client`, which the rest of this suite drives.
def test_the_generated_package_is_built_from_the_schema_bundle_this_sdk_expects(
    binary: Path,
) -> None:
    """The bundle version is what lets an SDK refuse a bundle it was not generated for.

    Version 8 published the documents contract's four types; version 9 published the two
    roots a document *read* answers with, which is what made those types reachable. So this
    asserts the version and the roots together — a version bumped without them, or them
    without the bump, is the drift the number exists to make visible.
    """
    import json
    import subprocess
    import sys
    from pathlib import Path

    sys.path.insert(0, str(Path(__file__).parents[1]))
    import generate

    emitted = subprocess.run(
        [str(binary), "schema"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    emitted_bundle = json.loads(emitted)
    # `validate_schema_bundle` narrows to the part generation consumes, so the version is
    # read from the raw document and the roots from the validated one.
    bundle = generate.validate_schema_bundle(emitted_bundle)

    assert emitted_bundle["version"] == 86
    # Version 85: a template states how its documents are titled, and a migration names the title
    # of each issue it records as one.
    assert "title_template" in emitted_bundle["roots"]["RenderedTemplate"]["properties"]
    assert "title" in json.dumps(emitted_bundle["roots"]["StoredFormsMigrated"])
    # Version 84: a review binds the image content it approved — `digest_version` 4 — and a
    # record predating that over a document referencing a local image is void, `images-unbound`.
    assert "images-unbound" in json.dumps(emitted_bundle["roots"]["VoidReason"])
    # Version 83: a Linear source may hold a plan as an issue and limit what it writes, and
    # its status report names the team that owns its statuses.
    linear = emitted_bundle["roots"]["LinearConfig"]["properties"]
    assert {"plans", "write_teams", "write_items"} <= linear.keys()
    assert "status_team" in emitted_bundle["roots"]["StatusNamesReport"]["properties"]
    # Version 80: an attestation names the digest version it was taken under, 1 when absent.
    attestation = emitted_bundle["roots"]["Attestation"]
    assert attestation["properties"]["digest_version"]["default"] == 1
    # Version 78: an asset named `.svg` is stored and served as `image/svg+xml`.
    assert "image/svg+xml" in json.dumps(emitted_bundle["roots"]["AssetContentType"])
    # Version 77: a Linear source states what a write needing a new project does.
    linear = emitted_bundle["roots"]["LinearConfig"]
    assert "new_projects" in linear["properties"]
    assert [value["const"] for value in linear["$defs"]["LinearNewProjects"]["oneOf"]] == [
        "reuse",
        "create",
    ]
    # Version 76: a document approval's answer, its request and the note its record keeps.
    assert emitted_bundle["roots"]["DocumentApproval"]["required"] == ["board_copy", "key"]
    assert "actor" in emitted_bundle["roots"]["DocumentApprovalRequest"]["required"]
    assert "on_behalf_of" in emitted_bundle["roots"]["ApprovalNote"]["properties"]
    # Version 75: a listing's projected matches and values, and each commented task.
    assert "ProjectedField" in emitted_bundle["roots"]["CommentsSince"]["$defs"]
    assert "tasks" in emitted_bundle["roots"]["CommentsSince"]["properties"]
    assert "projected" in emitted_bundle["roots"]["TaskQuery"]["properties"]
    # Version 74: a sweep reports projects and documents, and how it reached each kind.
    assert "kinds" in emitted_bundle["roots"]["SweepReport"]["$defs"]["SweepCoverage"]["properties"]
    # Version 73: what `template validate` answers.
    assert "TemplateValidation" in bundle["roots"]
    assert "template validate" in emitted_bundle["commands"]
    # `any` is appended, never inserted: both SDKs generate their enum from this order.
    item_types = [branch["const"] for branch in emitted_bundle["roots"]["ItemType"]["oneOf"]]
    assert item_types == ["string", "object", "any"]
    # Version 71: a find search's `limit` and its answer's `limited`.
    find_query = emitted_bundle["roots"]["FindRequest"]["$defs"]["FindQuery"]["properties"]
    assert find_query["limit"]["minimum"] == 1
    find_answer = emitted_bundle["roots"]["FoundTasks"]["$defs"]["FindAnswer"]["properties"]
    assert find_answer["limited"]["default"] is False
    # Version 70: the `in-review` status category.
    status_words = [
        branch["const"] for branch in emitted_bundle["roots"]["StatusCategory"]["oneOf"]
    ]
    assert status_words.index("in-review") == status_words.index("in-progress") + 1
    # Version 69: a duplicate close's `duplicate_of` on a targeted update.
    assert "duplicate_of" in emitted_bundle["roots"]["TaskUpdate"]["properties"]
    # Version 68: what `sources quota` answers, and the reading inside it.
    assert {"SourceQuota", "QuotaReading"} <= set(bundle["roots"])
    assert "sources quota" in emitted_bundle["commands"]
    # Version 67: what `sources migrate` answers.
    assert "StoredFormsMigrated" in bundle["roots"]
    assert "sources migrate" in emitted_bundle["commands"]
    # Version 66: what `task digest` answers.
    assert "TaskContentDigest" in bundle["roots"]
    assert "task digest" in emitted_bundle["commands"]
    # Version 65: a `project graph` node's `location`.
    graph_node = emitted_bundle["roots"]["ProjectGraph"]["$defs"]["GraphNode"]
    assert "location" in graph_node["properties"]
    # Version 64: a Linear configuration's `metadata_fields`, and the entries `sources fields`
    # reports for them.
    linear = bundle["roots"]["LinearConfig"]
    assert isinstance(linear, dict)
    linear_properties = linear["properties"]
    assert isinstance(linear_properties, dict)
    assert "metadata_fields" in linear_properties
    # Version 63: what `task assignee set` answers.
    assert "TaskAssigneeSet" in bundle["roots"]
    # Version 62: the documents the relation calls read and answer.
    assert {
        "ParentBatch",
        "ParentsSet",
        "LinkBatch",
        "LinksWritten",
        "TaskRelations",
    } <= set(bundle["roots"])
    assert {"task parent set-many", "task link add-many", "task relations"} <= set(
        emitted_bundle["commands"]
    )
    # Version 61: the batch documents `task find`, `task update-many` and `task comment
    # add-many` read and answer, and the priority guard `task update` reports.
    assert {
        "FindRequest",
        "FoundTasks",
        "UpdateBatch",
        "TasksUpdated",
        "CommentBatch",
        "CommentsAdded",
        "BatchOutcome",
    } <= set(bundle["roots"])
    assert "guard" in emitted_bundle["roots"]["TaskUpdated"]["properties"]
    assert {"task find", "task update-many", "task comment add-many"} <= set(
        emitted_bundle["commands"]
    )
    # Version 59: a template variable's `schema`, the attestation roots, and a project
    # template's plan-graph members and the plan a dry run answers.
    assert "schema" in emitted_bundle["roots"]["TemplateVariable"]["properties"]
    assert {
        "Attested",
        "Attestation",
        "AttestationCheck",
        "ProjectAttestationCheck",
        "AttestationState",
        "VoidReason",
        "MemberDeclaration",
        "PlannedProject",
    } <= set(bundle["roots"])
    assert "task attestation check" in emitted_bundle["commands"]
    # The current `write_policy` names the sanitise and terms commands and the caller's
    # replacement layer beside the two commands it already named.
    assert {"sanitize_command", "terms_command", "replacements", "sanitize_stored_on_write"} <= set(
        emitted_bundle["roots"]["WritePolicyConfig"]["properties"]
    )
    # Version 52 reports, on each copied item, what its copy could not do for the record's
    # section links and what finishing them cost — every figure left out when zero.
    outcome = emitted_bundle["roots"]["CopyReport"]["$defs"]["CopyOutcome"]
    for figure in (
        "section_links_unresolved",
        "section_links_unaddressable",
        "section_link_updates",
    ):
        assert figure in json.dumps(outcome), figure
    assert "LocateReport" in bundle["roots"]
    assert "reachable" in emitted_bundle["roots"]["SourceRoute"]["required"]
    assert "task locate" in emitted_bundle["commands"]
    # Version 47 adds `content` to `TaskContentSet`: the content the task then holds.
    # Version 45 adds the opaque dependency endpoint, `{designator, id, kind}`, and lets a
    # dependency read name a designator no configured source is.
    assert "designator" in {
        key
        for variant in emitted_bundle["roots"]["DependencyEdge"]["$defs"]["DependencyEndpoint"][
            "oneOf"
        ]
        if isinstance(variant, dict)
        for key in variant.get("properties", {})
    }
    # Version 46 publishes `PublicProjections`, the map a private destination project records
    # from each canonical task to its public view, and `TaskStatusSet.projection`.
    assert "PublicProjections" in bundle["roots"]
    for root in ("TaskStatusSet", "TaskUpdated"):
        assert "projection" in emitted_bundle["roots"][root]["properties"], root
        assert "projection" not in emitted_bundle["roots"][root].get("required", []), root
    # Version 44 lets copy report an explicitly selected destination task.
    assert "target-task" in {
        variant["const"]
        for variant in emitted_bundle["roots"]["CopyReport"]["$defs"]["CopyVia"]["oneOf"]
    }
    # Version 43 publishes the names returned after exporting a task's held images.
    assert "TaskAssetNames" in emitted_bundle["roots"]
    assert "task assets" in emitted_bundle["commands"]
    # Version 42 published each closure item's `kind`, the project item a held issue can name,
    # and what `project status set` answers with.
    for root in ("IssueCompleted", "StatusReconciled"):
        schema = json.dumps(emitted_bundle["roots"][root])
        assert '"kind"' in schema, root
    assert "kind" in emitted_bundle["roots"]["HeldTask"]["properties"]
    assert "kind" not in emitted_bundle["roots"]["HeldTask"].get("required", [])
    for root in ("ProjectStatusSet", "ContradictedItem"):
        assert root in emitted_bundle["roots"], root
    # Version 41 published the two capabilities `task status reconcile` and `task status
    # complete` are asked through, and the documents both verbs answer with.
    for member in ("reconcile_status", "complete_by_issue"):
        assert member in emitted_bundle["roots"]["Capabilities"]["properties"], member
    for root in ("StatusesReconciled", "IssuesCompleted", "IssueRef"):
        assert root in emitted_bundle["roots"], root
    # Version 40 published the sources a layer refines but no layer gives a plugin, left out
    # when there are none, so a configuration with none reads as it did.
    effective = emitted_bundle["roots"]["EffectiveConfig"]
    assert "incomplete_sources" in effective["properties"]
    assert "incomplete_sources" not in effective.get("required", [])
    # Version 39 published a dependency answer's and a project graph's `unanswered`, left out
    # when every source answered, so a complete answer reads as it did.
    for root in ("ProjectGraph", "QueryResponseOfQualifiedEdge"):
        schema = emitted_bundle["roots"][root]
        assert schema["properties"]["unanswered"]["default"] == [], root
        assert "unanswered" not in schema.get("required", []), root
    # Version 38 published a project's and a document's change token, each left out when
    # absent, so a project or document of a source giving none reads as it did.
    for root in ("Project", "Document"):
        assert "version" in emitted_bundle["roots"][root]["properties"], root
        assert "version" not in emitted_bundle["roots"][root].get("required", []), root
    assert "cache" in emitted_bundle["roots"]["TaskDetail"]["properties"]
    assert "enabled" in emitted_bundle["roots"]["SourceCacheConfig"]["properties"]
    assert "result" in emitted_bundle["roots"]["TaskPrioritySet"]["properties"]
    # Version 36 published a task's change token, a copied comment's origin, and what a
    # `--comments` copy reports of each item.
    assert "version" in emitted_bundle["roots"]["Task"]["properties"]
    assert "origin" in emitted_bundle["roots"]["Comment"]["properties"]
    assert "CommentCounts" in emitted_bundle["roots"]["CopyReport"]["$defs"]
    # Version 35 published a `github-projects` source's `metadata_fields`: its configuration's
    # list of `{field, key, path}` entries, and the `metadata_fields` list `sources fields`
    # answers with in a `FieldsReport`, each left out when empty.
    github_config = emitted_bundle["plugin_config"]["github-projects"]
    assert "metadata_fields" in github_config["properties"]
    assert github_config["properties"]["metadata_fields"]["default"] == []
    fields_report = emitted_bundle["roots"]["FieldsReport"]
    assert "metadata_fields" in fields_report["properties"]
    assert "metadata_fields" not in fields_report.get("required", [])
    from onetaskgraph_sdk import FieldsReport

    assert FieldsReport.model_validate({"source": "board", "fields": []}).metadata_fields == []
    # Version 34 published the public boundary: `classification` on a task, a project and a
    # document, and the shapes a store's `write_policy` and a caller's policy exchange.
    for root in ("Task", "Project", "Document"):
        assert "classification" in emitted_bundle["roots"][root]["properties"], root
    for root in (
        "Classification",
        "SourceVisibility",
        "WritePolicyConfig",
        "RepositoryVisibility",
        "PublicWriteInput",
        "WriteVerdict",
    ):
        assert root in bundle["roots"], root
    from onetaskgraph_sdk._generated.public_write_input import PublicWriteInput

    defaulted = PublicWriteInput.model_validate({"destination": "public"})
    assert (defaulted.text, defaulted.paths, defaulted.metadata) == ([], [], [])
    # Version 33 published `ProjectGraph`, what `project graph --format json` answers with: a
    # project's tasks and edges keyed by qualified id, the nodes and edges its Mermaid form draws.
    assert generate.RESPONSE_ROOTS["project_graph"] == "ProjectGraph"
    assert "ProjectGraph" in bundle["roots"]
    assert set(emitted_bundle["roots"]["ProjectGraph"]["required"]) == {
        "schema_version",
        "project",
        "direction",
        "nodes",
        "edges",
    }
    # Version 32 published the image assets a task and a document hold: `assets` beside a task
    # in what `task show` answers, the `DocumentDetail` `document show` and `document create`
    # now answer with, and the asset roots the stdio plugin protocol carries beside a write.
    for verb, root in (("document_show", "DocumentDetail"), ("document_create", "DocumentDetail")):
        assert generate.RESPONSE_ROOTS[verb] == root, verb
        assert root in bundle["roots"], root
    for root in ("TaskDetail", "DocumentDetail"):
        assert "assets" in emitted_bundle["roots"][root]["properties"], root
    for root in ("Asset", "AssetName", "AssetContentType", "AssetWrite", "AssetUploads"):
        assert root in bundle["roots"], root
    from onetaskgraph_sdk import DocumentDetail

    assert (
        DocumentDetail.model_validate(
            {"items": [], "next": None, "plan": {"per_source": []}, "errors": [], "assets": []}
        ).assets
        == []
    )
    # Version 31 published projects among the items rendered from a template: what `project
    # create`, `project render` and `project answers` answer with, and the provenance a
    # rendered project records, described as the task and document ones are.
    for verb, root in (
        ("project_create", "QueryResponseOfQualifiedProject"),
        ("project_render", "Regenerated"),
        ("project_answers", "TemplateAnswers"),
    ):
        assert generate.RESPONSE_ROOTS[verb] == root, verb
        assert root in bundle["roots"], root
    assert "project" in json.dumps(emitted_bundle["roots"]["TemplateProvenance"])
    # And a source's own id for one item, which `project create --id` takes, by name.
    assert "NativeId" in bundle["roots"]
    assert "NativeId" in generate.CONTRACT_ROOTS
    from onetaskgraph_sdk import NativeId

    assert NativeId.model_validate("plan:with:colons").root == "plan:with:colons"
    # Version 30 published the one `status_mapping` grammar as a root of its own, and the
    # generated package models it: a name for every kind, `null`, or a name per kind.
    assert "StatusMapping" in bundle["roots"]
    from onetaskgraph_sdk import StatusMapping

    mapping = StatusMapping.model_validate(
        {"todo": "Todo", "draft": None, "done": {"task": "Done", "project": "Completed"}}
    )
    assert mapping.model_dump(mode="json") == {
        "todo": "Todo",
        "draft": None,
        "done": {"task": "Done", "project": "Completed"},
    }
    for refused in ({"done": {}}, {"done": {"task": None}}, {"done": {"epic": "Done"}}):
        try:
            StatusMapping.model_validate(refused)
        except pydantic.ValidationError:
            pass
        else:
            raise AssertionError(f"{refused} was accepted")
    # Version 29 published routing: what `sources route` answers with, and the placement it and
    # every outcome of a routed copy's report name.
    assert generate.RESPONSE_ROOTS["sources_route"] == "SourceRoute"
    for root in ("SourceRoute", "Placement"):
        assert root in bundle["roots"], root
    assert '"placed"' in json.dumps(emitted_bundle["roots"]["CopyOutcome"])
    # Version 28 published a `linear` source's configuration as a root of its own, carrying the
    # `status_mapping` and the `project` the host's Linear work is written with — and the
    # generated package models it.
    linear_config = bundle["roots"]["LinearConfig"]
    assert isinstance(linear_config, dict)
    for member in ("status_mapping", "project"):
        assert member in linear_config["properties"], member
        assert member not in linear_config.get("required", []), member
    from onetaskgraph_sdk import LinearConfig

    configured = LinearConfig.model_validate(
        {
            "team": "ENG",
            "project": "P-1",
            "status_mapping": {"queued": "Queued", "draft": None, "todo": {"project": "Planned"}},
        }
    )
    # Keyed by the status category itself, valued by the shared grammar.
    assert configured.model_dump(mode="json")["status_mapping"] == {
        "queued": "Queued",
        "draft": None,
        "todo": {"project": "Planned"},
    }
    assert configured.project is not None and configured.project.root == "P-1"
    # A key that names no status category is refused, as the binary refuses it.
    try:
        LinearConfig.model_validate({"status_mapping": {"shipped": "Done"}})
    except pydantic.ValidationError:
        pass
    else:
        raise AssertionError("a status_mapping key naming no category was accepted")
    # Version 27 published what `task show-many` answers with: one `TaskDetail` per id.
    task_details = bundle["roots"]["TaskDetails"]
    assert isinstance(task_details, dict)
    assert task_details["required"] == ["details"]
    # Version 26 published the metadata values and the copy origin a task list may be narrowed
    # by: the query's `metadata` and `origin`, the `MetadataMatch` one of the first is, and the
    # two capabilities a source declares them with.
    task_query = bundle["roots"]["TaskQuery"]
    assert isinstance(task_query, dict)
    for member in ("metadata", "origin"):
        assert member in task_query["properties"], member
        assert member not in task_query.get("required", []), member
    listing = json.dumps(bundle["roots"]["SourceListing"])
    assert "filter_by_metadata" in listing
    assert "filter_by_origin" in listing
    # Version 25 published what a copy says about each item it landed beyond its action:
    # which rule found where it landed, and what became of the link it records at
    # `onetaskgraph.copies` — on the three actions that land an item, and not on an orphan.
    for root, words in (
        # Version 83 added `into`, the issue `project copy --into` adopted as a plan's counterpart.
        ("CopyVia", {"target-task", "into", "link", "origin", "scan", "match", "intent"}),
        # Version 36 added `skipped`, the link a `--no-link` copy leaves unwritten.
        ("CopyLink", {"recorded", "unchanged", "unrecorded", "skipped"}),
    ):
        assert root in bundle["roots"], root
        spelled = {entry["const"] for entry in emitted_bundle["roots"][root]["oneOf"]}
        assert spelled == words, root
    copy_action = json.dumps(emitted_bundle["roots"]["CopyAction"])
    assert '"via"' in copy_action and '"link"' in copy_action
    assert '"created"' in copy_action
    # Version 24 published the comment activity a task list may be narrowed by: the query's
    # `commented_since`, the capability a source declares it with, and the plan's predicate.
    task_query = bundle["roots"]["TaskQuery"]
    assert isinstance(task_query, dict)
    assert "commented_since" in task_query["properties"]
    assert "commented_since" not in task_query.get("required", [])
    # Version 23 published what `task update` is given and answers with, the field vocabulary
    # it reports what it wrote in, and the outcome a plugin answers a targeted update with.
    assert generate.RESPONSE_ROOTS["task_update"] == "TaskUpdated"
    for root in ("TaskUpdate", "TaskUpdated", "UpdatedField", "TaskUpdateOutcome"):
        assert root in bundle["roots"], root
    assert "UpdatedField" in generate.CONTRACT_ROOTS
    # Version 22 published what the create, render and answers verbs answer with, and the
    # `onetaskgraph.template` provenance entry a rendered item's metadata holds.
    for verb, root in (
        ("task_create", "TaskDetail"),
        ("task_render", "Regenerated"),
        ("task_answers", "TemplateAnswers"),
        ("document_create", "DocumentDetail"),
        ("document_render", "Regenerated"),
        ("document_answers", "TemplateAnswers"),
    ):
        assert generate.RESPONSE_ROOTS[verb] == root, verb
        assert root in bundle["roots"], root
    assert "TemplateProvenance" in bundle["roots"]
    assert "TemplateProvenance" in generate.CONTRACT_ROOTS
    # Version 21 published what `template variables` and `template render` answer with, and
    # the declaration and two vocabularies inside the first.
    for verb, root in (
        ("template_variables", "TemplateVariables"),
        ("template_render", "RenderedTemplate"),
    ):
        assert generate.RESPONSE_ROOTS[verb] == root, verb
        assert root in bundle["roots"], root
    for root in ("TemplateVariable", "VariableType", "ItemType"):
        assert root in bundle["roots"], root
        assert root in generate.CONTRACT_ROOTS, root
    # Version 20 published a task's `priority` and what `task priority set`, `task content
    # set` and `sources fields` answer with.
    for root in ("QueryResponseOfQualifiedTask", "TaskDetail"):
        assert "priority" in _schema_path(bundle["roots"][root], "$defs", "Task", "properties"), (
            root
        )
    assert "priority" in _generated_task_fields()
    for verb, root in (
        ("task_priority_set", "TaskPrioritySet"),
        ("task_content_set", "TaskContentSet"),
        ("sources_fields", "FieldsReport"),
    ):
        assert generate.RESPONSE_ROOTS[verb] == root, verb
        assert root in bundle["roots"], root
    assert "Priority" in bundle["roots"]
    # Version 19 published a task's `key`. A property is asserted on both sides, because
    # the bundle carrying one the generated model does not is exactly the drift the version
    # exists to make visible.
    for root in ("QueryResponseOfQualifiedTask", "TaskDetail"):
        assert "key" in _schema_path(bundle["roots"][root], "$defs", "Task", "properties"), root
    assert "key" in _generated_task_fields()
    # Version 15 published what the three `metadata set` verbs answer with.
    assert "MetadataSet" in bundle["roots"]
    for verb in ("task_metadata_set", "project_metadata_set", "document_metadata_set"):
        assert generate.RESPONSE_ROOTS[verb] == "MetadataSet", verb
    for root in ("Document", "DocumentQuery", "Location", "PageOfDocument"):
        assert root in bundle["roots"], root
        assert root in generate.CONTRACT_ROOTS, root
    # The two the `document` verb group returns, which is what an SDK generates a model
    # for and what a caller of `document_list` or `document_show` is handed.
    for root in ("QualifiedDocument", "QueryResponseOfQualifiedDocument"):
        assert root in bundle["roots"], root
    assert generate.RESPONSE_ROOTS["document_list"] == "QueryResponseOfQualifiedDocument"
    assert generate.RESPONSE_ROOTS["document_show"] == "DocumentDetail"
    assert generate.RESPONSE_ROOTS["document_copy"] == "CopyReport"


# llmlint: ignore-end[async_typed_clients_at_boundaries]


def _schema_path(schema: JsonValue, *keys: str) -> dict[str, JsonValue]:
    for key in keys:
        assert isinstance(schema, dict), key
        schema = schema[key]
    assert isinstance(schema, dict), keys
    return schema


def _generated_task_fields() -> set[str]:
    from onetaskgraph_sdk._generated.task_detail import Task

    return set(Task.model_fields)
