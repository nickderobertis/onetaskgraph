//! What approving a design costs the person waiting for it: ten `document approval record`, each
//! of a design nobody has approved yet, under the key this host made from what it holds. One
//! update each, and nothing read. `plan-approval-seconds` is taken from them.

use super::plan_board::{APPROVAL_BUDGET, DESIGN, MEASURED, PlanBoard, SETTLED};
use super::{record, timing, workload};

/// The one request an approval sends.
const UPDATE: &str = "adding a comment to a document this host has read";

#[test]
fn an_approval_of_what_this_host_holds_is_one_update() {
    let _alone = super::alone();
    let board = timing(PlanBoard::new(&MEASURED));
    board.github.pass_time(SETTLED);
    let held = board.sandbox.subdirectory("held-before");
    let mut runs = Vec::new();
    for _ in 0..10 {
        let key = board.snapshot(&[]);
        copy_all(&board.cache, &held);
        let approved = board.approved(&key);
        let sent: Vec<&str> = approved.sent.iter().map(|sent| sent.what).collect();
        assert_eq!(sent, [UPDATE], "one update, and nothing read");
        runs.push(approved);
        let comments = board.github.comments_on(DESIGN);
        assert_eq!(comments.len(), 1, "one approval of it");
        // Nobody has approved it again: the comment gone from the board, and this host holding
        // what it held before.
        board
            .github
            .delete_comment(comments[0]["id"].as_str().unwrap());
        std::fs::remove_dir_all(&board.cache).unwrap();
        copy_all(&held, &board.cache);
        std::fs::remove_dir_all(&held).unwrap();
    }
    record(
        APPROVAL_BUDGET,
        "approvals of a design",
        &workload(&board),
        &runs,
    );
}

fn copy_all(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_all(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}
