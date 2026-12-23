//! What the loopback Linear stores when it is written Markdown: a stand-in for Linear's own
//! whole-document Markdown serializer, so the journeys that drive the store against it meet a
//! destination that rewrites what it is sent as real Linear does.
//!
//! [`stored`] applies two sets of rewrites, outside a fenced block and outside an inline code
//! span, each of which it keeps byte for byte:
//!
//! - every rewrite real Linear was observed to make that the Linear plugin's earlier ruling
//!   declared — `- ` bullets as `* `, a table's delimiter row as `| -- |` and a table ending the
//!   content ending in its last row's line break, a domain-like token or URL autolinked,
//!   brackets and tildes escaped, `_y_` as `*y*`, a list item's next lines run on under it, a
//!   fence and a lone image set apart by blank lines, a run of blank lines kept as one — so a
//!   table ending the content followed by the metadata slot after two blank lines is stored with
//!   one, as spike `spike-linear-stored-content` measured;
//! - and the five that spike measured beyond them: an ordered item on a lazy-continuation line
//!   inside a list item escaped (`3\. `), a blank line set before a list after a heading or a
//!   paragraph line, an inline code span wrapped across two lines joined, `**bold**` spanning a
//!   line break split into one run per line, and an indented code block turned into a fenced
//!   one;
//! - and two measured of plan content copied to Linear on 2026-12-10, which spike's samples did
//!   not hold: a `~~~` fence stored as a backtick fence, and an italic span holding an inline
//!   code span split around it, `*run `x` now*` stored as `*run* `x` *now*` — Linear's editor
//!   gives a code span no other style. A bold span wrapped in a list item is split per line as
//!   one in a paragraph is, and `[` in an HTML comment is escaped as everywhere outside code.
//!
//! Where a link or a list item begins and ends is read off a Markdown parser, so a link keeps its
//! title and an ordered item after a nested bullet stays its list's own. Those two stored forms
//! are pinned beside the samples below and held to real Linear by the live lane's probes.
//!
//! Applying it to its own output changes nothing, which is what the spike measured of Linear: a
//! follow-up write of what Linear stored is stored as it was sent. The samples each rewrite is
//! held to are `crates/onetaskgraph-linear-e2e/tests/fixtures/linear_rewrites/`, whose README
//! names the spike report each comes from. Five more were observed of writes to `TES2` on
//! 2026-11-07, and are held by the module's tests: a bare Linear issue URL is stored under the
//! issue's identifier, fragment kept, as `[TES2-1766](https://linear.app/<workspace>/issue/TES2-1766)`;
//! a bare address with a non-ASCII character is linked under itself, its destination percent-encoded;
//! a word under `.md` with a fragment is linked under `http://` as a domain is; and every other link's
//! destination is stored in angle brackets. A bare document's or project's address stored under its
//! title, verbatim, is `fixtures::linear_titled`'s, and the `related` relation between two issues one of which
//! links the other is `fixtures::linear_derive_relations`'s. The plugin predicts none of this; it is the loopback's
//! alone, so the store's follow-up path runs on every gate at no Linear quota.

// llmlint: ignore-file[code_lands_in_the_domain_that_owns_it] This is the loopback Linear's own store: the loopback lives in this shared e2e harness because more than one suite drives it — the engine's own `onetaskgraph-e2e` and the Linear suite both copy into it — and its write handlers in `fixtures.rs` are what apply this rewrite, as the standing suppression on `LinearMarkdown` there records. A copy of it in one suite would leave the other's loopback storing what it is sent.

use std::collections::{BTreeMap, BTreeSet};

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

/// The top-level domains a bare domain-like token is autolinked under — the last label of its
/// host, compared without regard to case.
///
/// A list rather than every top-level domain, because a list is what can be declared and held:
/// a token under another one is left as written, and if Linear links it after all the stored
/// content differs from what was sent, which the store reports rather than records.
pub const AUTOLINKED_TOP_LEVEL_DOMAINS: &[&str] = &[
    "ai", "app", "co", "com", "dev", "edu", "gov", "info", "io", "live", "me", "net", "org",
];

/// `content` as the loopback Linear stores it: every rewrite of the module documentation applied,
/// outside a fenced block and outside an inline code span, each of which is kept byte for byte.
///
/// Applying it to its own output changes nothing.
#[must_use]
pub fn stored(content: &str) -> String {
    let content = indented_code_fenced(&bold_split(&italic_code_split(&code_spans_joined(
        &arrow_sections(&tilde_fences(content)),
    ))));
    let content = content.as_str();
    let structure = Structure::of(content);
    // The lists whose first item was stored as the text of the item before it, by where each opens.
    let mut run_on_lists = BTreeSet::new();
    let mut line_at = 0;
    let mut stored = String::with_capacity(content.len());
    let mut fence: Option<(char, usize)> = None;
    // The column a list item's text starts at, while the lines that follow continue it.
    let mut item: Option<usize> = None;
    // Whether the line before closed a fence or held an image alone, which the next line that
    // is not blank is set apart from by a blank line.
    let mut apart = false;
    let mut after_blank = true;
    // Whether the line before was blank, which a blank line after it joins rather than adds to.
    let mut blank_run = false;
    // Whether the line before was a heading or a paragraph's line, which a list opening on the
    // next line is set apart from by a blank line.
    let mut after_prose = false;
    // The kind of list the last unindented line holding anything was an item of, if any: the
    // lines indented under it are its items' own.
    let mut in_list: Option<ListKind> = None;
    for line in content.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let end = &line[body.len()..];
        let body_end = line_at + body.len();
        line_at += line.len();
        if let Some((mark, length)) = fence {
            if fence_mark(body).is_some_and(|(closing, run, rest)| {
                closing == mark && run >= length && rest.trim().is_empty()
            }) {
                fence = None;
                apart = true;
            }
            stored.push_str(line);
            (after_blank, blank_run) = (false, false);
            continue;
        }
        if body.trim().is_empty() {
            if !blank_run {
                stored.push_str(end);
            }
            (item, apart, after_blank, blank_run, after_prose) = (None, false, true, true, false);
            continue;
        }
        blank_run = false;
        let opens = fence_mark(body);
        let image = lone_image(body, body_end - body.len(), &structure);
        if !after_blank && (apart || opens.is_some() || image) {
            stored.push('\n');
        }
        (apart, after_blank) = (image, false);
        if let Some((mark, run, _)) = opens {
            fence = Some((mark, run));
            item = None;
            stored.push_str(line);
            continue;
        }
        let indent = &body[..body.len() - body.trim_start_matches([' ', '\t']).len()];
        let rest = &body[indent.len()..];
        let bullet = rest.strip_prefix("- ").or_else(|| rest.strip_prefix("* "));
        let numbered = structure.items.get(&(body_end - rest.len()));
        let sibling =
            numbered.is_some_and(|item| !item.first && !run_on_lists.contains(&item.list));
        let continued =
            item.filter(|_| bullet.is_none() && !image && !opens_block(rest) && !sibling);
        if let Some(run_on) = numbered.filter(|_| continued.is_some()) {
            run_on_lists.insert(run_on.list);
        }
        let listed = bullet.is_some() || ordered(rest).is_some();
        let marker = listed.then_some(if bullet.is_some() {
            ListKind::Bullet
        } else {
            ListKind::Ordered
        });
        let table_row = rest.starts_with('|') && rest.ends_with('|');
        // An unindented item of the list the last unindented line was one of continues it.
        let continues_list = marker.is_some() && indent.is_empty() && in_list == marker;
        // A list indented under an item of that list is nested in the item.
        let nested = marker.is_some() && !indent.is_empty() && in_list.is_some();
        // A list's items set apart by a blank line are stored together, as one tight list: the
        // blank line before an item continuing a list goes, and so does the one before a list
        // nested in a list item, of either kind.
        if marker.is_some()
            && continued.is_none()
            && (continues_list || nested)
            && stored.ends_with("\n\n")
        {
            stored.pop();
        }
        // A list, a heading or a table opening straight after a heading or a paragraph's line is
        // set apart from it — but for a list nested in a list item, which is not.
        if ((listed && !continues_list && !nested) || heading(rest) || table_row)
            && continued.is_none()
            && after_prose
            && !stored.ends_with("\n\n")
        {
            stored.push('\n');
        }
        if indent.is_empty() && continued.is_none() {
            in_list = marker;
        }
        after_prose = continued.is_none()
            && !listed
            && !image
            && delimiter_row(body).is_none()
            && !table_row
            && !rest.starts_with("<!--");
        if let Some(width) = continued {
            stored.push_str(indent);
            stored.push_str(&" ".repeat(width.saturating_sub(indent.len())));
        } else if let Some(row) = delimiter_row(body).filter(|_| !image) {
            item = None;
            stored.push_str(&row);
            stored.push_str(end);
            continue;
        } else {
            stored.push_str(indent);
        }
        let rest = match bullet {
            Some(text) => {
                stored.push_str("* ");
                item = Some(indent.len() + 2);
                text
            }
            None => {
                if continued.is_none() {
                    item = None;
                }
                rest
            }
        };
        if rest.starts_with("-->") {
            stored.push('\\');
        }
        // An ordered item's marker on a line that runs on from a list item is escaped, so it
        // stays the item's text rather than opening a list of its own.
        let rest = match (continued, ordered(rest)) {
            (Some(_), Some(digits)) => {
                stored.push_str(&rest[..digits]);
                stored.push('\\');
                &rest[digits..]
            }
            _ => rest,
        };
        stored.push_str(&inline(rest, body_end - rest.len(), &structure));
        stored.push_str(end);
    }
    if fence.is_none() {
        // The content ends at its last line holding anything: every line break and blank line
        // after it goes.
        loop {
            let last = stored.rfind('\n').map_or(0, |at| at + 1);
            if stored.ends_with('\n') {
                stored.pop();
                if stored.ends_with('\r') {
                    stored.pop();
                }
            } else if last > 0 && stored[last..].trim().is_empty() {
                stored.truncate(last);
            } else {
                break;
            }
        }
        // But for a table's last row, which Linear ends with its line break.
        if item.is_none() && ends_in_table_row(&stored) {
            stored.push('\n');
        }
    }
    stored
}

/// The entities Linear stores as the character each stands for, outside code: spike
/// `spike-expandable-blocks` recorded `&amp; &lt;tag&gt;` stored as `& <tag>`, in a paragraph and in
/// a collapsible section's summary alike.
const ENTITIES: [(&str, char); 3] = [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>')];

/// What a Markdown parser reads in the content that a line's own text does not say.
#[derive(Default)]
struct Structure {
    /// Each inline link and image written on one line, by where its `[` is.
    links: BTreeMap<usize, Link>,
    /// Each list item, by where its marker is.
    items: BTreeMap<usize, Item>,
}

/// An inline link or image, each position a byte offset from its `[`.
struct Link {
    /// Where the `]` ending its label is.
    label_end: usize,
    /// Just past its closing `)`.
    end: usize,
    /// Its destination and title, when it has a title.
    titled: Option<(String, String)>,
}

/// A list item's place in its list.
struct Item {
    /// Where its list opens.
    list: usize,
    /// Whether it is its list's first.
    first: bool,
}

impl Structure {
    fn of(content: &str) -> Self {
        let mut structure = Self::default();
        let mut lists: Vec<(usize, bool)> = Vec::new();
        // The links and images open, each by where its `[` is and where its label ends so far.
        let mut open: Vec<(usize, usize)> = Vec::new();
        let parser = Parser::new_ext(
            content,
            Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
        );
        for (event, range) in parser.into_offset_iter() {
            if let Event::End(TagEnd::Link | TagEnd::Image) = event {
                if let Some((at, label_end)) = open.pop()
                    && let Some(link) = structure.links.get_mut(&at)
                {
                    link.label_end = label_end - at;
                    // A label over several lines is left to the line's own reading.
                    if !content[label_end..].starts_with("](")
                        || content[at..range.end].contains('\n')
                    {
                        structure.links.remove(&at);
                    }
                }
                continue;
            }
            for (_, label_end) in &mut open {
                *label_end = range.end.max(*label_end);
            }
            match event {
                Event::Start(Tag::List(_)) => lists.push((range.start, true)),
                Event::End(TagEnd::List(_)) => {
                    lists.pop();
                }
                Event::Start(Tag::Item) => {
                    if let Some((list, first)) = lists.last_mut() {
                        let item = Item {
                            list: *list,
                            first: std::mem::take(first),
                        };
                        structure.items.insert(range.start, item);
                    }
                }
                Event::Start(
                    ref tag @ (Tag::Link {
                        link_type,
                        ref dest_url,
                        ref title,
                        ..
                    }
                    | Tag::Image {
                        link_type,
                        ref dest_url,
                        ref title,
                        ..
                    }),
                ) => {
                    let at = range.start + usize::from(matches!(tag, Tag::Image { .. }));
                    open.push((at, at + 1));
                    if link_type == LinkType::Inline {
                        let link = Link {
                            label_end: 1,
                            end: range.end - at,
                            titled: (!title.is_empty())
                                .then(|| (dest_url.to_string(), title.to_string())),
                        };
                        structure.links.insert(at, link);
                    }
                }
                _ => {}
            }
        }
        structure
    }

    /// The end in `text`, which opens at `text_at` of the content, of the link or image whose
    /// `[` is at `at` in it.
    fn link_end(&self, text: &str, text_at: usize, at: usize) -> Option<usize> {
        self.links
            .get(&(text_at + at))
            .map(|link| at + link.end)
            .or_else(|| link_end(text, at))
    }
}

/// The two kinds of list the loopback tells apart when it joins a list's items.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ListKind {
    /// Items opening `- ` or `* `.
    Bullet,
    /// Items opening with a number.
    Ordered,
}

/// Whether `text`, a line with its indentation taken off, is an ATX heading.
fn heading(text: &str) -> bool {
    let marks = text.chars().take_while(|c| *c == '#').count();
    (1..=6).contains(&marks) && (text[marks..].is_empty() || text[marks..].starts_with(' '))
}

/// `content` with Linear's editor shortcut for a collapsible section, `>>> <summary>` … `>>>`,
/// stored as its own `+++` form, outside fenced code — as spike `spike-expandable-blocks`
/// recorded it, nesting included: a bare `>>>` closes every section open, one `+++` line each set
/// apart by a blank line, and with none open opens one whose summary is empty; and a section the
/// content leaves open is closed after its last line.
fn arrow_sections(content: &str) -> String {
    let mut open = 0_usize;
    let mut stored = outside_fences(content, |lines, at| {
        if let Some(summary) = lines[at].strip_prefix(">>> ") {
            lines[at] = format!("+++ {summary}");
            open += 1;
        } else if lines[at] == ">>>" {
            lines[at] = if open == 0 {
                open = 1;
                "+++ ".to_owned()
            } else {
                vec!["+++"; std::mem::take(&mut open)].join("\n\n")
            };
        }
    });
    for _ in 0..open {
        stored.push_str("\n\n+++");
    }
    stored
}

/// Whether the last line of `text` is a table row: opening and closing with a pipe.
#[must_use]
pub fn ends_in_table_row(text: &str) -> bool {
    let last = text.rsplit('\n').next().unwrap_or_default().trim();
    last.len() > 1 && last.starts_with('|') && last.ends_with('|')
}

/// Whether `line`, its indentation taken off, holds one image and nothing else:
/// `![alt](target)`. `line` opens at `line_at` of the content `structure` was read from.
fn lone_image(line: &str, line_at: usize, structure: &Structure) -> bool {
    let text = line.trim();
    let text_at = line_at + line.len() - line.trim_start().len();
    text.starts_with("![") && structure.link_end(text, text_at, 1) == Some(text.len())
}

/// Whether `text`, a line with its indentation taken off, opens a block of its own that a list
/// item's text does not run on into — a heading, a quotation, an HTML block or an ordered list's
/// first item — so it is left where it is rather than indented under the item.
fn opens_block(text: &str) -> bool {
    text.starts_with(['#', '>', '<'])
        || text.starts_with("+ ")
        || text.starts_with("1. ")
        || text.starts_with("1) ")
}

/// The fence a line opens or closes with — its character, how many of it, and what follows —
/// or `None` when it is no fence line: at most three spaces, then three or more backticks or
/// tildes.
fn fence_mark(line: &str) -> Option<(char, usize, &str)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let mark = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = trimmed.len() - trimmed.trim_start_matches(mark).len();
    (run >= 3).then(|| (mark, run, &trimmed[run..]))
}

/// A table's delimiter row as Linear stores it — every cell `--`, its alignment colons kept,
/// one space either side of every pipe — or `None` when `line` is not one.
fn delimiter_row(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let inner = trimmed.strip_prefix('|')?.strip_suffix('|')?;
    let mut cells = Vec::new();
    for cell in inner.split('|') {
        let cell = cell.trim();
        let dashes = cell.trim_start_matches(':').trim_end_matches(':');
        if dashes.is_empty() || !dashes.chars().all(|c| c == '-') || cell.len() - dashes.len() > 2 {
            return None;
        }
        cells.push(format!(
            "{}--{}",
            if cell.starts_with(':') { ":" } else { "" },
            if cell.len() > 1 && cell.ends_with(':') {
                ":"
            } else {
                ""
            }
        ));
    }
    let indent = &line[..line.len() - line.trim_start().len()];
    Some(format!("{indent}| {} |", cells.join(" | ")))
}

/// One line's text outside a fence, its prose rewritten and its code spans and links kept: `text`
/// opens at `text_at` of the content `structure` was read from.
fn inline(text: &str, text_at: usize, structure: &Structure) -> String {
    let mut stored = String::with_capacity(text.len());
    let mut previous: Option<char> = None;
    let mut at = 0;
    while let Some(character) = text[at..].chars().next() {
        let taken = match character {
            '`' => {
                let run = text[at..].len() - text[at..].trim_start_matches('`').len();
                let end = code_span_end(text, at, run).unwrap_or(at + run);
                stored.push_str(&text[at..end]);
                end - at
            }
            '\\' => match text[at + 1..].chars().next() {
                Some('"') => {
                    stored.push('"');
                    2
                }
                Some(letter) if letter.is_ascii_alphabetic() => {
                    stored.push_str("\\\\");
                    stored.push(letter);
                    2
                }
                escaped => {
                    let escaped = escaped.map_or(0, char::len_utf8);
                    stored.push_str(&text[at..at + 1 + escaped]);
                    1 + escaped
                }
            },
            '!' if text[at + 1..].starts_with('[')
                && structure.link_end(text, text_at, at + 1).is_some() =>
            {
                let end = structure
                    .link_end(text, text_at, at + 1)
                    .expect("checked just now");
                stored.push_str(&text[at..end]);
                end - at
            }
            '[' => {
                if let Some(end) = structure.link_end(text, text_at, at) {
                    stored.push_str(&linked(
                        &text[at..end],
                        structure.links.get(&(text_at + at)),
                    ));
                    end - at
                } else {
                    stored.push_str("\\[");
                    1
                }
            }
            ']' => {
                stored.push_str("\\]");
                1
            }
            '&' => match ENTITIES
                .iter()
                .find(|(entity, _)| text[at..].starts_with(entity))
            {
                Some((entity, stands_for)) => {
                    stored.push(*stands_for);
                    entity.len()
                }
                None => {
                    stored.push('&');
                    1
                }
            },
            '~' => {
                stored.push_str("\\~");
                1
            }
            '_' => {
                if let Some(close) = emphasis_close(text, at, previous) {
                    stored.push('*');
                    stored.push_str(&text[at + 1..close]);
                    stored.push('*');
                    close + 1 - at
                } else {
                    stored.push('_');
                    1
                }
            }
            _ => match autolink(text, at, previous) {
                Some((token, target)) => {
                    match issue_identifier(token) {
                        Some(identifier) => {
                            stored.push_str(&format!("[{identifier}]({token})"));
                        }
                        None => stored.push_str(&format!("[{token}](<{target}>)")),
                    }
                    token.len()
                }
                None => {
                    stored.push(character);
                    character.len_utf8()
                }
            },
        };
        previous = text[..at + taken].chars().next_back();
        at += taken;
    }
    stored
}

/// The Markdown link `link`, read as `parsed` when a parser read it, as Linear stores it: its
/// destination in angle brackets and its title, if it has one, in double quotes — but for a link
/// to a Linear issue under its identifier, which it keeps as it stored it.
fn linked(link: &str, parsed: Option<&Link>) -> String {
    if let Some(Link {
        label_end,
        titled: Some((destination, title)),
        ..
    }) = parsed
    {
        return format!(
            "{}](<{}> \"{}\")",
            &link[..*label_end],
            escaped(destination, &['\\', '<', '>']),
            escaped(title, &['\\', '"'])
        );
    }
    let Some(label_end) = parsed
        .map(|parsed| parsed.label_end)
        .or_else(|| link.find("]("))
    else {
        return link.to_owned();
    };
    let text = &link[..label_end];
    let target = &link[label_end + 2..];
    let target = target.strip_suffix(')').unwrap_or(target);
    if target.starts_with('<') || issue_identifier(target) == Some(text.trim_start_matches('[')) {
        return link.to_owned();
    }
    format!("{text}](<{target}>)")
}

/// `text` with a backslash before each of `marks` in it.
fn escaped(text: &str, marks: &[char]) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if marks.contains(&character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// Where the code span opened by the `run` backticks at `at` ends — just past the next run of
/// exactly that many — or `None` when nothing on the line closes it.
fn code_span_end(text: &str, at: usize, run: usize) -> Option<usize> {
    let mut from = at + run;
    while let Some(found) = text[from..].find('`') {
        let start = from + found;
        let length = text[start..].len() - text[start..].trim_start_matches('`').len();
        if length == run {
            return Some(start + length);
        }
        from = start + length;
    }
    None
}

/// Where the Markdown link whose `[` is at `at` ends — `[text](target)`, the target bare or in
/// angle brackets — or `None` when no link starts there.
fn link_end(text: &str, at: usize) -> Option<usize> {
    // A link's text holds balanced brackets: Linear stores a title holding some as it is.
    let mut depth = 0_usize;
    let close = at
        + text[at..].find(|c: char| {
            depth = match c {
                '[' => depth + 1,
                ']' => depth - 1,
                _ => depth,
            };
            depth == 0
        })?;
    if text[at + 1..close].contains(['`', '\\']) {
        return None;
    }
    let target = close + 1;
    let rest = text[target..].strip_prefix('(')?;
    let length = if rest.starts_with('<') {
        rest.find(">)")? + 2
    } else {
        let end = rest.find(')')?;
        if rest[..end].contains(char::is_whitespace) {
            return None;
        }
        end + 1
    };
    Some(target + 1 + length)
}

/// Where the `_` closing a single-underscore emphasis opened at `at` is, or `None`: the opener
/// follows no letter, digit or underscore, the text between holds no underscore, backtick,
/// bracket, tilde, asterisk, backslash or angle bracket and neither begins nor ends with
/// whitespace, and the closer is followed by no letter, digit or underscore.
fn emphasis_close(text: &str, at: usize, previous: Option<char>) -> Option<usize> {
    if previous.is_some_and(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let inner_start = at + 1;
    let close = inner_start + text[inner_start..].find('_')?;
    let inner = &text[inner_start..close];
    let after = text[close + 1..].chars().next();
    let clean = !inner.is_empty()
        && !inner.contains(['`', '[', ']', '~', '*', '\\', '<', '>'])
        && inner.trim() == inner;
    (clean && !after.is_some_and(|c| c.is_alphanumeric() || c == '_')).then_some(close)
}

/// The token an autolink starting at `at` covers and the target Linear links it to, or `None`:
/// a URL opening `http://` or `https://`, or a domain-like token whose last label is one of
/// [`AUTOLINKED_TOP_LEVEL_DOMAINS`], each starting at the start of the text or after a character
/// that cannot continue a word, a path, an address or an escape — not after a letter, a digit or
/// one of `@ / . - _ : \ # = + %` — and ending before whitespace, with any trailing punctuation
/// left outside it.
fn autolink(text: &str, at: usize, previous: Option<char>) -> Option<(&str, String)> {
    if previous.is_some_and(|c| {
        c.is_alphanumeric()
            || matches!(
                c,
                '@' | '/' | '.' | '-' | '_' | ':' | '\\' | '#' | '=' | '+' | '%'
            )
    }) {
        return None;
    }
    let rest = &text[at..];
    let stops = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '`' | '[' | ']');
    let trailing: &[char] = &['.', ',', ':', ';', '!', '?', '\'', '"', ')', '*', '_', '~'];
    if rest.starts_with("http://") || rest.starts_with("https://") {
        let scheme = rest.find("://").expect("checked just now") + 3;
        let end = rest.find(stops).unwrap_or(rest.len());
        let token = rest[..end].trim_end_matches(trailing);
        return (token.len() > scheme).then(|| (token, percent_encoded(token)));
    }
    let host_end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '.'))
        .unwrap_or(rest.len());
    let host = rest[..host_end].trim_end_matches(['.', '-']);
    let labels: Vec<&str> = host.split('.').collect();
    let top = labels.last()?.to_ascii_lowercase();
    // A file name with a fragment, which reads as a domain under Moldova's.
    if top == "md" && labels.len() >= 2 && rest[host.len()..].starts_with('#') {
        let end = rest.find(stops).unwrap_or(rest.len());
        let token = rest[..end].trim_end_matches(trailing);
        return Some((token, format!("http://{token}")));
    }
    if labels.len() < 2
        || labels.iter().any(|label| label.is_empty())
        || !AUTOLINKED_TOP_LEVEL_DOMAINS.contains(&top.as_str())
    {
        return None;
    }
    let after_host = rest[host.len()..].chars().next();
    let token = if host.len() == host_end && after_host == Some('/') {
        let end = rest.find(stops).unwrap_or(rest.len());
        rest[..end].trim_end_matches(trailing)
    } else {
        if after_host.is_some_and(|c| c == '@' || c == '_') {
            return None;
        }
        host
    };
    Some((token, format!("http://{token}")))
}

/// `token` with each non-ASCII byte percent-encoded, as Linear writes the destination of an address
/// it autolinks under itself.
fn percent_encoded(token: &str) -> String {
    let mut encoded = String::with_capacity(token.len());
    for c in token.chars() {
        if c.is_ascii() {
            encoded.push(c);
        } else {
            let mut bytes = [0; 4];
            for byte in c.encode_utf8(&mut bytes).bytes() {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    encoded
}

// llmlint: ignore[contracts_have_one_source_or_a_drift_gate] This model of Linear states Linear's address independently of the engine on purpose: reusing `section_links`'s reading would let the two never disagree. The journeys through the binary drive one against the other, and it was observed of `TES2` on 2026-11-07.
/// The identifier a bare Linear issue URL names, a fragment after it or not: `TES2-1766` of
/// `https://linear.app/<workspace>/issue/TES2-1766`.
fn issue_identifier(url: &str) -> Option<&str> {
    let (_, identifier) = url
        .strip_prefix("https://linear.app/")?
        .split_once("/issue/")?;
    identifier.split(['/', '#']).next()
}

/// Where an ordered list item's number ends in `text`, a line with its indentation taken off —
/// one to nine digits, then `.` and a space — or `None` when it opens no such item.
fn ordered(text: &str) -> Option<usize> {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    ((1..=9).contains(&digits) && text[digits..].starts_with(". ")).then_some(digits)
}

/// Each line of `content` outside a fence, `f` applied to it with the line after it, and the
/// fences themselves kept byte for byte.
fn outside_fences(content: &str, mut f: impl FnMut(&mut Vec<String>, usize)) -> String {
    let mut lines: Vec<String> = content.split('\n').map(str::to_owned).collect();
    let mut fence: Option<(char, usize)> = None;
    let mut at = 0;
    while at < lines.len() {
        let mark =
            fence_mark(&lines[at]).map(|(mark, run, rest)| (mark, run, rest.trim().is_empty()));
        match (fence, mark) {
            (Some((open, length)), Some((closing, run, true)))
                if closing == open && run >= length =>
            {
                fence = None;
            }
            (Some(_), _) => {}
            (None, Some((mark, run, _))) => fence = Some((mark, run)),
            (None, None) => f(&mut lines, at),
        }
        at += 1;
    }
    lines.join("\n")
}

/// The byte ranges of `line`'s inline code spans, each opened and closed on it.
fn code_spans(line: &str) -> Vec<std::ops::Range<usize>> {
    let mut spans = Vec::new();
    let mut at = 0;
    while let Some(found) = line[at..].find('`') {
        let start = at + found;
        let run = line[start..].len() - line[start..].trim_start_matches('`').len();
        match code_span_end(line, start, run) {
            Some(end) => {
                spans.push(start..end);
                at = end;
            }
            None => at = start + run,
        }
    }
    spans
}

/// Whether `line` opens a code span it does not close: a backtick run nothing after it on the
/// line closes — the run's length, or `None`.
fn unclosed_span(line: &str) -> Option<usize> {
    let spans = code_spans(line);
    let mut at = 0;
    while let Some(found) = line[at..].find('`') {
        let start = at + found;
        let run = line[start..].len() - line[start..].trim_start_matches('`').len();
        if let Some(span) = spans.iter().find(|span| span.start == start) {
            at = span.end;
            continue;
        }
        return Some(run);
    }
    None
}

/// `content` with each inline code span wrapped across two lines joined onto the first, as
/// Linear stores a span it reads as one: the line break becomes a space.
fn code_spans_joined(content: &str) -> String {
    outside_fences(content, |lines, at| {
        while at + 1 < lines.len() {
            let Some(run) = unclosed_span(&lines[at]) else {
                return;
            };
            let next = lines[at + 1].trim_start().to_owned();
            let closes = next.contains(&"`".repeat(run));
            if next.is_empty() || fence_mark(&next).is_some() || !closes {
                return;
            }
            lines[at].push(' ');
            lines[at].push_str(&next);
            lines.remove(at + 1);
        }
    })
}

/// `content` with each closed `~~~` fence stored as a backtick fence, its info string and its
/// code kept: the fence is one backtick longer than any run of backticks opening a line inside it, and
/// three at least.
fn tilde_fences(content: &str) -> String {
    let mut lines: Vec<String> = content.split('\n').map(str::to_owned).collect();
    let mut at = 0;
    while at < lines.len() {
        let Some((mark, run, _)) = fence_mark(&lines[at]) else {
            at += 1;
            continue;
        };
        let close = (at + 1..lines.len()).find(|&next| {
            fence_mark(&lines[next]).is_some_and(|(closing, length, rest)| {
                closing == mark && length >= run && rest.trim().is_empty()
            })
        });
        // A fence the content leaves open is kept as written: only a closed one was observed.
        if mark == '~'
            && let Some(close) = close
        {
            let inner = &lines[at + 1..close];
            let longest = inner
                .iter()
                .map(|line| {
                    let text = line.trim_start();
                    text.len() - text.trim_start_matches('`').len()
                })
                .max()
                .unwrap_or(0);
            let fence = "`".repeat((longest + 1).max(3));
            for line in [at, close] {
                let indent = lines[line].len() - lines[line].trim_start_matches(' ').len();
                let rest = lines[line][indent..].trim_start_matches('~').to_owned();
                lines[line] = format!("{}{fence}{rest}", &lines[line][..indent]);
            }
        }
        at = close.map_or(lines.len(), |close| close + 1);
    }
    lines.join("\n")
}

/// `content` with each italic span holding an inline code span split around it, outside fences:
/// `*run `x` now*` and `_run `x` now_` stored as `*run* `x` *now*`, each stretch of text italic
/// on its own and the code span, which Linear's editor styles no further, between them.
fn italic_code_split(content: &str) -> String {
    outside_fences(content, |lines, at| {
        let mut line = std::mem::take(&mut lines[at]);
        let mut from = 0;
        while let Some((open, close)) = italic_around_code(&line, from) {
            let inner = line[open + 1..close].to_owned();
            let spans = code_spans(&inner);
            let mut split = String::new();
            let mut text_from = 0;
            let stretch = |text: &str, split: &mut String| {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    split.push_str(text);
                    return;
                }
                let lead = &text[..text.len() - text.trim_start().len()];
                let trail = &text[text.trim_end().len()..];
                split.push_str(&format!("{lead}*{trimmed}*{trail}"));
            };
            for span in &spans {
                stretch(&inner[text_from..span.start], &mut split);
                split.push_str(&inner[span.clone()]);
                text_from = span.end;
            }
            stretch(&inner[text_from..], &mut split);
            line.replace_range(open..=close, &split);
            from = open + split.len();
        }
        lines[at] = line;
    })
}

/// The `*` or `_` opening an italic span at or after `from` on `line` that holds an inline code
/// span, and the one closing it — a single delimiter each, outside code spans, the opener
/// followed and the closer preceded by something other than whitespace.
fn italic_around_code(line: &str, from: usize) -> Option<(usize, usize)> {
    let spans = code_spans(line);
    let in_span = |at: usize| spans.iter().any(|span| span.contains(&at));
    let single = |at: usize, mark: u8| {
        let bytes = line.as_bytes();
        bytes[at] == mark && (at == 0 || bytes[at - 1] != mark) && bytes.get(at + 1) != Some(&mark)
    };
    let bytes = line.as_bytes();
    for open in from..bytes.len() {
        let mark = bytes[open];
        if !matches!(mark, b'*' | b'_') || in_span(open) || !single(open, mark) {
            continue;
        }
        let before = line[..open].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric()) {
            continue;
        }
        if line[open + 1..]
            .chars()
            .next()
            .is_none_or(char::is_whitespace)
        {
            continue;
        }
        let close = (open + 1..bytes.len()).find(|&close| {
            !in_span(close) && single(close, mark) && !line[..close].ends_with(char::is_whitespace)
        })?;
        if spans
            .iter()
            .any(|span| span.start > open && span.end <= close)
        {
            return Some((open, close));
        }
    }
    None
}

/// How many `**` runs `line` holds outside its code spans.
fn bold_runs(line: &str) -> usize {
    let spans = code_spans(line);
    let mut count = 0;
    let mut at = 0;
    while let Some(found) = line[at..].find("**") {
        let start = at + found;
        if !spans.iter().any(|span| span.contains(&start)) {
            count += 1;
        }
        at = start + 2;
    }
    count
}

/// `content` with each `**bold**` run that spans a line break closed at the end of its first
/// line and opened again at the start of the next, one run per line, as Linear stores it.
fn bold_split(content: &str) -> String {
    outside_fences(content, |lines, at| {
        if at + 1 >= lines.len() || bold_runs(&lines[at]).is_multiple_of(2) {
            return;
        }
        let next = &lines[at + 1];
        if next.trim().is_empty() || bold_runs(next).is_multiple_of(2) {
            return;
        }
        let indent = next.len() - next.trim_start().len();
        let reopened = format!("{}**{}", &next[..indent], &next[indent..]);
        lines[at].push_str("**");
        lines[at + 1] = reopened;
    })
}

/// `content` with each indented code block — lines indented four spaces or more after a blank
/// line, below a line that is no list item's — turned into a fenced block of the same lines,
/// unindented, as Linear stores one.
fn indented_code_fenced(content: &str) -> String {
    let indented = |line: &str| line.starts_with("    ") && !line.trim().is_empty();
    let mut lines: Vec<String> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    let mut source = content.split('\n').peekable();
    // The last line holding anything, which says whether an indented line is code or a list
    // item's own continuation.
    let mut last_text: Option<String> = None;
    while let Some(line) = source.next() {
        if let Some((open, length)) = fence {
            if fence_mark(line).is_some_and(|(mark, run, rest)| {
                mark == open && run >= length && rest.trim().is_empty()
            }) {
                fence = None;
            }
            lines.push(line.to_owned());
            continue;
        }
        if let Some((mark, run, _)) = fence_mark(line) {
            fence = Some((mark, run));
            lines.push(line.to_owned());
            last_text = Some(line.to_owned());
            continue;
        }
        let after_blank = lines.last().is_none_or(|before| before.trim().is_empty());
        let under_item = last_text.as_deref().is_some_and(|text| {
            let rest = text.trim_start();
            text.starts_with(' ')
                || rest.starts_with("- ")
                || rest.starts_with("* ")
                || ordered(rest).is_some()
        });
        if indented(line) && after_blank && !under_item {
            lines.push("```".to_owned());
            lines.push(line[4..].to_owned());
            while let Some(next) = source.peek() {
                if indented(next) {
                    lines.push(next[4..].to_owned());
                    source.next();
                } else {
                    break;
                }
            }
            lines.push("```".to_owned());
            last_text = Some("```".to_owned());
            continue;
        }
        if !line.trim().is_empty() {
            last_text = Some(line.to_owned());
        }
        lines.push(line.to_owned());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::stored;

    /// Each rewrite, as the spike's own probe of it was stored: the line the spike report names
    /// as where the two first part, here as the loopback stores it.
    #[test]
    fn each_measured_rewrite_is_stored_and_storing_it_again_changes_nothing() {
        for (sent, wanted) in [
            (
                "| A | B |\n| --- | --- |\n| one | two |",
                "| A | B |\n| -- | -- |\n| one | two |\n",
            ),
            (
                "- first\n  - nested\n- third",
                "* first\n  * nested\n* third",
            ),
            (
                "Before.\n\n    one\n    two\n\nAfter.",
                "Before.\n\n```\none\ntwo\n```\n\nAfter.",
            ),
            (
                "See `a.rs` and a `span that\nwraps across` in prose.",
                "See `a.rs` and a `span that wraps across` in prose.",
            ),
            (
                "This has **bold that spans\na line break** in it.",
                "This has **bold that spans**\n**a line break** in it.",
            ),
            (
                "- a list item whose text wraps onto\n3. a lazy line\n- next",
                "* a list item whose text wraps onto\n  3\\. a lazy line\n* next",
            ),
            (
                "## A heading\n- first\n- second",
                "## A heading\n\n* first\n* second",
            ),
            ("A paragraph line.\n- first", "A paragraph line.\n\n* first"),
            (
                "![a](https://uploads.linear.app/a)\n![b](https://uploads.linear.app/b)",
                "![a](https://uploads.linear.app/a)\n\n![b](https://uploads.linear.app/b)",
            ),
            ("# Top\n\nText.", "# Top\n\nText."),
            ("1. one\n2. two\n3. three", "1. one\n2. two\n3. three"),
            (
                "| https://linear.app/w/issue/TES2-1 |\n",
                "| [TES2-1](https://linear.app/w/issue/TES2-1) |\n",
            ),
            (
                "| https://linear.app/w/issue/TES2-1#heading-a-12345678 |\n",
                "| [TES2-1](https://linear.app/w/issue/TES2-1#heading-a-12345678) |\n",
            ),
            (
                "[Design [v2]](<https://linear.app/w/document/d-1>)",
                "[Design [v2]](<https://linear.app/w/document/d-1>)",
            ),
            (
                "| https://linear.app/w/issue/TES2-1/its-title |\n",
                "| [TES2-1](https://linear.app/w/issue/TES2-1/its-title) |\n",
            ),
            (
                "See https://linear.app/w/document/日本語-c58f now.",
                "See [https://linear.app/w/document/日本語-c58f](<https://linear.app/w/document/%E6%97%A5%E6%9C%AC%E8%AA%9E-c58f>) now.",
            ),
            (
                "| second-task.md#budget | second-task.md |\n",
                "| [second-task.md#budget](<http://second-task.md#budget>) | second-task.md |\n",
            ),
            (
                "See [the first](https://linear.app/w/issue/TES2-1#heading-a-12345678).",
                "See [the first](<https://linear.app/w/issue/TES2-1#heading-a-12345678>).",
            ),
            (
                "```rust\n- [x] _y_ ~\n    kept\n```",
                "```rust\n- [x] _y_ ~\n    kept\n```",
            ),
            // A table ending the content and the metadata slot two blank lines after its row's
            // line break: one blank line between them, as the spike measured.
            (
                "| a |\n| -- |\n\n\n<!-- onetaskgraph.metadata `{}` -->",
                "| a |\n| -- |\n\n<!-- onetaskgraph.metadata `{}` -->",
            ),
            // And the collapsed block the source writes now, the same way.
            (
                "| a |\n| -- |\n\n\n+++ onetaskgraph metadata\n\n`{}`\n\n+++",
                "| a |\n| -- |\n\n+++ onetaskgraph metadata\n\n`{}`\n\n+++",
            ),
            // The two measured of plan content beyond the spike's samples, and the measured
            // rewrites the spike's samples held only in a paragraph, in a wrapped list item.
            (
                "~~~rust\nfn a() {}\n~~~\n\nAfter.",
                "```rust\nfn a() {}\n```\n\nAfter.",
            ),
            ("~~~\n```\nnested\n```\n~~~", "````\n```\nnested\n```\n````"),
            (
                "Before.\n\n~~~text\nlet x = 1;",
                "Before.\n\n~~~text\nlet x = 1;",
            ),
            (
                "Run *the `copy` verb* first, _then `check` it_.",
                "Run *the* `copy` *verb* first, *then* `check` *it*.",
            ),
            (
                "- an item whose **bold text\n  wraps onto** the next line",
                "* an item whose **bold text**\n  **wraps onto** the next line",
            ),
            (
                "<!-- a [bracket] in a comment -->",
                "<!-- a \\[bracket\\] in a comment -->",
            ),
            // Structure a line's own text does not show: a title, a label holding code or an escape,
            // and an ordered item after a nested bullet — but for one of a list whose first item
            // already ran on from the item before it.
            (
                "See [the notes](https://example.com/n 'Its \"own\" title').",
                "See [the notes](<https://example.com/n> \"Its \\\"own\\\" title\").",
            ),
            (
                "![a](https://example.com/a.png \"A\")\n[`b` \\[c\\]](d.md)",
                "![a](https://example.com/a.png \"A\")\n\n[`b` \\[c\\]](<d.md>)",
            ),
            (
                "- a\n  1. one\n     - nested\n  2. two\n- b",
                "* a\n  1. one\n     * nested\n  2. two\n* b",
            ),
            (
                "- wraps onto\n3. lazy\n4. lazier",
                "* wraps onto\n  3\\. lazy\n  4\\. lazier",
            ),
            // A `Fields` section's `- ` bullets stored as `* `, which is why the source writes `* `.
            (
                "+++ Fields\n\n- **Owner**: `nick`\n\n+++",
                "+++ Fields\n\n* **Owner**: `nick`\n\n+++",
            ),
        ] {
            assert_eq!(stored(sent), wanted, "{sent:?}");
            assert_eq!(stored(wanted), wanted, "storing {wanted:?} again");
        }
    }

    #[test]
    fn a_slot_a_fence_and_a_code_span_are_kept_byte_for_byte() {
        for kept in [
            "<!-- onetaskgraph.metadata `{\"k\":\"[x] ~ _y_ ** \\u0060\"}` -->",
            "+++ onetaskgraph metadata\n\n`{\"k\":\"[x] ~ _y_ ** example.com \\u0060\"}`\n\n+++",
            "+++ Fields\n\n* **Owner**: `nick`\n* **Bar**: `design-approval`\n\n+++\n\n\
             +++ onetaskgraph metadata\n\n`onetaskgraph.fields`\n\n`{\"k\":1}`\n\n+++",
            "`- [x] _y_ example.com ~ **`",
            "```\n- a **b\n    c\n```",
        ] {
            assert_eq!(stored(kept), kept, "{kept:?}");
        }
    }
}
