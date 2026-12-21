"""A file-backed source that serves image assets at URLs, spoken to over `docs/plugin-protocol.md`.

It is the out-of-process destination the asset journeys copy into: a peer that keeps its
tasks, projects and documents in a JSON file, so what one invocation writes the next one
reads, and that declares `assets` `"native"` and serves each asset at a URL derived from the
bytes it received — exactly what §4.9a asks of a hosted backend. It is written in Python, as
`document_store.py` beside it is and for that file's reasons: it shares not one line with the
engine's own half of the protocol, so the journeys that drive it test the claim that a plugin
can be written from the protocol document alone.

Its settings, handed over in the `initialize` request (§3), are
`{"store": <path>, "log": <path>, "assets": "native", "half_written": [<title>],
"malformed_creates": [<title>], "answer_content": "omit" | "null"}`. With `assets` absent the
handshake says nothing about assets, which is a plugin written before there were any. `log`
receives one JSON line per write this source is sent — what arrived and what it answered — which
is how a journey proves which bytes reached the plugin, and that a refused copy sent it nothing.
`half_written` names titles whose update is applied and then refused, so a journey can make a
copy fail after another item of it landed and watch it put that item back.
`malformed_creates` names titles whose create is stored and then answered without its `id`, so
a journey can make a copy fail on a write that left an item the engine never learned the id of.
`answer_content` bends the answer to a write carrying assets: `"omit"` leaves its required
`content` member out, the malformed answer a journey proves the engine refuses, and `"null"`
answers `null`, which §4.9a allows.

`write_checks: true` declares `check_task_write` (§4.9b) at the handshake, and every check it
is sent is logged beside the writes, so a journey reads the order the two arrived in.
`unrepresentable` names titles that check refuses as a field this source cannot represent;
`check_unavailable` names titles it answers as unavailable instead — a refusal of another
kind; and `refused_at_write` names titles whose check passes and whose create is then refused
as unrepresentable all the same. `check_answer: "list"` answers every check with a list
rather than the object §4.9b promises, so a journey proves the engine refuses that answer.

`closure` declares `reconcile_status` and `complete_by_issue` `"native"` (§4.2) and
`task_updates` (§3.6), and answers §4.23, §4.24 and `set_task_status` (§4.17) as its members
say, so a journey can hand the engine each malformed answer those methods can carry.
`contradictions` lists stored task ids, each answered as a card at `Todo` contradicting a
closure that reads `done` — an id listed twice is a task answered twice. `holdings` is how
§4.24 is answered: `"due"` answers the `N`th stored task due for the reference numbered `N`;
`"missing"`, `"extra"`, `"reordered"` and `"renamed"` answer every reference absent and then
drop the last, add one, swap the first two, or rename the first. `reads_back` is the category
`set_task_status` answers whatever it was asked to write, and `removed` lists stored task ids it
answers as no longer held — a task deleted after the closure method named it and before its
write arrived.
"""

# llmlint: ignore-file[modern_domain_modeling] This peer is a transcription of
# docs/plugin-protocol.md, and the protocol's own types are JSON objects. It is spawned with a
# cleared environment (§3.1) by whatever `python3` or `python` the host provides, so it may
# import nothing outside the standard library and cannot assume a version with the typing
# this rule asks for; `document_store.py` beside it records the same reasoning at length.

import base64
import binascii
import hashlib
import json
import os
import re
import sys

KIND = "asset-store"
PROTOCOL_VERSION = 2
MAX_PAGE_SIZE = 50
KINDS = {"task": "tasks", "project": "projects", "document": "documents"}
ASSETS_KEY = "onetaskgraph.assets"
# An asset name (§4.9a): a bare file name with an extension after a non-empty stem — an image
# when the extension, in any case, is an image's, and a file otherwise.
ASSET_NAME = re.compile(
    r"(?!.*\.\.)[^/\\\s()<>\x00-\x1f\x7f-\x9f]+\.[^./\\\s()<>\x00-\x1f\x7f-\x9f]+"
)
IMAGE_EXTENSIONS = {"png", "jpg", "jpeg", "gif", "webp", "svg"}
# A SHA-256 as the contract spells one: 64 lowercase hex digits.
SHA256 = re.compile(r"[0-9a-f]{64}")
CONTENT_TYPES = {
    "png": "image/png",
    "jpg": "image/jpeg",
    "jpeg": "image/jpeg",
    "gif": "image/gif",
    "webp": "image/webp",
    "svg": "image/svg+xml",
    "html": "text/html",
    "htm": "text/html",
    "txt": "text/plain",
    "log": "text/plain",
    "md": "text/markdown",
    "csv": "text/csv",
    "json": "application/json",
    "pdf": "application/pdf",
    "zip": "application/zip",
    "xml": "application/xml",
}


def content_type(name):
    """The content type `name`'s extension gives it: a named one, or a file's octet stream."""
    return CONTENT_TYPES.get(name.rsplit(".", 1)[1].lower(), "application/octet-stream")


def is_image(name):
    """Whether `name` names an image, referenced as `![alt](./<name>)`, not a file's link."""
    return name.rsplit(".", 1)[1].lower() in IMAGE_EXTENSIONS
TEMPLATE_KEY = "onetaskgraph.template"


class Refusal(Exception):
    """A refusal this source answers one request with, carrying the contract's own shape."""

    def __init__(self, error):
        super().__init__(error["message"])
        self.error = error


def refused(message):
    return Refusal({"kind": "refused", "message": message})


def malformed(message):
    return Refusal({"kind": "malformed", "message": message})


def read_store(path):
    """Every held item by kind, a store not written yet being an empty one."""
    try:
        with open(path, encoding="utf-8") as handle:
            held = json.load(handle)
    except FileNotFoundError:
        return {name: [] for name in KINDS.values()}
    except ValueError:
        raise malformed("%s is not JSON, so it is not this source's store" % path)
    if not isinstance(held, dict) or not all(
        isinstance(held.get(name, []), list) for name in KINDS.values()
    ):
        raise malformed("%s is not a store of tasks, projects and documents" % path)
    for name in KINDS.values():
        for item in held.get(name, []):
            checked_item(item, "%s's %s" % (path, name))
    return {name: held.get(name, []) for name in KINDS.values()}


def checked_item(item, what):
    """An item as this source holds it: an object with a string `id`, and a string or null
    `content` and an object or null `metadata`, the three members this source reads."""
    if (
        not isinstance(item, dict)
        or not isinstance(item.get("id"), str)
        or not isinstance(item.get("content", None), (str, type(None)))
        or not isinstance(item.get("metadata", None), (dict, type(None)))
    ):
        raise malformed(
            "%s holds an item that is not an object with a string id, a string or null "
            "content and an object or null metadata" % what
        )
    return item


def write_store(path, held):
    parent = os.path.dirname(path)
    if parent:
        os.makedirs(parent, exist_ok=True)
    with open(path, "w", encoding="utf-8") as handle:
        json.dump(held, handle, indent=2)


def log(settings, entry):
    path = settings.get("log")
    if path is None:
        return
    with open(path, "a", encoding="utf-8") as handle:
        handle.write(json.dumps(entry) + "\n")


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def served_at(digest, name):
    """The URL this source serves bytes with SHA-256 `digest` at: derived from the bytes."""
    return "https://assets.example.invalid/%s/%s" % (digest, name)


def reference(name):
    """An asset reference to `name`: a Markdown image whose target is `./<name>` for an image,
    and a link — no `!` before its `[` — whose target is `./<name>` for any other file."""
    # The target ends at `)`, or at blanks before an optional title in "…", '…' or (…) and then
    # `)`, all on the target's own line; anything else after the target is no image.
    opening = r"(!\[[^\]\n]*\]\()" if is_image(name) else r"((?<!!)\[[^\]\n]*\]\()"
    return re.compile(
        opening + r"\./"
        + re.escape(name)
        + r"(?=\)|[ \t]+(?:\"(?:\\.|[^\"\\\n])*\"|'(?:\\.|[^'\\\n])*'|\((?:\\.|[^()\\\n])*\))?[ \t]*\))"
    )


FENCE = re.compile(r"(`{3,}|~{3,})(.*)")
LIST_MARKER = re.compile(r"(?:[-+*]|([0-9]{1,9})[.)])(?=[ \t]|$)")
HEADING = re.compile(r"#{1,6}(?:[ \t]|$)")
# A setext heading's underline, which only a paragraph line can precede, and a thematic break.
UNDERLINE = re.compile(r"(?:=+|-+)[ \t]*")
BREAK = re.compile(r"(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,})")


def columns(text, column=0):
    """How many columns of indentation `text`, starting at `column`, opens with, a tab reaching
    the next multiple of 4, and how many characters that indentation is."""
    start = column
    for index, character in enumerate(text):
        if character not in " \t":
            return column - start, index
        column += 1 if character == " " else 4 - column % 4
    return column - start, len(text)


def code_spans(content, start, end, ranges):
    """Add to `ranges` every inline code span in `content[start:end]`: a run of backticks, not
    escaped, closed by the next run of exactly as many."""
    at = start
    while at < end:
        if content[at] != "`":
            at += 1
            continue
        run_end = at
        while run_end < end and content[run_end] == "`":
            run_end += 1
        if escaped(content, at):
            at += 1
            continue
        length = run_end - at
        search = run_end
        closed = None
        while search < end:
            if content[search] != "`":
                search += 1
                continue
            close_end = search
            while close_end < end and content[close_end] == "`":
                close_end += 1
            if close_end - search == length:
                closed = close_end
                break
            search = close_end
        if closed is None:
            at = run_end
            continue
        ranges.append((at, closed))
        at = closed


class Line:
    """One line of content being read left to right: where the reading is, and at which column."""

    def __init__(self, text):
        self.text = text
        self.at = 0
        self.column = 0

    def indent(self):
        """The columns of indentation from here, and how many characters they are."""
        return columns(self.text[self.at:], self.column)

    def rest(self):
        return self.text[self.at:]

    def skip(self, count, width):
        self.at += count
        self.column += width

    def blank(self):
        return not self.rest().strip()


def continues(line, container):
    """Whether `line` continues the open `container`, reading past its marker when it does."""
    width, count = line.indent()
    if container == "quote":
        if width > 3 or not line.text.startswith(">", line.at + count):
            return False
        line.skip(count + 1, width + 1)
        if line.text.startswith(" ", line.at):
            line.skip(1, 1)
        return True
    if line.blank():
        return True
    if line.column + width < container:
        return False
    while line.column < container:
        step, _ = columns(line.text[line.at : line.at + 1], line.column)
        line.skip(1, step)
    return True


def opens_block(rest):
    """Whether `rest`, read at a block's start, opens a block other than a paragraph."""
    return bool(
        rest.startswith(">")
        or FENCE.match(rest)
        or HEADING.match(rest)
        or BREAK.fullmatch(rest)
        or LIST_MARKER.match(rest)
    )


def code(content):
    """The (start, end) offsets of `content` that are code, as CommonMark reads it: fenced and
    indented code blocks, in whatever block quotes and list items hold them, and inline code
    spans.

    A line scan rather than a parser, because this peer imports nothing outside the standard
    library. Each line is read as CommonMark reads it: first past the markers of every block
    quote and list item still open, in order, then past any it opens, then as a code block, a
    fence, a heading or paragraph text.
    """
    ranges = []
    offset = 0
    # Each open container: "quote" for a block quote, or the content column of a list item.
    containers = []
    fence = None
    previous = "start"
    paragraph = None
    empty_level = 0

    def flush(until):
        if paragraph is not None:
            code_spans(content, paragraph, until, ranges)
        return None

    for text in content.split("\n"):
        line_start = offset
        line_end = offset + len(text)
        offset = line_end + 1
        line = Line(text)
        matched = 0
        for container in containers:
            if not continues(line, container):
                break
            matched += 1
        width, count = line.indent()
        if fence is not None:
            character, length, level = fence
            if matched >= level:
                closer = FENCE.match(line.rest()[count:]) if width <= 3 else None
                if (
                    closer
                    and closer.group(1)[0] == character
                    and len(closer.group(1)) >= length
                    and not closer.group(2).strip()
                ):
                    fence = None
                    previous = "block"
                ranges.append((line_start, line_end))
                continue
            # A line outside a container the fence opened in ends the fence with it.
            fence = None
            previous = "block"
        if line.blank():
            paragraph = flush(line_start)
            del containers[matched:]
            if previous == "empty" and len(containers) == empty_level:
                # A list item may begin with at most one blank line: one opened empty ends here.
                containers.pop()
            if previous == "code" and matched == len(containers):
                ranges.append((line_start, line_end))
            else:
                previous = "blank"
            continue
        # A container the line does not continue stays open only for a lazy continuation of
        # its paragraph, which no line opening a block of its own is.
        lazy = (
            matched < len(containers)
            and previous == "text"
            and (width >= 4 or not opens_block(line.rest()[count:]))
        )
        if matched < len(containers) and not lazy:
            paragraph = flush(line_start)
            del containers[matched:]
            previous = "block"
        opened = False
        while not lazy:
            width, count = line.indent()
            rest = line.rest()[count:]
            if width >= 4:
                break
            if rest.startswith(">"):
                line.skip(count, width)
                containers.append("quote")
                continues(line, "quote")
                opened = True
                continue
            marker = None if BREAK.fullmatch(rest) else LIST_MARKER.match(rest)
            after = rest[marker.end():] if marker else ""
            if marker and previous == "text" and not opened and (
                not after.strip() or (marker.group(1) is not None and int(marker.group(1)) != 1)
            ):
                marker = None
            if not marker:
                break
            line.skip(count + marker.end(), width + marker.end())
            gap, gap_count = line.indent()
            if not after.strip():
                containers.append(line.column + 1)
                line.skip(len(line.rest()), 0)
            elif gap > 4:
                containers.append(line.column + 1)
                line.skip(1, 1)
            else:
                containers.append(line.column + gap)
                line.skip(gap_count, gap)
            opened = True
        if opened:
            paragraph = flush(line_start)
        width, count = line.indent()
        rest = line.rest()[count:]
        at = line_start + line.at + count
        can_code = opened or previous in ("start", "blank", "code", "block", "fence", "empty")
        # llmlint: ignore-block[structural_pattern_matching] `match`/`case` is a syntax error
        # before Python 3.10, and this peer runs on whichever `python3` or `python` the host
        # has, as the note on `dispatch` below says; these are the leaf a line ends in.
        if lazy or (width >= 4 and not can_code):
            kind = "text"
        elif width >= 4:
            kind = "code"
            at = line_start + line.at
        elif not rest:
            kind = "empty"
        elif FENCE.match(rest) and not (
            rest[0] == "`" and "`" in FENCE.match(rest).group(2)
        ):
            opened_fence = FENCE.match(rest)
            fence = (opened_fence.group(1)[0], len(opened_fence.group(1)), len(containers))
            kind = "fence"
        elif (previous == "text" and not opened and UNDERLINE.fullmatch(rest)) or (
            BREAK.fullmatch(rest) or HEADING.match(rest)
        ):
            kind = "block"
        else:
            kind = "text"
        if kind != "text" or previous != "text" or opened:
            paragraph = flush(line_start)
        if kind in ("code", "fence"):
            ranges.append((at, line_end))
            previous = kind
        elif kind == "block":
            code_spans(content, at, line_end, ranges)
            previous = "block"
        elif kind == "empty":
            previous = "empty"
            empty_level = len(containers)
        else:
            if paragraph is None:
                paragraph = at
            previous = "text"
        # llmlint: ignore-end[structural_pattern_matching]
    flush(len(content))
    return ranges


def escaped(content, at):
    """Whether the character at `at` is escaped: preceded by an odd number of backslashes."""
    count = 0
    while at - count > 0 and content[at - count - 1] == "\\":
        count += 1
    return count % 2 == 1


def rewrite(content, name, url):
    """`content` with every reference to `name` outside code, and not escaped, pointed at `url`."""
    spans = code(content)

    def in_code(at):
        return any(start <= at < end for start, end in spans)

    def point(found):
        if escaped(content, found.start()) or in_code(found.start()) or in_code(found.end(1)):
            return found.group(0)
        return found.group(1) + url

    return reference(name).sub(point, content)


def store_assets(item, payloads, recorded):
    """Serve each asset of a write and point the item at them, as §4.9a asks.

    Answers what was received of each asset, for the log: its name, content type and the
    SHA-256 of the bytes as decoded here, or `None` for an asset sent without bytes.
    """
    if not isinstance(payloads, list):
        raise malformed("`assets` must be a list")
    if recorded is not None and not isinstance(recorded, dict):
        raise malformed("`recorded_assets` must be an object")
    uploads = {}
    received = []
    for payload in payloads:
        if not isinstance(payload, dict) or not all(
            isinstance(payload.get(member), str) for member in ("name", "sha256", "content_type")
        ):
            raise malformed("an asset is {name, sha256, content_type, bytes}")
        name = payload["name"]
        if not ASSET_NAME.fullmatch(name):
            raise malformed(
                "%r is not an asset name: a bare file name with an extension after a "
                "non-empty stem" % name
            )
        if payload["content_type"] != content_type(name):
            raise malformed(
                "the asset %s is sent as %s, which is not the content type its extension gives it"
                % (name, payload["content_type"])
            )
        if name in uploads:
            raise malformed("the asset %s is sent twice" % name)
        if "bytes" in payload:
            try:
                data = base64.b64decode(payload["bytes"], validate=True)
            except (binascii.Error, TypeError, ValueError):
                raise malformed("the asset %s's bytes are not base64" % name)
            digest = sha256(data)
            if not SHA256.fullmatch(payload["sha256"]) or digest != payload["sha256"]:
                raise refused(
                    "the asset %s's bytes do not hash to the sha256 %s it carries"
                    % (name, payload["sha256"])
                )
            uploads[name] = {"sha256": digest, "url": served_at(digest, name)}
            received.append(
                {
                    "name": name,
                    "content_type": payload["content_type"],
                    "decoded_sha256": digest,
                }
            )
        else:
            held = (recorded or {}).get(name)
            if (
                not isinstance(held, dict)
                or held.get("sha256") != payload["sha256"]
                or not SHA256.fullmatch(payload["sha256"])
                or not isinstance(held.get("url"), str)
                or not held["url"]
            ):
                raise refused(
                    "the asset %s carries no bytes and nothing records an upload of it with "
                    "sha256 %s" % (name, payload["sha256"])
                )
            uploads[name] = {"sha256": held["sha256"], "url": held["url"]}
            received.append(
                {"name": name, "content_type": payload["content_type"], "decoded_sha256": None}
            )
    content = item.get("content") or ""
    rewritten = content
    for name, upload in uploads.items():
        rewritten = rewrite(rewritten, name, upload["url"])
    metadata = dict(item.get("metadata") or {})
    entry = metadata.get(TEMPLATE_KEY)
    if (
        rewritten != content
        and isinstance(entry, dict)
        and entry.get("body_digest") == "sha256:" + sha256(content.encode("utf-8"))
    ):
        entry = dict(entry)
        entry["body_digest"] = "sha256:" + sha256(rewritten.encode("utf-8"))
        metadata[TEMPLATE_KEY] = entry
    if uploads:
        metadata[ASSETS_KEY] = uploads
    else:
        metadata.pop(ASSETS_KEY, None)
    if item.get("content") is not None:
        item["content"] = rewritten
    item["metadata"] = metadata
    return received


def unused(items, wanted):
    taken = {item["id"] for item in items}
    if wanted not in taken:
        return wanted
    attempt = 2
    while "%s-%d" % (wanted, attempt) in taken:
        attempt += 1
    return "%s-%d" % (wanted, attempt)


def write(settings, kind, params):
    """`write_task`, `write_project` or `write_document`, with §4.9a's assets when present."""
    written = params.get("write")
    if not isinstance(written, dict) or not isinstance(written.get("item"), dict):
        raise malformed("write_%s needs a `write` carrying an `item`" % kind)
    target = written.get("target")
    if target is not None and not isinstance(target, str):
        raise malformed("write_%s's target must be a native id or null" % kind)
    item = dict(checked_item(written["item"], "write_%s's item" % kind))
    carrying = "assets" in params
    if "recorded_assets" in params and not isinstance(params["recorded_assets"], dict):
        raise malformed("write_%s's `recorded_assets` is an object when present" % kind)
    if not carrying and "recorded_assets" in params:
        raise malformed(
            "write_%s carries `recorded_assets` without `assets`; a write carrying assets "
            "names them in `assets` (docs/plugin-protocol.md §4.9a)" % kind
        )
    entry = {
        "method": "write_" + kind,
        "target": target,
        "members": sorted(params.keys()),
        "recorded_assets": params.get("recorded_assets"),
    }
    if carrying:
        if settings.get("assets") != "native":
            log(settings, entry)
            raise refused("the %s plugin cannot store image assets" % KIND)
        entry["received"] = store_assets(item, params["assets"], params.get("recorded_assets"))
    if kind == "task" and item.get("title") in settings.get("refused_at_write", []):
        log(settings, dict(entry, refused=True))
        raise refused(
            "cannot represent the field `status` of %s: refused at its write"
            % item.get("title")
        )
    store = settings["store"]
    held = read_store(store)
    items = held[KINDS[kind]]
    if target is None:
        item["id"] = unused(items, item.get("id") or kind)
        items.append(item)
    else:
        at = [index for index, kept in enumerate(items) if kept["id"] == target]
        if not at:
            raise refused("%s names no %s this source holds" % (target, kind))
        item["id"] = target
        items[at[0]] = item
    write_store(store, held)
    # An update of an item whose title the settings name is applied and then refused: the
    # one way a journey can make a copy fail after another item of it has landed.
    if target is not None and item.get("title") in settings.get("half_written", []):
        log(settings, dict(entry, refused=True))
        raise refused("the update of %s was applied and then refused" % item.get("title"))
    answer = {"id": item["id"]}
    if carrying and settings.get("answer_content") != "omit":
        answer["content"] = (
            None if settings.get("answer_content") == "null" else item.get("content")
        )
    # A create of an item whose title the settings name is stored and then answered without
    # the id it was stored under: the malformed answer that leaves residue nobody can name.
    if target is None and item.get("title") in settings.get("malformed_creates", []):
        del answer["id"]
    entry["answered"] = answer
    log(settings, entry)
    return answer


def check(settings, params):
    """`check_task_write` (§4.9b): whether this source could hold the task a write carries."""
    written = params.get("write")
    if not isinstance(written, dict) or not isinstance(written.get("item"), dict):
        raise malformed("check_task_write needs a `write` carrying an `item`")
    title = written["item"].get("title")
    log(settings, {"method": "check_task_write", "title": title})
    if title in settings.get("unrepresentable", []):
        raise refused("cannot represent the field `status` of %s" % title)
    if title in settings.get("check_unavailable", []):
        raise Refusal(
            {"kind": "unavailable", "message": "the store is not answering for %s" % title}
        )
    if settings.get("check_answer") == "list":
        return []
    return {}


def contradictions(settings):
    """`status_contradictions` (§4.23), answering each listed task as out of line with `done`."""
    tasks = read_store(settings["store"])["tasks"]
    items = []
    for wanted in settings["closure"].get("contradictions", []):
        task = [task for task in tasks if task["id"] == wanted][0]
        items.append({"task": task, "option": "Todo", "closed_as": "done", "to": "Done"})
    return {"items": items}


def holdings(settings, params):
    """`issue_holdings` (§4.24), answered as `closure.holdings` says."""
    issues = params.get("issues")
    if not isinstance(issues, list) or not all(isinstance(issue, str) for issue in issues):
        raise malformed("issue_holdings needs `issues`, a list of references")
    mode = settings["closure"].get("holdings", "due")
    if mode == "due":
        tasks = read_store(settings["store"])["tasks"]
        answered = []
        for issue in issues:
            number = int(issue.rsplit("#", 1)[1])
            if number > len(tasks):
                answered.append({"issue": issue, "completion": "absent"})
                continue
            task = {"id": tasks[number - 1]["id"], "option": "Todo"}
            answered.append({"issue": issue, "completion": "due", "task": task, "to": "Done"})
        return {"holdings": answered}
    answered = [{"issue": issue, "completion": "absent"} for issue in issues]
    # llmlint: ignore-block[structural_pattern_matching] `match`/`case` is a syntax error before
    # Python 3.10, and this peer is spawned by whichever interpreter the host has; see
    # `document_store.py`, which records the same reason.
    if mode == "missing":
        answered = answered[:-1]
    elif mode == "extra":
        answered.append({"issue": "acme/other#1", "completion": "absent"})
    elif mode == "reordered" and len(answered) > 1:
        answered[0], answered[1] = answered[1], answered[0]
    elif mode == "renamed":
        answered[0] = {"issue": "acme/other#1", "completion": "absent"}
    # llmlint: ignore-end[structural_pattern_matching]
    return {"holdings": answered}


def set_status(settings, params):
    """`set_task_status` (§4.17), storing the category asked for and answering `reads_back`."""
    wanted = params.get("id")
    category = params.get("category")
    log(settings, {"method": "set_task_status", "target": wanted, "category": category})
    held = read_store(settings["store"])
    found = [task for task in held["tasks"] if task["id"] == wanted]
    if not found or wanted in settings["closure"].get("removed", []):
        return {"status": None}
    found[0]["status"] = {"category": category, "name": category}
    write_store(settings["store"], held)
    answered = settings["closure"].get("reads_back", category)
    return {"status": {"category": answered, "name": answered}}


def capabilities(settings):
    declared = {
        "projects": "native",
        "documents": "native",
        "orphan_tasks": "unsupported",
        "filter_by_label": "unsupported",
        "filter_by_status": "unsupported",
        "search_title": "unsupported",
        "search_content": "unsupported",
        "task_dependencies": "forward-only",
        "project_dependencies": "forward-only",
        "max_page_size": MAX_PAGE_SIZE,
    }
    if settings.get("assets") == "native":
        declared["assets"] = "native"
    if "closure" in settings:
        declared["reconcile_status"] = "native"
        declared["complete_by_issue"] = "native"
    return declared


def page_of(items, page):
    """One page of `items`: this source applies no predicate, so it answers the wider set."""
    if not isinstance(page, dict):
        raise malformed("a paged method needs a `page` object")
    cursor = page.get("cursor")
    limit = page.get("limit")
    if cursor is not None and not (isinstance(cursor, str) and re.fullmatch("[0-9]+", cursor)):
        raise malformed("cursor %r was not issued by this source" % (cursor,))
    if not isinstance(limit, int) or isinstance(limit, bool) or limit < 1:
        raise malformed("a page limit is a positive integer")
    start = int(cursor) if cursor is not None else 0
    end = min(start + min(limit, MAX_PAGE_SIZE), len(items))
    return {"items": items[start:end], "next": str(end) if end < len(items) else None}


# llmlint: ignore-block[structural_pattern_matching] `match`/`case` is a syntax error before
# Python 3.10, and this peer is spawned by whichever interpreter the host has; see
# `document_store.py`, which records the same reason.
def dispatch(settings, method, params):
    store = settings["store"]
    if method == "health":
        return {"reachable": True, "detail": "a file-backed asset store"}
    wanted = params.get("id")
    if method.startswith(("get_", "delete_")) and not (isinstance(wanted, str) and wanted):
        raise malformed("%s needs a native id, a non-empty string, under `id`" % method)
    for kind in KINDS:
        if method == "get_" + kind:
            found = [item for item in read_store(store)[KINDS[kind]] if item["id"] == wanted]
            return {kind: found[0] if found else None}
    if method == "query_tasks":
        return page_of(read_store(store)["tasks"], params.get("page"))
    if method == "query_projects":
        return page_of(read_store(store)["projects"], params.get("page"))
    if method == "query_documents":
        return page_of(read_store(store)["documents"], params.get("page"))
    if method in ("labels", "task_dependencies", "project_dependencies"):
        return {"items": [], "next": None}
    if method == "check_task_write" and settings.get("write_checks"):
        return check(settings, params)
    if "closure" in settings:
        if method == "status_contradictions":
            return contradictions(settings)
        if method == "issue_holdings":
            return holdings(settings, params)
        if method == "set_task_status":
            return set_status(settings, params)
    for kind in KINDS:
        if method == "write_" + kind:
            return write(settings, kind, params)
        if method == "delete_" + kind:
            held = read_store(store)
            held[KINDS[kind]] = [item for item in held[KINDS[kind]] if item["id"] != wanted]
            write_store(store, held)
            log(settings, {"method": method, "target": wanted})
            return {}
    raise malformed("protocol version %d has no method called %r" % (PROTOCOL_VERSION, method))


# llmlint: ignore-end[structural_pattern_matching]
def initialize(params):
    version = params.get("protocol_version")
    if version != PROTOCOL_VERSION:
        raise Refusal(
            {
                "kind": "config",
                "message": "protocol version %s is not supported by this plugin; it speaks "
                "version %d" % (version, PROTOCOL_VERSION),
            }
        )
    settings = params.get("config") or {}
    if (
        not isinstance(settings, dict)
        or not isinstance(settings.get("store"), str)
        or not isinstance(settings.get("log", ""), str)
        or settings.get("assets", "native") != "native"
        or not isinstance(settings.get("half_written", []), list)
        or not all(isinstance(title, str) for title in settings.get("half_written", []))
        or not isinstance(settings.get("malformed_creates", []), list)
        or not all(isinstance(title, str) for title in settings.get("malformed_creates", []))
        or settings.get("answer_content", "omit") not in ("omit", "null")
        or not isinstance(settings.get("write_checks", False), bool)
        or settings.get("check_answer", "object") not in ("object", "list")
        or not isinstance(settings.get("closure", {}), dict)
        or settings.get("closure", {}).get("holdings", "due")
        not in ("due", "missing", "extra", "reordered", "renamed")
        or not all(
            isinstance(settings.get(name, []), list)
            and all(isinstance(title, str) for title in settings.get(name, []))
            for name in ("unrepresentable", "check_unavailable", "refused_at_write")
        )
    ):
        raise Refusal(
            {
                "kind": "config",
                "message": 'this source\'s settings are {"store": <path>, "log": <path>, '
                '"assets": "native", "half_written": [<title>], "malformed_creates": '
                '[<title>], "answer_content": "omit" | "null", "write_checks": <bool>, '
                '"unrepresentable": [<title>], "check_unavailable": [<title>], '
                '"refused_at_write": [<title>], "check_answer": "object" | "list", '
                '"closure": {"contradictions": [<id>], "holdings": <mode>, '
                '"reads_back": <category>}}, all but the first optional',
            }
        )
    answer = {
        "protocol_version": PROTOCOL_VERSION,
        "kind": KIND,
        "capabilities": capabilities(settings),
        "writes": "supported",
    }
    if settings.get("write_checks"):
        answer["write_checks"] = True
    if "closure" in settings:
        answer["task_updates"] = True
    return settings, answer


def main():
    settings = None
    for line in sys.stdin:
        if not line.strip():
            continue
        try:
            request = json.loads(line)
            identifier = request["id"]
        except (ValueError, KeyError, TypeError):
            print("%s: ignoring an unaddressed line" % KIND, file=sys.stderr)
            continue
        if not isinstance(identifier, str):
            print("%s: ignoring a line whose id is not a string" % KIND, file=sys.stderr)
            continue
        method = request.get("method")
        params = request.get("params")
        try:
            if not isinstance(method, str):
                raise malformed("a request names its method as a string")
            if not isinstance(params, dict):
                raise malformed("a request carries an object `params`")
            if method == "initialize":
                settings, result = initialize(params)
            elif settings is None:
                raise malformed("%s arrived before the handshake" % method)
            else:
                result = dispatch(settings, method, params)
            answer = {"id": identifier, "result": result}
        except Refusal as refusal:
            answer = {"id": identifier, "error": refusal.error}
        sys.stdout.write(json.dumps(answer) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
