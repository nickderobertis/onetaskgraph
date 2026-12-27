//! The canonical form of a Markdown body that a version-2 attestation digest is taken over:
//! what the body *says*, with how it happens to be spelled left out.
//!
//! [`canonical_markdown`] is the one definition. The parent module's documentation states what
//! it keeps and what it erases; this module states how. It is frozen once released: a change
//! that moves the form of any body is a new digest version, never an edit of this one, and the
//! golden digests of the corpus beside the attestation tests turn red on any such change — the
//! parser's own included.
//!
//! # The form
//!
//! The body is parsed by `pulldown-cmark` with tables, strikethrough and task lists on — the
//! options the copy's own equivalence parses with — and its events are written as a JSON array
//! of tokens, each itself an array whose first member names it:
//!
//! - blocks: `["p"]`, `["h", <level>]`, `["quote"]`, `["list", null | <start>]`, `["item"]`,
//!   `["table", [<alignment>…]]`, `["head"]`, `["row"]`, `["cell"]`, each closed by the same
//!   name after a `/` (`["/p"]`); `["rule"]`; `["code-block", <info>, <code>]`; and
//!   `["html", <html>]`;
//! - inline: `["text", <styles>, <text>]`, `["space"]`, `["code", <code>]`,
//!   `["link", <destination>, <title>]` … `["/link"]`, `["image", <destination>, <title>]` …
//!   `["/image"]`, `["html-inline", <html>]`, `["break"]` and `["task", <checked>]`.
//!
//! A list item's text is a paragraph whether its list is tight or loose. Text is one run per
//! stretch of characters under the same styles — `emphasis`, `strong` and `strikethrough`,
//! joined by `+` in that order, `""` for none — with each run of whitespace one space and
//! whitespace itself unstyled, so a span closed and reopened around a space, a line break or an
//! inline code span reads as the span unsplit. An inline code span carries no style: a tracker
//! whose editor cannot style code drops it, and what it says is its bytes. HTML is compared with
//! each backslash escape of an ASCII punctuation character undone, and an HTML block without the
//! line breaks that end it. A link with no title whose label is its own `http(s)` destination —
//! but for the scheme a bare domain is linked under, and the percent-encoding of its non-ASCII
//! characters — is that label's text, as the bare address and its autolink are. A paragraph
//! holding nothing but two or more images is one paragraph per image.

use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use serde_json::{Value, json};

/// `body`'s canonical form: see the module documentation.
#[must_use]
pub fn canonical_markdown(body: &str) -> Value {
    canonical_markdown_relabelled(body, &|_, _| false)
}

/// `body`'s canonical form with each untitled link whose destination and plain label
/// `relabelled` holds of read as its destination's bare text, as [`canonical_markdown`] reads a
/// self-labelled link: for a body as a tracker stored it, which links some bare addresses it was
/// written under a label of its own. No digest is taken over this form; a copy compares with it.
#[must_use]
pub fn canonical_markdown_relabelled(body: &str, relabelled: &dyn Fn(&str, &str) -> bool) -> Value {
    let events: Vec<Event<'_>> = parser(body).collect();
    let mut writer = Writer {
        relabelled: Some(relabelled),
        ..Writer::default()
    };
    let mut at = 0;
    while at < events.len() {
        at = writer.event(&events, at);
    }
    writer.close_implicit();
    Value::Array(writer.tokens)
}

/// `body` as the form reads it.
fn parser(body: &str) -> Parser<'_> {
    Parser::new_ext(
        body,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
    )
}

/// One Markdown link with a title, displayed as the inline link it reads as —
/// `[text](destination "title")` — however the body spells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitledLink {
    text: String,
    destination: String,
    /// Never empty: only [`titled_links`] builds one, from a link that has a title.
    title: String,
}

impl TitledLink {
    /// What the link says, without its inline styling.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Where it points.
    #[must_use]
    pub fn destination(&self) -> &str {
        &self.destination
    }

    /// Its title, which is never empty.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }
}

impl std::fmt::Display for TitledLink {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "[{}]({} \"{}\")",
            self.text, self.destination, self.title
        )
    }
}

/// Every link of `body` with a title, in order, as [`canonical_markdown`] reads its links: a
/// reference-style link takes its definition's title, and nothing inside code is a link. An
/// image's own title is not one.
#[must_use]
pub fn titled_links(body: &str) -> Vec<TitledLink> {
    let mut links = Vec::new();
    let mut open: Option<TitledLink> = None;
    for event in parser(body) {
        match event {
            Event::Start(Tag::Link {
                dest_url, title, ..
            }) if !title.is_empty() => {
                open = Some(TitledLink {
                    text: String::new(),
                    destination: dest_url.into_string(),
                    title: title.into_string(),
                });
            }
            Event::End(TagEnd::Link) => links.extend(open.take()),
            Event::Text(text) | Event::Code(text) => {
                if let Some(link) = &mut open {
                    link.text.push_str(&text);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(link) = &mut open {
                    link.text.push(' ');
                }
            }
            _ => {}
        }
    }
    links
}

/// The inline styles in force, each counted so a span nested in one of its own kind closes
/// only itself.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Style {
    emphasis: u32,
    strong: u32,
    struck: u32,
}

impl Style {
    fn spelled(self) -> String {
        [
            (self.emphasis, "emphasis"),
            (self.strong, "strong"),
            (self.struck, "strikethrough"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(_, name)| name)
        .collect::<Vec<_>>()
        .join("+")
    }
}

/// One piece of a block's inline content, before its runs are joined.
enum Inline {
    Char(char, Style),
    Space,
    Code(String),
    Mark(Value),
}

/// A block the parser has open, as far as the form tells them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Block {
    Item,
    Other,
}

/// Whether an untitled link, by its destination and plain label, reads as its destination.
type Relabelled<'a> = dyn Fn(&str, &str) -> bool + 'a;

#[derive(Default)]
struct Writer<'a> {
    /// Which links, by destination and label, read as their destination's bare text.
    relabelled: Option<&'a Relabelled<'a>>,
    tokens: Vec<Value>,
    inline: Vec<Inline>,
    style: Style,
    blocks: Vec<Block>,
    /// Whether a list item's text is open as a paragraph its tight list did not write.
    implicit: bool,
    /// The code block open: its info string and the code read so far.
    code: Option<(String, String)>,
    /// The HTML block open: its HTML read so far.
    html: Option<String>,
}

impl Writer<'_> {
    /// Take the event at `at`, answering where the next one to take is.
    fn event(&mut self, events: &[Event<'_>], at: usize) -> usize {
        let event = &events[at];
        if let Some((_, code)) = &mut self.code {
            match event {
                Event::Text(text) => {
                    code.push_str(text);
                    return at + 1;
                }
                Event::End(TagEnd::CodeBlock) => {
                    let (info, code) = self.code.take().expect("checked just now");
                    self.tokens.push(json!(["code-block", info, code]));
                    self.blocks.pop();
                    return at + 1;
                }
                _ => {}
            }
        }
        if let Some(html) = &mut self.html {
            match event {
                Event::Html(text) | Event::Text(text) => {
                    html.push_str(text);
                    return at + 1;
                }
                Event::End(TagEnd::HtmlBlock) => {
                    let html = self.html.take().expect("checked just now");
                    self.tokens.push(json!([
                        "html",
                        unescaped(html.trim_end_matches(['\n', '\r']))
                    ]));
                    self.blocks.pop();
                    return at + 1;
                }
                _ => {}
            }
        }
        match event {
            Event::Start(tag) => return self.start(events, at, tag),
            Event::End(tag) => self.end(*tag),
            Event::Text(text) => {
                self.open_implicit();
                for character in text.chars() {
                    self.inline.push(if character.is_whitespace() {
                        Inline::Space
                    } else {
                        Inline::Char(character, self.style)
                    });
                }
            }
            Event::Code(code) => {
                self.open_implicit();
                self.inline.push(Inline::Code(code.to_string()));
            }
            Event::SoftBreak => {
                self.open_implicit();
                self.inline.push(Inline::Space);
            }
            Event::HardBreak => self.mark(json!(["break"])),
            Event::InlineHtml(html) | Event::Html(html) => {
                self.mark(json!(["html-inline", unescaped(html)]));
            }
            Event::TaskListMarker(checked) => self.mark(json!(["task", checked])),
            Event::Rule => {
                self.block_boundary();
                self.tokens.push(json!(["rule"]));
            }
            // None of these is parsed under the options the form is taken with; each is kept
            // as what it says should a later parser produce one.
            Event::FootnoteReference(text) => self.mark(json!(["footnote", text.as_ref()])),
            Event::InlineMath(text) => self.mark(json!(["math", text.as_ref()])),
            Event::DisplayMath(text) => self.mark(json!(["display-math", text.as_ref()])),
        }
        at + 1
    }

    fn start(&mut self, events: &[Event<'_>], at: usize, tag: &Tag<'_>) -> usize {
        match tag {
            Tag::Emphasis => {
                self.open_implicit();
                self.style.emphasis += 1;
            }
            Tag::Strong => {
                self.open_implicit();
                self.style.strong += 1;
            }
            Tag::Strikethrough => {
                self.open_implicit();
                self.style.struck += 1;
            }
            Tag::Superscript | Tag::Subscript => self.mark(json!(["script"])),
            Tag::Link {
                dest_url, title, ..
            } => {
                if title.is_empty()
                    && let Some((label, after)) = plain_label(events, at + 1)
                {
                    let text = if self_labelled(&label, dest_url) {
                        Some(label.as_str())
                    } else if self
                        .relabelled
                        .is_some_and(|relabelled| relabelled(dest_url, &label))
                    {
                        Some(dest_url.as_ref())
                    } else {
                        None
                    };
                    if let Some(text) = text {
                        self.open_implicit();
                        for character in text.chars() {
                            self.inline.push(Inline::Char(character, self.style));
                        }
                        return after;
                    }
                }
                self.mark(json!(["link", dest_url.as_ref(), title.as_ref()]));
            }
            Tag::Image {
                dest_url, title, ..
            } => self.mark(json!(["image", dest_url.as_ref(), title.as_ref()])),
            Tag::CodeBlock(kind) => {
                self.block_boundary();
                self.blocks.push(Block::Other);
                let info = match kind {
                    CodeBlockKind::Indented => String::new(),
                    CodeBlockKind::Fenced(info) => info.to_string(),
                };
                self.code = Some((info, String::new()));
            }
            Tag::HtmlBlock => {
                self.block_boundary();
                self.blocks.push(Block::Other);
                self.html = Some(String::new());
            }
            block => {
                self.block_boundary();
                let (token, kind) = match block {
                    Tag::Paragraph => (json!(["p"]), Block::Other),
                    Tag::Heading { level, .. } => (json!(["h", heading(*level)]), Block::Other),
                    Tag::BlockQuote(_) => (json!(["quote"]), Block::Other),
                    Tag::List(start) => (json!(["list", start]), Block::Other),
                    Tag::Item => (json!(["item"]), Block::Item),
                    Tag::Table(alignments) => (
                        json!([
                            "table",
                            alignments.iter().map(alignment).collect::<Vec<_>>()
                        ]),
                        Block::Other,
                    ),
                    Tag::TableHead => (json!(["head"]), Block::Other),
                    Tag::TableRow => (json!(["row"]), Block::Other),
                    Tag::TableCell => (json!(["cell"]), Block::Other),
                    _ => (json!(["block"]), Block::Other),
                };
                self.blocks.push(kind);
                self.tokens.push(token);
            }
        }
        at + 1
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Emphasis => self.style.emphasis = self.style.emphasis.saturating_sub(1),
            TagEnd::Strong => self.style.strong = self.style.strong.saturating_sub(1),
            TagEnd::Strikethrough => self.style.struck = self.style.struck.saturating_sub(1),
            TagEnd::Superscript | TagEnd::Subscript => self.mark(json!(["/script"])),
            TagEnd::Link => self.mark(json!(["/link"])),
            TagEnd::Image => self.mark(json!(["/image"])),
            block => {
                if block == TagEnd::Paragraph {
                    self.split_images();
                }
                self.block_boundary();
                self.blocks.pop();
                let name = match block {
                    TagEnd::Paragraph => "/p",
                    TagEnd::Heading(_) => "/h",
                    TagEnd::BlockQuote(_) => "/quote",
                    TagEnd::List(_) => "/list",
                    TagEnd::Item => "/item",
                    TagEnd::Table => "/table",
                    TagEnd::TableHead => "/head",
                    TagEnd::TableRow => "/row",
                    TagEnd::TableCell => "/cell",
                    _ => "/block",
                };
                self.tokens.push(json!([name]));
            }
        }
    }

    /// An inline token that is not text.
    fn mark(&mut self, token: Value) {
        self.open_implicit();
        self.inline.push(Inline::Mark(token));
    }

    /// Open a list item's text as a paragraph, when the item's list is tight and wrote none.
    fn open_implicit(&mut self) {
        if !self.implicit && self.blocks.last() == Some(&Block::Item) {
            self.tokens.push(json!(["p"]));
            self.implicit = true;
        }
    }

    fn close_implicit(&mut self) {
        if self.implicit {
            self.split_images();
        }
        self.flush();
        if self.implicit {
            self.tokens.push(json!(["/p"]));
            self.implicit = false;
        }
    }

    /// A block opens or closes: the inline content before it is written.
    fn block_boundary(&mut self) {
        self.close_implicit();
    }

    /// A paragraph holding nothing but two or more images, whitespace between them, is one
    /// paragraph per image: a tracker holding an image as a block of its own sets each apart.
    /// Every image but the last is written, each closing its paragraph and the next opening one.
    fn split_images(&mut self) {
        let mut depth = 0_usize;
        let mut images = Vec::new();
        for (at, piece) in self.inline.iter().enumerate() {
            match piece {
                Inline::Mark(token) if token[0] == "image" => {
                    if depth == 0 {
                        images.push(at);
                    }
                    depth += 1;
                }
                Inline::Mark(token) if token[0] == "/image" => depth = depth.saturating_sub(1),
                Inline::Space => {}
                _ if depth > 0 => {}
                _ => return,
            }
        }
        if images.len() < 2 {
            return;
        }
        let mut groups: Vec<Vec<Inline>> = Vec::new();
        for (at, piece) in std::mem::take(&mut self.inline).into_iter().enumerate() {
            if images.contains(&at) {
                groups.push(Vec::new());
            }
            // Whitespace before the first image is none of them.
            if let Some(group) = groups.last_mut() {
                group.push(piece);
            }
        }
        let last = groups.pop().unwrap_or_default();
        for group in groups {
            self.inline = group;
            self.flush();
            self.tokens.push(json!(["/p"]));
            self.tokens.push(json!(["p"]));
        }
        self.inline = last;
    }

    /// Write the inline content read so far as its runs.
    fn flush(&mut self) {
        let mut started = false;
        let mut space = false;
        let mut run: Option<(Style, String)> = None;
        let close = |run: &mut Option<(Style, String)>, tokens: &mut Vec<Value>| {
            if let Some((style, text)) = run.take() {
                tokens.push(json!(["text", style.spelled(), text]));
            }
        };
        for piece in std::mem::take(&mut self.inline) {
            match piece {
                Inline::Space => space = started,
                Inline::Char(character, style) => {
                    match &mut run {
                        Some((held, text)) if *held == style => {
                            if space {
                                text.push(' ');
                            }
                            text.push(character);
                        }
                        _ => {
                            close(&mut run, &mut self.tokens);
                            if space {
                                self.tokens.push(json!(["space"]));
                            }
                            run = Some((style, character.to_string()));
                        }
                    }
                    (space, started) = (false, true);
                }
                Inline::Code(code) => {
                    close(&mut run, &mut self.tokens);
                    if space {
                        self.tokens.push(json!(["space"]));
                    }
                    self.tokens.push(json!(["code", code]));
                    (space, started) = (false, true);
                }
                Inline::Mark(token) => {
                    close(&mut run, &mut self.tokens);
                    if space {
                        self.tokens.push(json!(["space"]));
                    }
                    self.tokens.push(token);
                    (space, started) = (false, true);
                }
            }
        }
        close(&mut run, &mut self.tokens);
    }
}

/// The text of a link's label that holds nothing but text, and the index of the event after
/// the link's end — `None` for a label holding anything else.
fn plain_label(events: &[Event<'_>], from: usize) -> Option<(String, usize)> {
    let mut label = String::new();
    for (offset, event) in events[from..].iter().enumerate() {
        match event {
            Event::Text(text) => label.push_str(text),
            Event::End(TagEnd::Link) => return Some((label, from + offset + 1)),
            _ => return None,
        }
    }
    None
}

/// Whether `label` is the address `destination` links to: an `http(s)` URL, or a domain-like
/// token linked under either scheme, each as written or with its non-ASCII characters
/// percent-encoded.
fn self_labelled(label: &str, destination: &str) -> bool {
    if label.is_empty() || label.contains(char::is_whitespace) {
        return false;
    }
    let schemed = label.starts_with("https://") || label.starts_with("http://");
    if !schemed && !label.contains('.') {
        return false;
    }
    let addresses = if schemed {
        vec![label.to_owned()]
    } else {
        vec![format!("http://{label}"), format!("https://{label}")]
    };
    addresses.iter().any(|address| {
        destination == address
            || destination == percent_encoded(address, true)
            || destination == percent_encoded(address, false)
    })
}

/// `text` with each byte of its non-ASCII characters percent-encoded, in upper or lower hex.
fn percent_encoded(text: &str, upper: bool) -> String {
    let mut encoded = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_ascii() {
            encoded.push(character);
            continue;
        }
        let mut bytes = [0; 4];
        for byte in character.encode_utf8(&mut bytes).bytes() {
            encoded.push_str(&if upper {
                format!("%{byte:02X}")
            } else {
                format!("%{byte:02x}")
            });
        }
    }
    encoded
}

/// `html` with each backslash escape of an ASCII punctuation character undone.
fn unescaped(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut characters = html.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\\'
            && let Some(next) = characters.peek().copied()
            && next.is_ascii_punctuation()
        {
            text.push(next);
            characters.next();
            continue;
        }
        text.push(character);
    }
    text
}

fn heading(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn alignment(alignment: &Alignment) -> &'static str {
    match alignment {
        Alignment::None => "none",
        Alignment::Left => "left",
        Alignment::Center => "center",
        Alignment::Right => "right",
    }
}
