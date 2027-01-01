//! Reading a whole plan at once — `Engine::read_project`, `held_project`, `check_reading` and
//! `project attestation check-all` — over the loopback board: what this host holds stands for
//! what has not moved, and nothing that has is ever read as if it had not.
//!
//! Every answer is compared with what the separate reads and single checks say of the same
//! board with nothing held, so a journey fails on any difference and not only on one it looked
//! for. The unchanged case, which `plan-read-seconds` is taken from, is `read_seconds.rs`'s.

use super::plan_board::{
    DESIGN, PROJECT, PlanBoard, SETTLED, Shape, answered, block_on, checked, design, id, issue,
    separately,
};
use onetaskgraph_e2e_support::fixtures::labelled;
use onetaskgraph_e2e_support::{reading_told, readings};
use onetaskgraph_github_projects::graphql;
use serde_json::{Value, json};

const SMALL: Shape = Shape {
    others: 30,
    tasks: 3,
    body: 900,
};

const LIGHT: &str = "reading what moved in a project";
const MOVED: &str = "reading the items of a project that moved";
const WHOLE: &str = "reading a project whole";

/// A small plan reviewed and approved, and held by this host from a read made once every time on
/// the board had settled.
fn held() -> PlanBoard {
    let board = PlanBoard::new(&SMALL).reviewed(SMALL.tasks);
    board.github.pass_time(SETTLED);
    board.read();
    board
}

/// A reading of the plan is what the separate reads and single checks say of the board now.
#[track_caller]
fn agrees(board: &PlanBoard, what: &str) -> Vec<&'static str> {
    agrees_with(board, what, &separately(board))
}

/// [`agrees`], with what was `said` separately of a board nobody has changed since: it takes a
/// process for each record and kind, so a journey reading one state again asks for it once.
#[track_caller]
fn agrees_with(board: &PlanBoard, what: &str, said: &(Value, Vec<Value>)) -> Vec<&'static str> {
    let (reading, sent) = board.sending(|| board.read());
    let (separate, entries) = said;
    readings::assert_told_alike(what, &reading_told!(reading), separate);
    readings::assert_told_alike(
        &format!("{what}, checked"),
        &Value::from(checked(board, &reading)),
        &Value::from(entries.clone()),
    );
    sent
}

/// One change somebody else makes on the board: its name, the change, and the requests reading
/// it takes.
type Change = (&'static str, fn(&PlanBoard), &'static [&'static str]);

const ONE: &[&str] = &[LIGHT];
const TWO: &[&str] = &[LIGHT, MOVED];

const CHANGES: &[Change] = &[
    ("nothing", |_| {}, ONE),
    (
        "a task's title",
        |board| board.github.edit_title("STEP-2", "Step 2, said again"),
        TWO,
    ),
    (
        "a task's body",
        |board| board.github.edit_text("STEP-2", "Another thing to do."),
        TWO,
    ),
    (
        "a dependency added",
        |board| {
            board
                .github
                .block("STEP-3", &["STEP-2".into(), "STEP-1".into()])
        },
        ONE,
    ),
    (
        "a dependency removed",
        |board| board.github.unblock("STEP-3", "STEP-2"),
        ONE,
    ),
    (
        "a dependency on another plan's task",
        |board| {
            board
                .github
                .block("STEP-3", &["STEP-2".into(), "OTHER-3".into()])
        },
        TWO,
    ),
    (
        "a task's status",
        |board| board.github.move_card("STEP-1", "In Progress"),
        TWO,
    ),
    (
        "a task closed",
        |board| board.github.close("STEP-1", Some("COMPLETED")),
        TWO,
    ),
    (
        "a board field of a task",
        |board| board.github.set_origin_field("STEP-1", "elsewhere:STEP-1"),
        TWO,
    ),
    (
        "a status option renamed",
        |board| board.github.rename_status_option("Todo", "To do"),
        TWO,
    ),
    (
        "a task's labels",
        |board| board.github.set_labels("STEP-1", &["L-plan"]),
        TWO,
    ),
    (
        "a label renamed",
        |board| board.github.rename_label("L-plan", "planned"),
        ONE,
    ),
    (
        "the project's description",
        |board| board.github.edit_text(PROJECT, "For something else."),
        TWO,
    ),
    (
        "the design",
        |board| board.github.edit_text(DESIGN, "Another design."),
        TWO,
    ),
    (
        "the design's title",
        |board| board.github.edit_title(DESIGN, &labelled("Another title")),
        TWO,
    ),
    (
        "the design's image",
        |board| {
            let (body, slot) = design("The same words.", &"b".repeat(64));
            board.github.edit_body(
                DESIGN,
                &format!("{body}\n\n<!-- onetaskgraph.metadata\n{slot}\n-->"),
            );
        },
        TWO,
    ),
    (
        "a task added",
        |board| {
            board.github.add_items(vec![issue(
                "STEP-9",
                "One more step",
                Some(PROJECT),
                "Something nobody reviewed.",
                &json!({"plan.area": "reads"}),
            )]);
        },
        TWO,
    ),
    (
        "a task taken out",
        |board| board.github.file_under("STEP-3", None),
        ONE,
    ),
    (
        "a task taken off the board",
        |board| board.github.take_off_the_board("STEP-3"),
        TWO,
    ),
    (
        "an approval added",
        |board| {
            let first = board.github.comments_on(DESIGN)[0]["body"]
                .as_str()
                .unwrap()
                .replace("\"actor\": \"ada\"", "\"actor\": \"grace\"");
            board.github.add_comment(DESIGN, &first);
        },
        ONE,
    ),
    (
        "the approval withdrawn",
        |board| {
            let comment = board.github.comments_on(DESIGN)[0]["id"].clone();
            board.github.delete_comment(comment.as_str().unwrap());
        },
        ONE,
    ),
    (
        "somebody's remark on the design",
        |board| {
            board.github.add_comment_by(DESIGN, "Looks right.", "grace");
        },
        ONE,
    ),
];

#[test]
fn any_one_change_somebody_else_makes_is_read_as_the_board_holds_it() {
    std::thread::scope(|scope| {
        for changes in CHANGES.chunks(CHANGES.len().div_ceil(4)) {
            scope.spawn(move || {
                for (what, change, sends) in changes {
                    let board = held();
                    change(&board);
                    let said = separately(&board);
                    assert_eq!(
                        agrees_with(&board, what, &said),
                        *sends,
                        "{what}: what it was read with"
                    );
                    // Once every time has settled again, what was read stands like the rest.
                    board.github.pass_time(SETTLED);
                    agrees_with(&board, what, &said);
                    assert_eq!(
                        agrees_with(&board, what, &said),
                        ONE,
                        "{what}: and is then held"
                    );
                }
            });
        }
    });
}

#[test]
fn a_board_without_a_field_nothing_sits_in_is_still_one_light_read() {
    let board = held();
    board.github.without_priority_field();
    assert_eq!(agrees(&board, "no Priority field"), ONE);
}

#[test]
fn a_body_changed_in_the_second_it_was_read_is_read_again() {
    let board = PlanBoard::new(&SMALL).reviewed(SMALL.tasks);
    board.github.read_as_it_changes(true);
    board.github.hold_clock();
    board.github.edit_text("STEP-2", "First.");
    let before = board.read();
    board
        .github
        .edit_text("STEP-2", "Then this, in the same second.");
    board.github.release_clock();
    board.github.read_as_it_changes(false);
    // Its time is the one held, so nothing but the rule tells the two apart — and because the
    // time was never trusted, the body is asked for with the rest.
    assert_eq!(agrees(&board, "the same second"), ONE);
    assert_ne!(
        reading_told!(before)["tasks"],
        reading_told!(board.read())["tasks"]
    );
}

#[test]
fn a_far_end_whose_kind_changed_is_read_as_what_it_now_is() {
    let board = held();
    board.github.add_items(vec![issue(
        "OUT-1",
        "Something elsewhere",
        None,
        "Not in this plan.",
        &json!({}),
    )]);
    board
        .github
        .block("STEP-3", &["STEP-2".into(), "OUT-1".into()]);
    board.github.pass_time(SETTLED);
    assert_eq!(agrees(&board, "an outside far end"), TWO);
    assert_eq!(agrees(&board, "the same again"), ONE);
    board
        .github
        .set_metadata("OUT-1", "onetaskgraph.item_kind", json!("project"));
    assert_eq!(agrees(&board, "the far end made a project"), TWO);
}

/// The file this host holds the plan in.
fn plan_file(board: &PlanBoard) -> std::path::PathBuf {
    let directory = board.cache.join("plans-v1");
    std::fs::read_dir(&directory)
        .expect("plans are held")
        .map(|file| file.unwrap().path())
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("plan-"))
        })
        .expect("the plan is held")
}

#[test]
fn a_plan_held_unreadably_is_read_whole_and_nothing_is_answered_as_held() {
    let board = held();
    let said = separately(&board);
    let path = plan_file(&board);
    let whole = std::fs::read(&path).unwrap();
    let line = whole.iter().position(|byte| *byte == b'\n').unwrap();
    let mut header: Value = serde_json::from_slice(&whole[..line]).unwrap();
    header["schema"] = json!(0);
    let mut another_release = header.to_string().into_bytes();
    another_release.extend_from_slice(&whole[line..]);
    for (what, bytes) in [
        ("cut short", whole[..whole.len() - 7].to_vec()),
        ("torn, at its full length", {
            let mut torn = whole.clone();
            let end = torn.len();
            torn[end - 600..].fill(0);
            torn
        }),
        ("emptied", Vec::new()),
        ("not a plan", b"{\"remote\": 3}\nnothing".to_vec()),
        ("another release's", another_release),
    ] {
        std::fs::write(&path, bytes).unwrap();
        assert!(board.held().is_none(), "{what}: nothing readable is held");
        assert_eq!(agrees_with(&board, what, &said), [WHOLE], "{what}");
        assert_eq!(
            agrees_with(&board, what, &said),
            ONE,
            "{what}: and is then held"
        );
    }
    // The context the plugin keeps is its own to read, and one it cannot is nothing held.
    let mut header: Value = serde_json::from_slice(&whole[..line]).unwrap();
    header["held"]["whole"]["context"] = json!({"items": 7});
    let mut odd = header.to_string().into_bytes();
    odd.extend_from_slice(&whole[line..]);
    std::fs::write(&path, odd).unwrap();
    assert_eq!(
        agrees_with(&board, "a context no build wrote", &said),
        [WHOLE]
    );

    // What the store keeps, it clears: nothing of a plan is left behind.
    answered(&board.timed(&["cache", "clear", "--json"], ""));
    assert!(
        std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .next()
            .is_none(),
        "a cleared cache holds no plan"
    );
    assert!(board.held().is_none());
}

#[test]
fn a_held_plan_is_the_last_one_read_and_asks_the_board_nothing() {
    let board = PlanBoard::new(&SMALL);
    let (nothing, sent) = board.sending(|| board.held());
    assert!(nothing.is_none(), "nothing was ever read here");
    assert!(sent.is_empty(), "{sent:?}");

    let read = board.read();
    board.github.edit_text("STEP-1", "Changed since.");
    let (held, sent) = board.sending(|| board.held());
    let held = held.expect("the plan is held");
    assert!(sent.is_empty(), "{sent:?}");
    assert_eq!(
        reading_told!(held),
        reading_told!(read),
        "true then, perhaps not now"
    );
    assert_ne!(
        reading_told!(held)["tasks"],
        reading_told!(board.read())["tasks"]
    );

    // An approval recorded here, and then undone here, is in it, with the board still unasked.
    let key = board.snapshot(&[]);
    board.approved(&key);
    let approvals = |reading| {
        checked(&board, reading)
            .into_iter()
            .filter(|entry| entry[0] == "board:DESIGN-1" && entry[1] == "design-approval")
            .map(|entry| entry[2].clone())
            .collect::<Vec<_>>()
    };
    let (held, sent) = board.sending(|| board.held().unwrap());
    assert!(sent.is_empty(), "{sent:?}");
    assert_eq!(approvals(&held), [json!("valid")]);
    // A kind only a comment carries is among those the plan is approved under.
    let kinds: Vec<String> = held
        .attestation_kinds()
        .iter()
        .map(|kind| kind.as_str().to_owned())
        .collect();
    assert_eq!(kinds, ["design-approval"]);
    answered(&board.decided("undo", &key));
    assert_eq!(approvals(&board.held().unwrap()), [json!("absent")]);
}

#[test]
fn a_check_of_a_plans_reviews_keeps_what_a_private_source_last_said_of_it() {
    let board = held();
    board.github.set_metadata(
        "STEP-2",
        "onetaskgraph.copied_destination_version",
        json!("sha256:00"),
    );
    let recording = json!({"plugin": "in-memory", "config": {"tasks": [{
        "id": "V-1", "title": "Something private", "labels": [],
        "status": {"category": "todo", "name": "Todo"},
        "metadata": {"onetaskgraph.depended_on_by": {
            "board:STEP-2": {"id": "board:STEP-2", "kind": "task"}}},
    }]}});
    let silent = json!({"plugin": "in-memory", "config": {"tasks": []}});
    // Its credential is nowhere, so it cannot be asked.
    let unreachable = json!({"plugin": "github-projects", "config": {
        "owner": "nobody", "project_number": 1, "token_env": "NO_SUCH_TOKEN"}});
    // What STEP-2 waits on in the vault, and whether the vault's word on it is missing.
    let said = |reading: &onetaskgraph_core::ProjectReading| {
        let step = id("STEP-2");
        let edges = reading.edges_of(&step);
        let waits = edges
            .iter()
            .any(|edge| edge.to.id.to_string() == "vault:V-1");
        (waits, reading.unanswered.contains_key(&step))
    };
    for (vault, then, last) in [
        (&recording, &silent, (true, false)),
        (&unreachable, &recording, (false, true)),
    ] {
        board.with_vault(vault);
        assert_eq!(said(&board.read()), last);
        // The board has moved, so the check holds a new reading, and the vault would now say
        // otherwise: what it said is what a launch finds held until one asks it again.
        board.with_vault(then);
        board
            .github
            .edit_title("STEP-1", &format!("After {last:?}"));
        let answer = board.timed(
            &[
                "project",
                "attestation",
                "check-all",
                "board:PLAN-1",
                "--require",
                "plan-review=bar-1",
                "--json",
            ],
            "",
        );
        let answer: Value = serde_json::from_slice(&answer.output.stdout).expect("JSON");
        assert_eq!(
            answer["entries"].as_array().map(Vec::len),
            Some(5),
            "{answer}"
        );
        let held = board.held().expect("the plan is held");
        assert_eq!(held.tasks[0].item.title, format!("After {last:?}"));
        assert_eq!(said(&held), last);
        assert_ne!(
            said(&board.read()),
            last,
            "a read of the plan asks it again"
        );
    }
}

#[test]
fn a_plan_of_more_items_than_a_page_is_read_whole_and_then_light() {
    // Held past one page whole, and then past one page light.
    for (tasks, whole, light) in [(60, 2, 1), (120, 3, 2)] {
        let board = PlanBoard::new(&Shape {
            others: 0,
            tasks,
            body: 200,
        });
        board.github.pass_time(SETTLED);
        let (reading, sent) = board.sending(|| board.read());
        assert_eq!(reading.tasks.len(), tasks);
        assert_eq!(sent, vec![WHOLE; whole], "{tasks} tasks, nothing held");
        let (again, sent) = board.sending(|| board.read());
        assert_eq!(reading_told!(again), reading_told!(reading));
        assert_eq!(sent, vec![LIGHT; light], "{tasks} tasks, held");
        // The last of them, which only the last page names, is read as it now is.
        board
            .github
            .edit_text(&format!("STEP-{tasks}"), "Changed on the last page.");
        let changed = board.read();
        assert_eq!(
            changed.tasks[tasks - 1].item.content.as_deref(),
            Some("Changed on the last page.")
        );
        assert_eq!(changed.tasks[..tasks - 1], reading.tasks[..tasks - 1]);
    }
}

#[test]
fn a_task_blocked_by_more_than_a_page_carries_every_edge() {
    let board = PlanBoard::new(&Shape {
        others: 70,
        tasks: 3,
        body: 200,
    });
    // One of this plan's and fifty-five of other plans', whose every tenth item is a project: a
    // page of blockers is fifty, and each task of this plan is read by a process of its own.
    let blockers: Vec<String> = std::iter::once("STEP-2".to_owned())
        .chain(
            (0..70)
                .filter(|n| n % 10 != 0)
                .take(55)
                .map(|n| format!("OTHER-{n}")),
        )
        .collect();
    board.github.block("STEP-3", &blockers);
    board.github.pass_time(SETTLED);
    let said = separately(&board);
    for what in ["with nothing held", "and held"] {
        let reading = board.read();
        let edges = reading.edges_of(&id("STEP-3"));
        for blocker in &blockers {
            assert!(
                edges.iter().any(|edge| edge.to.id == id(blocker)),
                "{what}: {blocker} is among {} edges",
                edges.len()
            );
        }
        agrees_with(&board, what, &said);
    }
}

#[test]
fn a_reading_checked_after_a_newer_one_leaves_nothing_of_itself_behind() {
    let board = held();
    let old = board.read();
    board
        .github
        .edit_text("STEP-2", "Changed after that reading.");
    board.github.pass_time(SETTLED);
    board.read();
    // The old reading's reviews still hold of the old reading, and its digests are not taken for
    // the newer plan's.
    let stood = checked(&board, &old);
    let review = |entries: &[Value]| -> Value {
        entries
            .iter()
            .find(|entry| entry[0] == "board:STEP-2" && entry[1] == "plan-review")
            .expect("the task's review")[2]
            .clone()
    };
    assert_eq!(review(&stood), "valid");
    agrees(&board, "after an older reading was checked");
    assert_eq!(review(&checked(&board, &board.read())), "void");
}

#[cfg(unix)]
#[test]
fn a_plan_that_cannot_be_held_is_read_right_and_held_again_once_it_can_be() {
    use std::os::unix::fs::PermissionsExt as _;
    let board = held();
    let directory = board.cache.join("plans-v1");
    let allow = |mode| {
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    allow(0o555);
    board
        .github
        .edit_text("STEP-1", "Changed while nothing could be held.");
    agrees(&board, "a directory nothing can be written to");
    assert!(
        board.held().is_none(),
        "what could not be replaced is no longer the plan, and is not answered as it"
    );
    allow(0o755);
    agrees(&board, "and one that can");
    assert!(board.held().is_some());
}

#[test]
fn clearing_a_cache_leaves_another_boards_plans() {
    let board = held();
    let other = PlanBoard::holding_in(&SMALL, Some(board.cache.clone()));
    other.github.pass_time(SETTLED);
    let read = other.read();
    answered(&board.timed(&["cache", "clear", "--json"], ""));
    assert!(board.held().is_none(), "this board's is cleared");
    let stands = other.held().expect("the other's stands");
    assert_eq!(reading_told!(stands), reading_told!(read));
}

#[test]
fn a_plan_that_is_not_there_is_refused_by_name() {
    let board = PlanBoard::new(&SMALL);
    let refused = block_on(board.engine().read_project(&id("NOWHERE"))).unwrap_err();
    assert!(
        matches!(
            refused,
            onetaskgraph_core::EngineError::NoSuchProject { .. }
        ),
        "{refused}"
    );
    // A task is no project, and nothing of one is held as if it were.
    let refused = block_on(board.engine().read_project(&id("STEP-1"))).unwrap_err();
    assert!(
        matches!(
            refused,
            onetaskgraph_core::EngineError::NoSuchProject { .. }
        ),
        "{refused}"
    );
}

#[test]
fn a_light_read_of_an_unchanged_plan_asks_for_no_body() {
    let board = held();
    let mark = board.github.served_count();
    board.read();
    let asked = board.github.served_since(mark);
    assert_eq!(asked.len(), 1, "{asked:?}");
    let sent = graphql::without_reported_cost(&asked[0].0).unwrap_or(asked[0].0.clone());
    assert_eq!(graphql::inventoried(&sent), graphql::PLAN_LIGHT);
    // The one body it selects is each comment's, of the document alone.
    assert_eq!(sent.matches(" body").count(), 1, "{sent}");
    assert!(!sent.contains("PlanItem"), "{sent}");
}
