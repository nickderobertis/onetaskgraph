//! How a copy puts its writes to the caller's check, read off the record of every boundary
//! command the store ran: the released onevcs commands behind a recorder, against an onevcs
//! home of synthetic identities, with every hosted backend a loopback stand-in.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use onetaskgraph_e2e_support::onevcs::{BoundaryCall, BoundaryCommand, BoundaryRecord};
use serde_json::{Value, json};

use super::{OnevcsHome, PLAIN, Sandbox, Store, folder, landed_ids, registered, tree};
use crate::common::stderr;
use crate::fixtures::linear_rate_limited;

/// The public plan: a project of three tasks in `draft`, one naming a public repository, two
/// depending on the one before them, copied whole to the public `site`.
fn plan(store: &Store) {
    store.record(
        "draft",
        "projects",
        "goal",
        "title: Goal\nstatus: todo",
        PLAIN,
    );
    store.record(
        "draft",
        "tasks",
        "library",
        &format!(
            "title: Library\nstatus: todo\nproject: goal\nrepositories: [{}]",
            super::OPEN
        ),
        PLAIN,
    );
    store.record(
        "draft",
        "tasks",
        "consumer",
        "title: Consumer\nstatus: todo\nproject: goal\ndepends_on: [library]",
        PLAIN,
    );
    store.record(
        "draft",
        "tasks",
        "rollout",
        &format!("title: Rollout\nstatus: todo\nproject: goal\nrepositories: [{}]\ndepends_on: [consumer]", super::OPEN),
        PLAIN,
    );
}

/// A store screening its writes through a recorder of the boundary commands, holding the
/// public folders `draft` and `site` and, unrelated to the plan, the private Linear source
/// `ledger`, whose every request is refused as rate limited and counted.
fn screened() -> (
    Store,
    BoundaryRecord,
    std::sync::Arc<std::sync::Mutex<usize>>,
) {
    let sandbox = Sandbox::new();
    let mut home = OnevcsHome::new(&sandbox);
    registered(&mut home);
    let record = home.recorded(&sandbox);
    let (ledger, asked) = linear_rate_limited(&sandbox);
    let extra = json!({
        "draft": folder(&sandbox, "draft", "public"),
        "ledger": {"plugin": "linear", "config": ledger, "visibility": "private"},
    });
    let policy = record.write_policy().clone();
    let store = Store::configured(sandbox, Some(home), Some(policy), extra);
    (store, record, asked)
}

/// When `site`'s first file was last written, since the Unix epoch.
fn first_written(store: &Store) -> Option<Duration> {
    tree(&store.folder("site"))
        .into_keys()
        .filter_map(|path| std::fs::metadata(store.folder("site").join(path)).ok())
        .filter_map(|meta| meta.modified().ok())
        .map(|at| at.duration_since(UNIX_EPOCH).unwrap_or_default())
        .min()
}

fn checks(calls: &[BoundaryCall]) -> Vec<&BoundaryCall> {
    calls
        .iter()
        .filter(|call| call.command == BoundaryCommand::Check)
        .collect()
}

#[test]
fn a_public_copy_screens_its_writes_together_before_the_first_and_never_asks_an_unrelated_private_source()
 {
    let (store, record, ledger) = screened();
    plan(&store);
    let started = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let output = store.run(&["project", "copy", "draft:goal", "--to", "site", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        *ledger.lock().unwrap(),
        0,
        "the private Linear source nothing of the plan names was never asked"
    );
    assert!(
        !stderr(&output).contains("withheld"),
        "a copy that withholds nothing says nothing of it: {}",
        stderr(&output)
    );
    let first = record.calls();
    // One inspect of the one repository the plan names, however many records name it.
    let inspected: Vec<&Value> = first
        .iter()
        .filter(|call| call.command == BoundaryCommand::Inspect)
        .map(|call| &call.input["repository"])
        .collect();
    assert_eq!(inspected, [&json!(super::OPEN)], "{first:?}");
    // One check, of every record of the plan together, finished before the first write.
    let union = checks(&first);
    assert_eq!(union.len(), 1, "{first:?}");
    let carried = union[0].input["metadata"].as_array().unwrap();
    for title in ["Goal", "Library", "Consumer", "Rollout"] {
        assert!(carried.contains(&json!(title)), "{title} in {carried:?}");
    }
    let written = first_written(&store).expect("the copy wrote the plan");
    assert!(
        started < union[0].finished && union[0].finished <= written,
        "the check finished before the first write"
    );

    // The next command is screened again: its own inspect and its own check.
    store.record(
        "draft",
        "tasks",
        "rollout",
        &format!("title: Rollout, revised\nstatus: todo\nproject: goal\nrepositories: [{}]\ndepends_on: [consumer]", super::OPEN),
        PLAIN,
    );
    let output = store.run(&["project", "copy", "draft:goal", "--to", "site", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let second = record.calls()[first.len()..].to_vec();
    assert_eq!(
        second
            .iter()
            .filter(|call| call.command == BoundaryCommand::Inspect)
            .count(),
        1,
        "{second:?}"
    );
    let rechecked = checks(&second);
    assert_eq!(rechecked.len(), 1, "{second:?}");
    assert!(
        rechecked[0].input["metadata"]
            .as_array()
            .unwrap()
            .contains(&json!("Rollout, revised")),
        "the changed exposure is screened again"
    );
    assert_eq!(*ledger.lock().unwrap(), 0);
}

#[test]
fn a_refused_union_refuses_the_whole_copy_on_its_one_check_and_nothing_is_written() {
    let (store, record, _) = screened();
    plan(&store);
    store.record(
        "draft",
        "tasks",
        "consumer",
        "title: Consumer\nstatus: todo\nproject: goal\ndepends_on: [library]",
        super::A_TEXT,
    );
    let (kind, said) = store.refused(&["project", "copy", "draft:goal", "--to", "site"]);
    assert_eq!(kind, "boundary-refused", "{said}");
    assert!(
        said.contains("this copy's 4 writes"),
        "it names the copy, not a record of it: {said}"
    );
    assert!(!said.contains("draft:consumer"), "nor which write: {said}");
    assert!(!said.contains("quietharbor"), "neutrally: {said}");
    assert!(
        tree(&store.folder("site")).is_empty(),
        "nothing was written"
    );
    let calls = record.calls();
    let checked = checks(&calls);
    assert_eq!(
        checked.len(),
        1,
        "one check, refused, and no other: {calls:?}"
    );
    assert_eq!(checked[0].exit, Some(1), "{calls:?}");
}

#[test]
fn a_dependency_on_an_item_of_an_unavailable_private_source_is_withheld_and_said_on_standard_error()
{
    // The consumer depends on an item of `ledger`, a source declared private which answers
    // every request rate limited: the copy lands, the public destination carries no edge or id
    // of it, and standard error names the edge it left out and why.
    let (store, _, _) = screened();
    plan(&store);
    store.record(
        "draft",
        "tasks",
        "consumer",
        "title: Consumer\nstatus: todo\nproject: goal\ndepends_on: [library, {id: \"ledger:LED-1\", item: task}]",
        PLAIN,
    );
    let output = store.run(&["project", "copy", "draft:goal", "--to", "site", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let landed = landed_ids(&String::from_utf8_lossy(&output.stdout));
    let consumer = &landed["draft:consumer"];
    assert!(
        stderr(&output).contains(
            "onetaskgraph: withheld draft:consumer's dependency on ledger:LED-1 from site: its \
             source ledger is declared private, and its source named no tracker an opaque \
             reference to it could point into\n",
        ),
        "{}",
        stderr(&output)
    );
    for (path, bytes) in tree(&store.folder("site")) {
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            !text.contains("ledger") && !text.contains("LED-1"),
            "{path} names the private item: {text}"
        );
    }
    assert!(consumer.starts_with("site:"), "{consumer}");
}

/// A linking caller's policy whose answer about every repository it is asked is `public` until
/// it is told otherwise, and which counts what it was asked: each repository's visibility, and
/// each check, which it passes.
#[derive(Default)]
struct Counted {
    private: std::sync::atomic::AtomicBool,
    inspected: std::sync::atomic::AtomicUsize,
    checked: std::sync::atomic::AtomicUsize,
}

#[async_trait::async_trait]
impl onetaskgraph_core::boundary::WritePolicy for Counted {
    async fn repository_visibility(
        &self,
        _: &onetaskgraph_plugin_api::Repository,
    ) -> Result<
        onetaskgraph_core::boundary::RepositoryVisibility,
        onetaskgraph_core::boundary::PolicyError,
    > {
        use std::sync::atomic::Ordering;
        self.inspected.fetch_add(1, Ordering::SeqCst);
        Ok(if self.private.load(Ordering::SeqCst) {
            onetaskgraph_core::boundary::RepositoryVisibility::Private
        } else {
            onetaskgraph_core::boundary::RepositoryVisibility::Public
        })
    }

    async fn check_public_write(
        &self,
        _: &onetaskgraph_core::boundary::PublicWriteInput,
    ) -> Result<onetaskgraph_core::boundary::WriteVerdict, onetaskgraph_core::boundary::PolicyError>
    {
        self.checked
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(onetaskgraph_core::boundary::WriteVerdict::Pass)
    }
}

#[tokio::test]
async fn what_a_policy_answered_is_held_for_one_command_and_asked_again_after_end_command() {
    use std::sync::atomic::Ordering;
    let store = Store::new(None, json!({}));
    store.public_project_p();
    let policy = std::sync::Arc::new(Counted::default());
    let engine = super::linked_engine(&store).with_write_policy(policy.clone());
    // Two writes of one command naming one repository, with one text: the repository is asked
    // about once and the text checked once.
    for _ in 0..2 {
        engine
            .create_task(&super::task_on_site(PLAIN, &[super::OPEN]))
            .await
            .expect("a public repository's task");
    }
    assert_eq!(policy.inspected.load(Ordering::SeqCst), 1);
    assert_eq!(policy.checked.load(Ordering::SeqCst), 1);
    // A changed text in the same command is checked again.
    engine
        .create_task(&super::task_on_site("Another plain step.", &[super::OPEN]))
        .await
        .expect("a public repository's task");
    assert_eq!(policy.checked.load(Ordering::SeqCst), 2);
    // The repository turns private. The next command asks again and is refused, writing
    // nothing.
    policy.private.store(true, Ordering::SeqCst);
    engine.end_command().await.expect("the command ends");
    let before = tree(&store.folder("site"));
    let refused = engine
        .create_task(&super::task_on_site(PLAIN, &[super::OPEN]))
        .await
        .expect_err("a task of a repository now private");
    assert_eq!(super::kind_of(&refused), "not-private-destination");
    assert_eq!(policy.inspected.load(Ordering::SeqCst), 2);
    assert_eq!(tree(&store.folder("site")), before, "nothing was written");
}

#[tokio::test]
async fn a_replaced_policy_answers_for_itself_though_the_command_has_not_ended() {
    use std::sync::atomic::Ordering;
    let store = Store::new(None, json!({}));
    store.public_project_p();
    let first = std::sync::Arc::new(Counted::default());
    let engine = super::linked_engine(&store).with_write_policy(first.clone());
    engine
        .create_task(&super::task_on_site(PLAIN, &[super::OPEN]))
        .await
        .expect("a public repository's task");
    // The same engine, asking a policy for which that repository is private: nothing the first
    // answered is taken as this one's, so the same write is asked about again and refused.
    let second = std::sync::Arc::new(Counted::default());
    second.private.store(true, Ordering::SeqCst);
    let engine = engine.with_write_policy(second.clone());
    let before = tree(&store.folder("site"));
    let refused = engine
        .create_task(&super::task_on_site(PLAIN, &[super::OPEN]))
        .await
        .expect_err("a task of a repository the new policy holds private");
    assert_eq!(super::kind_of(&refused), "not-private-destination");
    assert_eq!(second.inspected.load(Ordering::SeqCst), 1);
    assert_eq!(first.inspected.load(Ordering::SeqCst), 1);
    assert_eq!(tree(&store.folder("site")), before, "nothing was written");
}

#[tokio::test]
async fn a_check_passed_under_one_term_scope_is_asked_again_under_another() {
    use std::sync::atomic::Ordering;
    let store = Store::new(None, json!({}));
    store.public_project_p();
    let policy = std::sync::Arc::new(Counted::default());
    let engine = super::linked_engine(&store)
        .with_write_policy(policy.clone())
        .with_term_scope(Some(Vec::new()));
    engine
        .create_task(&super::task_on_site(PLAIN, &[super::OPEN]))
        .await
        .expect("a public repository's task");
    assert_eq!(policy.checked.load(Ordering::SeqCst), 1);
    // Every registered identity's terms now apply: the pass under no terms says nothing about
    // them, so the same text is checked again.
    let engine = engine.with_term_scope(None);
    engine
        .create_task(&super::task_on_site(PLAIN, &[super::OPEN]))
        .await
        .expect("a public repository's task");
    assert_eq!(policy.checked.load(Ordering::SeqCst), 2);
}

/// A linking caller's policy whose every repository is public and whose check answers what
/// `verdict` makes of each write, recording how many titles each check it was asked carried.
struct Judging {
    verdict: fn(
        &onetaskgraph_core::boundary::PublicWriteInput,
    ) -> onetaskgraph_core::boundary::WriteVerdict,
    checked: std::sync::Mutex<Vec<usize>>,
}

#[async_trait::async_trait]
impl onetaskgraph_core::boundary::WritePolicy for Judging {
    async fn repository_visibility(
        &self,
        _: &onetaskgraph_plugin_api::Repository,
    ) -> Result<
        onetaskgraph_core::boundary::RepositoryVisibility,
        onetaskgraph_core::boundary::PolicyError,
    > {
        Ok(onetaskgraph_core::boundary::RepositoryVisibility::Public)
    }

    async fn check_public_write(
        &self,
        input: &onetaskgraph_core::boundary::PublicWriteInput,
    ) -> Result<onetaskgraph_core::boundary::WriteVerdict, onetaskgraph_core::boundary::PolicyError>
    {
        let titles = ["Goal", "Library", "Consumer", "Rollout"]
            .iter()
            .filter(|title| input.metadata.iter().any(|value| value == *title))
            .count();
        self.checked.lock().unwrap().push(titles);
        Ok((self.verdict)(input))
    }
}

/// A store holding the plan in a public `draft`, and a linking caller's engine over it asking
/// a [`Judging`] policy answering `verdict`.
fn judged_engine(
    verdict: fn(
        &onetaskgraph_core::boundary::PublicWriteInput,
    ) -> onetaskgraph_core::boundary::WriteVerdict,
) -> (Store, std::sync::Arc<Judging>, onetaskgraph_core::Engine) {
    let store = Store::laid(
        None,
        |sandbox| json!({"draft": folder(sandbox, "draft", "public")}),
    );
    plan(&store);
    let policy = std::sync::Arc::new(Judging {
        verdict,
        checked: std::sync::Mutex::default(),
    });
    let engine = super::linked_engine(&store).with_write_policy(policy.clone());
    (store, policy, engine)
}

/// The project copy of the plan to `site`.
fn plan_copy_request() -> onetaskgraph_core::CopyRequest {
    onetaskgraph_core::CopyRequest {
        items: onetaskgraph_core::CopyItems::new(vec!["draft:goal".parse().unwrap()])
            .expect("one item"),
        scope: onetaskgraph_core::CopyScope::Projects {
            tasks: true,
            documents: false,
        },
        destination: onetaskgraph_plugin_api::SourceName::new("site").unwrap(),
        target_task: None,
        match_by: None,
        recreate: false,
        create: false,
        dry_run: false,
        comments: false,
        no_link: false,
        expect: None,
        status_policy: onetaskgraph_core::StatusPolicy::Source,
        statuses: Vec::new(),
        conditions: Default::default(),
    }
}

/// A check refusing only what holds both the plan's project and its last task.
fn refusing_together(
    input: &onetaskgraph_core::boundary::PublicWriteInput,
) -> onetaskgraph_core::boundary::WriteVerdict {
    if input.metadata.iter().any(|value| value == "Goal")
        && input.metadata.iter().any(|value| value == "Rollout")
    {
        onetaskgraph_core::boundary::WriteVerdict::Refuse {
            reason: "only together".to_owned(),
        }
    } else {
        onetaskgraph_core::boundary::WriteVerdict::Pass
    }
}

#[tokio::test]
async fn a_union_refused_is_refused_again_in_the_same_command_though_each_write_passed_alone() {
    // The refusal's record-by-record checks pass each write alone; none of those is taken as
    // the union having passed, so the same copy asked again before the command ends is checked
    // whole again and refused again, writing nothing.
    let (store, policy, engine) = judged_engine(refusing_together);
    for attempt in 0..2 {
        let refused = engine
            .copy(&plan_copy_request())
            .await
            .expect_err("the union is refused");
        assert_eq!(
            super::kind_of(&refused),
            "boundary-refused",
            "attempt {attempt}"
        );
        assert!(tree(&store.folder("site")).is_empty(), "attempt {attempt}");
    }
    let checked = policy.checked.lock().unwrap().clone();
    assert_eq!(
        checked.iter().filter(|titles| **titles == 4).count(),
        2,
        "{checked:?}"
    );
}

/// The plan's project copied to `site` through a linking caller's engine asking `policy`.
async fn copied_through(
    verdict: fn(
        &onetaskgraph_core::boundary::PublicWriteInput,
    ) -> onetaskgraph_core::boundary::WriteVerdict,
) -> (
    Store,
    std::sync::Arc<Judging>,
    Result<onetaskgraph_core::CopyReport, onetaskgraph_core::EngineError>,
) {
    let store = Store::laid(
        None,
        |sandbox| json!({"draft": folder(sandbox, "draft", "public")}),
    );
    plan(&store);
    let policy = std::sync::Arc::new(Judging {
        verdict,
        checked: std::sync::Mutex::default(),
    });
    let engine = super::linked_engine(&store).with_write_policy(policy.clone());
    let request = onetaskgraph_core::CopyRequest {
        items: onetaskgraph_core::CopyItems::new(vec!["draft:goal".parse().unwrap()])
            .expect("one item"),
        scope: onetaskgraph_core::CopyScope::Projects {
            tasks: true,
            documents: false,
        },
        destination: onetaskgraph_plugin_api::SourceName::new("site").unwrap(),
        target_task: None,
        match_by: None,
        recreate: false,
        create: false,
        dry_run: false,
        comments: false,
        no_link: false,
        expect: None,
        status_policy: onetaskgraph_core::StatusPolicy::Source,
        statuses: Vec::new(),
        conditions: Default::default(),
    };
    let copied = engine.copy(&request).await;
    (store, policy, copied)
}

#[tokio::test]
async fn a_union_refused_whose_writes_each_pass_alone_is_still_refused_and_nothing_is_written() {
    // A check refusing only what the whole plan says together — every record of it at once —
    // would pass each record alone: the copy is refused on that one check, named as the copy
    // rather than any record of it, no record is put to the check again, and nothing is written.
    let (store, policy, copied) = copied_through(|input| {
        if input.metadata.iter().any(|value| value == "Goal")
            && input.metadata.iter().any(|value| value == "Rollout")
        {
            onetaskgraph_core::boundary::WriteVerdict::Refuse {
                reason: "only together".to_owned(),
            }
        } else {
            onetaskgraph_core::boundary::WriteVerdict::Pass
        }
    })
    .await;
    let refused = copied.expect_err("the union is refused");
    assert_eq!(super::kind_of(&refused), "boundary-refused");
    assert!(
        refused.to_string().contains("this copy's 4 writes"),
        "{refused}"
    );
    assert!(!refused.to_string().contains("draft:"), "{refused}");
    let checked = policy.checked.lock().unwrap().clone();
    assert_eq!(checked, [4], "the union alone: {checked:?}");
    assert!(
        tree(&store.folder("site")).is_empty(),
        "nothing was written"
    );
}

#[tokio::test]
async fn a_union_the_check_cannot_decide_is_the_copys_unavailability_and_nothing_is_written() {
    let (store, policy, copied) =
        copied_through(|_| onetaskgraph_core::boundary::WriteVerdict::Unavailable {
            reason: "the check could not be run".to_owned(),
        })
        .await;
    let refused = copied.expect_err("an unavailable check is never a pass");
    assert_eq!(super::kind_of(&refused), "boundary-unavailable");
    assert!(
        refused.to_string().contains("this copy's 4 writes"),
        "{refused}"
    );
    assert_eq!(
        policy.checked.lock().unwrap().clone(),
        [4],
        "the union alone, with no record checked again"
    );
    assert!(
        tree(&store.folder("site")).is_empty(),
        "nothing was written"
    );
}

/// A linking caller's policy that cannot answer the first repository it is asked about, and
/// answers `public` for every later one, passing every check.
#[derive(Default)]
struct FailingOnce {
    inspected: std::sync::atomic::AtomicUsize,
}

#[async_trait::async_trait]
impl onetaskgraph_core::boundary::WritePolicy for FailingOnce {
    async fn repository_visibility(
        &self,
        _: &onetaskgraph_plugin_api::Repository,
    ) -> Result<
        onetaskgraph_core::boundary::RepositoryVisibility,
        onetaskgraph_core::boundary::PolicyError,
    > {
        if self
            .inspected
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            == 0
        {
            return Err(onetaskgraph_core::boundary::PolicyError {
                message: "the visibility command could not be run".to_owned(),
            });
        }
        Ok(onetaskgraph_core::boundary::RepositoryVisibility::Public)
    }

    async fn check_public_write(
        &self,
        _: &onetaskgraph_core::boundary::PublicWriteInput,
    ) -> Result<onetaskgraph_core::boundary::WriteVerdict, onetaskgraph_core::boundary::PolicyError>
    {
        Ok(onetaskgraph_core::boundary::WriteVerdict::Pass)
    }
}

#[tokio::test]
async fn a_repository_the_policy_could_not_answer_is_asked_again_in_the_same_command() {
    // The first answer fails, so that write is refused as naming a repository nobody vouched
    // for; the failure is not held, so the next write in the same command asks again, is told
    // the repository is public, and is written.
    let store = Store::new(None, json!({}));
    store.public_project_p();
    let policy = std::sync::Arc::new(FailingOnce::default());
    let engine = super::linked_engine(&store).with_write_policy(policy.clone());
    let refused = engine
        .create_task(&super::task_on_site(PLAIN, &[super::OPEN]))
        .await
        .expect_err("a repository nobody vouched for");
    assert_eq!(
        super::kind_of(&refused),
        "repository-visibility-unconfirmed"
    );
    engine
        .create_task(&super::task_on_site(PLAIN, &[super::OPEN]))
        .await
        .expect("asked again, and public");
    assert_eq!(
        policy.inspected.load(std::sync::atomic::Ordering::SeqCst),
        2
    );
}

#[test]
fn a_dependency_on_an_item_classified_private_is_withheld_and_said_on_standard_error() {
    // The consumer depends on a task of `ledgerless`, a public folder whose task is classified
    // private by its own record: the copy lands, the public destination carries no edge or id of
    // it, and standard error names the edge it left out and why.
    let (store, _, _) = screened();
    let path = store.folder("ledgerless");
    std::fs::create_dir_all(path.join("tasks")).unwrap();
    std::fs::write(
        path.join("tasks/secret.md"),
        "---\ntitle: Secret\nstatus: todo\nclassification: private\n---\nHeld close.\n",
    )
    .unwrap();
    let document = store.sandbox.project().join("onetaskgraph.yaml");
    let mut configured: Value =
        serde_json::from_str(&std::fs::read_to_string(&document).unwrap()).unwrap();
    configured["sources"]["ledgerless"] = json!({"plugin": "local-md", "config": {"root": path}});
    std::fs::write(&document, configured.to_string()).unwrap();
    plan(&store);
    store.record(
        "draft",
        "tasks",
        "consumer",
        "title: Consumer\nstatus: todo\nproject: goal\ndepends_on: [library, {id: \"ledgerless:secret\", item: task}]",
        PLAIN,
    );
    let output = store.run(&["project", "copy", "draft:goal", "--to", "site", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        stderr(&output).contains(
            "onetaskgraph: withheld draft:consumer's dependency on ledgerless:secret from site: it \
             is classified private, and its source named no tracker an opaque reference to it \
             could point into\n"
        ),
        "{}",
        stderr(&output)
    );
    for (path, bytes) in tree(&store.folder("site")) {
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            !text.contains("ledgerless") && !text.contains("secret"),
            "{path} names the private item: {text}"
        );
    }
}

#[tokio::test]
async fn a_refused_union_is_refused_whole_whatever_its_writes_would_answer_alone() {
    // The union is refused; the check could not have decided the consumer alone, but it is
    // never asked about the consumer alone: the copy is refused on its one check, and nothing
    // is written.
    let (store, policy, copied) = copied_through(|input| {
        let names = |title: &str| input.metadata.iter().any(|value| value == title);
        if names("Goal") && names("Rollout") {
            onetaskgraph_core::boundary::WriteVerdict::Refuse {
                reason: "only together".to_owned(),
            }
        } else if names("Consumer") {
            onetaskgraph_core::boundary::WriteVerdict::Unavailable {
                reason: "the check could not be run".to_owned(),
            }
        } else {
            onetaskgraph_core::boundary::WriteVerdict::Pass
        }
    })
    .await;
    let refused = copied.expect_err("the union is refused");
    assert_eq!(super::kind_of(&refused), "boundary-refused");
    assert!(!refused.to_string().contains("draft:consumer"), "{refused}");
    let checked = policy.checked.lock().unwrap().clone();
    assert_eq!(checked, [4], "the union alone: {checked:?}");
    assert!(
        tree(&store.folder("site")).is_empty(),
        "nothing was written"
    );
}

/// A task copy of `ids` of the plan to `site`, recording no link back at `draft`, so a later
/// copy of the same tasks exposes exactly what this one did.
fn tasks_copied(ids: &[&str]) -> onetaskgraph_core::CopyRequest {
    onetaskgraph_core::CopyRequest {
        items: onetaskgraph_core::CopyItems::new(
            ids.iter().map(|id| id.parse().unwrap()).collect(),
        )
        .expect("an item"),
        scope: onetaskgraph_core::CopyScope::Tasks,
        no_link: true,
        ..plan_copy_request()
    }
}

/// A check refusing only what holds both of two plain tasks.
fn refusing_the_pair(
    input: &onetaskgraph_core::boundary::PublicWriteInput,
) -> onetaskgraph_core::boundary::WriteVerdict {
    if input.metadata.iter().any(|value| value == "Alpha")
        && input.metadata.iter().any(|value| value == "Beta")
    {
        onetaskgraph_core::boundary::WriteVerdict::Refuse {
            reason: "only together".to_owned(),
        }
    } else {
        onetaskgraph_core::boundary::WriteVerdict::Pass
    }
}

#[tokio::test]
async fn writes_that_passed_in_separate_checks_are_checked_together_before_they_are_written_together()
 {
    // Each task copied alone passes. Copied together in the same command, every value either
    // exposes has passed a check — but never in one input — so the two are put to the check
    // together, which refuses them, and nothing more is written.
    let (store, policy, engine) = judged_engine(refusing_the_pair);
    // Two tasks of no project and no edge, so each exposes the same alone as together.
    for (id, title) in [("alpha", "Alpha"), ("beta", "Beta")] {
        store.record(
            "draft",
            "tasks",
            id,
            &format!("title: {title}\nstatus: todo"),
            PLAIN,
        );
    }
    // Copied alone twice each: from the second copy on, each exposes the record of the copy
    // before it too, and exposes exactly that again copied with the other.
    for alone in ["draft:alpha", "draft:beta", "draft:alpha", "draft:beta"] {
        engine
            .copy(&tasks_copied(&[alone]))
            .await
            .expect("one task alone passes");
    }
    let before = tree(&store.folder("site"));
    let refused = engine
        .copy(&tasks_copied(&["draft:alpha", "draft:beta"]))
        .await
        .expect_err("the two together are refused");
    assert_eq!(super::kind_of(&refused), "boundary-refused");
    assert_eq!(
        policy.checked.lock().unwrap().len(),
        4 + 1,
        "four alone, then the pair once"
    );
    assert_eq!(
        tree(&store.folder("site")),
        before,
        "nothing more was written"
    );
}

#[tokio::test]
async fn a_value_that_passed_on_one_surface_is_checked_again_on_another() {
    // The same string passed as a task's prose, then named as a task's title: a check reads
    // each surface on its own terms, so the title is put to it rather than taken as passed.
    let store = Store::new(None, json!({}));
    store.public_project_p();
    let policy = std::sync::Arc::new(Counted::default());
    let engine = super::linked_engine(&store).with_write_policy(policy.clone());
    let mut prose = super::task_on_site("zeta", &[]);
    prose.title = "Linked".to_owned();
    engine.create_task(&prose).await.expect("prose passes");
    let mut titled = super::task_on_site("Linked", &[]);
    titled.title = "zeta".to_owned();
    engine.create_task(&titled).await.expect("a title passes");
    assert_eq!(
        policy.checked.load(std::sync::atomic::Ordering::SeqCst),
        2,
        "the value moved to another surface was checked"
    );
}

/// One record read through the binary.
fn shown(store: &Store, kind: &str, id: &str) -> Value {
    let answer: Value = serde_json::from_str(&store.ok(&[kind, "show", id, "--json"]))
        .unwrap_or_else(|problem| panic!("{kind} show {id}: {problem}"));
    answer["items"][0]["item"].clone()
}

/// What a screen answers of copying `item` alone to `site`, under a check passing everything.
async fn screened_copy(store: &Store, item: &str) -> onetaskgraph_core::ScreenVerdict {
    let engine = super::linked_engine(store).with_write_policy(std::sync::Arc::new(Judging {
        verdict: |_| onetaskgraph_core::boundary::WriteVerdict::Pass,
        checked: std::sync::Mutex::default(),
    }));
    let report = engine
        .screen(&onetaskgraph_core::ScreenRequest {
            destination: onetaskgraph_plugin_api::SourceName::new("site").expect("a name"),
            writes: vec![onetaskgraph_core::PlannedWrite::Task {
                item: item.parse().expect("a qualified id"),
            }],
        })
        .await
        .unwrap_or_else(|error| panic!("the screen of {item}: {error}"));
    report.writes[0].verdict.clone()
}

#[tokio::test]
async fn a_public_copy_whose_title_or_caller_metadata_names_a_private_record_is_refused_unwritten()
{
    let store = Store::new(Some(registered), json!({}));
    store.record(
        "vault",
        "tasks",
        "secret",
        "title: Secret\nstatus: todo",
        PLAIN,
    );
    let path = shown(&store, "task", "vault:secret")["location"]["path"]
        .as_str()
        .expect("a folder's record is at a path")
        .to_owned();
    store.record(
        "vault",
        "tasks",
        "titled",
        "title: Follow up vault:secret\nstatus: todo",
        PLAIN,
    );
    store.record(
        "vault",
        "tasks",
        "nested",
        "title: Nested\nstatus: todo\nmetadata: {team.ref: {note: \"see vault:secret.\"}}",
        PLAIN,
    );
    store.record(
        "vault",
        "tasks",
        "listed",
        &format!("title: Listed\nstatus: todo\nmetadata: {{team.refs: [plain, {path:?}]}}"),
        PLAIN,
    );
    store.record(
        "vault",
        "tasks",
        "reserved",
        "title: Reserved\nstatus: todo\nmetadata: {onetaskgraph.note: [vault:secret]}",
        PLAIN,
    );
    for (item, field) in [
        ("vault:titled", "its title"),
        ("vault:reserved", "its metadata key `onetaskgraph.note`"),
        ("vault:nested", "its metadata key `team.ref`"),
        ("vault:listed", "its metadata key `team.refs`"),
    ] {
        for dry in [&[][..], &["--dry-run"][..]] {
            let mut arguments = vec!["task", "copy", item, "--to", "site"];
            arguments.extend(dry);
            let (kind, said) = store.refused(&arguments);
            assert_eq!(kind, "boundary-refused", "{item} {dry:?}: {said}");
            assert!(
                said.contains(field) && said.contains("names a private record"),
                "{item} {dry:?}: {said}"
            );
            assert!(
                !said.contains("vault:secret") && !said.contains(&path),
                "the diagnostic names the field, never the address: {said}"
            );
        }
        assert_eq!(
            super::files_under(&store, "site"),
            Vec::<String>::new(),
            "{item}: nothing is written"
        );
        match screened_copy(&store, item).await {
            onetaskgraph_core::ScreenVerdict::Refused(refusal) => {
                assert_eq!(
                    refusal.surface,
                    onetaskgraph_core::RefusedSurface::Metadata,
                    "{item}"
                );
                assert!(refusal.reason.contains(field), "{item}: {refusal:?}");
            }
            other => panic!("{item}: the screen answered {other:?}"),
        }
    }
    // A title and caller metadata naming only public ids are written as they were.
    store.record(
        "site",
        "tasks",
        "other",
        "title: Other\nstatus: todo",
        PLAIN,
    );
    store.record(
        "vault",
        "tasks",
        "clean",
        "title: Follow up site:other\nstatus: todo\nmetadata: {team.ref: {note: \"see site:other.\"}}",
        PLAIN,
    );
    assert_eq!(
        screened_copy(&store, "vault:clean").await,
        onetaskgraph_core::ScreenVerdict::Admitted
    );
    let landed = landed_ids(&store.ok(&["task", "copy", "vault:clean", "--to", "site", "--json"]));
    let copied = shown(&store, "task", &landed["vault:clean"]);
    assert_eq!(copied["title"], "Follow up site:other");
    assert_eq!(
        copied["metadata"]["team.ref"],
        json!({"note": "see site:other."})
    );
}

#[test]
fn a_public_copy_records_no_private_origin_and_every_lineage_reader_resolves_it_privately() {
    let store = Store::laid(
        Some(registered),
        |sandbox| json!({"open": folder(sandbox, "open", "public")}),
    );
    store.record(
        "vault",
        "projects",
        "proj",
        "title: Proj\nstatus: todo",
        PLAIN,
    );
    store.record(
        "vault",
        "tasks",
        "origin",
        "title: Origin\nstatus: todo\nproject: proj",
        PLAIN,
    );
    let vault_root = store.folder("vault").display().to_string();
    let landed =
        landed_ids(&store.ok(&["project", "copy", "vault:proj", "--to", "site", "--json"]));
    let (project, task) = (&landed["vault:proj"], &landed["vault:origin"]);
    let leaks = |store: &Store| {
        for (path, bytes) in tree(&store.folder("site")) {
            let text = String::from_utf8_lossy(&bytes);
            for private in [
                "vault",
                "onetaskgraph.origin",
                "onetaskgraph.lineage",
                &vault_root,
            ] {
                assert!(
                    !text.contains(private),
                    "{path} carries {private:?}:\n{text}"
                );
            }
        }
    };
    leaks(&store);
    let copies = &shown(&store, "task", "vault:origin")["metadata"]["onetaskgraph.copies"];
    assert_eq!(
        copies["site"],
        json!(task),
        "the link is kept privately: {copies}"
    );

    // Copied again, the same counterpart is updated.
    let file = store.folder("vault").join("tasks").join("origin.md");
    let held = std::fs::read_to_string(&file).expect("the private record");
    std::fs::write(
        &file,
        held.replace("title: Origin", "title: Origin, revised"),
    )
    .expect("the private record edited");
    let again = landed_ids(&store.ok(&["task", "copy", "vault:origin", "--to", "site", "--json"]));
    assert_eq!(&again["vault:origin"], task);
    assert_eq!(shown(&store, "task", task)["title"], "Origin, revised");
    assert_eq!(
        super::files_under(&store, "site").len(),
        2,
        "one project, one task"
    );
    leaks(&store);

    // Located through the private link.
    let located: Value = serde_json::from_str(&store.ok(&[
        "task",
        "locate",
        "vault:origin",
        "--to",
        "site",
        "--json",
    ]))
    .expect("JSON");
    assert_eq!(
        located["items"][0]["counterpart"]["id"],
        json!(task),
        "{located:#}"
    );

    // Its status projected back onto the private record, and a copy back updating it.
    store.ok(&["task", "status", "set", task, "done"]);
    let vault_files = super::files_under(&store, "vault").len();
    store.ok(&[
        "project",
        "copy",
        project,
        "--to",
        "vault",
        "--update-fields",
        "status",
    ]);
    assert_eq!(
        shown(&store, "task", "vault:origin")["status"]["category"],
        "done"
    );
    let back = landed_ids(&store.ok(&["task", "copy", task, "--to", "vault", "--json"]));
    assert_eq!(back[task.as_str()], "vault:origin");
    assert_eq!(
        super::files_under(&store, "vault").len(),
        vault_files,
        "nothing new privately"
    );

    // A later private reference to it is written as its public counterpart.
    store.record(
        "vault",
        "tasks",
        "later",
        "title: Later\nstatus: todo",
        "After vault:origin.",
    );
    let later = landed_ids(&store.ok(&["task", "copy", "vault:later", "--to", "site", "--json"]));
    assert_eq!(
        shown(&store, "task", &later["vault:later"])["content"]
            .as_str()
            .expect("content")
            .trim_end(),
        format!("After {task}.")
    );
    leaks(&store);

    // A private destination still records the origin.
    let kept = landed_ids(&store.ok(&["task", "copy", "vault:origin", "--to", "plan", "--json"]));
    assert_eq!(
        shown(&store, "task", &kept["vault:origin"])["metadata"]["onetaskgraph.origin"],
        "vault:origin"
    );

    // A public copy naming only public ids is written as it was.
    let named = format!("See {task} and [it]({task}).");
    store.record(
        "site",
        "tasks",
        "shared",
        &format!("title: About {task}\nstatus: todo\nmetadata: {{team.ref: [{task:?}]}}"),
        &named,
    );
    let shared = landed_ids(&store.ok(&["task", "copy", "site:shared", "--to", "open", "--json"]));
    let copied = shown(&store, "task", &shared["site:shared"]);
    assert_eq!(copied["title"], format!("About {task}"));
    assert_eq!(
        copied["content"].as_str().expect("content").trim_end(),
        named
    );
    assert_eq!(copied["metadata"]["team.ref"], json!([task]));
    assert_eq!(copied["metadata"]["onetaskgraph.origin"], "site:shared");
}
