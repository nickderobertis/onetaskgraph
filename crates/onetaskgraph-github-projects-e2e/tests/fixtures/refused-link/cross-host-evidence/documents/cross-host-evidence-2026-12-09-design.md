---
title: Cross-host follow-up evidence design
project: cross-host-evidence-2026-12-09
metadata:
  onetaskgraph.template:
    template: onepipeline:design-doc
    digest: sha256:4c67c6cd1009a6972675600cf75e6b9b8033592f60968b6591a58297a19bdb6e
    body_digest: sha256:6dccb67a2fe5b5d9f9054ca70c7a7df36e0a425635ded31396f15fa6c441098c
    answers_digest: sha256:b1a3abc5906dfe16cf624828525635101cffc09b3e9e65663ef6fc21ba16fd85
---
## What

Allow verified follow-up evidence from any host to reach the matching ticket, whoever owns it. Adopt the released change on this host, then deliver four held comments and confirm each appears exactly once.

## Why

Evidence from several machines shows ticket owners when a problem recurs and where it happens. Withholding that evidence hides useful reports, including recurrences on closed tickets; delivering it without transferring ownership preserves a clear responsibility for acting on it.

## Goals

- Publish verified evidence on another host’s ticket while keeping every other write, including comment answering, with its owning host.
- Retry previously held evidence successfully and never post the same evidence twice.
- Install the released fix through config/onefollowup.version.
- Deliver the held batch’s evidence once each to oneharness #1342, oneharness #1679, ai-orchestrator #1970 and onepipeline-ui #761, leaving the priority writes withheld and the tickets otherwise unchanged.

## Architecture

onefollowup changes the publication rule; ai-orchestrator adopts its published release before the host retries the held batch.

### onefollowup publish — `onefollowup` (`crates/onefollowup/src/verify/publish.rs`)

Evidence publication becomes independent of ticket ownership; the README states the same contract.

#### Publish evidence across host ownership boundaries

Only evidence comments bypass ownership holds, including while a takeover is pending.

<details>
<summary><strong>High cost to undo</strong></summary>

Installed releases and other hosts rely on this published behaviour.

</details>

A batch with evidence and a re-estimate for another host’s ticket posts the evidence while the re-estimate remains withheld.

<details>
<summary>All other writes retain their ownership checks</summary>

`StagedWrite::Comment` bypasses `reassigned-away` and `awaiting-takeover`, both from `Hosting::hold` and from a held re-estimate or assignee on the same item. Bound copies, withdrawals, re-estimates, assignees, status, Host and Owning runs fields, takeover, and the `comments gather`/`settle`/`answer` pass retain their existing ownership rules.

</details>

<details>
<summary>Routing failures and public-boundary screening still apply</summary>

`route-command-failed` still withholds the comment alongside the item’s other writes, and `screened_comments` still checks every evidence comment.

</details>

<details>
<summary>Previously held evidence retries without changing stored formats</summary>

An unsettled 0.19.x batch with an evidence entry withheld `reassigned-away` in `pending.json` posts it on the next `publish --batch` and drops that pending entry; held re-estimates and assignees remain withheld. Existing receipts or read-back of the existing comment marker prevent another post. Receipt kinds, pending-entry shape and marker syntax stay unchanged.

```text
<!-- <namespace>:follow-up-comment run="…" root_cause="…" -->
```

</details>

**Reversible decisions (1):**

<details>
<summary>Keep requests batched through the governor</summary>

Comments still use one `comment add-many` per source, with no added per-item reads or writes and no Host-field listing for a comments-only publish.

</details>

### ai-orchestrator onefollowup pin — `ai-orchestrator` (`config/onefollowup.version`)

The host installs the onefollowup release carrying the evidence change.

`config/onefollowup.version`, the `onefollowup-cli` requirement in `pyproject.toml` and its `uv.lock` entry name the same released version.

**Decisions, all reversible (2):**

<details>
<summary>Wait for the published release before adoption</summary>

The adoption depends on `evidence-any-host` with no `consumes`, uses `adoption: published` and waits for `pypi:onefollowup-cli`, released automatically through release-plz.

</details>

<details>
<summary>Update host expectations with the release</summary>

Update `tests/linked_divergences.py` and any affected tests, docs or templates to the new rule; `onefollowup.yaml` stays unchanged.

</details>

### Held follow-up evidence — `ai-orchestrator` (`.onefollowup/`)

The canonical host checkout publishes the held batch twice to deliver evidence and verify duplicate prevention.

```sh
onefollowup publish --batch Plan-nodes-name-the-skills-their-worker-must-use-and-their-judge-checks
```

**Decisions, all reversible (3):**

<details>
<summary>Comment on closed tickets without reopening them</summary>

The rerun adds evidence to ai-orchestrator #1970 (Cancelled) and onepipeline-ui #761 (Done), as well as oneharness #1342 and #1679, without reopening, refiling or changing any ticket’s status, Host, priority or body.

</details>

<details>
<summary>Retry publication only from the existing host store</summary>

The direct node uses the adopted release and existing gitignored `.onefollowup/` store, runs neither `settle` nor the `comments` pass, and leaves the canonical checkout clean on its base branch.

</details>

<details>
<summary>Report remaining held writes after evidence is delivered</summary>

After the second publish, report comment URLs and marker counts, the removed pending comment entries, the three priority entries still withheld, and whether those writes keep the batch’s publish record open.

</details>

## Acceptance criteria

### Judge-verified

- `config/onefollowup.version`, the `onefollowup-cli` requirement in `pyproject.toml` and the `onefollowup-cli` entry in `uv.lock` all name the onefollowup release carrying the `evidence-any-host` change; the report quotes `onefollowup --version` as installed in this node's worktree after provisioning, naming that release.
- No test, doc or template of this repository states that an evidence comment is held to the board's Host field; the report quotes the search it ran over docs, tests and templates and its result.
- The report quotes the installed `onefollowup --version` in this checkout naming the release `config/onefollowup.version` names, and the first publish's output or receipts showing each of the four held evidence comments receipted written, with its comment URL.
- Each of oneharness #1342, oneharness #1679, ai-orchestrator #1970 and onepipeline-ui #761 holds exactly one comment carrying the follow-up-comment marker of batch `Plan-nodes-name-the-skills-their-worker-must-use-and-their-judge-checks`, shown by the issues' comment listings quoted in the report after the second publish, which receipts no new comment write.
- `.onefollowup/feedback/pending.json` no longer holds the four comment entries of batch `Plan-nodes-name-the-skills-their-worker-must-use-and-their-judge-checks`, and still holds its priority entries withheld `reassigned-away`, quoted in the report; the four tickets' status, Host field, priority and body are as they were before the publish, as their reads before and after show.
- The checkout's `git status` is clean and on its base branch at the end, quoted in the report.

### Merge-path-verified

- Publishing a batch that stages an evidence comment on an item whose Host field names another host posts the comment on that item, receipted with the store's written answer, whether the comment is staged alone or beside other writes; every other write staged on that item — a re-copy of its bound copy, a withdrawal, an assignee, a status change and a re-estimate — is receipted `reassigned-away` and recorded withheld in `pending.json`, and none of them reaches the store. The same holds for an item awaiting the takeover, its non-comment writes receipted `awaiting-takeover`.
- A batch whose publish under the previous behaviour left an evidence comment withheld `reassigned-away` in `pending.json` (its publish record unsettled) has that comment posted on its item by the next `publish --batch`, its `pending.json` entry dropped, while that item's held re-estimate stays withheld `reassigned-away`; a further `publish --batch` posts no second comment, and the item holds exactly one comment carrying the batch's marker for that root cause.
- An evidence comment on an item whose route command failed is still withheld `route-command-failed` with that item's other writes, and the comment pass (`comments settle`) still withholds a reply-driven ticket change to an item whose Host field names another host as `reassigned away`.
- Every ai-orchestrator follow-up e2e journey passes against the adopted onefollowup release.

## Planned tasks

![Dependency graph of the plan's tasks](./cross-host-evidence-dag.png)

<details>
<summary>All 3 planned tasks</summary>

| Task | Unit | What it delivers | Depends on | Where it lives |
| --- | --- | --- | --- | --- |
| feat(publish): post evidence comments on a ticket whichever host owns it, keeping every other write the owner's | onefollowup publish | Cross-host evidence publication and regression journeys | none | /home/whoop/ai-orchestrator/.plans/tasks/feat-publish-post-evidence-comments-on-a-ticket-whichever-host-owns-it-keeping-every-other-write-the-owner-s.md |
| fix(deps): adopt the onefollowup that posts evidence comments on a ticket whichever host owns it | ai-orchestrator onefollowup pin | Published release installed and host expectations aligned | [feat(publish): post evidence comments on a ticket whichever host owns it, keeping every other write the owner's](/home/whoop/ai-orchestrator/.plans/tasks/feat-publish-post-evidence-comments-on-a-ticket-whichever-host-owns-it-keeping-every-other-write-the-owner-s.md) | /home/whoop/ai-orchestrator/.plans/tasks/fix-deps-adopt-the-onefollowup-that-posts-evidence-comments-on-a-ticket-whichever-host-owns-it.md |
| Send the skills batch's held evidence comments to the four tickets other hosts own and confirm each landed once | Held follow-up evidence | Four evidence comments delivered once and verified | [fix(deps): adopt the onefollowup that posts evidence comments on a ticket whichever host owns it](/home/whoop/ai-orchestrator/.plans/tasks/fix-deps-adopt-the-onefollowup-that-posts-evidence-comments-on-a-ticket-whichever-host-owns-it.md) | /home/whoop/ai-orchestrator/.plans/tasks/send-the-skills-batch-s-held-evidence-comments-to-the-four-tickets-other-hosts-own-and-confirm-each-landed-once.md |

</details>

