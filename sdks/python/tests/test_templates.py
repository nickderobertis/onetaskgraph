"""Task templates through the SDK, driving the real binary."""

from __future__ import annotations

import asyncio
import os
from collections.abc import Coroutine
from pathlib import Path

import pytest

from onetaskgraph_sdk import (
    Client,
    ItemType,
    OnetaskgraphError,
    RenderedTemplate,
    TemplateValidation,
    TemplateVariables,
    VariableType,
)

TASK = """---
onetaskgraph_template: 1
variables:
  title:
    description: What the task is called
  steps:
    description: What to do
    type: list
  size:
    description: How big
    type: integer
    default: 1
---
{% extends "base.md" %}
{% block body %}
{{ title }} ({{ size }})
{% for step in steps %}
- {{ step }}
{% endfor %}
{% endblock %}
"""

BASE = """---
onetaskgraph_template: 1
variables:
  owner:
    description: Who owns it
    default: nobody
---
# Owned by {{ owner }}
{% block body %}{% endblock %}
"""


def run[T](call: Coroutine[object, object, T]) -> T:
    """Drive one public async SDK call to completion."""
    return asyncio.run(call)


def template(tmp_path: Path) -> tuple[Path, Path]:
    """Write the task template and, in a directory of its own, the base it extends."""
    library = tmp_path / "library"
    library.mkdir()
    (library / "base.md").write_text(BASE, encoding="utf-8", newline="\n")
    task = tmp_path / "task.md"
    task.write_text(TASK, encoding="utf-8", newline="\n")
    return task, library


def interactive_client(binary: Path, tmp_path: Path) -> Client:
    """A client whose environment turns prompting on, which the SDK must override."""
    environment = dict(os.environ)
    environment["ONETASKGRAPH_INTERACTIVE"] = "true"
    return Client(binary, cwd=tmp_path, environment=environment)


def test_template_variables_reads_the_declared_set_down_the_chain(
    binary: Path, tmp_path: Path
) -> None:
    """Every declared variable comes back typed, with the chain's digest."""
    task, library = template(tmp_path)
    described = run(
        Client(binary, cwd=tmp_path).template_variables(str(task), search_path=[str(library)])
    )
    assert isinstance(described, TemplateVariables)
    assert described.template == "task.md"
    assert described.digest.startswith("sha256:")
    assert len(described.digest) == len("sha256:") + 64
    assert [
        (variable.name, variable.type, variable.declared_in) for variable in described.variables
    ] == [
        ("title", VariableType.VariableTypeString, "task.md"),
        ("steps", VariableType.VariableTypeList, "task.md"),
        ("size", VariableType.VariableTypeInteger, "task.md"),
        ("owner", VariableType.VariableTypeString, "base.md"),
    ]
    steps = described.variables[1]
    assert steps.items == ItemType.ItemTypeString
    assert steps.required
    assert described.variables[3].default == "nobody"


def test_template_render_hands_the_answers_over_on_stdin_and_never_prompts(
    binary: Path, tmp_path: Path
) -> None:
    """A mapping of answers renders, a --var outranks it, and a default fills the rest."""
    task, library = template(tmp_path)
    client = interactive_client(binary, tmp_path)
    rendered = run(
        client.template_render(
            str(task),
            search_path=[str(library)],
            answers={"title": "Ship it", "steps": ["build", "release"], "size": 3},
            var=["size=5"],
        )
    )
    assert isinstance(rendered, RenderedTemplate)
    assert rendered.body == "# Owned by nobody\nShip it (5)\n- build\n- release\n"
    assert rendered.answers == {
        "title": "Ship it",
        "steps": ["build", "release"],
        "size": 5,
        "owner": "nobody",
    }

    # Nothing answers `owner`, and prompting is on in the environment: a call that could
    # prompt would be refused for having no terminal. The SDK passes --no-interactive, so the
    # default is taken instead.
    described = run(client.template_variables(str(task), search_path=[str(library)]))
    assert rendered.digest == described.digest


def test_a_caller_setting_interactive_back_on_is_refused_rather_than_prompted(
    binary: Path, tmp_path: Path
) -> None:
    """`--set` outranks the SDK's --no-interactive, and the pipe it hands over is no terminal."""
    task, library = template(tmp_path)
    client = Client(binary, cwd=tmp_path)

    async def render() -> RenderedTemplate:
        # Bounded, so a call that waited on a prompt fails here instead of hanging the suite.
        return await asyncio.wait_for(
            client.template_render(
                str(task),
                search_path=[str(library)],
                set=["interactive=true"],
                answers={"steps": ["build"]},
            ),
            timeout=60,
        )

    with pytest.raises(OnetaskgraphError) as refused:
        run(render())
    assert refused.value.exit_code == 2
    assert "title" in str(refused.value)
    assert "not a terminal" in str(refused.value)
    assert "--no-interactive" in str(refused.value)


def test_every_refused_answer_is_exit_two_naming_what_it_refuses(
    binary: Path, tmp_path: Path
) -> None:
    """Missing, mistyped and undeclared answers each raise with the binary's exit 2."""
    task, library = template(tmp_path)
    client = interactive_client(binary, tmp_path)

    with pytest.raises(OnetaskgraphError) as missing:
        run(client.template_render(str(task), search_path=[str(library)]))
    assert missing.value.exit_code == 2
    assert "required variables are unanswered: title, steps" in str(missing.value)

    with pytest.raises(OnetaskgraphError) as mistyped:
        run(
            client.template_render(
                str(task),
                search_path=[str(library)],
                answers={"title": "t", "steps": "not a list"},
            )
        )
    assert mistyped.value.exit_code == 2
    assert '"steps" is not a list' in str(mistyped.value)

    with pytest.raises(OnetaskgraphError) as undeclared:
        run(
            client.template_render(
                str(task),
                search_path=[str(library)],
                answers={"title": "t", "steps": [], "colour": "blue"},
            )
        )
    assert undeclared.value.exit_code == 2
    assert "colour" in str(undeclared.value)


def test_answers_json_cannot_carry_are_refused_before_the_binary_is_started(
    binary: Path, tmp_path: Path
) -> None:
    """A non-finite number, a non-string key and a value that is not JSON never reach it."""
    task, library = template(tmp_path)
    client = Client(binary, cwd=tmp_path)
    refused: list[object] = [
        {"title": "t", "steps": [], "size": float("nan")},
        {"title": "t", "steps": [], 1: "a key that is not a string"},
        {"title": "t", "steps": {"a", "set"}},
    ]
    for answers in refused:
        with pytest.raises(TypeError, match="answers are not a JSON mapping"):
            run(
                client.template_render(  # ty: ignore[no-matching-overload] Deliberately invalid input tests runtime validation.
                    str(task),
                    search_path=[str(library)],
                    # Deliberately outside the declared type: the runtime half of that check.
                    answers=answers,
                )
            )

    # An iterable of pairs is not a mapping, though `dict` would make one of it.
    with pytest.raises(TypeError, match="answers are a list, not a mapping"):
        run(
            client.template_render(  # ty: ignore[no-matching-overload] Deliberately invalid input tests runtime validation.
                str(task),
                search_path=[str(library)],
                answers=[("title", "t"), ("steps", [])],
            )
        )


def test_a_template_file_that_is_not_a_path_string_is_refused_before_the_binary_is_started(
    binary: Path, tmp_path: Path
) -> None:
    """A non-string, an empty path and one the binary would read as an option are refused."""
    _, library = template(tmp_path)
    client = Client(binary, cwd=tmp_path)
    # Deliberately outside the declared type, as a caller whose values reached it untyped.
    refused: list[object] = [7, tmp_path / "task.md", "", "--json", "-"]
    for file in refused:
        with pytest.raises(TypeError, match="template_variables: file is not a template path"):
            run(client.template_variables(file))  # ty: ignore[no-matching-overload] Deliberately invalid input tests runtime validation.
        with pytest.raises(TypeError, match="template_render: file is not a template path"):
            run(
                client.template_render(  # ty: ignore[no-matching-overload] Deliberately invalid input tests runtime validation.
                    file,
                    search_path=[str(library)],
                )
            )

    # No file at all is a template named by `template_loader` instead, so with neither the
    # binary refuses the invocation.
    with pytest.raises(OnetaskgraphError) as neither:
        run(client.template_variables(None))
    assert neither.value.exit_code == 2

    # The remedy the refusal names: the same file spelled from the directory it is in.
    (tmp_path / "-dashed.md").write_text("dashed\n", encoding="utf-8", newline="\n")
    assert run(client.template_render("./-dashed.md")).body == "dashed\n"


def test_a_search_path_or_var_that_is_not_strings_is_refused_before_the_binary_is_started(
    binary: Path, tmp_path: Path
) -> None:
    """Each entry becomes one process argument, so only a list or tuple of strings is sent."""
    task, library = template(tmp_path)
    client = Client(binary, cwd=tmp_path)
    # Deliberately outside the declared types, as a caller whose values reached it untyped.
    refusals: list[tuple[object, str]] = [
        (str(library), "search_path is a str, not a list"),
        ([str(library), 7], r"search_path\[1\] is a int, not a string"),
        ([library], r"search_path\[0\] is a \w*Path, not a string"),
    ]
    for search_path, message in refusals:
        with pytest.raises(TypeError, match=f"template_variables: ({message})"):
            run(
                client.template_variables(  # ty: ignore[no-matching-overload] Deliberately invalid input tests runtime validation.
                    str(task),
                    search_path=search_path,
                )
            )
        with pytest.raises(TypeError, match=f"template_render: ({message})"):
            run(
                client.template_render(  # ty: ignore[no-matching-overload] Deliberately invalid input tests runtime validation.
                    str(task),
                    search_path=search_path,
                )
            )
    for var, message in [
        ("title=t", "var is a str, not a list"),
        (["title=t", 5], r"var\[1\] is a int, not a string"),
    ]:
        with pytest.raises(TypeError, match=f"template_render: {message}"):
            run(
                client.template_render(  # ty: ignore[no-matching-overload] Deliberately invalid input tests runtime validation.
                    str(task),
                    search_path=[str(library)],
                    var=var,
                )
            )

    # A tuple of strings is a sequence the binary is handed as it is.
    rendered = run(
        client.template_render(
            str(task),
            search_path=(str(library),),
            var=("title=t", "size=1", "steps=[a]"),
        )
    )
    assert rendered.answers["title"] == "t"


CRITERIA = """---
onetaskgraph_template: 1
variables:
  criteria:
    description: Each a sentence or a checked criterion
    type: list
    items: any
    schema:
      type: array
      items:
        oneOf:
          - {type: string}
          - type: object
            required: [text, check]
            properties: {text: {type: string}, check: {type: string}}
---
{% for criterion in criteria %}
{% if criterion is string %}
- {{ criterion }}
{% elif criterion is mapping %}
- {{ criterion.text }} (checked by {{ criterion.check }})
{% endif %}
{% endfor %}
"""


def test_a_list_declared_items_any_reads_back_as_any_and_renders_mixed_entries(
    binary: Path, tmp_path: Path
) -> None:
    """Pins the generated enum member a Python caller compares `items` against."""
    criteria = tmp_path / "criteria.md"
    criteria.write_text(CRITERIA, encoding="utf-8", newline="\n")
    client = Client(binary, cwd=tmp_path)
    described = run(client.template_variables(str(criteria)))
    assert described.variables[0].items == ItemType.ItemTypeAny
    rendered = run(
        client.template_render(
            str(criteria),
            answers={"criteria": ["Plans load", {"text": "Gate green", "check": "just check"}]},
        )
    )
    assert rendered.body == "- Plans load\n- Gate green (checked by just check)\n"


def test_template_validate_answers_whether_answers_conform_without_rendering(
    binary: Path, tmp_path: Path
) -> None:
    """A pass, a refusal answered as data on exit 2, and `partial`, never prompting."""
    task, library = template(tmp_path)
    client = interactive_client(binary, tmp_path)

    passed = run(
        client.template_validate(
            str(task), search_path=[str(library)], answers={"title": "t", "steps": ["a"]}
        )
    )
    assert isinstance(passed, TemplateValidation)
    assert passed.model_dump(mode="json", exclude_none=True) == {"valid": True}

    refused = run(
        client.template_validate(
            str(task), search_path=[str(library)], answers={"steps": "not a list"}, partial=True
        )
    )
    assert refused.valid is False
    assert refused.refusal is not None
    assert (refused.refusal.kind, refused.refusal.variable, refused.refusal.pointer) == (
        "template-mistyped-answer",
        "steps",
        None,
    )

    missing = run(client.template_validate(str(task), search_path=[str(library)], var=["size=2"]))
    assert missing.refusal is not None
    assert missing.refusal.kind == "template-missing-required"
    assert run(
        client.template_validate(
            str(task), search_path=[str(library)], var=["size=2"], partial=True
        )
    ).valid

    with pytest.raises(OnetaskgraphError) as unloadable:
        run(client.template_validate(str(tmp_path / "absent.md")))
    assert unloadable.value.exit_code == 1


def test_document_and_project_lists_keep_the_items_holding_every_metadata_value(
    binary: Path, tmp_path: Path
) -> None:
    """Both lists take `metadata` as `task_list` does, over a folder of Markdown."""
    root = tmp_path / "notes"
    (root / "projects").mkdir(parents=True)
    (root / "documents").mkdir()
    for name, kind in [("P-1", "plan"), ("P-2", "other")]:
        (root / "projects" / f"{name}.md").write_text(
            f"---\ntitle: {name}\nstatus: todo\nmetadata:\n  caller.review:\n    kind: {kind}\n"
            "---\nbody\n",
            encoding="utf-8",
            newline="\n",
        )
        (root / "documents" / f"D-{name}.md").write_text(
            f"---\ntitle: D-{name}\nproject: {name}\nmetadata:\n  caller.review:\n    "
            f"kind: {kind}\n---\nbody\n",
            encoding="utf-8",
            newline="\n",
        )
    (tmp_path / "onetaskgraph.yaml").write_text(
        f'{{"sources": {{"notes": {{"plugin": "local-md", "config": {{"root": "{root.as_posix()}", '
        '"status_mapping": {"todo": "todo"}}}}}',
        encoding="utf-8",
    )
    client = Client(binary, cwd=tmp_path)

    projects = run(client.project_list(metadata=["caller.review/kind=plan"]))
    assert [item.id.root for item in projects.items] == ["notes:P-1"]
    documents = run(client.document_list(metadata=["caller.review/kind=plan"]))
    assert [item.id.root for item in documents.items] == ["notes:D-P-1"]
    assert run(client.document_list(metadata=["caller.review/kind=Plan"])).items == []
