---
title: Follow-up evidence comments reach tickets another host owns
status: todo
metadata:
  onepipeline.goal:
    text: Any host's verified evidence comment reaches the matching follow-up ticket whichever host owns it, every other write stays the owning host's, this host adopts that onefollowup release, and the four held evidence comments of the skills batch land once each.
  onepipeline.schema_version: 3
  onepipeline.user_words:
    session: 91fdc2f9-4337-530f-bc7d-ae02396dfe81
    quotes:
    - wait for matched tickets another host owns, we should be posting evidence comments still is that not how we're configured?
    - i want you to plan to fix this, different hosts should be able to add evidence comments. and once it's fixed, then rerun on these to ensure it works
  onetaskgraph.attestations:
    plan-review:
      kind: plan-review
      by: review-plan
      at: 2026-12-09T15:42:08Z
      content_digest: sha256:36885b45a32d2840b54128bf7ff5d1ffcf3d06abd5eab823f88bc81b255cb7aa
      bar: 01c6950f9c0d3b9ef2cfc7dcbd983673082ccb369833857933e3f47ed3f0ac73
      excludes:
      - onepipeline.amendment
      - onepipeline.branch
      - onepipeline.change_url
      - onepipeline.context
      - onepipeline.dispatch
      - onepipeline.driver
      - onepipeline.inputs
      - onepipeline.landing
      - onepipeline.landing_commit
      - onepipeline.landing_evidence
      - onepipeline.node
      - onepipeline.parked
      - onepipeline.projected_status
      - onepipeline.publishing
      - onepipeline.resume
      - onepipeline.rework
      - onepipeline.settlement
      - onepipeline.supersedes
      - onepipeline.withdrawal
  onetaskgraph.template:
    template: onepipeline:plan-description
    digest: sha256:3b1e513429270ca53b2f2723c3eefcfd70c701d93f35f624a1ab110414b6f824
    body_digest: sha256:4448a98d5fe207f4f45946fcc832a2526ece16955fc781b517d0d5b4d690feb8
    answers_digest: sha256:58f3a24489b27c56555842067cd354247d8ba476e9321d8d8af8db3d8d56f7c6
---
Let any host's verified follow-up evidence land as a comment on the matching ticket whoever owns it, keep every other write to a ticket with its owning host, adopt that onefollowup release on this host, and then send the four evidence comments one batch on this host is holding, confirming each lands once.

Three nodes in a chain. `evidence-any-host` (onefollowup) changes `publish` so an evidence comment is never held to the board's Host field, with the e2e journeys and README that state the new contract. `adopt-onefollowup` (ai-orchestrator) moves `config/onefollowup.version` to the release carrying it, waiting on that published release. `rerun-held-evidence`, a direct node in this host's canonical checkout, re-runs the held batch's publish and confirms the comments on the four tickets.

**Requested**

The user asked, of tickets another host owns: "we should be posting evidence comments still is that not how we're configured?" After the manager explained the cause and offered three choices, the user chose the first: "i want you to plan to fix this, different hosts should be able to add evidence comments. and once it's fixed, then rerun on these to ensure it works".

The manager's brief, on the user's behalf, asks that the fix land in onefollowup as a general feature of the library, be released and adopted here through `config/onefollowup.version`, and that the held evidence of batch `Plan-nodes-name-the-skills-their-worker-must-use-and-their-judge-checks` then be sent and confirmed on oneharness #1342, oneharness #1679, ai-orchestrator #1970 and onepipeline-ui #761. Its constraints: ownership is unchanged for everything but evidence comments (copies, withdrawals, re-estimates, assignees, status and comment answering stay the owning host's); whether a closed ticket is reopened, refiled or only commented on is not settled by the brief and is raised if the design depends on it; added GitHub reads and writes stay batched through onefollowup's governor; and the rerun never double-posts.

**Decided**

- **The hold is lifted for evidence comments only, in `publish`** (planner). Today `comments()` in `crates/onefollowup/src/verify/publish.rs` withholds a comment both through `Hosting::hold` and because the same item's re-estimate was held. The change exempts `StagedWrite::Comment` from both `reassigned-away` and `awaiting-takeover`; `route-command-failed` and the public-boundary screen still apply. The `comments` pass (replies and the ticket changes they drive) stays owner-only. Exempting comments from `awaiting-takeover` as well as `reassigned-away` is manager ruling `a0` (channel question c-b3345e1c662c4c965b413df9316d85dc), choosing option (a): a comment changes no record field, so the takeover has nothing to protect from it, holding it would only delay the evidence, and every other write keeps both holds exactly as today.
- **Closed tickets are commented on and nothing more** (planner). Two of the four tickets are Done or Cancelled. The user approved evidence comments and nothing beyond them, and the design does not depend on the answer, so the plan neither reopens nor refiles a closed ticket; the comment itself shows its owner that the problem recurred. This is escalated to the manager as an exception for the user to see.
- **No new contract between nodes** (planner). The receipt kinds, `pending.json`'s entry shape and the comment marker line stay as they are; only which writes publish holds changes, so no format's schema moves and nothing is landed ahead of the behaviour. The upgrade path, a batch whose comment a 0.19 publish held, is held by an e2e journey in `evidence-any-host`, because the rerun depends on it.
- **Release and adoption** (planner). `evidence-any-host` is `feat(publish):`, a minor release under onefollowup's pre-1.0 regime, changing no API or record schema. `adopt-onefollowup` depends on it with no `consumes` and `adoption: published`, waiting on the default `pypi:onefollowup-cli` target this host installs; onefollowup releases through release-plz automatically, so no person performs the release.
- **The rerun is a direct node** (planner). Its deliverable is comments on the board, sent from this checkout's gitignored `.onefollowup/` store, so it commits nothing. It runs `publish` only and never `settle`, which would raise a new review item; it reports whether the batch's publish stays open on the three priority writes that remain the owning hosts'.
- **No budget is added or changed** (planner). Comments keep going out in one `comment add-many` per source through the governor, and the change adds no read; onefollowup's existing `follow-up-batch-store-operations` and `publish-graphql-points-per-batch` budgets keep covering publish. So the plan carries no budget analysis.
- **No spikes** (planner). Nothing needs measuring before the plan is final, and no view a user sees changes.


## The user's words

These quotes are the user's own words, and they bind absolutely. A context line is the
manager's paraphrase of what the user was replying to, there only so the reply can be
understood, and it never binds. The rest of this document restates the user's words and the
manager's guidance; that guidance is a strong default that yields wherever it conflicts with
the user's words. Raise such a conflict to the manager, and never settle it silently.

*Context, paraphrased by the manager: The manager had reported that the skills run's follow-up batch matched four existing tickets that another host owns, and wrote nothing to them.*

> wait for matched tickets another host owns, we should be posting evidence comments still is that not how we're configured?

*Context, paraphrased by the manager: The manager had explained that this host's configuration does not cause this. Since 0.18, onefollowup holds every write to a ticket, evidence comments included, to the board's Host field, so only the owning host writes, and it has no setting for anything else. The manager offered three choices. The first, recommended, changes onefollowup so evidence comments reach any host's ticket while every other write stays owner-only. The second hands these four tickets to this host. The third leaves things as they are. The user chose the first.*

> i want you to plan to fix this, different hosts should be able to add evidence comments. and once it's fixed, then rerun on these to ensure it works

## Manager guidance

This is the manager's guidance, verbatim. It is a suggestion only: it yields wherever a
better way reaches the user's words, except for any part the user's words confirm, which
binds.

**Motivation.** Several machines run orchestrators against the same follow-ups board, and each owns the tickets it filed. When one machine's run hits a problem that another machine's ticket already tracks, that evidence is the most useful thing the follow-up loop produces. It shows the problem recurs, how often, and on which host. Today it never reaches the ticket. The user wants any host's verified evidence to land as a comment on the matching ticket, whoever owns it.

**What happened.** The follow-up batch of run `Plan-nodes-name-the-skills-their-worker-must-use-and-their-judge-checks` (onefollowup 0.19.1, this host `shulgin`) matched four tickets owned by other hosts. Its publish receipted the writes to them `reassigned-away`, and they sit in `.onefollowup/feedback/pending.json` (7 entries for that run):
- oneharness #1342, owned by `lima-hp`.
- oneharness #1679, owned by `U-17UN402ICR95C`.
- ai-orchestrator #1970, owned by `U-17UN402ICR95C` and Cancelled. This run's evidence shows its problem came back: a killed pre-push hook leaves its gate sampling loops running.
- onepipeline-ui #761, owned by `U-17UN402ICR95C` and Done. This run's evidence shows its problem came back: Linux CI exceeds its job window on full-project runs.

onefollowup's README states the rule ("A bound copy, withdrawal, re-estimate, assignee or evidence comment to an item it does not list is receipted `reassigned-away`"), and this host adopted it in commit b085fe38.

**Needs.**
- A host's verified evidence comment reaches a matching ticket that another host owns.
- The fix lands in onefollowup, the library that owns the seam, as a general feature of that library rather than this host's special case. It is released and adopted here through `config/onefollowup.version`.
- Then the held evidence from the skills batch is sent, and it is confirmed that the comments now sit on those four tickets. This is the user's "rerun on these to ensure it works".

**Constraints.**
- Ownership stays what it is for everything other than evidence comments. That is the choice the user picked. Copies, withdrawals, re-estimates, assignees, status and comment answering remain the owning host's.
- Two of the four tickets are closed while the evidence shows their problems recur. Whether a closed ticket should be reopened, refiled, or only commented on is a decision this brief does not settle. Raise it as a question if the design depends on it, because the user approved evidence comments and nothing beyond that.
- GitHub's REST quota is shared across hosts and CI and runs low here. Keep added reads and writes batched, as onefollowup's governor already does.
- The rerun must not double-post: an evidence comment already on an item is never sent again.




<!-- onetaskgraph:template-answers
check_runtime_summary: null
checklist: null
manager_guidance: |
  **Motivation.** Several machines run orchestrators against the same follow-ups board, and each owns the tickets it filed. When one machine's run hits a problem that another machine's ticket already tracks, that evidence is the most useful thing the follow-up loop produces. It shows the problem recurs, how often, and on which host. Today it never reaches the ticket. The user wants any host's verified evidence to land as a comment on the matching ticket, whoever owns it.

  **What happened.** The follow-up batch of run `Plan-nodes-name-the-skills-their-worker-must-use-and-their-judge-checks` (onefollowup 0.19.1, this host `shulgin`) matched four tickets owned by other hosts. Its publish receipted the writes to them `reassigned-away`, and they sit in `.onefollowup/feedback/pending.json` (7 entries for that run):
  - oneharness #1342, owned by `lima-hp`.
  - oneharness #1679, owned by `U-17UN402ICR95C`.
  - ai-orchestrator #1970, owned by `U-17UN402ICR95C` and Cancelled. This run's evidence shows its problem came back: a killed pre-push hook leaves its gate sampling loops running.
  - onepipeline-ui #761, owned by `U-17UN402ICR95C` and Done. This run's evidence shows its problem came back: Linux CI exceeds its job window on full-project runs.

  onefollowup's README states the rule ("A bound copy, withdrawal, re-estimate, assignee or evidence comment to an item it does not list is receipted `reassigned-away`"), and this host adopted it in commit b085fe38.

  **Needs.**
  - A host's verified evidence comment reaches a matching ticket that another host owns.
  - The fix lands in onefollowup, the library that owns the seam, as a general feature of that library rather than this host's special case. It is released and adopted here through `config/onefollowup.version`.
  - Then the held evidence from the skills batch is sent, and it is confirmed that the comments now sit on those four tickets. This is the user's "rerun on these to ensure it works".

  **Constraints.**
  - Ownership stays what it is for everything other than evidence comments. That is the choice the user picked. Copies, withdrawals, re-estimates, assignees, status and comment answering remain the owning host's.
  - Two of the four tickets are closed while the evidence shows their problems recur. Whether a closed ticket should be reopened, refiled, or only commented on is a decision this brief does not settle. Raise it as a question if the design depends on it, because the user approved evidence comments and nothing beyond that.
  - GitHub's REST quota is shared across hosts and CI and runs low here. Keep added reads and writes batched, as onefollowup's governor already does.
  - The rerun must not double-post: an evidence comment already on an item is never sent again.
overview: |
  Let any host's verified follow-up evidence land as a comment on the matching ticket whoever owns it, keep every other write to a ticket with its owning host, adopt that onefollowup release on this host, and then send the four evidence comments one batch on this host is holding, confirming each lands once.

  Three nodes in a chain. `evidence-any-host` (onefollowup) changes `publish` so an evidence comment is never held to the board's Host field, with the e2e journeys and README that state the new contract. `adopt-onefollowup` (ai-orchestrator) moves `config/onefollowup.version` to the release carrying it, waiting on that published release. `rerun-held-evidence`, a direct node in this host's canonical checkout, re-runs the held batch's publish and confirms the comments on the four tickets.

  **Requested**

  The user asked, of tickets another host owns: "we should be posting evidence comments still is that not how we're configured?" After the manager explained the cause and offered three choices, the user chose the first: "i want you to plan to fix this, different hosts should be able to add evidence comments. and once it's fixed, then rerun on these to ensure it works".

  The manager's brief, on the user's behalf, asks that the fix land in onefollowup as a general feature of the library, be released and adopted here through `config/onefollowup.version`, and that the held evidence of batch `Plan-nodes-name-the-skills-their-worker-must-use-and-their-judge-checks` then be sent and confirmed on oneharness #1342, oneharness #1679, ai-orchestrator #1970 and onepipeline-ui #761. Its constraints: ownership is unchanged for everything but evidence comments (copies, withdrawals, re-estimates, assignees, status and comment answering stay the owning host's); whether a closed ticket is reopened, refiled or only commented on is not settled by the brief and is raised if the design depends on it; added GitHub reads and writes stay batched through onefollowup's governor; and the rerun never double-posts.

  **Decided**

  - **The hold is lifted for evidence comments only, in `publish`** (planner). Today `comments()` in `crates/onefollowup/src/verify/publish.rs` withholds a comment both through `Hosting::hold` and because the same item's re-estimate was held. The change exempts `StagedWrite::Comment` from both `reassigned-away` and `awaiting-takeover`; `route-command-failed` and the public-boundary screen still apply. The `comments` pass (replies and the ticket changes they drive) stays owner-only. Exempting comments from `awaiting-takeover` as well as `reassigned-away` is manager ruling `a0` (channel question c-b3345e1c662c4c965b413df9316d85dc), choosing option (a): a comment changes no record field, so the takeover has nothing to protect from it, holding it would only delay the evidence, and every other write keeps both holds exactly as today.
  - **Closed tickets are commented on and nothing more** (planner). Two of the four tickets are Done or Cancelled. The user approved evidence comments and nothing beyond them, and the design does not depend on the answer, so the plan neither reopens nor refiles a closed ticket; the comment itself shows its owner that the problem recurred. This is escalated to the manager as an exception for the user to see.
  - **No new contract between nodes** (planner). The receipt kinds, `pending.json`'s entry shape and the comment marker line stay as they are; only which writes publish holds changes, so no format's schema moves and nothing is landed ahead of the behaviour. The upgrade path, a batch whose comment a 0.19 publish held, is held by an e2e journey in `evidence-any-host`, because the rerun depends on it.
  - **Release and adoption** (planner). `evidence-any-host` is `feat(publish):`, a minor release under onefollowup's pre-1.0 regime, changing no API or record schema. `adopt-onefollowup` depends on it with no `consumes` and `adoption: published`, waiting on the default `pypi:onefollowup-cli` target this host installs; onefollowup releases through release-plz automatically, so no person performs the release.
  - **The rerun is a direct node** (planner). Its deliverable is comments on the board, sent from this checkout's gitignored `.onefollowup/` store, so it commits nothing. It runs `publish` only and never `settle`, which would raise a new review item; it reports whether the batch's publish stays open on the three priority writes that remain the owning hosts'.
  - **No budget is added or changed** (planner). Comments keep going out in one `comment add-many` per source through the governor, and the change adds no read; onefollowup's existing `follow-up-batch-store-operations` and `publish-graphql-points-per-batch` budgets keep covering publish. So the plan carries no budget analysis.
  - **No spikes** (planner). Nothing needs measuring before the plan is final, and no view a user sees changes.
realistic_data: []
repo_wide_effects: null
schema_version: null
sizing: null
spike_findings: []
ten_x: null
ten_x_summary: null
user_words:
- quote: wait for matched tickets another host owns, we should be posting evidence comments still is that not how we're configured?
  context: The manager had reported that the skills run's follow-up batch matched four existing tickets that another host owns, and wrote nothing to them.
- quote: i want you to plan to fix this, different hosts should be able to add evidence comments. and once it's fixed, then rerun on these to ensure it works
  context: The manager had explained that this host's configuration does not cause this. Since 0.18, onefollowup holds every write to a ticket, evidence comments included, to the board's Host field, so only the owning host writes, and it has no setting for anything else. The manager offered three choices. The first, recommended, changes onefollowup so evidence comments reach any host's ticket while every other write stays owner-only. The second hands these four tickets to this host. The third leaves things as they are. The user chose the first.
workload: null
-->
