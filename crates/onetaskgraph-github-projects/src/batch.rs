//! The batched calls of [`TaskSource`] — many searches, many comments, many updates — answered
//! in as few requests as GitHub's GraphQL API allows: aliased fields of one document where the
//! single-item call sends one document each.
//!
//! Every item stays its own: one alias GitHub refuses fails that item's answer alone, and the
//! others are answered beside it, because GitHub runs each aliased field on its own and answers
//! a refusal at the refused field's path. What GitHub refuses as a whole — a batched node read
//! naming an id that resolves to nothing — is read again one item at a time, as
//! [`GitHubProjectsSource::items_by_ids`] already reads it.
//!
//! [`TaskSource`]: onetaskgraph_plugin_api::TaskSource

use std::collections::BTreeMap;

use onetaskgraph_plugin_api::{
    BatchAnswer, BatchComment, BatchUpdate, Comment, Cursor, ItemKind, NativeId, Page, PageRequest,
    ProjectFilter, SourceError, Task, TaskQuery, TaskSource, TaskUpdateOutcome, decided_on,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    ANSWER_ERRORS, BoardKind, COMMENT_BATCH, ContentKind, DETAIL_BATCH, GitHubProjectsSource,
    MAX_PAGE_SIZE, MUTATION_BATCH, ORIGIN_FIELD, Resolved, SEARCH_BATCH, SEARCH_BATCH_ORIGINS,
    SEARCH_CURSOR_VERSION, SearchConnection, SearchPosition, TASK_FIELD_BATCH, as_stored,
    comment_from, graphql, optional_nodes, optional_str, quoted, refuse_unsearchable,
    required_bool, required_str, search_qualifiers, task_matches, validate_cursor_progress,
    validate_page,
};

/// The board field writes and issue updates a batch of targeted updates holds back while it
/// runs, each against the task it was made for, so they go out together once every update has
/// been composed: every field write first, then every issue update of a task whose field writes
/// all landed. Held only for the length of one [`GitHubProjectsSource::updates_batched`].
#[derive(Default)]
pub(super) struct TaskWrites {
    /// The task whose update is being composed.
    current: Option<NativeId>,
    /// Each task's board field writes: the board, the board item, each `(field, value)`
    /// written and each field cleared.
    fields: Vec<(NativeId, HeldFields)>,
    /// Each task's issue update, its `UpdateIssueInput` members other than `id`.
    issues: Vec<(NativeId, Value)>,
}

/// One task's board field writes on one board, held by [`TaskWrites`].
pub(super) struct HeldFields {
    board: String,
    item: String,
    writes: Vec<(String, Value)>,
    clears: Vec<String>,
}

/// Where a batched origin lookup stands between two pages of its answer: each of its two
/// connections, and the candidates its earlier pages already answered.
///
/// Its own shape, which [`SearchPosition`] cannot be read as, so a cursor of one never resumes
/// the other.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OriginPosition {
    version: u32,
    origin_items: SearchConnection,
    origin_search: SearchConnection,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    answered: Vec<NativeId>,
}

/// One search of a batch, as one slot of [`graphql::SEARCH_BATCH`] asks it.
struct Slotted {
    /// The search, scoped to this board.
    search: String,
    /// Where its page resumes; `None` for its first page.
    after: Option<String>,
    /// The rows its page asks for, counted from `after`: the rows already handed out at the
    /// start of that page, `skip`, and then as many as the caller still lacks.
    first: u32,
    /// How many rows from `after` an earlier page of this search already handed out — a
    /// search that shared a page with another of the same text and stopped inside it.
    skip: usize,
}

impl Slotted {
    /// Whether this asks GitHub exactly what `other` does, but perhaps for fewer rows: one
    /// slot at the larger page answers both.
    fn shares(&self, other: &Self) -> bool {
        self.search == other.search && self.after == other.after && self.skip == other.skip
    }
}

/// One task query of a batch that [`graphql::SEARCH_BATCH`] answers.
enum Batched {
    /// A narrowed issue search.
    Search(Slotted),
    /// An origin lookup: the board's field filter, and the issue search for the origin's
    /// mirror in the body — each `None` once walked to its end.
    Origin {
        filter: String,
        items: Option<Slotted>,
        search: Option<Slotted>,
        answered: Vec<NativeId>,
    },
}

impl Batched {
    fn search_slots(&self) -> usize {
        match self {
            Self::Search(_) => 1,
            Self::Origin { search, .. } => usize::from(search.is_some()),
        }
    }
    fn origin_slots(&self) -> usize {
        match self {
            Self::Search(_) => 0,
            Self::Origin { items, .. } => usize::from(items.is_some()),
        }
    }

    /// This ask, each of its parts given the next free slot of its kind.
    fn placed(self, searches: &mut usize, origins: &mut usize) -> Slots {
        let next = |free: &mut usize| {
            let slot = *free;
            *free += 1;
            slot
        };
        match self {
            Self::Search(slotted) => Slots::Search(slotted, next(searches)),
            Self::Origin {
                filter,
                items,
                search,
                answered,
            } => Slots::Origin {
                filter,
                items: items.map(|items| (items, next(origins))),
                search: search.map(|search| (search, next(searches))),
                answered,
            },
        }
    }
}

/// A [`Batched`] ask placed in one request, each part beside the slot it was given.
enum Slots {
    /// A narrowed issue search, in this `s<slot>`.
    Search(Slotted, usize),
    /// An origin lookup: its board filter in an `o<slot>`, its body search in an `s<slot>`.
    Origin {
        filter: String,
        items: Option<(Slotted, usize)>,
        search: Option<(Slotted, usize)>,
        answered: Vec<NativeId>,
    },
}

/// One batched ask placed in a request: where its answer goes, its query, and its slots.
struct Placed {
    at: usize,
    slots: Slots,
}

/// Which issues one page of one connection of a batched search hit, in the order it answered
/// them, and where that connection goes on — `None` once it has ended.
#[derive(Clone)]
struct Hits {
    ids: Vec<NativeId>,
    next: Option<Resume>,
}

/// Where a connection goes on after one answer of it.
#[derive(Clone)]
enum Resume {
    /// From the end of the page GitHub answered: its `endCursor`.
    After(String),
    /// From inside a page another search of the same text asked for more of: `offset` rows
    /// past `after` (`None` for the connection's start).
    Within {
        after: Option<String>,
        offset: usize,
    },
}

/// One page of a search slot as GitHub answered it, which every search sharing the slot
/// answers its own rows from.
#[derive(Clone)]
struct SearchPage {
    /// Each row from where the slot resumed, `None` for one that is no issue.
    rows: Vec<Option<NativeId>>,
    /// Where the slot resumed, and how many of its rows an earlier page already handed out.
    after: Option<String>,
    skip: usize,
    /// The page's own `endCursor`, when GitHub has more past it.
    next: Option<String>,
}

impl SearchPage {
    /// What a search asking `first` rows of this slot is answered: the rows past those already
    /// handed out and up to its own `first`, and — where the page holds rows past those — the
    /// row it stopped at, else where the page itself goes on.
    fn hits(&self, first: u32) -> Hits {
        let end = (first as usize).min(self.rows.len());
        Hits {
            ids: self.rows[self.skip.min(end)..end]
                .iter()
                .flatten()
                .cloned()
                .collect(),
            next: if end < self.rows.len() {
                Some(Resume::Within {
                    after: self.after.clone(),
                    offset: end,
                })
            } else {
                self.next.clone().map(Resume::After)
            },
        }
    }
}

/// What one batched ask's slots of a [`graphql::SEARCH_BATCH`] answer said, before any issue
/// it names is read.
#[derive(Clone)]
enum Heard {
    /// A narrowed issue search's page, which every search sharing its slot answers from.
    Search { page: SearchPage },
    /// An origin lookup's page of each connection it asked — `None` for one walked to its end
    /// before this page — and the candidates its earlier pages answered.
    Origin {
        items: Option<Hits>,
        search: Option<Hits>,
        answered: Vec<NativeId>,
    },
    /// The refusal of one of its slots, or of the whole request.
    Refused(SourceError),
}

impl Heard {
    /// Every issue it names, in order.
    fn ids(&self) -> impl Iterator<Item = &NativeId> {
        let (page, pages): (Option<&SearchPage>, Vec<&Hits>) = match self {
            Self::Search { page } => (Some(page), Vec::new()),
            Self::Origin { items, search, .. } => {
                (None, [items, search].into_iter().flatten().collect())
            }
            Self::Refused(_) => (None, Vec::new()),
        };
        // A shared page's rows from the first one not yet handed out: every one of them is some
        // sharing search's.
        let rows = page
            .into_iter()
            .flat_map(|page| page.rows[page.skip.min(page.rows.len())..].iter().flatten());
        rows.chain(pages.into_iter().flat_map(|hits| hits.ids.iter()))
    }
}

/// The messages of every GraphQL error a response carried beside its data whose path begins at
/// `alias`, or every error naming no alias at all — what refused the field `alias`.
pub(super) fn errors_at(data: &Value, alias: &str) -> Vec<String> {
    data.get(ANSWER_ERRORS)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|error| {
            error
                .get("path")
                .and_then(Value::as_array)
                .and_then(|path| path.first())
                .and_then(Value::as_str)
                .is_none_or(|first| first == alias)
        })
        .map(|error| {
            error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("GitHub returned a GraphQL error")
                .to_owned()
        })
        .collect()
}

/// The refusal of the aliased field `alias` of a request `doing` something, in GitHub's words
/// when it gave any.
fn refused_alias(data: &Value, alias: &str, doing: &str) -> SourceError {
    let said = errors_at(data, alias);
    SourceError::Refused {
        message: if said.is_empty() {
            format!("GitHub answered nothing for {alias} while {doing}")
        } else {
            format!("GitHub refused {alias} while {doing}: {}", said.join("; "))
        },
    }
}

/// `data`'s answer for `alias`: `None` when it is absent or null. One answered beside an error
/// naming that alias is partial — and, for a write, may still have landed — so it is malformed,
/// never taken as the alias's whole answer.
pub(super) fn alias_answer<'a>(
    data: &'a Value,
    alias: &str,
    doing: &str,
) -> Result<Option<&'a Value>, SourceError> {
    let Some(value) = data.get(alias).filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    // llmlint: ignore[boundary_inputs_validated] Only an error whose path starts at this alias is about this alias: GraphQL gives every error raised while executing a field that field's path, and a pathless one is a request error answered with no data, so it never stands beside a populated alias. Counting pathless errors here would also turn every write that landed beside another alias's failure into an error, inviting a duplicate retry.
    let own: Vec<&str> = data
        .get(ANSWER_ERRORS)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|error| {
            error
                .get("path")
                .and_then(Value::as_array)
                .and_then(|path| path.first())
                .and_then(Value::as_str)
                == Some(alias)
        })
        .map(|error| {
            error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("GitHub returned a GraphQL error")
        })
        .collect();
    if own.is_empty() {
        return Ok(Some(value));
    }
    Err(SourceError::Malformed {
        message: format!(
            "GitHub answered {alias} while {doing} beside an error naming it ({}); what it \
             asked may have been done, so read it before sending it again",
            own.join("; ")
        ),
    })
}

impl GitHubProjectsSource {
    /// Whether this process has written anything of this board, which a narrowed read
    /// completes its answer with — see `with_own_writes` — and a batched one cannot.
    fn wrote_any(&self) -> Result<bool, SourceError> {
        Ok(!self.created()?.is_empty() || !self.updated()?.is_empty())
    }

    /// How [`graphql::SEARCH_BATCH`] would answer `query` at `page`, or `None` for a query its
    /// own read answers — one validated or refused there, narrowed by a project or by comment
    /// activity, carrying no narrowing, or resumed from a cursor that read handed out.
    fn batched(query: &TaskQuery, page: &PageRequest, scope: &str) -> Option<Batched> {
        if validate_page(page).is_err()
            || refuse_unsearchable(query).is_err()
            || query.commented_since.is_some()
            || matches!(query.project, ProjectFilter::Is(_))
        {
            return None;
        }
        // Every page asks all the rows the caller still lacks, up to GitHub's page maximum:
        // a slot is priced as one connection whatever its page size, so a smaller page would
        // cost a round more for nothing.
        let limit = page.limit.clamp(1, MAX_PAGE_SIZE);
        let first = |_: &Option<String>| limit;
        let max_rows = MAX_PAGE_SIZE as usize;
        let resumed = |connection: &SearchConnection| match connection {
            SearchConnection::Initial {} => Some(None),
            SearchConnection::Continuing { after } => Some(Some(after.0.clone())),
            SearchConnection::Exhausted {} => None,
        };
        if let Some(origin) = &query.origin {
            let (items, search, answered) = match &page.cursor {
                None => (Some(None), Some(None), Vec::new()),
                Some(cursor) => {
                    let position = serde_json::from_str::<OriginPosition>(&cursor.0)
                        .ok()
                        .filter(|position| position.version == SEARCH_CURSOR_VERSION)?;
                    (
                        resumed(&position.origin_items),
                        resumed(&position.origin_search),
                        position.answered,
                    )
                }
            };
            let search_for = format!("{scope} in:body {}", quoted(&as_stored(origin)));
            return Some(Batched::Origin {
                filter: format!("{ORIGIN_FIELD}:{}", quoted(origin)),
                items: items.map(|after| Slotted {
                    search: String::new(),
                    first: first(&after),
                    after,
                    skip: 0,
                }),
                search: search.map(|after| Slotted {
                    search: search_for,
                    first: first(&after),
                    after,
                    skip: 0,
                }),
                answered,
            });
        }
        let also = search_qualifiers(query)?;
        // A cursor of a batched page: the end of a page, or — for a search that shared a page
        // with a larger one of its text and stopped inside it — that page's start and the rows
        // of it already handed out, which the next page asks again and skips.
        let (after, skip) = match &page.cursor {
            None => (None, 0),
            Some(cursor) => {
                let position = serde_json::from_str::<SearchPosition>(&cursor.0).ok()?;
                if position.version != SEARCH_CURSOR_VERSION
                    || !position.seen.is_empty()
                    || !position.own.is_empty()
                    || position.offset >= max_rows
                {
                    return None;
                }
                match position.connection {
                    SearchConnection::Continuing { after } if !after.0.is_empty() => {
                        (Some(after.0), position.offset)
                    }
                    SearchConnection::Initial {} if position.offset > 0 => (None, position.offset),
                    _ => return None,
                }
            }
        };
        let rows = u32::try_from(skip).unwrap_or(MAX_PAGE_SIZE);
        Some(Batched::Search(Slotted {
            search: format!("{scope} {also}"),
            first: rows.saturating_add(first(&after)).min(MAX_PAGE_SIZE),
            after,
            skip,
        }))
    }

    /// [`TaskSource::query_tasks_batch`](onetaskgraph_plugin_api::TaskSource::query_tasks_batch):
    /// every narrowed search and origin lookup a page at a time in one
    /// [`graphql::SEARCH_BATCH`] request per [`SEARCH_BATCH`] searches, and every other query
    /// by its own read.
    ///
    /// The searches read which issues match; the distinct issues they hit — across every
    /// search of the call, each once — are then read whole, [`DETAIL_BATCH`] to a
    /// [`graphql::ISSUE_DETAILS`] request, and every page answered from those reads. A search
    /// asked twice, the same text from the same place for the same rows, is asked once and
    /// answered to both; an issue this command already read whole is not read again.
    pub(super) async fn search_batched(
        &self,
        asks: &[(TaskQuery, PageRequest)],
    ) -> Vec<Result<Page<Task>, SourceError>> {
        let mut answers: Vec<Option<Result<Page<Task>, SourceError>>> =
            asks.iter().map(|_| None).collect();
        let scope = self.board_search(None);
        // What this process wrote completes a narrowed read's answer, which only that read's
        // own walk does; a batch is asked of a board this process has not written.
        let batchable = match self.wrote_any() {
            Ok(wrote) => !wrote,
            Err(error) => return asks.iter().map(|_| Err(error.clone())).collect(),
        };
        let mut batched: Vec<(usize, Batched)> = Vec::new();
        // Each ask whose search GitHub is asked exactly as an earlier one's — the same text from
        // the same place — with the rows it asks for: answered from that one's slot, which asks
        // the most rows any of them does.
        let mut sharing: Vec<(usize, usize)> = Vec::new();
        // The rows each search asked for itself, before a slot it shares grew to another's.
        let mut own_rows: BTreeMap<usize, u32> = BTreeMap::new();
        if batchable {
            for (at, (query, page)) in asks.iter().enumerate() {
                let Some(ask) = Self::batched(query, page, &scope) else {
                    continue;
                };
                let same = batched
                    .iter_mut()
                    .find_map(|(earlier, held)| match (held, &ask) {
                        (Batched::Search(held), Batched::Search(asked)) if held.shares(asked) => {
                            held.first = held.first.max(asked.first);
                            Some(*earlier)
                        }
                        _ => None,
                    });
                if let Batched::Search(asked) = &ask {
                    own_rows.insert(at, asked.first);
                }
                match same {
                    Some(earlier) => sharing.push((at, earlier)),
                    None => batched.push((at, ask)),
                }
            }
        }
        let mut heard: Vec<(usize, Heard)> = Vec::with_capacity(batched.len());
        while !batched.is_empty() {
            let mut placed: Vec<Placed> = Vec::new();
            let (mut searches, mut origins) = (0, 0);
            let mut rest = Vec::new();
            for (at, ask) in batched {
                if searches + ask.search_slots() <= SEARCH_BATCH
                    && origins + ask.origin_slots() <= SEARCH_BATCH_ORIGINS
                {
                    placed.push(Placed {
                        at,
                        slots: ask.placed(&mut searches, &mut origins),
                    });
                } else {
                    rest.push((at, ask));
                }
            }
            batched = rest;
            heard.extend(self.search_round(placed, &scope).await);
        }
        let read = self.read_hits(&heard).await;
        let heard: BTreeMap<usize, Heard> = heard.into_iter().collect();
        for (at, page) in &heard {
            let rows = own_rows.get(at).copied();
            answers[*at] = Some(self.answer_heard(page.clone(), rows, &asks[*at].0, &read));
        }
        // Each search sharing a slot: its own rows of that slot's page, its own query confirming
        // them.
        for (at, earlier) in sharing {
            if let Some(page) = heard.get(&earlier) {
                let rows = own_rows.get(&at).copied();
                answers[at] = Some(self.answer_heard(page.clone(), rows, &asks[at].0, &read));
            }
        }
        let mut out = Vec::with_capacity(asks.len());
        for ((query, page), answer) in asks.iter().zip(answers) {
            out.push(match answer {
                Some(answer) => answer,
                None => TaskSource::query_tasks(self, query, page).await,
            });
        }
        out
    }

    /// One [`graphql::SEARCH_BATCH`] request asking every ask `placed` holds, each with which
    /// issues its slots hit or the refusal of its own slots.
    async fn search_round(&self, placed: Vec<Placed>, scope: &str) -> Vec<(usize, Heard)> {
        let mut variables = serde_json::Map::new();
        for (name, value) in [
            ("owner", json!(self.owner)),
            ("number", json!(self.project_number)),
            ("type", json!("ISSUE")),
        ] {
            variables.insert(name.to_owned(), value);
        }
        // A slot no ask holds is left out by its `@include`, bound to a well-formed search of
        // one row, which GitHub requires of a variable it never runs.
        for slot in 0..SEARCH_BATCH {
            variables.insert(format!("search{slot}"), json!(scope));
            variables.insert(format!("after{slot}"), Value::Null);
            variables.insert(format!("first{slot}"), json!(1));
            variables.insert(format!("ask{slot}"), json!(false));
        }
        for slot in 0..SEARCH_BATCH_ORIGINS {
            variables.insert(format!("filter{slot}"), json!(""));
            variables.insert(format!("itemsAfter{slot}"), Value::Null);
            variables.insert(format!("itemsFirst{slot}"), json!(1));
            variables.insert(format!("origin{slot}"), json!(false));
        }
        for ask in &placed {
            let (search, origin) = match &ask.slots {
                Slots::Search(slotted, slot) => (Some((slotted, *slot)), None),
                Slots::Origin {
                    filter,
                    items,
                    search,
                    ..
                } => (
                    search.as_ref().map(|(search, slot)| (search, *slot)),
                    items.as_ref().map(|(items, slot)| (items, *slot, filter)),
                ),
            };
            if let Some((search, slot)) = search {
                variables.insert(format!("search{slot}"), json!(search.search));
                variables.insert(format!("after{slot}"), json!(search.after));
                variables.insert(format!("first{slot}"), json!(search.first));
                variables.insert(format!("ask{slot}"), json!(true));
            }
            if let Some((items, slot, filter)) = origin {
                variables.insert(format!("filter{slot}"), json!(filter));
                variables.insert(format!("itemsAfter{slot}"), json!(items.after));
                variables.insert(format!("itemsFirst{slot}"), json!(items.first));
                variables.insert(format!("origin{slot}"), json!(true));
            }
        }
        let data = match self
            .graphql(graphql::SEARCH_BATCH, Value::Object(variables))
            .await
        {
            Ok(data) => data,
            Err(error) => {
                return placed
                    .into_iter()
                    .map(|ask| (ask.at, Heard::Refused(error.clone())))
                    .collect();
            }
        };
        placed
            .into_iter()
            .map(|ask| (ask.at, self.heard_slots(&data, ask)))
            .collect()
    }

    /// Which issues one ask's slots of a [`graphql::SEARCH_BATCH`] answer hit, in order, and
    /// where each of its connections goes on — or the refusal of one of them.
    fn heard_slots(&self, data: &Value, ask: Placed) -> Heard {
        let doing = "searching this board's issues several ways at once";
        let connection = |alias: &str, pointer: &str| -> Result<Value, SourceError> {
            match alias_answer(data, alias, doing)? {
                Some(value) => value
                    .pointer(pointer)
                    .filter(|value| !value.is_null())
                    .cloned()
                    .ok_or_else(|| SourceError::Refused {
                        message: format!(
                            "GitHub project {}/{} was not found or is not visible to the token",
                            self.owner, self.project_number
                        ),
                    }),
                None => Err(refused_alias(data, alias, doing)),
            }
        };
        let next_of =
            |connection: &Value, after: Option<&str>| -> Result<Option<String>, SourceError> {
                let info = connection
                    .get("pageInfo")
                    .ok_or_else(|| SourceError::Malformed {
                        message: "GitHub search connection has no pageInfo".into(),
                    })?;
                let next = required_bool(info, "hasNextPage")?
                    .then(|| required_str(info, "endCursor"))
                    .transpose()?
                    .map(str::to_owned);
                if let Some(next) = &next {
                    validate_cursor_progress(after, next)?;
                }
                Ok(next)
            };
        // Each issue a search's page hit, by its id: a hit that is no issue is none of a
        // task query's answer, as a narrowed read reads it.
        let searched = |alias: &str, after: Option<&str>| -> Result<Hits, SourceError> {
            let read = connection(alias, "")?;
            let mut ids = Vec::new();
            for node in optional_nodes(Some(&read), "search")?.into_iter().flatten() {
                if optional_str(node, "__typename")? == Some("Issue") {
                    ids.push(NativeId(required_str(node, "id")?.to_owned()));
                }
            }
            Ok(Hits {
                ids,
                next: next_of(&read, after)?.map(Resume::After),
            })
        };
        let heard = || -> Result<Heard, SourceError> {
            Ok(match ask.slots {
                Slots::Search(slotted, slot) => {
                    let read = connection(&format!("s{slot}"), "")?;
                    let mut rows = Vec::new();
                    for node in optional_nodes(Some(&read), "search")?.into_iter().flatten() {
                        rows.push(if optional_str(node, "__typename")? == Some("Issue") {
                            Some(NativeId(required_str(node, "id")?.to_owned()))
                        } else {
                            None
                        });
                    }
                    Heard::Search {
                        page: SearchPage {
                            rows,
                            next: next_of(&read, slotted.after.as_deref())?,
                            after: slotted.after,
                            skip: slotted.skip,
                        },
                    }
                }
                Slots::Origin {
                    items,
                    search,
                    answered,
                    ..
                } => {
                    let items = match &items {
                        Some((items, slot)) => {
                            let read = connection(&format!("o{slot}"), "/projectV2/items")?;
                            let mut ids = Vec::new();
                            for item in optional_nodes(Some(&read), "project items")?
                                .into_iter()
                                .flatten()
                            {
                                // The board's own items list its drafts too, and a draft is no
                                // issue: no narrowed read answers with one, whatever its origin
                                // field holds.
                                let content =
                                    item.get("content").ok_or_else(|| SourceError::Malformed {
                                        message: "GitHub project item is missing content".into(),
                                    })?;
                                if !content.is_null()
                                    && optional_str(content, "__typename")? == Some("Issue")
                                {
                                    ids.push(NativeId(required_str(content, "id")?.to_owned()));
                                }
                            }
                            Some(Hits {
                                ids,
                                next: next_of(&read, items.after.as_deref())?.map(Resume::After),
                            })
                        }
                        None => None,
                    };
                    let search = match &search {
                        Some((search, slot)) => {
                            Some(searched(&format!("s{slot}"), search.after.as_deref())?)
                        }
                        None => None,
                    };
                    Heard::Origin {
                        items,
                        search,
                        answered,
                    }
                }
            })
        };
        heard().unwrap_or_else(Heard::Refused)
    }

    /// Every distinct issue `heard` names, read whole: each this command already read whole
    /// from what it holds, and the rest [`DETAIL_BATCH`] to a [`graphql::ISSUE_DETAILS`]
    /// request, each read once however many searches hit it — `None` for an issue that is not
    /// an item of this board, and the refusal of the read that would have answered it for an
    /// issue whose read failed.
    async fn read_hits(
        &self,
        heard: &[(usize, Heard)],
    ) -> BTreeMap<NativeId, Result<Option<Resolved>, SourceError>> {
        let mut read: BTreeMap<NativeId, Result<Option<Resolved>, SourceError>> = BTreeMap::new();
        let mut wanted: Vec<NativeId> = Vec::new();
        {
            // A record left inconsistent by an earlier failure answers nothing here: every
            // issue is then read afresh.
            let held = self.resolved_cache().ok();
            for id in heard.iter().flat_map(|(_, heard)| heard.ids()) {
                if read.contains_key(id) || wanted.contains(id) {
                    continue;
                }
                match held.as_ref().and_then(|held| held.get(id)) {
                    Some(item) => {
                        read.insert(id.clone(), Ok(Some(item.clone())));
                    }
                    None => wanted.push(id.clone()),
                }
            }
        }
        for batch in wanted.chunks(DETAIL_BATCH) {
            match self.items_by_ids(batch).await {
                Ok(items) => {
                    for (id, item) in batch.iter().zip(items) {
                        read.insert(id.clone(), Ok(item));
                    }
                }
                Err(error) => {
                    for id in batch {
                        read.insert(id.clone(), Err(error.clone()));
                    }
                }
            }
        }
        read
    }

    /// The page one ask answers, from which issues its slots hit — `heard` — and each issue
    /// read whole in `read`.
    fn answer_heard(
        &self,
        heard: Heard,
        rows: Option<u32>,
        query: &TaskQuery,
        read: &BTreeMap<NativeId, Result<Option<Resolved>, SourceError>>,
    ) -> Result<Page<Task>, SourceError> {
        let mut found: Vec<Resolved> = Vec::new();
        let mut keep = |ids: &[NativeId]| -> Result<(), SourceError> {
            for id in ids {
                let item = read.get(id).ok_or_else(|| SourceError::Malformed {
                    message: format!("a batched search hit {} and it was never read", id.0),
                })?;
                if let Some(item) = item.clone()?
                    && !found.iter().any(|held| held.id == item.id)
                {
                    found.push(item);
                }
            }
            Ok(())
        };
        match heard {
            Heard::Refused(error) => Err(error),
            Heard::Search { page } => {
                let hits = page.hits(rows.unwrap_or(MAX_PAGE_SIZE));
                keep(&hits.ids)?;
                let tasks = self.matching(&found, query)?;
                Ok(Page {
                    items: tasks,
                    next: hits.next.map(|resume| {
                        let position = match resume {
                            Resume::After(after) => SearchPosition {
                                connection: SearchConnection::Continuing {
                                    after: Cursor(after),
                                },
                                ..SearchPosition::default()
                            },
                            Resume::Within { after, offset } => SearchPosition {
                                connection: after.map_or(SearchConnection::Initial {}, |after| {
                                    SearchConnection::Continuing {
                                        after: Cursor(after),
                                    }
                                }),
                                offset,
                                ..SearchPosition::default()
                            },
                        };
                        Cursor(
                            serde_json::to_string(&position)
                                .expect("search position is serializable"),
                        )
                    }),
                })
            }
            Heard::Origin {
                items,
                search,
                mut answered,
            } => {
                let continuing =
                    |hits: &Option<Hits>| match hits.as_ref().and_then(|h| h.next.clone()) {
                        // An origin's connections are never shared, so each goes on from its
                        // page's end.
                        Some(Resume::After(next)) => SearchConnection::Continuing {
                            after: Cursor(next),
                        },
                        Some(Resume::Within { .. }) | None => SearchConnection::Exhausted {},
                    };
                let (items_next, search_next) = (continuing(&items), continuing(&search));
                for hits in [&items, &search].into_iter().flatten() {
                    keep(&hits.ids)?;
                }
                // A candidate an earlier page answered is not answered again.
                found.retain(|item| !answered.contains(&item.id));
                answered.extend(found.iter().map(|item| item.id.clone()));
                let tasks = self.matching(&found, query)?;
                let more = !items_next.exhausted() || !search_next.exhausted();
                Ok(Page {
                    items: tasks,
                    next: more.then(|| {
                        let position = OriginPosition {
                            version: SEARCH_CURSOR_VERSION,
                            origin_items: items_next,
                            origin_search: search_next,
                            answered,
                        };
                        Cursor(
                            serde_json::to_string(&position)
                                .expect("origin position is serializable"),
                        )
                    }),
                })
            }
        }
    }

    /// Every task among `found` that `query` keeps, in order — confirmed exactly as a read of
    /// one confirms its candidates.
    fn matching(&self, found: &[Resolved], query: &TaskQuery) -> Result<Vec<Task>, SourceError> {
        let mut tasks = Vec::new();
        for item in found
            .iter()
            .filter(|item| item.kind == BoardKind::Work(ItemKind::Task))
        {
            let task = item.task()?;
            if task_matches(&task, query, &query.project) {
                tasks.push(task);
            }
        }
        Ok(tasks)
    }

    /// Read the first page of each candidate's comments that a comment-activity read is about
    /// to confirm, together — [`DETAIL_BATCH`](super::DETAIL_BATCH) to a
    /// [`graphql::ISSUE_DETAILS`] request — and hold each for the confirmation and for the one
    /// comment listing of that task that follows in this command.
    ///
    /// So confirming a page of candidates and then listing their comments costs one request
    /// per batch rather than two per candidate. A candidate whose read fails is left to its own
    /// read, as it always was.
    pub(super) async fn hold_comment_pages(
        &self,
        candidates: &[NativeId],
    ) -> Result<(), SourceError> {
        let unheld: Vec<NativeId> = {
            let held = self.held_comments()?;
            candidates
                .iter()
                .filter(|id| !held.contains_key(id))
                .cloned()
                .collect()
        };
        if unheld.len() < 2 {
            return Ok(());
        }
        let page = PageRequest {
            cursor: None,
            limit: MAX_PAGE_SIZE,
        };
        let read = self.issue_details(&unheld, Some(&page)).await;
        let mut held = self.held_comments()?;
        for (id, read) in unheld.into_iter().zip(read) {
            if let Ok(Some(onetaskgraph_plugin_api::TaskDetailRead {
                comments: Some(Ok(Some(first))),
                ..
            })) = read
            {
                held.insert(id, first);
            }
        }
        Ok(())
    }

    /// The tasks among `items` whose comments a read of `query`'s comment activity confirms
    /// it by: each task issue it otherwise keeps that changed at or after the instant, or that
    /// this process commented on — none, for a query not narrowed by comment activity.
    pub(super) fn comment_candidates<'a>(
        &self,
        items: impl Iterator<Item = &'a Resolved>,
        query: &TaskQuery,
        project: &ProjectFilter,
    ) -> Result<Vec<NativeId>, SourceError> {
        let Some(since) = query.commented_since else {
            return Ok(Vec::new());
        };
        let commented = self.commented()?.clone();
        let mut candidates = Vec::new();
        for item in items {
            if item.kind != BoardKind::Work(ItemKind::Task)
                || item.content_kind != ContentKind::Issue
                || (item.updated_at.is_some_and(|updated| updated < since)
                    && !commented.contains(&item.id))
                || candidates.contains(&item.id)
            {
                continue;
            }
            if task_matches(&item.task()?, query, project) && self.projected_holds(item, query)? {
                candidates.push(item.id.clone());
            }
        }
        Ok(candidates)
    }

    pub(super) fn held_comments(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, BTreeMap<NativeId, Page<Comment>>>, SourceError> {
        self.held_comments
            .lock()
            .map_err(|_| SourceError::Unavailable {
                message: "comment pages held for this command were left inconsistent; run the \
                          command again"
                    .into(),
            })
    }

    /// [`TaskSource::add_comments`](onetaskgraph_plugin_api::TaskSource::add_comments): one
    /// batched read of every task commented on — deciding each comment's hold on it — and every
    /// comment that read lets through in one [`graphql::ADD_COMMENTS`] request per
    /// [`COMMENT_BATCH`].
    pub(super) async fn comments_batched(
        &self,
        comments: &[BatchComment],
    ) -> Vec<Result<BatchAnswer<Comment>, SourceError>> {
        if comments.len() < 2 || self.expected.journaling() {
            let mut answers = Vec::with_capacity(comments.len());
            for each in comments {
                answers.push(self.comment_alone(each).await);
            }
            return answers;
        }
        let mut answers: Vec<Option<Result<BatchAnswer<Comment>, SourceError>>> =
            comments.iter().map(|_| None).collect();
        // An author is refused before anything is read, as one comment's is.
        for (at, each) in comments.iter().enumerate() {
            if each.comment.author.is_some() {
                answers[at] = Some(
                    TaskSource::add_comment(self, &each.task, &each.comment)
                        .await
                        .map(|written| written.map_or(BatchAnswer::Missing, BatchAnswer::Written)),
                );
            }
        }
        let wanted: Vec<NativeId> = comments
            .iter()
            .zip(&answers)
            .filter(|(_, answer)| answer.is_none())
            .map(|(each, _)| each.task.clone())
            .fold(Vec::new(), |mut ids, id| {
                if !ids.contains(&id) {
                    ids.push(id);
                }
                ids
            });
        let read = match self.items_by_ids(&wanted).await {
            Ok(read) => read,
            Err(error) => {
                return answers
                    .into_iter()
                    .map(|answer| answer.unwrap_or_else(|| Err(error.clone())))
                    .collect();
            }
        };
        let item_of = |id: &NativeId| {
            wanted
                .iter()
                .position(|wanted| wanted == id)
                .and_then(|at| read[at].clone())
        };
        let mut sending: Vec<(usize, NativeId, String)> = Vec::new();
        // A held comment on a task an earlier comment of this batch is sent to is decided only
        // once that one is answered: a comment moves its task's version.
        let mut later: Vec<usize> = Vec::new();
        for (at, each) in comments.iter().enumerate() {
            if answers[at].is_some() {
                continue;
            }
            if each.if_version.is_some()
                && sending
                    .iter()
                    .any(|(earlier, _, _)| comments[*earlier].task == each.task)
            {
                later.push(at);
                continue;
            }
            let item =
                item_of(&each.task).filter(|item| item.kind == BoardKind::Work(ItemKind::Task));
            let decided = match &item {
                Some(item) if item.content_kind == ContentKind::DraftIssue => {
                    Some(Err(self.draft_has_no_comments(&each.task)))
                }
                Some(item) => match item.task() {
                    Ok(task) => {
                        decided_on(self, Some(&task), each.if_version.as_deref(), &[], None).map(Ok)
                    }
                    Err(error) => Some(Err(error)),
                },
                None => Some(Ok(BatchAnswer::Missing)),
            };
            match (decided, item) {
                (Some(answer), _) => answers[at] = Some(answer),
                (None, Some(item)) => {
                    sending.push((at, item.id, each.comment.body.as_str().to_owned()));
                }
                (None, None) => answers[at] = Some(Ok(BatchAnswer::Missing)),
            }
        }
        for chunk in sending.chunks(COMMENT_BATCH) {
            for (at, answer) in self.comment_round(chunk).await {
                answers[at] = Some(answer);
            }
        }
        for at in later {
            let each = &comments[at];
            let moved = (0..at).any(|earlier| {
                comments[earlier].task == each.task
                    && matches!(answers[earlier], Some(Ok(BatchAnswer::Written(_))))
            });
            answers[at] = Some(if moved {
                // The earlier comment moved the task past the version this one is held to, to
                // one no write's answer settles.
                Ok(BatchAnswer::VersionMoved { found: None })
            } else {
                self.comment_alone(each).await
            });
        }
        answers
            .into_iter()
            .map(|answer| answer.unwrap_or(Ok(BatchAnswer::Missing)))
            .collect()
    }

    /// One comment of a batch on its own, as the default of
    /// [`TaskSource::add_comments`](onetaskgraph_plugin_api::TaskSource::add_comments) adds it:
    /// one read where its hold needs one, then the comment.
    async fn comment_alone(
        &self,
        each: &BatchComment,
    ) -> Result<BatchAnswer<Comment>, SourceError> {
        if each.if_version.is_some() {
            let task = TaskSource::get_task(self, &each.task).await?;
            if let Some(answer) =
                decided_on(self, task.as_ref(), each.if_version.as_deref(), &[], None)
            {
                return Ok(answer);
            }
        }
        Ok(TaskSource::add_comment(self, &each.task, &each.comment)
            .await?
            .map_or(BatchAnswer::Missing, BatchAnswer::Written))
    }

    /// One [`graphql::ADD_COMMENTS`] request adding every comment of `chunk` — each `(answer
    /// index, issue, body)` — answered one per comment.
    async fn comment_round(
        &self,
        chunk: &[(usize, NativeId, String)],
    ) -> Vec<(usize, Result<BatchAnswer<Comment>, SourceError>)> {
        let input = |(_, issue, body): &(usize, NativeId, String)| json!({"subjectId": issue.0, "body": body});
        let mut variables = serde_json::Map::new();
        for slot in 0..COMMENT_BATCH {
            // A slot no comment holds repeats the first one's input, well formed as GitHub
            // requires of a variable it never runs.
            variables.insert(
                format!("comment{slot}"),
                input(chunk.get(slot).unwrap_or(&chunk[0])),
            );
            variables.insert(format!("send{slot}"), json!(slot < chunk.len()));
        }
        if let Ok(mut held) = self.held_comments() {
            for (_, issue, _) in chunk {
                held.remove(issue);
            }
        }
        let data = match self
            .graphql(graphql::ADD_COMMENTS, Value::Object(variables))
            .await
        {
            Ok(data) => data,
            Err(error) => {
                return chunk
                    .iter()
                    .map(|(at, _, _)| (*at, Err(error.clone())))
                    .collect();
            }
        };
        let mut answered = Vec::with_capacity(chunk.len());
        for (slot, (at, issue, _)) in chunk.iter().enumerate() {
            let alias = format!("comment{slot}");
            let doing = "adding several comments together";
            let answer = match alias_answer(&data, &alias, doing) {
                Err(error) => Err(error),
                Ok(None) => Err(refused_alias(&data, &alias, doing)),
                Ok(Some(added)) => self.added_comment(added, issue),
            };
            answered.push((*at, answer));
        }
        answered
    }

    /// One `addComment` payload of `issue`, read as [`TaskSource::add_comment`] reads its own.
    ///
    /// [`TaskSource::add_comment`]: onetaskgraph_plugin_api::TaskSource::add_comment
    fn added_comment(
        &self,
        added: &Value,
        issue: &NativeId,
    ) -> Result<BatchAnswer<Comment>, SourceError> {
        let subject = added
            .get("subject")
            .filter(|value| !value.is_null())
            .ok_or_else(|| SourceError::Malformed {
                message: "GitHub comment addition returned no subject".into(),
            })?;
        if required_str(subject, "id")? != issue.0 {
            return Err(SourceError::Malformed {
                message: "GitHub comment addition answered about another issue".into(),
            });
        }
        let node = added
            .pointer("/commentEdge/node")
            .filter(|value| !value.is_null())
            .ok_or_else(|| SourceError::Malformed {
                message: "GitHub comment addition returned no comment".into(),
            })?;
        let comment = comment_from(node)?;
        self.remember_commented(issue)?;
        Ok(BatchAnswer::Written(comment))
    }

    fn task_writes(&self) -> Result<std::sync::MutexGuard<'_, Option<TaskWrites>>, SourceError> {
        self.task_writes
            .lock()
            .map_err(|_| SourceError::Unavailable {
                message: "the writes a batch of updates held back were left inconsistent; run the \
                      command again"
                    .into(),
            })
    }

    /// Whether the batch of updates running is holding back the writes of the update of `id`
    /// it is composing.
    pub(super) fn holding_writes_of(&self, id: &NativeId) -> bool {
        self.task_writes().is_ok_and(|held| {
            held.as_ref()
                .is_some_and(|batch| batch.current.as_ref() == Some(id))
        })
    }

    /// Hold one task's board field writes on `board` for the batch of updates running, when one
    /// is: answers whether they were held.
    pub(super) fn hold_fields(
        &self,
        board: &str,
        item: &str,
        writes: &[(String, Value)],
        clears: &[&str],
    ) -> Result<bool, SourceError> {
        let mut held = self.task_writes()?;
        let Some(batch) = held.as_mut() else {
            return Ok(false);
        };
        let Some(task) = batch.current.clone() else {
            return Ok(false);
        };
        batch.fields.push((
            task,
            HeldFields {
                board: board.to_owned(),
                item: item.to_owned(),
                writes: writes.to_vec(),
                clears: clears.iter().map(|field| (*field).to_owned()).collect(),
            },
        ));
        Ok(true)
    }

    /// Hold one task's issue update for the batch of updates running, when one is: answers
    /// whether it was held.
    pub(super) fn hold_issue(&self, fields: &Value) -> Result<bool, SourceError> {
        let mut held = self.task_writes()?;
        let Some(batch) = held.as_mut() else {
            return Ok(false);
        };
        let Some(task) = batch.current.clone() else {
            return Ok(false);
        };
        batch.issues.push((task, fields.clone()));
        Ok(true)
    }

    /// One update of a batch on its own, as the default of
    /// [`TaskSource::update_tasks`](onetaskgraph_plugin_api::TaskSource::update_tasks) makes it:
    /// one read where its hold or its guard needs one, then the update.
    async fn update_alone(
        &self,
        each: &BatchUpdate,
    ) -> Result<BatchAnswer<TaskUpdateOutcome>, SourceError> {
        if each.if_version.is_some()
            || !each.when_priority.is_empty()
            || each.when_assignees.is_some()
        {
            let task = TaskSource::get_task(self, &each.id).await?;
            if let Some(answer) = decided_on(
                self,
                task.as_ref(),
                each.if_version.as_deref(),
                &each.when_priority,
                each.when_assignees.as_deref(),
            ) {
                return Ok(answer);
            }
        }
        Ok(self
            .targeted_update(&each.id, &each.update)
            .await?
            .map_or(BatchAnswer::Missing, BatchAnswer::Written))
    }

    /// [`TaskSource::update_tasks`](onetaskgraph_plugin_api::TaskSource::update_tasks): one
    /// batched read of every task updated, deciding each update's hold and guard on it; then
    /// every update that read lets through composed exactly as one update is, with its board
    /// field writes and its issue update held back, and sent together in
    /// [`graphql::WRITE_TASKS`] requests — every field write first, then the issue update of
    /// every task whose field writes all landed.
    ///
    /// A batch of one is the update alone, as are a task that is a board draft, an update
    /// naming dependencies, and one of an item whose body this process has not read — each
    /// sends writes of its own the batch does not hold — and every update of a batch carrying a
    /// duplicate close.
    pub(super) async fn updates_batched(
        &self,
        updates: &[BatchUpdate],
    ) -> Vec<Result<BatchAnswer<TaskUpdateOutcome>, SourceError>> {
        // A duplicate close ends in a `closeIssue` the held writes of a batch would be reordered
        // around, so a batch carrying one is made update by update.
        let alone = updates.len() < 2
            || updates
                .iter()
                .any(|each| each.update.duplicate_of.is_some())
            || self.expected.journaling()
            || self.deferring().unwrap_or(true)
            || self.task_writes().map_or(true, |held| held.is_some());
        if alone {
            // Every person the batch assigns, looked up together; a lookup that fails leaves
            // each update to look its own up, and answer that failure as its own.
            let _ = self.resolve_people(&assigned(updates.iter())).await;
            let mut answers = Vec::with_capacity(updates.len());
            for each in updates {
                answers.push(self.update_alone(each).await);
            }
            return answers;
        }
        let mut answers: Vec<Option<Result<BatchAnswer<TaskUpdateOutcome>, SourceError>>> =
            updates.iter().map(|_| None).collect();
        let wanted: Vec<NativeId> =
            updates
                .iter()
                .map(|each| each.id.clone())
                .fold(Vec::new(), |mut ids, id| {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                    ids
                });
        let read = match self.items_by_ids(&wanted).await {
            Ok(read) => read,
            Err(error) => return updates.iter().map(|_| Err(error.clone())).collect(),
        };
        let mut writing: Vec<usize> = Vec::new();
        let mut separately: Vec<usize> = Vec::new();
        // An update of a task an earlier update of this batch writes, decided only once that
        // one is written, on what it left; and each such task as this batch read it.
        let mut later: Vec<usize> = Vec::new();
        let mut first_read: BTreeMap<NativeId, Task> = BTreeMap::new();
        for (at, each) in updates.iter().enumerate() {
            if first_read.contains_key(&each.id) {
                later.push(at);
                continue;
            }
            let item = wanted
                .iter()
                .position(|id| *id == each.id)
                .and_then(|slot| read[slot].clone())
                .filter(|item| item.kind == BoardKind::Work(ItemKind::Task));
            let Some(item) = item else {
                answers[at] = Some(Ok(BatchAnswer::Missing));
                continue;
            };
            let task = match item.task() {
                Ok(task) => task,
                Err(error) => {
                    answers[at] = Some(Err(error));
                    continue;
                }
            };
            if let Some(answer) = decided_on(
                self,
                Some(&task),
                each.if_version.as_deref(),
                &each.when_priority,
                each.when_assignees.as_deref(),
            ) {
                answers[at] = Some(Ok(answer));
                continue;
            }
            first_read.insert(each.id.clone(), task);
            if item.content_kind == ContentKind::DraftIssue
                || each.update.depends_on.is_some()
                || self.is_unread(&each.id)
            {
                separately.push(at);
            } else {
                writing.push(at);
            }
        }
        // Every person the updates the read let through assign, looked up together before any
        // is composed; a lookup that fails leaves each to look its own up and answer it.
        let _ = self
            .resolve_people(&assigned(
                writing
                    .iter()
                    .chain(separately.iter())
                    .chain(later.iter())
                    .map(|at| &updates[*at]),
            ))
            .await;
        // A task updated more than once is written one update at a time, in the batch's order,
        // each composed on what the one before left.
        let repeated: Vec<usize> = writing
            .iter()
            .copied()
            .filter(|at| {
                later
                    .iter()
                    .any(|other| updates[*other].id == updates[*at].id)
            })
            .collect();
        writing.retain(|at| !repeated.contains(at));
        separately.extend(repeated);
        separately.extend(later.iter().copied());
        separately.sort_unstable();
        // A later update is decided on what the write before it left — its version unknown, as no
        // write's answer settles one — or, that write not made, on the task as this batch read it.
        let mut left: BTreeMap<NativeId, Task> = BTreeMap::new();
        for at in separately {
            let each = &updates[at];
            if later.contains(&at) {
                let basis = left.get(&each.id).or_else(|| first_read.get(&each.id));
                let decided = match basis {
                    Some(task) => decided_on(
                        self,
                        Some(task),
                        each.if_version.as_deref(),
                        &each.when_priority,
                        each.when_assignees.as_deref(),
                    ),
                    // The task's first update in this batch found it missing or unreadable.
                    None => Some(BatchAnswer::Missing),
                };
                if let Some(answer) = decided {
                    answers[at] = Some(Ok(answer));
                    continue;
                }
            }
            let written = self.targeted_update(&each.id, &each.update).await;
            if let Ok(Some(outcome)) = &written {
                let mut task = outcome.task.clone();
                task.version = None;
                left.insert(each.id.clone(), task);
            }
            answers[at] = Some(
                written.map(|written| written.map_or(BatchAnswer::Missing, BatchAnswer::Written)),
            );
        }
        if let Err(error) = self
            .task_writes()
            .map(|mut held| *held = Some(TaskWrites::default()))
        {
            for at in writing {
                answers[at] = Some(Err(error.clone()));
            }
            return answers
                .into_iter()
                .map(|answer| answer.unwrap_or(Ok(BatchAnswer::Missing)))
                .collect();
        }
        let mut composed: Vec<(usize, TaskUpdateOutcome)> = Vec::new();
        for at in writing {
            let id = &updates[at].id;
            if let Ok(mut held) = self.task_writes()
                && let Some(batch) = held.as_mut()
            {
                batch.current = Some(id.clone());
            }
            let written = self.targeted_update(id, &updates[at].update).await;
            match written {
                Ok(Some(outcome)) => composed.push((at, outcome)),
                failed => {
                    // Nothing of an update that was not composed whole is sent.
                    if let Ok(mut held) = self.task_writes()
                        && let Some(batch) = held.as_mut()
                    {
                        batch.fields.retain(|(task, _)| task != id);
                        batch.issues.retain(|(task, _)| task != id);
                    }
                    answers[at] =
                        Some(failed.map(|written| {
                            written.map_or(BatchAnswer::Missing, BatchAnswer::Written)
                        }));
                }
            }
        }
        let held = self
            .task_writes()
            .map(|mut held| held.take())
            .ok()
            .flatten()
            .unwrap_or_default();
        let refused = self.send_task_writes(held).await;
        let versions = self
            .versions_after_writes(
                composed
                    .iter()
                    .map(|(at, _)| updates[*at].id.clone())
                    .filter(|id| !refused.contains_key(id))
                    .collect(),
            )
            .await;
        for (at, mut outcome) in composed {
            let id = &updates[at].id;
            answers[at] = Some(match refused.get(id) {
                None => {
                    outcome.task.version = versions.get(id).cloned();
                    Ok(BatchAnswer::Written(outcome))
                }
                Some(error) => {
                    // What this process recorded of the write is not what the board holds.
                    let _ = self.forget(id);
                    Err(error.clone())
                }
            });
        }
        answers
            .into_iter()
            .map(|answer| answer.unwrap_or(Ok(BatchAnswer::Missing)))
            .collect()
    }

    /// The change token each task in `written` holds after this batch's writes of it: the one
    /// its issue update's own answer in [`graphql::WRITE_TASKS`] spelled, which selects the
    /// issue whole; and, for a task whose update wrote its board fields alone — no answer of
    /// which shows the issue — the one a batched read of those tasks, made once every write has
    /// been sent, spells. A task neither can answer gets no version, never the one it was read
    /// at before the writes; and that read failing leaves every write as written.
    async fn versions_after_writes(&self, written: Vec<NativeId>) -> BTreeMap<NativeId, String> {
        let mut versions = BTreeMap::new();
        let mut unanswered = Vec::new();
        for id in written {
            match self.written_answer(&id) {
                Some(Some(token)) => {
                    versions.insert(id, token);
                }
                // Shown whole without every part of a token: a read would read the same parts.
                Some(None) => {}
                None => unanswered.push(id),
            }
        }
        if unanswered.is_empty() {
            return versions;
        }
        let Ok(read) = self.items_by_ids(&unanswered).await else {
            return versions;
        };
        for (id, item) in unanswered.into_iter().zip(read) {
            if let Some(item) = item
                && let Some(token) = item.written_version()
            {
                self.remember_written_token(&item, token.clone());
                versions.insert(id, token);
            }
        }
        versions
    }

    /// Send every write `held` holds, in [`graphql::WRITE_TASKS`] requests: every task's field
    /// writes and clears, then the issue update of every task none of whose field writes was
    /// refused — answering, by task, the refusal of each that was not written whole.
    async fn send_task_writes(&self, held: TaskWrites) -> BTreeMap<NativeId, SourceError> {
        let mut refused: BTreeMap<NativeId, SourceError> = BTreeMap::new();
        // Every board-field write and clear of one task goes in one request — its issue update
        // follows in a later one, sent only once those all landed.
        let mut requests: Vec<Vec<&(NativeId, HeldFields)>> = Vec::new();
        let (mut writes, mut clears) = (0, 0);
        for held in &held.fields {
            let (more_writes, more_clears) = (held.1.writes.len(), held.1.clears.len());
            let fits = writes + more_writes <= TASK_FIELD_BATCH
                && clears + more_clears <= MUTATION_BATCH
                && !requests.is_empty();
            if !fits {
                requests.push(Vec::new());
                (writes, clears) = (0, 0);
            }
            writes += more_writes;
            clears += more_clears;
            if let Some(request) = requests.last_mut() {
                request.push(held);
            }
        }
        for request in requests {
            for (task, error) in self.send_field_writes(&request).await {
                refused.entry(task).or_insert(error);
            }
        }
        let issues: Vec<&(NativeId, Value)> = held
            .issues
            .iter()
            .filter(|(task, _)| !refused.contains_key(task))
            .collect();
        for chunk in issues.chunks(MUTATION_BATCH) {
            for (task, error) in self.send_issue_updates(chunk).await {
                refused.entry(task).or_insert(error);
            }
        }
        refused
    }

    /// The variables of one [`graphql::WRITE_TASKS`] request sending nothing, every input well
    /// formed and naming `filler`, as GitHub requires of a variable it never runs.
    fn unsent_task_writes(filler: &str) -> serde_json::Map<String, Value> {
        let mut variables = serde_json::Map::new();
        for slot in 0..TASK_FIELD_BATCH {
            variables.insert(
                format!("field{slot}"),
                json!({"projectId":filler,"itemId":filler,"fieldId":filler,"value":{"text":""}}),
            );
            variables.insert(format!("sendField{slot}"), json!(false));
        }
        for slot in 0..MUTATION_BATCH {
            variables.insert(
                format!("clear{slot}"),
                json!({"projectId":filler,"itemId":filler,"fieldId":filler}),
            );
            variables.insert(format!("sendClear{slot}"), json!(false));
            variables.insert(format!("update{slot}"), json!({"id":filler}));
            variables.insert(format!("sendUpdate{slot}"), json!(false));
        }
        // What each issue update selects of the issue it wrote is read at a read's page sizes.
        variables.insert("nestedFirst".to_owned(), json!(super::NESTED_PAGE_SIZE));
        variables.insert("boardItems".to_owned(), json!(super::BOARD_ITEMS_PAGE_SIZE));
        variables.insert("duplicates".to_owned(), json!(true));
        variables
    }

    /// One [`graphql::WRITE_TASKS`] request of `request`'s field writes and clears, answering
    /// each task with a write GitHub refused or answered about another item.
    async fn send_field_writes(
        &self,
        request: &[&(NativeId, HeldFields)],
    ) -> Vec<(NativeId, SourceError)> {
        let Some((_, first)) = request.first() else {
            return Vec::new();
        };
        let mut variables = Self::unsent_task_writes(&first.item);
        let mut sent: Vec<(String, &NativeId, &str)> = Vec::new();
        let (mut writes, mut clears) = (0, 0);
        for (task, held) in request {
            for (field, value) in &held.writes {
                let alias = format!("field{writes}");
                variables.insert(
                    alias.clone(),
                    json!({"projectId":held.board,"itemId":held.item,"fieldId":field,"value":value}),
                );
                variables.insert(format!("sendField{writes}"), json!(true));
                sent.push((alias, task, &held.item));
                writes += 1;
            }
            for field in &held.clears {
                let alias = format!("clear{clears}");
                variables.insert(
                    alias.clone(),
                    json!({"projectId":held.board,"itemId":held.item,"fieldId":field}),
                );
                variables.insert(format!("sendClear{clears}"), json!(true));
                sent.push((alias, task, &held.item));
                clears += 1;
            }
        }
        let doing = "writing several tasks' board fields together";
        let data = match self
            .graphql(graphql::WRITE_TASKS, Value::Object(variables))
            .await
        {
            Ok(data) => data,
            Err(error) => {
                return request
                    .iter()
                    .map(|(task, _)| (task.clone(), error.clone()))
                    .collect();
            }
        };
        let mut refused = Vec::new();
        for (alias, task, item) in sent {
            let answered = match alias_answer(&data, &alias, doing) {
                Ok(answered) => answered
                    .and_then(|value| value.pointer("/projectV2Item/id"))
                    .and_then(Value::as_str),
                Err(error) => {
                    refused.push((task.clone(), error));
                    continue;
                }
            };
            match answered {
                Some(answered) if answered == item => {}
                Some(_) => refused.push((
                    task.clone(),
                    SourceError::Malformed {
                        message: format!(
                            "GitHub answered {alias} while {doing} with another project item"
                        ),
                    },
                )),
                None => refused.push((task.clone(), refused_alias(&data, &alias, doing))),
            }
        }
        refused
    }

    /// One [`graphql::WRITE_TASKS`] request of the issue updates of `chunk`, answering each task
    /// GitHub refused or answered about another issue.
    async fn send_issue_updates(
        &self,
        chunk: &[&(NativeId, Value)],
    ) -> Vec<(NativeId, SourceError)> {
        let Some((first, _)) = chunk.first() else {
            return Vec::new();
        };
        let mut variables = Self::unsent_task_writes(&first.0);
        for (slot, (task, fields)) in chunk.iter().enumerate() {
            let mut input = fields.clone();
            input["id"] = json!(task.0);
            variables.insert(format!("update{slot}"), input);
            variables.insert(format!("sendUpdate{slot}"), json!(true));
        }
        let doing = "updating several tasks together";
        let data = match self
            .graphql(graphql::WRITE_TASKS, Value::Object(variables))
            .await
        {
            Ok(data) => data,
            Err(error) => {
                return chunk
                    .iter()
                    .map(|(task, fields)| {
                        (task.clone(), self.refusing_people(fields, error.clone()))
                    })
                    .collect();
            }
        };
        let mut refused = Vec::new();
        for (slot, (task, fields)) in chunk.iter().enumerate() {
            let alias = format!("update{slot}");
            let answered = match alias_answer(&data, &alias, doing) {
                Ok(answered) => answered
                    .and_then(|value| value.pointer("/issue/id"))
                    .and_then(Value::as_str),
                Err(error) => {
                    refused.push((task.clone(), self.refusing_people(fields, error)));
                    continue;
                }
            };
            match answered {
                Some(answered) if answered == task.0 => {
                    let issue = data.get(&alias).and_then(|value| value.get("issue"));
                    // GitHub leaves a person it cannot assign off without refusing the alias,
                    // so this item is refused on its own answer, and the others stand.
                    if let Err(error) = self.assigned_as_asked(fields, issue) {
                        refused.push((task.clone(), error));
                        continue;
                    }
                    if let Some(issue) = issue {
                        self.record_written_issue(issue);
                    }
                }
                Some(_) => refused.push((
                    task.clone(),
                    SourceError::Malformed {
                        message: format!(
                            "GitHub answered {alias} while {doing} with another issue"
                        ),
                    },
                )),
                None => refused.push((
                    task.clone(),
                    self.refusing_people(fields, refused_alias(&data, &alias, doing)),
                )),
            }
        }
        refused
    }
}

/// Every person `updates` assign, each as often as one names them.
fn assigned<'a>(updates: impl Iterator<Item = &'a BatchUpdate>) -> Vec<String> {
    updates
        .filter_map(|each| each.update.assignees.clone())
        .flatten()
        .collect()
}
