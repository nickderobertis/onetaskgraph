//! The real selection adapter passes the policy's exclusions and fresh job identity to Nx.
use onetaskgraph_e2e_support::common::Sandbox;
use serde_json::{Value, json};

#[test]
fn test_recipe_launches_the_real_nx_script_through_bash() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let recipe = std::process::Command::new("just")
        .args(["--dry-run", "test"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(recipe.status.success());
    let rendered = String::from_utf8(recipe.stderr).unwrap();
    assert!(
        rendered.contains("scripts/live-lane-selection.sh bash ./scripts/nx.sh"),
        "the collection adapter must launch the shell script with its interpreter: {rendered}"
    );
    let sandbox = Sandbox::new();
    let graph = sandbox.subdirectory("recipe-launch").join("graph.json");
    std::fs::create_dir_all(graph.parent().unwrap()).unwrap();
    // Keep the recipe's real adapter and launch arguments; ask Nx for its graph
    // instead of executing targets that could open a hosted session.
    let query = rendered.replace(
        "affected -t test budgets",
        &format!(
            "run-many -p onetaskgraph-github-projects -t test --graph='{}'",
            graph.display()
        ),
    );
    assert_ne!(query, rendered);
    let runner = root.join("crates/onetaskgraph-github-projects-e2e/lane_runner.py");
    // Use the adapter's real resolver for the outer shell too, so Windows never
    // resolves System32's WSL launcher before reaching the recipe under test.
    let launch = "import runpy,subprocess,sys; from pathlib import Path; m=runpy.run_path(sys.argv[1]); b=m['executable']('bash'); assert Path(b).is_absolute(); sys.exit(subprocess.call([b,'-uc',sys.argv[2]]))";
    // Windows pipes carry the ANSI code page unless a producer names its encoding;
    // forcing it everywhere makes every platform write what that runner writes. The
    // unresolvable base makes the selection helper explain itself with an em dash
    // (cp1252 byte 0x97), which the collection step decodes and passes on.
    let output = std::process::Command::new("python3")
        .args(["-c", launch])
        .arg(&runner)
        .arg(&query)
        .current_dir(root)
        .env("NX_DAEMON", "false")
        .env("NX_BASE", "missing-base-for-recipe-launch")
        .env("PYTHONIOENCODING", "cp1252")
        .env_remove("GH_PROJECTS_TOKEN")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let explained = "cannot be read — answering `run`".as_bytes();
    assert!(
        output
            .stderr
            .windows(explained.len())
            .any(|window| window == explained),
        "the helper's em dash must arrive as the UTF-8 it was written in: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&std::fs::read(&graph).unwrap()).unwrap();
    assert!(parsed["tasks"]["tasks"]["onetaskgraph-github-projects:test"].is_object());
    std::fs::remove_file(&graph).unwrap();
    let refused = std::process::Command::new("python3")
        .args(["-c", launch])
        .arg(&runner)
        .arg(query.replace("./scripts/nx.sh", "./scripts/missing-nx-launch.sh"))
        .current_dir(root)
        .env("NX_BASE", "missing-base-for-recipe-launch")
        .env_remove("GH_PROJECTS_TOKEN")
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("missing-nx-launch.sh"));
    assert!(!graph.exists());
}

#[test]
fn real_nx_orders_both_contributions_and_keeps_one_main_task() {
    let sandbox = Sandbox::new();
    let graph = sandbox.subdirectory("nx").join("session-graph.json");
    std::fs::create_dir_all(graph.parent().unwrap()).unwrap();
    let output = std::process::Command::new("bun")
        .args([
            "x",
            "nx",
            "run-many",
            "-p",
            "onetaskgraph-github-projects,onetaskgraph-github-projects-e2e,onetaskgraph-github-projects-e2e-live",
            "-t",
            "test,budgets",
        ])
        .arg(format!("--graph={}", graph.display()))
        .env("NX_DAEMON", "false")
        .current_dir(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(2)
                .unwrap(),
        )
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let graph: Value = serde_json::from_slice(&std::fs::read(graph).unwrap()).unwrap();
    let tasks = graph["tasks"]["tasks"].as_object().unwrap();
    assert_eq!(
        tasks
            .keys()
            .filter(|key| *key == "onetaskgraph-github-projects:test")
            .count(),
        1
    );
    // The asset journey runs beside the plugin's main session: its test target does not wait
    // on the plugin's, and the journey itself waits for the main record before it makes a
    // request. Neither does the suite's own test, which runs its stand-in journeys alone.
    // Budgets, which report the session, still wait on both contributors.
    let dependencies = &graph["tasks"]["dependencies"];
    for task in [
        "onetaskgraph-github-projects-e2e-live:test",
        "onetaskgraph-github-projects-e2e:test",
    ] {
        assert!(
            !dependencies[task]
                .as_array()
                .unwrap()
                .contains(&json!("onetaskgraph-github-projects:test")),
            "{task} must not wait behind the plugin's main session"
        );
    }
    let project: Value = serde_json::from_slice(
        &std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("project.json"))
            .unwrap(),
    )
    .unwrap();
    assert!(
        project["targets"]["coverage"]["dependsOn"]
            .as_array()
            .unwrap()
            .contains(&json!("onetaskgraph-github-projects:coverage")),
        "the instrumented pair needs the plugin's compiled fixture and main binaries first"
    );
    let budgets = dependencies["onetaskgraph-github-projects-e2e-live:budgets"]
        .as_array()
        .unwrap();
    assert!(budgets.contains(&json!("onetaskgraph-github-projects-e2e-live:test")));
    assert!(budgets.contains(&json!("onetaskgraph-github-projects:test")));
    // The suite's own budgets report its stand-in journeys alone, so they reach no live session:
    // otherwise every change selecting the suite, the engine's included, would open the lane.
    let offline = dependencies["onetaskgraph-github-projects-e2e:budgets"]
        .as_array()
        .unwrap();
    assert_eq!(
        offline,
        &vec![json!("onetaskgraph-github-projects-e2e:test")]
    );
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    for (name, file) in [
        (
            "onetaskgraph-github-projects",
            crates.join("onetaskgraph-github-projects/project.json"),
        ),
        (
            "onetaskgraph-github-projects-e2e-live",
            crates.join("onetaskgraph-github-projects-e2e/live/project.json"),
        ),
    ] {
        let project: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let inputs = project["targets"]["test"]["inputs"].as_array().unwrap();
        for identity in [
            "GITHUB_LIVE_SESSION_ID",
            "GITHUB_LIVE_SOURCE_REVISION",
            "GITHUB_LIVE_SESSION_DIR",
            "GITHUB_LIVE_SELECTION",
        ] {
            assert!(
                inputs.contains(&json!({"env":identity})),
                "{name}: missing {identity}"
            );
        }
        for report in ["main.json", "assets.json"] {
            assert!(
                project["targets"]["test"]["outputs"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(format!(
                        "{{workspaceRoot}}/target/debug/telemetry/github-live-session/*/{report}"
                    )))
            );
        }
    }
}

/// The cargo target directory this test executable was built in (`<target>/debug/deps/<test>`).
///
/// The budgets the checker runs are `cargo test` commands of this crate. Under coverage this
/// executable was built instrumented in `target/llvm-cov-target`, where those commands find
/// their test binary already built; left to `.cargo/config.toml`'s `target`, they compiled
/// the whole suite again in `target/debug`, which the coverage job never builds — minutes of
/// each run spent on a build no test asserts on.
fn running_target_directory() -> std::path::PathBuf {
    let executable = std::env::current_exe().expect("the running test executable has a path");
    executable
        .ancestors()
        .nth(3)
        .expect("a test executable sits at <target>/<profile>/deps/<name>")
        .to_path_buf()
}

#[test]
fn budget_adapter_uses_the_real_checker_and_never_substitutes_missing_live_evidence() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("budget-adapter");
    std::fs::create_dir_all(&root).unwrap();
    let results = root.join("budget-results.json");
    let runner = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("lane_runner.py");
    for (selection, credential, unavailable) in [
        ("run", true, false),
        ("not-selected", true, true),
        ("run", false, true),
    ] {
        let mut command = std::process::Command::new("python3");
        command
            .arg(&runner)
            .arg("budgets")
            .args([
                "github-asset-requests-per-new-asset",
                "github-plan-copy-seconds-first",
                "github-live-session-points",
            ])
            .env("GITHUB_ASSET_TELEMETRY_DIR", root.join("missing-offline"))
            .env("GITHUB_BUDGET_RESULTS_FILE", &results)
            .env("GITHUB_LIVE_SESSION_DIR", root.join("missing-live"))
            .env("GITHUB_LIVE_SESSION_ID", "adapter-fixture")
            .env("GITHUB_LIVE_SOURCE_REVISION", "a".repeat(40))
            .env("GITHUB_LIVE_SELECTION", selection)
            .env("CARGO_TARGET_DIR", running_target_directory())
            .env_remove("GH_PROJECTS_TOKEN");
        if credential {
            command.env("GH_PROJECTS_TOKEN", "fixture-token");
        }
        let _ = std::fs::remove_file(&results);
        let output = command.output().unwrap();
        assert!(
            !output.status.success(),
            "missing telemetry must never produce a successful measurement"
        );
        // The fixture's verdicts land in its sandbox, never over the workspace's saved
        // results, which a replayed `budgets` restores and the CI report job reads.
        let saved = std::fs::read_to_string(&results)
            .unwrap_or_else(|error| panic!("no results saved at {}: {error}", results.display()));
        assert!(
            saved.contains("github-asset-requests-per-new-asset"),
            "{saved}"
        );
        let received = String::from_utf8_lossy(&output.stdout);
        assert!(
            !received.contains("budget sanitize-sweep-requests:"),
            "{received}"
        );
        assert!(
            !received.contains("budget sanitize-complete-sweep-requests:"),
            "{received}"
        );
        assert!(
            received.contains("budget github-asset-requests-per-new-asset:"),
            "{received}"
        );
        // The real time the host's load moves is `budgets-host`'s alone, never the gate's.
        assert!(
            received.contains("budget github-plan-copy-seconds-first:")
                && !received.contains("github-plan-copy-real-seconds"),
            "{received}"
        );
        assert_eq!(
            received.contains("budget github-live-session-points:"),
            !unavailable,
            "{received}"
        );
        assert_eq!(
            received.contains("github-live-session-points unavailable"),
            unavailable,
            "{received}"
        );
        if !unavailable {
            assert!(received.contains("live-session measurement unavailable"));
        }
    }
    let output = std::process::Command::new("python3")
        .arg(runner)
        .arg("budgets")
        .env("GITHUB_LIVE_SELECTION", "unknown")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("invalid propagated GitHub live selection")
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("budget github-asset"));
}

/// The suite's two budgets targets split one file: `--offline` (the suite's own, which the
/// engine's changes select) never judges the live session, and `--live` (the asset journey's
/// project, which only the lane's own inputs select) judges nothing else.
#[test]
fn each_budget_scope_judges_only_its_own_side_of_the_live_session() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("budget-scopes");
    std::fs::create_dir_all(&root).unwrap();
    let results = root.join("budget-results.json");
    let runner = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("lane_runner.py");
    let run = |scope: &str, ids: &[&str], credential: bool| {
        let mut command = std::process::Command::new("python3");
        command
            .arg(&runner)
            .args(["budgets", scope])
            .args(ids)
            .env("GITHUB_ASSET_TELEMETRY_DIR", root.join("missing-offline"))
            .env("GITHUB_BUDGET_RESULTS_FILE", &results)
            .env("GITHUB_LIVE_SESSION_DIR", root.join("missing-live"))
            .env("GITHUB_LIVE_SESSION_ID", "scope-fixture")
            .env("GITHUB_LIVE_SOURCE_REVISION", "a".repeat(40))
            .env("GITHUB_LIVE_SELECTION", "run")
            .env("CARGO_TARGET_DIR", running_target_directory())
            .env_remove("GH_PROJECTS_TOKEN");
        if credential {
            command.env("GH_PROJECTS_TOKEN", "fixture-token");
        }
        let _ = std::fs::remove_file(&results);
        let output = command.output().unwrap();
        let saved: Value =
            serde_json::from_slice(&std::fs::read(&results).unwrap_or_else(|error| {
                panic!("no results saved at {}: {error}", results.display())
            }))
            .unwrap();
        let judged: Vec<String> = saved["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|result| result["id"].as_str().unwrap().to_owned())
            .collect();
        (output, judged)
    };
    // Selected and credentialed, the offline scope still leaves the live session out.
    let (output, judged) = run(
        "--offline",
        &[
            "github-asset-requests-per-new-asset",
            "github-live-session-points",
        ],
        true,
    );
    assert_eq!(judged, ["github-asset-requests-per-new-asset"]);
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(!said.contains("github-live-session-points"), "{said}");
    // The live scope judges the session alone, and never substitutes missing evidence for it.
    let (output, judged) = run("--live", &[], true);
    assert!(!output.status.success());
    assert_eq!(judged, ["github-live-session-points"]);
    // Without a credential it says so, judges nothing and passes, saving an empty report.
    let (output, judged) = run("--live", &[], false);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(judged.is_empty(), "{judged:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .contains("github-live-session-points unavailable: no GitHub credential was supplied")
    );
}

/// The budgets of seconds a person waits are timed by the step that judges them, over the binary
/// it names: nothing an earlier run left is ever judged in their place.
#[test]
fn a_timed_budget_is_judged_on_what_its_own_step_timed_and_on_nothing_else() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("timed-budgets");
    std::fs::create_dir_all(&root).unwrap();
    let results = root.join("budget-results.json");
    let runner = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("lane_runner.py");
    const TIMED: [&str; 2] = ["plan-approval-seconds", "plan-read-seconds"];
    let judged = |binary: &std::path::Path| {
        // What an earlier run recorded: a figure any limit would let through.
        for budget in TIMED {
            std::fs::write(
                root.join(format!("{budget}.json")),
                json!({"budget": budget, "value": 0.001, "detail": "an earlier run's", "runs": 10,
                       "workload": {"board": 2000, "tasks": 20, "documents": 1, "images": 1,
                                    "body_megabytes": 1.2, "held": true}})
                .to_string(),
            )
            .unwrap();
        }
        let _ = std::fs::remove_file(&results);
        let output = std::process::Command::new("python3")
            .arg(&runner)
            .args(["budgets", "--offline"])
            .args(TIMED)
            .env("GITHUB_ASSET_TELEMETRY_DIR", &root)
            .env("GITHUB_BUDGET_RESULTS_FILE", &results)
            .env("ONETASKGRAPH_TIMES_COMMANDS", "1")
            .env("ONETASKGRAPH_TIMED_BINARY", binary)
            .env("CARGO_TARGET_DIR", running_target_directory())
            .env_remove("GH_PROJECTS_TOKEN")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stdout).into_owned()
            + &String::from_utf8_lossy(&output.stderr);
        let saved = std::fs::read_to_string(&results)
            .unwrap_or_else(|error| panic!("no results were saved: {error}: {said}"));
        assert!(!saved.contains("an earlier run's"), "{saved}");
        (output.status.success(), said, saved)
    };
    // Whether the two are within their limits is the budgets step's to say, on a quiet machine;
    // here each is judged on ten runs this step made.
    let (_, said, saved) = judged(onetaskgraph_e2e_support::binary());
    for budget in TIMED {
        let recorded: Value = std::fs::read(root.join(format!("{budget}.json")))
            .map(|held| serde_json::from_slice(&held).unwrap())
            .unwrap_or_else(|error| panic!("{budget} was not recorded: {error}: {said}"));
        assert_eq!(recorded["runs"], 10, "{said}");
        let detail = recorded["detail"].as_str().unwrap();
        assert!(
            saved.contains(&detail[..detail.find(';').unwrap()]),
            "{budget} is judged on {detail}: {saved}"
        );
    }
    // With no binary nothing is timed, and the step fails naming what to build.
    let (passed, said, _) = judged(&root.join("never-built"));
    assert!(!passed, "{said}");
    assert!(
        said.contains("nothing was timed") && said.contains("onetaskgraph:build"),
        "{said}"
    );
    for budget in TIMED {
        assert!(!root.join(format!("{budget}.json")).exists(), "{budget}");
    }
}

/// Only the job that says it times commands judges them; any other leaves them out and says so.
#[test]
fn a_timed_budget_is_left_out_by_name_wherever_commands_are_not_timed() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("untimed-budgets");
    std::fs::create_dir_all(&root).unwrap();
    let results = root.join("budget-results.json");
    let runner = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("lane_runner.py");
    let run = |times: &str, ids: &[&str]| {
        let _ = std::fs::remove_file(&results);
        let output = std::process::Command::new("python3")
            .arg(&runner)
            .args(["budgets", "--offline"])
            .args(ids)
            .env("ONETASKGRAPH_TIMES_COMMANDS", times)
            .env("ONETASKGRAPH_TIMED_BINARY", root.join("never-built"))
            .env("GITHUB_ASSET_TELEMETRY_DIR", &root)
            .env("GITHUB_BUDGET_RESULTS_FILE", &results)
            .env("CARGO_TARGET_DIR", running_target_directory())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stdout).into_owned()
            + &String::from_utf8_lossy(&output.stderr);
        let judged: Vec<String> = std::fs::read(&results).map_or_else(
            |_| Vec::new(),
            |saved| {
                let saved: Value = serde_json::from_slice(&saved).unwrap();
                saved["results"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|result| result["id"].as_str().unwrap().to_owned())
                    .collect()
            },
        );
        (output.status.success(), said, judged)
    };
    const ASSETS: &str = "github-asset-requests-per-new-asset";
    const READ: &str = "plan-read-seconds";
    let (_, said, judged) = run("", &[ASSETS, READ]);
    assert_eq!(judged, [ASSETS], "{said}");
    assert!(
        said.contains("plan-approval-seconds, plan-read-seconds: not judged here"),
        "{said}"
    );
    // Where commands are timed it is judged, and with nothing timed it fails.
    let (passed, said, judged) = run("1", &[READ]);
    assert!(!passed, "{said}");
    assert_eq!(judged, [READ], "{said}");
    let (passed, said, judged) = run("yes", &[READ]);
    assert!(!passed && said.contains("1 or unset"), "{said}");
    assert!(judged.is_empty(), "{judged:?}");
}

#[test]
fn the_real_policy_gives_each_invocation_a_fresh_directory_and_refuses_unsafe_identities() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("session-identity");
    std::fs::create_dir_all(&root).unwrap();
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let runner = manifest.join("lane_runner.py");
    let policy = manifest
        .ancestors()
        .nth(2)
        .unwrap()
        .join("scripts/live-lane-selection.sh");
    for identity in [
        "../escape",
        "/absolute",
        "bad name",
        ".",
        "x\\y",
        "",
        "job-1",
    ] {
        let directory = root.join("must-be-fresh");
        let graph = root.join("graph.json");
        let mut command = std::process::Command::new("python3");
        command
            .arg(&runner)
            .arg("select")
            .arg(&policy)
            .args([
                "bun",
                "x",
                "nx",
                "run-many",
                "-p",
                "onetaskgraph-github-projects",
                "-t",
                "test",
            ])
            .arg(format!("--graph={}", graph.display()))
            .env("NX_DAEMON", "false")
            .env("NX_BASE", "missing-base-for-session-validation")
            .env("GH_PROJECTS_TOKEN", "fixture-token")
            .env("GITHUB_LIVE_SESSION_ID", identity)
            .env("GITHUB_LIVE_SESSION_DIR", &directory);
        let output = command.output().unwrap();
        if identity.is_empty() || identity == "job-1" {
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(directory.exists());
            let rendered: Value = serde_json::from_slice(&std::fs::read(&graph).unwrap()).unwrap();
            assert!(
                rendered["tasks"]["tasks"]
                    .as_object()
                    .unwrap()
                    .contains_key("onetaskgraph-github-projects:test")
            );
            std::fs::remove_file(&graph).unwrap();
            // A repeat in the same job (the gate's recipe checks drive `just check` and
            // `just gate` again under the job's own location) proceeds into a fresh
            // sibling, and the earlier invocation's records stay exactly as written.
            let earlier = directory.join("main.json");
            std::fs::write(&earlier, "earlier invocation's record").unwrap();
            let mut received = Vec::new();
            for ordinal in [2, 3] {
                let recorded = root.join(format!("received-{ordinal}"));
                let repeat = std::process::Command::new("python3")
                    .arg(&runner)
                    .arg("select")
                    .arg(&policy)
                    .args([
                        "python3",
                        "-c",
                        "import os,sys; open(sys.argv[1],'w').write(os.environ['GITHUB_LIVE_SESSION_DIR'])",
                    ])
                    .arg(&recorded)
                    .env("NX_BASE", "missing-base-for-session-validation")
                    .env("GH_PROJECTS_TOKEN", "fixture-token")
                    .env("GITHUB_LIVE_SESSION_ID", identity)
                    .env("GITHUB_LIVE_SESSION_DIR", &directory)
                    .output()
                    .unwrap();
                let said = String::from_utf8_lossy(&repeat.stderr);
                assert!(repeat.status.success(), "{said}");
                let sibling = root.join(format!("must-be-fresh.{ordinal}"));
                assert!(
                    said.contains("holds an earlier invocation's records"),
                    "{said}"
                );
                assert_eq!(
                    std::path::PathBuf::from(std::fs::read_to_string(&recorded).unwrap())
                        .canonicalize()
                        .unwrap(),
                    sibling.canonicalize().unwrap()
                );
                assert_eq!(std::fs::read_dir(&sibling).unwrap().count(), 0);
                received.push(sibling);
                std::fs::remove_file(recorded).unwrap();
            }
            assert_eq!(
                std::fs::read_to_string(&earlier).unwrap(),
                "earlier invocation's record"
            );
            std::fs::remove_file(earlier).unwrap();
            std::fs::remove_dir(directory).unwrap();
            for sibling in received {
                std::fs::remove_dir(sibling).unwrap();
            }
        } else {
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr).contains("safe path component"));
            assert!(!directory.exists());
            assert!(!graph.exists());
        }
    }
}
