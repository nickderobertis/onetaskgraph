//! This session's own board, and the namespace that holds the lane to it; why each session
//! has one is [`onetaskgraph_github_live::RUN_BOARD_PREFIX`]'s to say.
use super::{PollBackoff, github_pause, graphql_variables};
use onetaskgraph_github_live::{
    COPY_BOARD_DOCUMENT, DELETE_BOARD_DOCUMENT, TEMPLATE_DOCUMENT, TEMPLATE_ITEMS_DOCUMENT,
    run_board_stamp,
};
use serde_json::{Value, json};
use std::sync::Mutex;

/// The item count of a board, by number.
const BOARD_ITEMS_DOCUMENT: &str = "query LiveRunBoardItems($owner:String!,$number:Int!){repositoryOwner(login:$owner){... on ProjectV2Owner{projectV2(number:$number){id items(first:1){totalCount}}}}}";

/// How the copy's item count is read before the copy is refused as incomplete. GitHub copies a
/// board's draft items after it answers the mutation; this bounds the wait. Two minutes,
/// because a real copy has taken 36 seconds to reach 59 of its 60 drafts and was still one
/// short 24 seconds later, inside the [`LISTING_LAG`] a listing is known to run behind. A copy
/// has never been seen whole within its first few seconds, so it asks after four and backs off
/// to every sixteen: 10 reads at most where reading every two spent 60, for the reason
/// [`PollBackoff`] states.
pub const COPY_SETTLE_POLL: PollBackoff = PollBackoff {
    first: std::time::Duration::from_secs(4),
    longest: std::time::Duration::from_secs(16),
    bound: std::time::Duration::from_secs(120),
};

/// A board this session copied for itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunBoard {
    /// The copy's node id.
    pub id: String,
    /// The copy's number under the nominated owner.
    pub number: u32,
}

/// What this process may name on the account: the boards it copied for its own sessions,
/// and — only to copy it — the template. One process may run more than one session (the e2e
/// binary's asset and reconcile journeys are two tests of one binary), each on a copy of its
/// own; another process's copies are learned from the answers this one relays.
#[derive(Clone, Debug, Default)]
struct Namespace {
    own: Vec<RunBoard>,
    templates: Vec<(String, u32)>,
    /// Boards of other processes' sessions this one has seen answered: never to be named.
    foreign: Vec<(String, u32)>,
}

static NAMESPACE: Mutex<Option<Namespace>> = Mutex::new(None);

/// Refuses, before it is sent, a request whose variables name a board outside this process's
/// namespace — the template, other than to copy it, or another run's copy — by id or number.
pub fn admit(document: &str, variables: &Value) -> Result<(), String> {
    if document == TEMPLATE_DOCUMENT || document == COPY_BOARD_DOCUMENT {
        return Ok(());
    }
    let namespace = NAMESPACE.lock().unwrap();
    let Some(namespace) = namespace.as_ref() else {
        return Ok(());
    };
    // A later session in this process also counts the template before copying it.
    if document == TEMPLATE_ITEMS_DOCUMENT
        && namespace
            .templates
            .iter()
            .any(|(id, _)| variables.get("id").and_then(Value::as_str) == Some(id.as_str()))
    {
        return Ok(());
    }
    let own_number = |number: u32| namespace.own.iter().any(|board| board.number == number);
    // Once this process has a board of its own, a board it names by number or as `projectId`
    // is one of its own or it is refused, whether or not it was ever seen answered.
    if !namespace.own.is_empty() {
        if let Some(number) = variables.get("number").and_then(Value::as_u64)
            && !u32::try_from(number).is_ok_and(own_number)
        {
            return Err(format!(
                "refused before sending: this live session named board #{number}, which is not \
                 one this run copied for itself"
            ));
        }
        let mut projects = Vec::new();
        project_ids(variables, &mut projects);
        if let Some(project) = projects
            .iter()
            .find(|project| !namespace.own.iter().any(|board| board.id == **project))
        {
            return Err(format!(
                "refused before sending: this live session named board {project}, which is not \
                 one this run copied for itself"
            ));
        }
    }
    for (id, number) in namespace.templates.iter().chain(&namespace.foreign) {
        if !own_number(*number)
            && variables.get("number").and_then(Value::as_u64) == Some(u64::from(*number))
        {
            return Err(format!(
                "refused before sending: this live session named board #{number}, which is not \
                 one this run copied for itself"
            ));
        }
        if names(variables, id) {
            return Err(format!(
                "refused before sending: this live session named board {id}, which is not one \
                 this run copied for itself"
            ));
        }
    }
    Ok(())
}

/// Learns, from an answer, every run board that is not one of this process's.
pub fn learn(response: &Value) {
    let mut found = Vec::new();
    boards_in(response, &mut found);
    if found.is_empty() {
        return;
    }
    let mut namespace = NAMESPACE.lock().unwrap();
    let namespace = namespace.get_or_insert_with(Namespace::default);
    for (id, number) in found {
        if !namespace.own.iter().any(|board| board.id == id)
            && !namespace.foreign.iter().any(|(known, _)| *known == id)
        {
            namespace.foreign.push((id, number));
        }
    }
}

fn boards_in(value: &Value, found: &mut Vec<(String, u32)>) {
    match value {
        Value::Object(object) => {
            if let (Some(id), Some(number), Some(title)) = (
                object.get("id").and_then(Value::as_str),
                object.get("number").and_then(Value::as_u64),
                object.get("title").and_then(Value::as_str),
            ) && run_board_stamp(title).is_some()
                && let Ok(number) = u32::try_from(number)
            {
                found.push((id.to_owned(), number));
            }
            object.values().for_each(|child| boards_in(child, found));
        }
        Value::Array(items) => items.iter().for_each(|item| boards_in(item, found)),
        _ => {}
    }
}

/// Every `projectId` a request's variables carry, nested inputs included.
fn project_ids(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                match (key.as_str(), child) {
                    ("projectId", Value::String(id)) => found.push(id.clone()),
                    _ => project_ids(child, found),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| project_ids(item, found)),
        _ => {}
    }
}

fn names(value: &Value, id: &str) -> bool {
    match value {
        Value::String(text) => text == id,
        Value::Object(object) => object.values().any(|child| names(child, id)),
        Value::Array(items) => items.iter().any(|item| names(item, id)),
        _ => false,
    }
}

/// How an entry point sends one GraphQL document — its own accounting — and gets back the
/// whole answer: `(document, what it is for, variables)`.
pub trait Sender: AsyncFn(&'static str, &'static str, Value) -> Result<Value, String> {}
impl<F: AsyncFn(&'static str, &'static str, Value) -> Result<Value, String>> Sender for F {}

/// The main entry point's sender: the journey's own accounting.
pub fn main_sender(token: &str) -> impl Sender + '_ {
    async move |document, what, variables| graphql_variables(token, document, what, variables).await
}

/// Copies the template `template` of `owner` into a board of this session's own, titled
/// with `stamp`, and waits until GitHub holds the copy's draft items; from here on every lane
/// request is held to that board.
pub async fn copy(
    send: &impl Sender,
    owner: &str,
    template: u32,
    stamp: &str,
) -> Result<RunBoard, String> {
    let title = onetaskgraph_github_live::run_board_title(
        onetaskgraph_github_live::RunStamp::read(stamp)
            .ok_or_else(|| format!("{stamp:?} is not a stamp a live session writes"))?,
    );
    let found = send(
        TEMPLATE_DOCUMENT,
        "live template lookup",
        json!({"owner":owner,"number":template}),
    )
    .await?;
    let owner_id = found
        .pointer("/data/repositoryOwner/id")
        .and_then(Value::as_str)
        .filter(|id| usable_id(id))
        .ok_or_else(|| format!("GH_PROJECTS_OWNER={owner} names no owner this credential can see"))?
        .to_owned();
    let template_id = found
        .pointer("/data/repositoryOwner/projectV2/id")
        .and_then(Value::as_str)
        .filter(|id| usable_id(id))
        .ok_or_else(|| {
            format!(
                "GH_PROJECTS_OWNER={owner} with GH_PROJECTS_NUMBER={template} names no project \
                 this credential can see"
            )
        })?
        .to_owned();
    let _total = found
        .pointer("/data/repositoryOwner/projectV2/items/totalCount")
        .and_then(Value::as_u64)
        .ok_or("GitHub did not answer the template item count")?;
    // Only draft items travel with copyProjectV2; issues and pull requests stay behind.
    let expected = count_drafts(send, &template_id).await?;
    let target = Target {
        owner,
        owner_id: &owner_id,
        template,
        template_id: &template_id,
        title: &title,
        expected,
    };
    // GitHub has made a copy that settled one draft short and stayed there (run 42872346902:
    // 59 of 60 for two minutes) while copies of the same template on either side of it were
    // whole, so a copy that stops short is deleted and the template copied once more; any
    // other refusal, or a second copy short too, ends the session.
    match copy_once(send, &target).await {
        Err(Copied::Short(first)) => copy_once(send, &target).await.map_err(|again| {
            format!(
                "{first}; it was deleted and the template copied again, and that copy failed \
                 too: {}",
                again.said()
            )
        }),
        result => result.map_err(Copied::said),
    }
}

/// What one copy is made from and must hold.
struct Target<'a> {
    owner: &'a str,
    owner_id: &'a str,
    template: u32,
    template_id: &'a str,
    title: &'a str,
    expected: u64,
}

/// Why one copy was not this session's board.
enum Copied {
    /// It settled below the template's draft count, and was deleted.
    Short(String),
    /// It was not made, was answered unusably, never settled, could not be counted, or
    /// could not be deleted: copying again would not help.
    Refused(String),
}

impl Copied {
    fn said(self) -> String {
        match self {
            Self::Short(said) | Self::Refused(said) => said,
        }
    }
}

/// One copy of the template, waited on until it holds every draft.
async fn copy_once(send: &impl Sender, target: &Target<'_>) -> Result<RunBoard, Copied> {
    let Target {
        owner,
        owner_id,
        template,
        template_id,
        title,
        expected,
    } = *target;
    let copied = send(
        COPY_BOARD_DOCUMENT,
        "live board copy",
        json!({"input":{"projectId":template_id,"ownerId":owner_id,"title":title,"includeDraftIssues":true}}),
    )
    .await
    .map_err(Copied::Refused)?;
    let board = copied.pointer("/data/copyProjectV2/projectV2");
    let answered = board
        .and_then(|board| board.get("title"))
        .and_then(Value::as_str);
    if answered != Some(title) {
        return Err(Copied::Refused(format!(
            "GitHub answered the live board copy titled {answered:?}, not {title:?}"
        )));
    }
    let (Some(id), Some(number)) = (
        board
            .and_then(|board| board.get("id"))
            .and_then(Value::as_str),
        board
            .and_then(|board| board.get("number"))
            .and_then(Value::as_u64)
            // A board's number is a GraphQL `Int`, and every later request sends it as one.
            .and_then(|number| i32::try_from(number).ok())
            .and_then(|number| u32::try_from(number).ok()),
    ) else {
        return Err(Copied::Refused(
            "GitHub did not answer the live board copy with its id and number".into(),
        ));
    };
    if !usable_id(id) || id == template_id || number == 0 || number == template {
        return Err(Copied::Refused(format!(
            "the live board copy answered an unusable board: {id:?} #{number}"
        )));
    }
    let board = RunBoard {
        id: id.to_owned(),
        number,
    };
    {
        let mut namespace = NAMESPACE.lock().unwrap();
        let namespace = namespace.get_or_insert_with(Namespace::default);
        // The copy's own answer named it, and taught `learn` it was some run's: it is ours.
        namespace.foreign.retain(|(known, _)| *known != board.id);
        namespace.own.push(board.clone());
        if !namespace
            .templates
            .iter()
            .any(|(known, _)| *known == template_id)
        {
            namespace.templates.push((template_id.to_owned(), template));
        }
    }
    // GitHub copies the draft items after it answers; the session starts once they are there.
    // A copy that never settles, or whose count cannot be read, is this session's board all
    // the same, and is deleted before the refusal is reported.
    match settle(send, owner, &board, expected, &copied).await {
        Ok(()) => Ok(board),
        Err(error) => {
            let short = error.short;
            let error = error.said;
            match delete(send, &board).await {
                Ok(()) if short => Err(Copied::Short(error)),
                Ok(()) => Err(Copied::Refused(error)),
                Err(deleted) => Err(Copied::Refused(format!(
                    "{error}; additionally, the copy was not deleted: {deleted}"
                ))),
            }
        }
    }
}

/// Why a copy did not settle, and whether it stopped short of the template's draft count:
/// its last two counts agreed on a number of drafts above none and below that count.
struct Unsettled {
    said: String,
    short: bool,
}

/// What GitHub answered the copy and each of its count reads, verbatim and in order, so a
/// refusal states the cause from answers already received rather than from a request more.
fn answered(copied: &Value, reads: &[Value]) -> String {
    let reads: Vec<String> = reads
        .iter()
        .enumerate()
        .map(|(read, answer)| format!("read {}: {answer}", read + 1))
        .collect();
    format!(
        "GitHub answered the copy {copied} and its count reads [{}]",
        reads.join(", ")
    )
}

async fn settle(
    send: &impl Sender,
    owner: &str,
    board: &RunBoard,
    expected: u64,
    copied: &Value,
) -> Result<(), Unsettled> {
    let number = board.number;
    let mut counts = Vec::new();
    let mut reads = Vec::new();
    let sleeps = COPY_SETTLE_POLL.sleeps();
    for read in 0..=sleeps.len() {
        if read > 0 {
            github_pause(sleeps[read - 1]).await;
        }
        let answer = send(
            BOARD_ITEMS_DOCUMENT,
            "live board copy item count",
            json!({"owner":owner,"number":number}),
        )
        .await
        .map_err(|said| Unsettled {
            said: format!(
                "{said}, on read {} of the live board copy #{number}; {}",
                read + 1,
                answered(copied, &reads)
            ),
            short: false,
        })?;
        let items = answer
            .pointer("/data/repositoryOwner/projectV2/items/totalCount")
            .and_then(Value::as_u64);
        counts.push(items);
        reads.push(answer);
        if items == Some(expected) && counts.iter().rev().nth(1) == Some(&Some(expected)) {
            return Ok(());
        }
    }
    let last = counts.last().copied().flatten();
    Err(Unsettled {
        said: format!(
            "the live board copy #{number} did not settle across {} reads in {}s \
             (observed item counts {counts:?}); template holds {expected} draft items; {}",
            counts.len(),
            COPY_SETTLE_POLL.bound.as_secs(),
            answered(copied, &reads)
        ),
        short: last.is_some_and(|last| last > 0 && last < expected)
            && counts.iter().rev().nth(1) == Some(&last),
    })
}

/// How long GitHub's item listing has been seen to lag a draft's create: about twenty
/// seconds after a fill, its listing still left the newest out. A count is decided on only
/// once two reads this far apart agree.
const LISTING_LAG: std::time::Duration = std::time::Duration::from_secs(30);

/// The template's draft items, counted until two counts `LISTING_LAG` apart agree, so a count
/// read while GitHub's listing still lags a write is never what a fill is decided on.
async fn settled_drafts(send: &impl Sender, id: &str) -> Result<u64, String> {
    const READS: usize = 6;
    let mut last = count_drafts(send, id).await?;
    for _ in 1..READS {
        github_pause(LISTING_LAG).await;
        let now = count_drafts(send, id).await?;
        if now == last {
            return Ok(now);
        }
        last = now;
    }
    Err(format!(
        "the template's draft count did not settle across {READS} reads {}s apart (last {last})",
        LISTING_LAG.as_secs()
    ))
}

/// One count of the template's draft items, every page of its listing read.
async fn count_drafts(send: &impl Sender, id: &str) -> Result<u64, String> {
    const LISTING_PAGES: usize = 1_000;
    let mut drafts = 0u64;
    let mut after = Value::Null;
    for listed in 1..=LISTING_PAGES {
        let page = send(
            TEMPLATE_ITEMS_DOCUMENT,
            "live template items",
            json!({"id":id,"after":after}),
        )
        .await?;
        let items = page
            .pointer("/data/node/items")
            .ok_or("the template's items were not reported")?;
        for node in items["nodes"]
            .as_array()
            .ok_or("the template's item nodes were not reported")?
        {
            // `null` content is an item this credential cannot see, which is no draft; any
            // other content has to say what it is, or the count could not be trusted.
            match node.get("content") {
                Some(Value::Null) => {}
                Some(content) => match content.get("__typename").and_then(Value::as_str) {
                    Some("DraftIssue") => drafts += 1,
                    Some(_) => {}
                    None => {
                        return Err(format!(
                            "the template's item listing answered an item without its type: {node}"
                        ));
                    }
                },
                None => {
                    return Err(format!(
                        "the template's item listing answered an item without its content: {node}"
                    ));
                }
            }
        }
        match items
            .pointer("/pageInfo/hasNextPage")
            .and_then(Value::as_bool)
        {
            Some(false) => break,
            Some(true) => {}
            None => return Err("the template's item listing reported no hasNextPage".into()),
        }
        let next = items
            .pointer("/pageInfo/endCursor")
            .and_then(Value::as_str)
            .filter(|next| !next.is_empty())
            .ok_or("the template's item listing reported no endCursor")?;
        if after.as_str() == Some(next) {
            return Err("the template's item listing did not advance".into());
        }
        after = json!(next);
        if listed == LISTING_PAGES {
            return Err(format!(
                "the template's item listing ran past {LISTING_PAGES} pages"
            ));
        }
    }
    Ok(drafts)
}

/// Whether GitHub answered an id this lane may put into a later request.
fn usable_id(id: &str) -> bool {
    !id.is_empty() && !id.chars().any(char::is_control)
}

/// Deletes this session's board, and with it every item and field it held.
pub async fn delete(send: &impl Sender, board: &RunBoard) -> Result<(), String> {
    let answer = send(
        DELETE_BOARD_DOCUMENT,
        "live board deletion",
        json!({"input":{"projectId":board.id}}),
    )
    .await?;
    if answer
        .pointer("/data/deleteProjectV2/projectV2/id")
        .and_then(Value::as_str)
        != Some(board.id.as_str())
    {
        return Err(format!(
            "GitHub did not confirm deleting live board #{}",
            board.number
        ));
    }
    Ok(())
}

/// Deletes the board when dropped unless [`Guard::disarm`] was called: the way out of a
/// session that panicked anywhere between the copy and its own cleanup.
pub struct Guard {
    token: String,
    board: Mutex<Option<RunBoard>>,
}

impl Guard {
    pub fn new(token: &str, board: &RunBoard) -> Self {
        Self {
            token: token.to_owned(),
            board: Mutex::new(Some(board.clone())),
        }
    }

    /// Disarms the guard: the session's own cleanup has asked for the board's deletion, and
    /// reports what came of it itself.
    pub fn disarm(&self) {
        *self.board.lock().unwrap() = None;
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let Some(board) = self.board.lock().unwrap().take() else {
            return;
        };
        let token = self.token.clone();
        // A fresh runtime on a thread of its own: this may run while a runtime unwinds.
        let outcome = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| error.to_string())?
                .block_on(delete(&main_sender(&token), &board))
        })
        .join();
        match outcome {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                eprintln!("the live board copy was not deleted after a failure: {error}");
            }
            Err(_) => eprintln!("the live board copy's deletion panicked after a failure"),
        }
    }
}

/// The variable asking the main entry point for the operator's template setup instead of its
/// journey: `dry-run` reports, `fill` writes. See `just github-live-template`.
pub const TEMPLATE_VARIABLE: &str = "ONETASKGRAPH_GITHUB_TEMPLATE";

/// What [`TEMPLATE_VARIABLE`] asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemplateSetup {
    /// Count the template's draft items and say what filling would add; write nothing.
    DryRun,
    /// Add draft items until the template holds [`onetaskgraph_github_live::TEMPLATE_DRAFTS`].
    Fill,
}

impl TemplateSetup {
    /// `None` when the variable is unset: the entry point runs its journey.
    pub fn read() -> Result<Option<Self>, String> {
        match std::env::var(TEMPLATE_VARIABLE) {
            Err(std::env::VarError::NotPresent) => Ok(None),
            Ok(value) => Self::parse(&value).map(Some),
            Err(std::env::VarError::NotUnicode(_)) => {
                Err(format!("{TEMPLATE_VARIABLE} must be dry-run or fill"))
            }
        }
    }

    /// The setup `value` names.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "dry-run" => Ok(Self::DryRun),
            "fill" => Ok(Self::Fill),
            _ => Err(format!(
                "{TEMPLATE_VARIABLE} must be dry-run or fill, not {value:?}"
            )),
        }
    }
}

/// The operator's one-time setup of the nominated template every session copies: it counts
/// the template's draft items — the only items a copy carries — and, filling, adds draft items
/// titled [`onetaskgraph_github_live::TEMPLATE_DRAFT_TITLE`], one a second, until it holds
/// [`onetaskgraph_github_live::TEMPLATE_DRAFTS`]. Idempotent: a template already holding that
/// many is left as it is. A template holding more drafts than the registered workload's board
/// is reported, never trimmed. Returns one line per finding.
pub async fn setup_template(
    send: &impl Sender,
    owner: &str,
    template: u32,
    setup: TemplateSetup,
) -> Result<Vec<String>, String> {
    use onetaskgraph_github_live::{
        ADD_DRAFT_DOCUMENT, TEMPLATE_DRAFT_TITLE, TEMPLATE_DRAFTS, quota::reference_workload,
    };
    let found = send(
        TEMPLATE_DOCUMENT,
        "live template lookup",
        json!({"owner":owner,"number":template}),
    )
    .await?;
    let id = found
        .pointer("/data/repositoryOwner/projectV2/id")
        .and_then(Value::as_str)
        .filter(|id| usable_id(id))
        .ok_or_else(|| format!("{owner} has no board #{template} this credential can see"))?
        .to_owned();
    let drafts = settled_drafts(send, &id).await?;
    let ceiling = reference_workload().initial_items;
    let mut report = vec![format!("template #{template} holds {drafts} draft items")];
    if drafts > ceiling {
        report.push(format!(
            "template #{template} holds more than the {ceiling} items the registered workload \
             measured; remove draft items by hand — nothing here deletes from the template"
        ));
        return Ok(report);
    }
    let missing = TEMPLATE_DRAFTS.saturating_sub(drafts);
    match (setup, missing) {
        (_, 0) => report.push("nothing to add".into()),
        (TemplateSetup::DryRun, _) => report.push(format!(
            "would add {missing} draft items titled {TEMPLATE_DRAFT_TITLE:?}, reaching {TEMPLATE_DRAFTS}"
        )),
        (TemplateSetup::Fill, _) => {
            for added in 0..missing {
                if added > 0 {
                    github_pause(std::time::Duration::from_secs(1)).await;
                }
                let answer = send(
                    ADD_DRAFT_DOCUMENT,
                    "live template draft",
                    json!({"input":{"projectId":id,"title":TEMPLATE_DRAFT_TITLE}}),
                )
                .await?;
                if answer
                    .pointer("/data/addProjectV2DraftIssue/projectItem/id")
                    .and_then(Value::as_str)
                    .is_none_or(str::is_empty)
                {
                    return Err(format!(
                        "GitHub did not answer draft item {} of {missing} with its id; {added} \
                         were added before it — run the dry run to count what the template holds",
                        added + 1
                    ));
                }
            }
            report.push(format!("added {missing} draft items, reaching {TEMPLATE_DRAFTS}"));
            // GitHub lists a draft some seconds after it answers its create: say what the
            // template settles at, so a re-run is read against the settled count.
            let settled = settled_drafts(send, &id).await?;
            report.push(format!("template #{template} now lists {settled} draft items"));
        }
    }
    Ok(report)
}
