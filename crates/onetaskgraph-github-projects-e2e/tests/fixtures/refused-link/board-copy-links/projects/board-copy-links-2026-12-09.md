---
title: Plan board copies keep the dependency links GitHub refuses as already taken
status: todo
metadata:
  onepipeline.goal:
    text: A plan copy onto the plans board writes each dependency link once and names what a refused copy attempted, released in onetaskgraph and adopted here through config/onetaskgraph.version.
  onepipeline.schema_version: 3
  onepipeline.user_words:
    session: 91fdc2f9-4337-530f-bc7d-ae02396dfe81
    quotes:
    - is there any in flight fix for the problem we're facing or would pulling main help?
    - plan a fix for the refused link
  onetaskgraph.template:
    template: onepipeline:plan-description
    digest: sha256:3b1e513429270ca53b2f2723c3eefcfd70c701d93f35f624a1ab110414b6f824
    body_digest: sha256:8f03066cf4f0a2b0842bdb1ffc09a42bc64438dc161d695253a4d05491a8faec
    answers_digest: sha256:0b0e349c4dde3843b61bed44e69b80368a111feb08d1f157ace2c6704667eedd
---
Find why GitHub refuses one dependency link of a fresh plan copy as "Target issue has already been taken", fix it in onetaskgraph's board copy so every plan copies with each dependency link written exactly once, make a copy that GitHub refuses name the link and the issues it attempted, and adopt the release carrying the fix on this host through `config/onetaskgraph.version`.

The plan is two nodes in a chain, with one spike before them. `spike-refused-link` (onetaskgraph, in the spikes project) reproduces the refusal against onetaskgraph's own loopback board. It names the cause and every link shape 0.18.3 refuses, and finalize reshapes this plan from that report. `fix-refused-link` (onetaskgraph) fixes the cause, with e2e journeys on a loopback board that refuses a duplicate link as GitHub does. `adopt-onetaskgraph` (ai-orchestrator) moves the pin to the published release that carries the fix.

**Requested**

The user asked, of the failing board copy: "is there any in flight fix for the problem we're facing or would pulling main help?" When the manager found none and recommended an onetaskgraph fix, the user answered: "plan a fix for the refused link".

The manager's brief, on the user's behalf, asks that the cause be found and fixed in onetaskgraph as a general fix, released and adopted here through `config/onetaskgraph.version`. After adoption, `authoring:cross-host-evidence-2026-12-09` must copy onto the `plans` board with its dependency links intact, which is the user's proof that the fix works. A copy that fails partway must not leave the user unable to see what it attempted, and the design must say whether delete-on-failure hid the cause here. The brief's constraints:
- Nothing is worked around in ai-orchestrator.
- This plan's own board copy runs on 0.18.3, so this plan has to be copyable on it.
- Reproduction uses onetaskgraph's fixtures or a scratch board, with live attempts kept to the minimum.
- GitHub reads and writes stay batched, and a rate-limited request is never retried.

**Decided**

- **A spike establishes the cause and which links fail before the plan is final** (planner). Reading could not settle it. The 0.18.2..0.18.3 diff leaves the edge-writing code untouched (`send_deferred`, `hold_back` and `partition_edges` in `crates/onetaskgraph-github-projects/src/lib.rs`). A plan of the same shape (three tasks, a cross-repository `blocks` chain) was created on the board on 0.18.2 on 2026-12-07. The failing copy is the only fresh copy with dependency links onto `plans` since 0.18.3 was adopted. A data-dependent cause is plausible: the copy engine writes an item a second time when one of its edges or `delivers` was unresolved on the first pass (`crates/onetaskgraph-core/src/engine/copy.rs`). Only a reproduction can tell. The spike reproduces the failure offline on the loopback board, taught GitHub's refusal of a duplicate `blockedBy` pair. It may make one attempt on onetaskgraph's own live scratch board, only if the fixture does not reproduce, and none in real repositories (manager ruling `a0`, point 2).
- **This plan's own link is shaped from the spike's report** (manager ruling `a0`, point 1). The plan holds one link: `adopt-onetaskgraph` (ai-orchestrator) is blocked by `fix-refused-link` (onetaskgraph). That is a cross-repository link like the one refused. If the spike finds only some link shapes refused, finalize reshapes this plan to avoid them. If it finds every link refused on 0.18.3, the plan holds `fix-refused-link` alone, and the manager launches the adoption as its own one-node plan once the release is published. The adoption cannot be launched without its link, because it waits on the release only through that link.
- **The blocked plan's copy is the manager's, not a node** (manager ruling `a0`, point 3). The manager copies `authoring:cross-host-evidence-2026-12-09` with `just finish-plan` after the adoption lands, because that copy also brings that plan's design to the user for approval. So the brief's need that it copies with its links intact is met outside this plan, and is escalated as an exception. `adopt-onetaskgraph`'s report states that the adopted CLI is installed.
- **Only the CLI pin moves** (planner). The board copy is the standalone CLI's `project copy`, installed from the `pypi:onetaskgraph-cli` wheel that `config/onetaskgraph.version` governs, which governs no dispatch (`orchestrator/host_installs.py`). So the engine pin `config/onepipeline.version` is not moved, and `adopt-onetaskgraph` waits on onetaskgraph's default `pypi` target, published.
- **A refused copy names what it attempted, and still takes back what it created** (planner). The copy's undo contract is kept: a failed copy leaves the destination as it found it. Its refusal now names the refused link's two items and the issues the copy created and took back, so the user can see what it attempted. The spike's report says whether delete-on-failure hid the cause here, and the design document restates that.
- **No contract between nodes changes** (planner). The release is the only thing `adopt-onetaskgraph` consumes. `project copy`'s flags and its `--json` output keep their shape, because `just copy-plan` reads them. The refusal's message text is diagnostic, so the fix releases as a patch.
- **No budget is added or changed** (planner). The fix writes the same links with no more requests. The copy's request and point cost is already held by onetaskgraph's existing plan-copy budgets in `crates/onetaskgraph-github-projects-e2e/budgets.yaml`, which the fix stays within.


## The user's words

These quotes are the user's own words, and they bind absolutely. A context line is the
manager's paraphrase of what the user was replying to, there only so the reply can be
understood, and it never binds. The rest of this document restates the user's words and the
manager's guidance; that guidance is a strong default that yields wherever it conflicts with
the user's words. Raise such a conflict to the manager, and never settle it silently.

*Context, paraphrased by the manager: The manager had reported that copying a reviewed plan onto the plans board fails on every attempt, because GitHub refuses one dependency link as "already been taken" and the copy then deletes the issues it created.*

> is there any in flight fix for the problem we're facing or would pulling main help?

*Context, paraphrased by the manager: The manager had found no in-flight fix (onetaskgraph main and the pending 0.18.4 release carry nothing for it, and pulling ai-orchestrator main changes no onetaskgraph pin), and had recommended planning an onetaskgraph fix for the refused link, adopting it here, then copying the blocked plan.*

> plan a fix for the refused link

## Manager guidance

This is the manager's guidance, verbatim. It is a suggestion only: it yields wherever a
better way reaches the user's words, except for any part the user's words confirm, which
binds.

**Motivation.** A plan reaches the user for approval only as its board copy: the design document the user approves is the copy on the `plans` GitHub Projects board. Right now a reviewed plan cannot get there, so the user cannot approve it and nothing launches. The blocked plan is `authoring:cross-host-evidence-2026-12-09` (lets any host post follow-up evidence comments on another host's ticket), which passed every review. The user wants the plan store fixed so that plan, and any other plan like it, can be copied, rather than a workaround in this repository.

**What happened.** `just copy-plan authoring:cross-host-evidence-2026-12-09 plans` runs `onetaskgraph project copy authoring:cross-host-evidence-2026-12-09 --to plans --documents --no-interactive` (onetaskgraph 0.18.3, adopted here in e8f5b884). It failed twice, identically:

    onetaskgraph: source plans could not do it: the source refused the request: An error occurred while adding the blocking issue to the issue. Validation failed: Target issue has already been taken
    next: fix what the source named above, then copy again.

Each attempt created issues and then deleted them: ai-orchestrator #2929–#2932 and onefollowup #137–#138 now answer HTTP 410 "This issue was deleted", and a `--dry-run` afterwards still reports every record as to be created, with no copy location recorded. The plan has a project, a design document and three tasks: a onefollowup task (repositories: onefollowup); an ai-orchestrator task depending on it (`kind: blocks`); and a task naming no repository (so filed in ai-orchestrator) depending on the second. Each task lists exactly one dependency, so nothing in the plan names a link twice. Earlier plans copied fine on 0.18.2; no plan has been seen to copy with a cross-repository dependency on 0.18.3, so whether 0.18.3 introduced this is unknown. No open onetaskgraph issue or PR covers it.

**Needs.**
- The cause is found and fixed in onetaskgraph, the library that owns the board copy, as a general fix, released and adopted here through `config/onetaskgraph.version`.
- After adoption, `authoring:cross-host-evidence-2026-12-09` copies onto the `plans` board with its dependency links intact. That copy is the user's proof the fix works; launching or approving that plan is not part of this work.
- A copy that fails partway should not leave the user unable to see what it attempted; if the delete-on-failure behaviour hid the cause here, say so in the design.

**Constraints.**
- Nothing is worked around in ai-orchestrator; its part is adopting the release.
- This plan's own board copy runs on the current, broken 0.18.3, so it must be copyable on it: a plan whose own dependency links trip the same failure cannot reach the user for approval. Research which links fail before shaping the plan.
- Reproduce against onetaskgraph's own fixtures or a scratch board where possible. Every real attempt creates and deletes issues in real repositories and notifies their watchers, so keep live attempts to the minimum needed to confirm the cause.
- GitHub's API allowance is shared across hosts and runs low here; it ran out earlier today. Keep reads and writes batched and never retry a rate-limited request.




<!-- onetaskgraph:template-answers
check_runtime_summary: null
checklist: null
manager_guidance: |
  **Motivation.** A plan reaches the user for approval only as its board copy: the design document the user approves is the copy on the `plans` GitHub Projects board. Right now a reviewed plan cannot get there, so the user cannot approve it and nothing launches. The blocked plan is `authoring:cross-host-evidence-2026-12-09` (lets any host post follow-up evidence comments on another host's ticket), which passed every review. The user wants the plan store fixed so that plan, and any other plan like it, can be copied, rather than a workaround in this repository.

  **What happened.** `just copy-plan authoring:cross-host-evidence-2026-12-09 plans` runs `onetaskgraph project copy authoring:cross-host-evidence-2026-12-09 --to plans --documents --no-interactive` (onetaskgraph 0.18.3, adopted here in e8f5b884). It failed twice, identically:

      onetaskgraph: source plans could not do it: the source refused the request: An error occurred while adding the blocking issue to the issue. Validation failed: Target issue has already been taken
      next: fix what the source named above, then copy again.

  Each attempt created issues and then deleted them: ai-orchestrator #2929–#2932 and onefollowup #137–#138 now answer HTTP 410 "This issue was deleted", and a `--dry-run` afterwards still reports every record as to be created, with no copy location recorded. The plan has a project, a design document and three tasks: a onefollowup task (repositories: onefollowup); an ai-orchestrator task depending on it (`kind: blocks`); and a task naming no repository (so filed in ai-orchestrator) depending on the second. Each task lists exactly one dependency, so nothing in the plan names a link twice. Earlier plans copied fine on 0.18.2; no plan has been seen to copy with a cross-repository dependency on 0.18.3, so whether 0.18.3 introduced this is unknown. No open onetaskgraph issue or PR covers it.

  **Needs.**
  - The cause is found and fixed in onetaskgraph, the library that owns the board copy, as a general fix, released and adopted here through `config/onetaskgraph.version`.
  - After adoption, `authoring:cross-host-evidence-2026-12-09` copies onto the `plans` board with its dependency links intact. That copy is the user's proof the fix works; launching or approving that plan is not part of this work.
  - A copy that fails partway should not leave the user unable to see what it attempted; if the delete-on-failure behaviour hid the cause here, say so in the design.

  **Constraints.**
  - Nothing is worked around in ai-orchestrator; its part is adopting the release.
  - This plan's own board copy runs on the current, broken 0.18.3, so it must be copyable on it: a plan whose own dependency links trip the same failure cannot reach the user for approval. Research which links fail before shaping the plan.
  - Reproduce against onetaskgraph's own fixtures or a scratch board where possible. Every real attempt creates and deletes issues in real repositories and notifies their watchers, so keep live attempts to the minimum needed to confirm the cause.
  - GitHub's API allowance is shared across hosts and runs low here; it ran out earlier today. Keep reads and writes batched and never retry a rate-limited request.
overview: |
  Find why GitHub refuses one dependency link of a fresh plan copy as "Target issue has already been taken", fix it in onetaskgraph's board copy so every plan copies with each dependency link written exactly once, make a copy that GitHub refuses name the link and the issues it attempted, and adopt the release carrying the fix on this host through `config/onetaskgraph.version`.

  The plan is two nodes in a chain, with one spike before them. `spike-refused-link` (onetaskgraph, in the spikes project) reproduces the refusal against onetaskgraph's own loopback board. It names the cause and every link shape 0.18.3 refuses, and finalize reshapes this plan from that report. `fix-refused-link` (onetaskgraph) fixes the cause, with e2e journeys on a loopback board that refuses a duplicate link as GitHub does. `adopt-onetaskgraph` (ai-orchestrator) moves the pin to the published release that carries the fix.

  **Requested**

  The user asked, of the failing board copy: "is there any in flight fix for the problem we're facing or would pulling main help?" When the manager found none and recommended an onetaskgraph fix, the user answered: "plan a fix for the refused link".

  The manager's brief, on the user's behalf, asks that the cause be found and fixed in onetaskgraph as a general fix, released and adopted here through `config/onetaskgraph.version`. After adoption, `authoring:cross-host-evidence-2026-12-09` must copy onto the `plans` board with its dependency links intact, which is the user's proof that the fix works. A copy that fails partway must not leave the user unable to see what it attempted, and the design must say whether delete-on-failure hid the cause here. The brief's constraints:
  - Nothing is worked around in ai-orchestrator.
  - This plan's own board copy runs on 0.18.3, so this plan has to be copyable on it.
  - Reproduction uses onetaskgraph's fixtures or a scratch board, with live attempts kept to the minimum.
  - GitHub reads and writes stay batched, and a rate-limited request is never retried.

  **Decided**

  - **A spike establishes the cause and which links fail before the plan is final** (planner). Reading could not settle it. The 0.18.2..0.18.3 diff leaves the edge-writing code untouched (`send_deferred`, `hold_back` and `partition_edges` in `crates/onetaskgraph-github-projects/src/lib.rs`). A plan of the same shape (three tasks, a cross-repository `blocks` chain) was created on the board on 0.18.2 on 2026-12-07. The failing copy is the only fresh copy with dependency links onto `plans` since 0.18.3 was adopted. A data-dependent cause is plausible: the copy engine writes an item a second time when one of its edges or `delivers` was unresolved on the first pass (`crates/onetaskgraph-core/src/engine/copy.rs`). Only a reproduction can tell. The spike reproduces the failure offline on the loopback board, taught GitHub's refusal of a duplicate `blockedBy` pair. It may make one attempt on onetaskgraph's own live scratch board, only if the fixture does not reproduce, and none in real repositories (manager ruling `a0`, point 2).
  - **This plan's own link is shaped from the spike's report** (manager ruling `a0`, point 1). The plan holds one link: `adopt-onetaskgraph` (ai-orchestrator) is blocked by `fix-refused-link` (onetaskgraph). That is a cross-repository link like the one refused. If the spike finds only some link shapes refused, finalize reshapes this plan to avoid them. If it finds every link refused on 0.18.3, the plan holds `fix-refused-link` alone, and the manager launches the adoption as its own one-node plan once the release is published. The adoption cannot be launched without its link, because it waits on the release only through that link.
  - **The blocked plan's copy is the manager's, not a node** (manager ruling `a0`, point 3). The manager copies `authoring:cross-host-evidence-2026-12-09` with `just finish-plan` after the adoption lands, because that copy also brings that plan's design to the user for approval. So the brief's need that it copies with its links intact is met outside this plan, and is escalated as an exception. `adopt-onetaskgraph`'s report states that the adopted CLI is installed.
  - **Only the CLI pin moves** (planner). The board copy is the standalone CLI's `project copy`, installed from the `pypi:onetaskgraph-cli` wheel that `config/onetaskgraph.version` governs, which governs no dispatch (`orchestrator/host_installs.py`). So the engine pin `config/onepipeline.version` is not moved, and `adopt-onetaskgraph` waits on onetaskgraph's default `pypi` target, published.
  - **A refused copy names what it attempted, and still takes back what it created** (planner). The copy's undo contract is kept: a failed copy leaves the destination as it found it. Its refusal now names the refused link's two items and the issues the copy created and took back, so the user can see what it attempted. The spike's report says whether delete-on-failure hid the cause here, and the design document restates that.
  - **No contract between nodes changes** (planner). The release is the only thing `adopt-onetaskgraph` consumes. `project copy`'s flags and its `--json` output keep their shape, because `just copy-plan` reads them. The refusal's message text is diagnostic, so the fix releases as a patch.
  - **No budget is added or changed** (planner). The fix writes the same links with no more requests. The copy's request and point cost is already held by onetaskgraph's existing plan-copy budgets in `crates/onetaskgraph-github-projects-e2e/budgets.yaml`, which the fix stays within.
realistic_data: []
repo_wide_effects: null
schema_version: null
sizing: null
spike_findings: []
ten_x: null
ten_x_summary: null
user_words:
- context: The manager had reported that copying a reviewed plan onto the plans board fails on every attempt, because GitHub refuses one dependency link as "already been taken" and the copy then deletes the issues it created.
  quote: is there any in flight fix for the problem we're facing or would pulling main help?
- context: The manager had found no in-flight fix (onetaskgraph main and the pending 0.18.4 release carry nothing for it, and pulling ai-orchestrator main changes no onetaskgraph pin), and had recommended planning an onetaskgraph fix for the refused link, adopting it here, then copying the blocked plan.
  quote: plan a fix for the refused link
workload: null
-->
