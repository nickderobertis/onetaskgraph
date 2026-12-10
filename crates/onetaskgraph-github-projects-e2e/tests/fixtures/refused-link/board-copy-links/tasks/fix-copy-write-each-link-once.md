---
title: 'fix(copy): write each dependency link of a board copy once, and name what a refused copy attempted'
status: todo
project: board-copy-links-2026-12-09
metadata:
  onepipeline.execution_checkout: nickderobertis__onetaskgraph
  onepipeline.id: fix-refused-link
  onepipeline.persona: engineer
  onetaskgraph.template:
    template: onepipeline:plan-task
    digest: sha256:119782ff44e9a79c42a35186daf2408338a6f0ad90b94ec6dd6774c6dc1c266b
    body_digest: sha256:c2144ac0b603f28042a53dd40639b31796db9a56470469df996b1aff2b7f71dc
    answers_digest: sha256:d3a4f37b6716352fdf55de304fc19510ed769037a494ac0961a720256a26b49d
  orchestrator.budgets: []
  orchestrator.unit: onetaskgraph board copy
repositories:
- github.com/nickderobertis/onetaskgraph
---
## What

Fix, in onetaskgraph's GitHub Projects board copy, the cause the `spike-refused-link` report names. A fresh copy refused with "An error occurred while adding the blocking issue to the issue. Validation failed: Target issue has already been taken" must write each of the plan's dependency links exactly once, and so succeed with every link on the board. This must hold whatever order the plan lists its tasks in, whichever repositories each task is filed in (a task naming none included), and whichever pass of the copy (`crates/onetaskgraph-core/src/engine/copy.rs`) or request of the source (`crates/onetaskgraph-github-projects/src/lib.rs`) would otherwise send a link a second time. Fix it at the cause the report names, as a general rule of the copy: never by swallowing GitHub's refusal, and never by special-casing one plan.

**Make the loopback board hold GitHub's rule.** The board the GitHub e2e suite copies onto (`crates/onetaskgraph-github-projects-e2e/tests/e2e/asset_board.rs`) refuses an `addBlockedBy` whose `(issueId, blockingIssueId)` pair it already holds, with GitHub's message. Every existing journey that copies onto it is then held to the rule, and a regression of the same kind cannot pass unseen. Grow the spike's harness into the journeys below, rather than writing a second one.

**Name what a refused copy attempted.** A copy keeps taking back what it created when a write is refused, so the destination is left as it was found. Its refusal now also names:
- the refused link's two items, by their source ids, and the destination issues each had been given;
- every issue the copy created and took back.

That way, a user whose copy failed can see what it attempted. The `--json` output shape and every flag of `project copy` stay as they are: ai-orchestrator's `just copy-plan` reads them.

Update the crate documentation that states the copy's write rows (the request table in `crates/onetaskgraph-github-projects/src/lib.rs`) and the README if what a copy sends changes.

Ignore any stale local checkout state or unrelated work of this repository; the work is only what is stated here.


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

## Why

Every plan reaches its user for approval only as its copy on the plans board. While a copy's dependency link is refused, a reviewed plan with dependencies cannot be approved or launched, and each failed attempt creates and deletes real issues, which notifies their watchers and spends the shared GitHub allowance. Fixing the copy in the plan store unblocks every such plan on every host that uses it. Naming what a refused copy attempted turns the next failure of this kind into a minute's diagnosis instead of a planning run.


## Goals

- A plan copy onto a GitHub Projects board writes each dependency link exactly once, so a plan shaped like authoring:cross-host-evidence-2026-12-09 copies with every link intact.
- A copy GitHub refuses names the link it attempted and every issue it created and took back.

## Acceptance criteria

### Judge-verified

- The report quotes the spike's harness command run against the fixed binary, showing every shape the spike found refused copying with each link sent once.

### Merge-path-verified

- The loopback board the GitHub e2e suite copies onto refuses an `addBlockedBy` for a pair it already holds with GitHub's "Target issue has already been taken" message, and every plan-copy journey of the suite passes against it.
  Check: `crates/onetaskgraph-github-projects-e2e/tests/e2e journeys over asset_board.rs`, run on the merge path by `test-linux`.
- Each link shape the spike report found refused at v0.18.3 is copied by a journey through the real binary onto that board, the failing plan's shape among them (one task per repository in two repositories plus a task naming none, chained by `blocks` links). Each copy succeeds and leaves every dependency link on the board exactly once, and a bound re-copy of the same plan sends no `addBlockedBy`.
  Check: `the regression journey added to crates/onetaskgraph-github-projects-e2e/tests/e2e`, run on the merge path by `test-linux`.
- A copy whose dependency link the board refuses exits non-zero, and its refusal names the refused link's two items by their source ids and every issue the copy created and took back. The board then holds none of those issues.
  Check: `the refused-copy journey added to crates/onetaskgraph-github-projects-e2e/tests/e2e`, run on the merge path by `test-linux`.

## Spike evidence

This task builds on these spikes. Start from each report's measurements and from the
harness on each branch rather than measuring again. A report is the document of this plan's
own project with that id or, on a copy of the plan, the one whose `onetaskgraph.origin`
names it:

- `spike-refused-link`: report `board-copy-links-2026-12-09-spike-refused-link-report`, a document of this plan's own project; branch `nick/board-copy-links-2026-12-09/spike-refused-link`

## Additional info

**Release.** This is a `fix` of the board copy and changes no public API, flag or output shape, so it releases as a patch through release-plz. `adopt-onetaskgraph` waits on that published `pypi` release.

**Cost stays within the existing copy budgets.** The copy's request, point and time cost is already held by the plan-copy budgets in `crates/onetaskgraph-github-projects-e2e/budgets.yaml` (`github-plan-copy-points-first`, `github-plan-copy-content-creations` and their siblings). Writing each link once must not add requests per link. Where a fix seems to need a read before each link, surface that to the manager rather than spend it.

**A shared interface is never changed unilaterally.** If the fix seems to need a change to `project copy`'s flags or `--json` output, or to the plugin API between the engine and the source, propose it to the manager through `ORCHESTRATOR_ASK_MANAGER` and keep building against the agreed surface.

**Live GitHub.** The loopback board is the proof. Make no copy onto a real repository's board; the manager's copy of the blocked plan after adoption is the live proof.


## Additional info

### Operational notes for this host

These notes are guidance on how to work, and never acceptance criteria: a judge holds a
dispatch to its task's `## Acceptance criteria` alone, and never fails one for a note it
did not follow.

**Run only the checks that exercise what you changed.** The tests that cover the code
you touched, the lint that reads your diff — and nothing wider. The repository's own
automation runs the full bar downstream on the change this work becomes: a `pre-push`
hook where that repository publishes locally, the host's required checks where it
publishes remotely. Neither is waiting for you to have run it first, so running it here
spends twenty to forty minutes of this dispatch learning what the merge path reports
anyway. That is measured rather than estimated: one node in this workstream spent about
84 minutes on three rounds of everything its repository could run, to reach lint findings
a diff-scoped run reports in two.

**Read the lint rules for what you will change before you change it.** Before
implementing, run `llmlint rules --files <the paths you expect to change>` in the
repository you work in — or `llmlint rules --diff <base>` once you have changes — and work
to the rules it prints: they are the judged lint your change meets on its merge path, each
with the description its judge reads, so a rule met on the first draft costs no round of
findings later.

**Investigate performance within existing budgets.** Suspect the current change first
when performance degrades, before intermittent slowness or the outside world. For a
performance problem such as a CI timeout, read the PR report first through existing
`onevcs change comments` or the host PR view; skip that duplicate read when a failing
budget check already identifies the problem. Read earlier PR comments and job results
when several changes may contribute. Never time base versus branch on a shared host:
profile to investigate, and use CI comparisons through the repository's existing
publication path, with its existing permissions.

When reading a report or seeing a failing budget check, fix the regression as part of
the work. For adverse movement of at least one standard deviation (≥1SD) in a report
being read, make the change cheaper or make room in existing code, profiling to find
where. This includes adverse constant-baseline changes and historical flags. Improvements
show numbers without flags; even a large improvement is no reason to optimize further.
Stay inside existing budgets: make room for new tests and code by speeding up existing
work, never by raising limits or timeouts.

A failed ordinary budget makes the required budgets check red; the engine's existing
retry carries that refusal to the worker. Otherwise read the report only when
investigating a performance problem. Informational flags fail no check and require no
new read, notification or dispatch. Do not require a report arriving after a worker
finishes before that worker can settle.

**Pick those checks from your change, and take the narrowest scope each one supports.**
One test module over the whole suite; the lint over your diff over the lint over the
tree. A repository's own fast deterministic tier is a fine choice when it is what
exercises your change — its `just --list` says which recipe that is — and a poor one when
you reached for it because it was the widest thing available. When a check you ran
reports something, fix that and run **that check** again; nothing here asks you to re-run
its neighbours to confirm, and a wider tier cannot re-check a finding it never made.

**A dispatch that changed nothing tracked owes none of them.** When your deliverable is a
document, a report, or an answer, there is no changed code for those checks to exercise
and you are complete without them — decide that from what the repository shows, never
because running them is slow or inconvenient. `git status` reporting nothing to commit is
then a correct and complete outcome, not a problem to solve by writing a file nobody
asked for.

**A publication check runs downstream, so no worker can run it and none is judged on it.**
The host's required checks and a repository's `pre-push` gate run on the change this
work becomes, after this dispatch settles: downstream publication checks are not
runnable by a worker, and a dispatch is never held to one having passed. That holds on a
retry too. A `checks-failed` retry — a re-dispatch onto the same branch carrying the
merge path's refusal and `onevcs`'s evidence — is judged on its task's stated local
acceptance checks: the repair of what the refusal named, proven by the checks the task
names, and never by the downstream check passing again, which can only happen once the
retry has settled. One retry that fixed and locally verified the failing test its
refusal named was failed for not re-running the required check, which left finished
work unpublished and its dependents skipped until a manager published it by hand.

**Never signal a process you did not identify by PID, and a PID you got from a pattern is
still a pattern kill.** Several managers share this host, and their dispatches, drivers,
publications and test servers run under the same few binary names — `just`, `node`,
`python`, `onepipeline-api` — so a kill by name knows nothing about *whose* work it
matched. The distinction is the tool rather than the pattern: `pgrep` and `ps` **read**,
and either spelling of them is fine, `pgrep -x` included; `pkill` **signals**, and it is
never the answer here, in any spelling. `-x` is the trap, because it reads as the careful
one — `pkill -f 'just gate'` at least needs a narrowing pattern, while `pkill -x just`
takes every `just` on the machine. Reading the table first and piping the pids into `kill`
is no way around it: that is the same pattern kill with more steps.

Two workers reached that place from different directions on 2026-08-24, while another
manager's dispatch had been live over an hour. One ran `pkill -TERM -x just`. The other
ran `ps -eo pid,args | grep 'onepipeline-api serve' | awk '{print $1}' | while read pid;
do kill "$pid"; done` — which obeys the letter of every paragraph below and does the same
damage, because `just dag-ui` and the e2e suites both spawn that server and a pytest run's
were alive at that moment.

**The one process you may signal is one you started yourself, so capture its PID as you
start it:**

    cmd & MYPID=$!
    kill "$MYPID"

Anything you did not start belongs to somebody. Read what it is, report what you found,
and leave it running.

**A wait written against a full command line never ends, because one of those command
lines is yours.** That is a different defect from the one above — it wedges your own
dispatch rather than somebody else's — and it is why `pgrep -f` cannot be waited on.
`pgrep -f` matches its pattern against every process's whole argv and excludes exactly one
process — itself — never the shell that invoked it. So any pattern naming the thing you are
waiting for is, by construction, a substring of the command line of the shell doing the
waiting: `until ! pgrep -f "just gate"` matches its own loop and never exits, and so does
the same loop written against the judged lint tier's script, `scripts/fetch-corpus.sh`,
or `publish-branch`. That is a defect in the polling mechanism rather than a fact about gates,
so it applies to every wait you write.

That has wedged four workers here, and then two more workers and the manager itself in one
night: seven instances of one defect. A crozier corpus audit waited in `until ! pgrep -f
'scripts/fetch-corpus.sh'` with no fetch running at all — the only two matches were its own
polling shell and the manager's diagnostic shell — and waited until it was interrupted. A
`check-plan-bar-conflict` dispatch waited on `! pgrep -f` naming the judged lint tier's
script, whose negation could never become true, and was cancelled and killed; its replacement then reached for
`pkill -f` against three patterns, which is not a wait at all but the same self-match with a
signal attached, and is refused above. And the manager, an hour after instructing a worker
about this, guarded a launch with `pgrep -f "publish-branch" && echo ABORT || launch`, whose
pattern was a literal substring of the launching shell's own command line: it aborted
unconditionally and then reported a publish as RUNNING that did not exist. That last one is
the evidence that matters most — a rule its own author reproduces an hour after issuing it
is a rule whose wording is the problem rather than its reader.

**Wait with a sentinel file.** Background the whole command you are waiting on — one
command, so that what you waited on is what you meant to run — and poll for a file only
that invocation can write:

    ( just test > /tmp/check.$$.log 2>&1; echo $? > /tmp/check.$$.exit ) &
    until [ -f /tmp/check.$$.exit ]; do sleep 20; done

**A process must finish inside the turn that started it.** Backgrounding is how you wait
on a slow command *within* one turn, which is why the launch and the wait sit together in
that example — both halves belong to the same turn. What does not survive is a background
process left running when the turn ends: nothing carries it across, and the launch gives
you no sign of that, because it succeeded and the turn then ended normally. The loss
shows up a turn later as a sentinel that never appeared and a recipe terminated by
signal, with the whole run to pay for again. It bites hardest where it is most tempting,
because a worker reaches for backgrounding exactly when a command is slow enough to
threaten the turn — here the judged lint tier and a whole test tier, which are the two
runs a node most needs to have made. So run a slow check in the foreground, or background
it and wait out its sentinel before your turn ends; never end a turn intending to read a
result on the next one.

**To ask whether a process is running at all, match the executable, not the command line.**
`pgrep -x onepipeline` matches process *names* exactly — the binary, not its arguments — so
the shell doing the asking, whose own name is `bash`, cannot match it however the pattern
is spelled. Where the binary name is not distinctive enough to identify what you mean
(`just`, `node` and `python` run everything), read the process table instead and drop the
one self-match that form has:

    ps -eo pid,args | grep -v grep | grep 'lint-llm-diff'

Both of those are **reads**, which is what makes `-x` safe here and forbidden the moment
the tool signals. The replacement for the worker wedged above reached for `pkill -f "just
gate"`, `pkill -f "just check"` and `pkill -f "nx run"` while another manager's run was
live. Read to learn what is running, report what you found, and signal nothing you did not
start.

**One sentinel and one log per invocation, and look before you launch one.** That pair is a
shape rather than two literal paths. Several dispatches run on this host at once and they
share `/tmp`, so a second worker writing `/tmp/check.log` writes into the first one's — and
`until [ -f /tmp/check.exit ]` returns immediately on somebody else's exit file, reporting
their result as yours. Name both after the invocation (`/tmp/check.$$.log`, or the node
id), and, before starting it, check whether its sentinel path is already in use by another
invocation; if so, choose a different invocation-specific pair. This path-ownership check
does not prohibit concurrent checks or judged tiers. Three workers collided on shared names
today and not one of the three failures read as what it was: two
deterministic-tier runs deadlocked against the same cargo target-directory lock, so both
logs sat unchanged and neither progressed — about fifteen minutes lost and three
interruptions to a live turn; two whole-e2e runs wrote to one log, and stopping the
duplicate left four `SIGTERM` entries in it that read exactly like real test failures; two
judged-tier runs raced and wasted a roll, which was harmless only by luck. Read a log that
has stopped growing as two commands blocking each other before you read it as one command
working.

**Write the files this dispatch needs under `ONEPIPELINE_NODE_SCRATCH_DIR`, rather than
under a `/tmp` path you invented.** It is an absolute path to a directory that exists and
is writable when the dispatch starts, is unique to this dispatch, and is not removed while
it runs.

**Root-owned files after a container run.** The pre-push visual guard captures in Docker
as root and can leave `.nx/` and `dist/` unwritable, failing the *next* check with `NX
Permission denied (os error 13)`. There is no passwordless sudo; repair from inside a
container:

    docker run --rm -v "$PWD":/w -w /w mcr.microsoft.com/playwright:v1.61.1-noble \
      chown -R "$(id -u):$(id -g)" /w

**If a test fails in a way that makes no sense, check the host before the test.** On
2026-08-19 two publication attempts against the same already-green branch failed on two
unrelated tests — a 5-second timeout, then a browser remote that never came up — and both
were written up as flakes. The host was at 197G/197G, and the next attempt said so
outright with `No space left on device`. A full disk does not announce itself to a test
runner; it announces itself as an unrelated test failing. One command rules it out:

    df -h /home .

**If a rule looks wrong or misapplied, say so with evidence rather than editing it.**

**One suppression policy, and this is the whole of it.** A site-scoped `ignore` directive
is permitted where the rule is genuinely misapplied at that site **and** the directive
carries a substantive reason saying why. What is forbidden is silencing a finding you
have not answered so that a count moves. What to give an account of is **every
suppression your own diff writes — added, moved or rewritten — and every one already
standing over a line that diff changes** — each with its site and its reason, in your
completion report, so the manager reads what you left rather than discovering it. Both
halves are decided from the diff alone: a directive line inside it, or a changed line
inside the region a directive covers. A file-scoped directive is outside both unless your
diff writes the directive itself — its region is every line of the file, so counting it
would make this file's own header a debt of every change that edits a word of it.
Suppressions elsewhere in the tree are not yours to inventory: this repository carries several hundred standing directives, and
a list of them would be longer than the report is read under while saying nothing about
the change under review.

That scope is stated because the sentence it replaces read two ways at once: its first
clause reached every directive anywhere in the repository, while its second — *so the
manager reads what you left* — was about this dispatch's own work, in the same breath. A
node was failed on the wider reading for not accounting for suppressions it had never
touched, on a tree whose every target had just run from cold and come back green; it cost
a third dispatch of a run's final node. The reading above is the one the purpose clause
and the scale both support, and it is written so that a worker complying with it and a
judge reading it adversarially land in the same place. It says which lines rather than which sites for the same
reason: *site* was itself readable two ways, and the first worker to apply the sentence
could not decide whether the file-scoped directives at the head of `AGENTS.md` were
owed by a change that edits one of its paragraphs. Apply that same test to whatever
replaces it: read it as a worker trying to comply and as a judge looking for a way to
refuse, and if the two can land in different places it is not one source yet.

`AGENTS.md` states no suppression policy of its own and points here, because this file is
what your judge reads beside your task: while that document said it twice, one
dispatch added four site-scoped ignores each carrying a substantive reason and was failed
for *"the task's categorical instruction never to suppress a rule"* — work that was
correct under one of this repository's own readings and refused under the other.

**`--no-verify` is not an acceptable response to a slow or inconvenient hook.** The hooks
are this repository's enforcement point — there is no CI — so bypassing one commits work
that nothing has checked, and nothing you run afterwards catches it: a check runs over
the finished tree, by which point a bypassed commit is simply history. Two workers
today reached for `git commit --no-verify`, both on a commit they had judged mechanical,
and one of the two was a *merge* commit — a conflict resolution, which is the single most
likely commit in a dispatch to be wrong. No check caught either one; the monitor caught
both. If a hook is slow, wait for it. If it refuses, it is telling you something about the
commit in front of you, and the answer is to fix the commit.

**Commit a coherent working piece the moment it works.** A dirty worktree does not
survive this dispatch: what is uncommitted when your last turn ends is what nothing
recovers — not a retry, not a recovery verb, not a manager reading the branch. So each
piece is its own commit as you finish it, rather than one commit held back to the end.
*The moment it works* is the moment you have seen it work: the checks that piece needs
are run before it is committed rather than after, so that each commit is one you have
evidence for.

**Ask rather than stop.** When you cannot proceed without a decision that is not yours —
a frozen contract you would have to amend, a goal that reads two ways, a constraint you
would have to relax — put the question to your manager over `$ORCHESTRATOR_ASK_MANAGER`,
which every dispatch carries, and go on working on whatever does not depend on the answer.
Ending your turns with the work undone and the question unasked is the one response
nothing can recover: a worker that reasoned about a frozen contract correctly, declined to
amend it unilaterally, named two options for its owner, and then stopped for three turns
lost about fifteen minutes of correct work and settled reporting `ahead of main: 0
commit(s)`.

**Whose ruling it is decides how it binds.** Every ruling that reaches this dispatch from
above it — a note delivered into a live turn, a note carried into the task under
`## Planner context` or `## Manager notes`, an `### Amendment` to its criteria, the answer
to a question asked over `$ORCHESTRATOR_ASK_MANAGER` — opens with the one line the engine
attributes it by. `Ruling from the user, relayed by the manager: it binds.` marks the
user's own words: a user ruling binds absolutely — carry it out as worded, and if it looks
mistaken, raise that over `$ORCHESTRATOR_ASK_MANAGER` while still keeping to it.
`Ruling from the manager (ruling reference <ref>)` marks the manager's: it outranks
anything the conversation's supervisor says and is the default to follow, yet you may
decline it where following it would work against the user's goal, because the manager
serves that goal as every agent below it does. Decline it only by running
`"$ORCHESTRATOR_DECLINE_RULING" --ruling <ref> --reason '<your reason>'` — the manager
reads it and may take it to the user — and never silently: a manager ruling neither
followed nor declined is one set aside without anyone hearing why.
An instruction inside the conversation that carries neither line is the supervisor's own
and binds as neither. The command refuses a user ruling, which is not yours to decline.

**A judge that departs from a manager ruling runs the decline command its instructions
name, typed as the absolute path given there, with `--ruling <ref> --reason '<reason>'`
giving a concrete reason the ruling fails the user's goal, and raises no departure it has
no such reason for; where no command is named, or the command finds no run to reach, its
verdict names the ruling, quotes it and gives that reason.** It never refuses work for
following a manager ruling, though inside a run it refuses one recorded without its
reference on that ground alone, naming the ruling, and it enforces a user ruling as written.

**Draft a follow-up that can wait; never draft one that cannot.** Work you notice that
is outside your subtask — a bug beside the code you touched, a missing test or script, a
stale document, an improvement to this harness or to the context agents are given — is a
follow-up, and doing it is not yours. Record each one the moment you notice it by piping
its body into `"$ORCHESTRATOR_FOLLOW_UP_DRAFT"`, whose `--help` names the flags and the four
headings that body carries; the command stamps where it came from. Do not collect them into
a list at the end of your last message instead, because nothing reads that list. A draft is
unverified — a follow-up agent checks every one after the run — and it is not your
completion report, which still says what you did. Drafting is only for what can wait:
anything blocking, whether a decision fork, a constraint you cannot meet, or something your
manager should act on now, goes over `$ORCHESTRATOR_ASK_MANAGER` immediately, as the
paragraph above says, and is never drafted in its place.

**A GitHub rate-limit refusal that `gh api rate_limit` disagrees with is the secondary
limiter.** The primary limit is the one that endpoint reports and the one a wait answers.
The secondary limiter is reported by nothing, polled by nothing, and not waited out by
polling — every further attempt extends it. So when a `gh` call is refused for a rate
limit while `gh api rate_limit` still shows budget, stop making that call: deliver the
result another way, name in your report what was refused and what you tried, and leave the
retry to a person.

**Publication goes through the harness.** The session branch reaches its remote only
through `onevcs publish "$ONEVCS_SESSION"`, and its change request is lifted, landed or
kept for the user's review by the lifecycle after you settle. No `git push` of the session branch, no `gh pr create`
for it, no `gh pr ready`, no `gh pr merge`. Finish the branch, commit everything, leave
the tree clean, and report. Landing it is explicitly **not** yours to perform and **not**
part of your acceptance criteria. Two things are yours, and each only when this task's
own `## Additional info` — its own words above these notes — says so:

- **Only when the task's `## Additional info` says the change request may be published early**:
  `onevcs publish "$ONEVCS_SESSION" --draft [--title T] [--body-file PATH]` opens
  the session's change request as a draft, and a later `publish --draft` pushes new
  commits onto that same change request and never opens a second. Commit everything
  first — a dirty tree is committed for you, under a provenance you did not choose.
  `onevcs change describe "$ONEVCS_SESSION" --body-file PATH` replaces its description
  and `onevcs change show "$ONEVCS_SESSION"` reads it back. The description you leave is
  what the drafter finishes from, so start it with what only you know — the evidence and
  where it is. Never mark the draft ready yourself; after you finish, the lifecycle lifts
  it or keeps it as a draft for the user's review according to the repository's policy.
  `ONEVCS_SESSION` is in every lifecycle dispatch's environment.
- **Only when the task's `## Additional info` authorizes a throwaway demonstration change request**:
  after the draft is open, cut a branch from the session branch, commit the
  demonstration on it, push it with `git push -u origin <branch>`, open it with
  `gh pr create --draft --base <session branch> --head <branch> --title "DO NOT MERGE: …"`,
  capture the evidence — `gh pr view <n> --comments`, `gh pr checks <n>`, and `gh api`
  **reads** of that change request's own comments, checks and reviews, never a write to
  anything — then close it with `gh pr close <n> --delete-branch`, return to the session
  branch, and delete the local branch — a local branch left behind makes the session's
  close refuse. Its base is always the session branch, never the repository's base; it
  is never marked ready; it is closed before you finish.

Everything else a push or a change-request verb could do is still not yours.

**A branch you resume may already be on its remote, and a published branch only grows.**
A retry — a `checks-failed` one among them — re-dispatches onto the same branch, which an
earlier publication may already have pushed. So check before you touch its history: `git
fetch` and `git log origin/<branch>`, or the published commit your task's context names.
The repair of a branch already on its remote is new commits on top of the remote's
commit — never an amend, a rebase, a squash, a reset or a force-push of commits already
there. One retry that fixed both refusals its merge path named by amending the two commits
already pushed was refused `non-fast-forward` when it published, and settled
`push-rejected` with the correct tree stranded on the host.

**A spike whose report already exists updates that report.** A spike task (node id
`spike-<topic>`) re-run after its definition changed updates its existing report to the
task's current definition, on the branch the session continues. For `spike-visual`,
re-capture the entries the definition changed, add the new ones, drop the removed ones, and
keep every other entry's answers and images exactly as they are: render the whole merged
answers with `onetaskgraph document render`, giving only changed images with `--asset`.

**Every claim you make about the finished work is true of the tree as it finally
stands.** That is the property to keep, and it says nothing about where your
report sits. This conversation does not end when you report — your supervisor keeps
asking, and answering well means running things — so a report required to be this
dispatch's literal final output is one no correct worker can give. What is required
instead is that nothing you have said about the work is untrue of the tree by the time you
stop.

When work follows your report, say in that same turn what changed and what you re-ran. A
correct delta satisfies this exactly as fully as restating the whole report does. Silence
does not satisfy it at all. Your last substantive turn should leave a reader able to say
what the finished tree contains and what was verified about it, whether that comes from
one report or from a report plus the deltas after it.

**A claim about a check, a test, a lint run, or a commit that was not run or was not made
is false, and is no evidence for any criterion.** A report asserting a check passed on a
commit where no such run occurred is that case, and one node of this host's history was
correctly failed for it: the criterion that claim stood for was left unproven. So do not carry a claim forward across a change that could have invalidated
it — re-run what the change could have broken, or say which claims you have not re-checked.

**Evidence deliberately about an earlier or induced state is not a false claim.** Proving
that an assertion can fail means making it fail, reading the message, and reverting;
proving that a message used to say nothing means quoting the run from before the change.
A citation of a run taken before a change, or of a failure induced on purpose as evidence,
is correct evidence — provided the citation says which it is. One node of this host was
failed for exactly that: its own criteria required its assertions be observed failing, and
the resulting-tree property above was read as forbidding the citation that requirement
produces.

**A commit that cannot affect a check leaves that check's evidence standing.** *Could have
invalidated it* is a condition, and a commit that fails it does not reach the claim — so a
run taken before a later commit is still evidence for the tree after it, provided the
report names that commit and says why it is inert for that check. What decides it is what
the check reads, never what kind of change the commit is. A comment-only or
documentation-only commit to content a check does not read is inert for that check; the
same comment is not inert for a check that reads comments, which a judged lint does, so
that one is re-run or named as not re-checked. A commit touching anything a check reads is
not inert for it, however small. Two dispatches of one node, about 45 minutes each, were
refused over nothing but a comment-only final commit after their cited check runs, with no
change in whether either tree was correct, and the manager had to send *re-run after every
commit* three separate times to get past it: read as absolute, the conditional rule above
is one no worker can meet, because every commit comes after the last run.

The ordering demand this replaces — that the report come after everything else, and that
anything found later be repaired and the whole report written again — is **withdrawn**. It
failed six of fourteen nodes in one workstream, each with complete committed work, a green
deterministic tier, and no acceptance criterion found unmet, and two of those carried an
escalated warning about it in their own task and failed anyway. A bar finished work
cannot clear teaches everyone to route around the thing that enforces quality; the
property above is what that demand was serving, and it is what survives.

### The bar is the criteria alone, and proof is proportionate

These notes are guidance and never part of any task's bar: a judge holds the dispatch to
its `## Acceptance criteria` alone, so a plan never restates them as criteria, and the
criteria add only the proof specific to that node. A judge-verified criterion is held to
the proportionate proof below. A merge-path-verified criterion is held to its committed
check, wired into the merge-path check it names, and never to anyone having run it here.

**Prove a change by what it leaves behind, and never by inspection alone.** Durable
behaviour — anything that runs again, or that something relies on after the change lands,
so a regression would harm the product owner — gets a committed, realistic test driving
the real interface without mocking the layer under test. One-off or point-in-time work — a
one-time data fix or backfill, a cutover, a pin adoption with no local reader to change, a
measurement, a check of current state — is proved by commands run once inside the
dispatch, their output quoted in its report for the judge to read. A test's cost weighs
against committing it: its runtime, the code it adds, its maintenance and its flakiness,
and the costlier it is, the further the choice leans to one-off proof. A schema migration
that replays on every fresh database is durable; a one-time data backfill is not.


<!-- onetaskgraph:template-answers
acceptance_criteria:
- verifier: merge-path
  criterion: The loopback board the GitHub e2e suite copies onto refuses an `addBlockedBy` for a pair it already holds with GitHub's "Target issue has already been taken" message, and every plan-copy journey of the suite passes against it.
  check: crates/onetaskgraph-github-projects-e2e/tests/e2e journeys over asset_board.rs
  merge_path: test-linux
- verifier: merge-path
  criterion: Each link shape the spike report found refused at v0.18.3 is copied by a journey through the real binary onto that board, the failing plan's shape among them (one task per repository in two repositories plus a task naming none, chained by `blocks` links). Each copy succeeds and leaves every dependency link on the board exactly once, and a bound re-copy of the same plan sends no `addBlockedBy`.
  check: the regression journey added to crates/onetaskgraph-github-projects-e2e/tests/e2e
  merge_path: test-linux
- verifier: merge-path
  criterion: A copy whose dependency link the board refuses exits non-zero, and its refusal names the refused link's two items by their source ids and every issue the copy created and took back. The board then holds none of those issues.
  check: the refused-copy journey added to crates/onetaskgraph-github-projects-e2e/tests/e2e
  merge_path: test-linux
- The report quotes the spike's harness command run against the fixed binary, showing every shape the spike found refused copying with each link sent once.
additional_info: |
  **Release.** This is a `fix` of the board copy and changes no public API, flag or output shape, so it releases as a patch through release-plz. `adopt-onetaskgraph` waits on that published `pypi` release.

  **Cost stays within the existing copy budgets.** The copy's request, point and time cost is already held by the plan-copy budgets in `crates/onetaskgraph-github-projects-e2e/budgets.yaml` (`github-plan-copy-points-first`, `github-plan-copy-content-creations` and their siblings). Writing each link once must not add requests per link. Where a fix seems to need a read before each link, surface that to the manager rather than spend it.

  **A shared interface is never changed unilaterally.** If the fix seems to need a change to `project copy`'s flags or `--json` output, or to the plugin API between the engine and the source, propose it to the manager through `ORCHESTRATOR_ASK_MANAGER` and keep building against the agreed surface.

  **Live GitHub.** The loopback board is the proof. Make no copy onto a real repository's board; the manager's copy of the blocked plan after adoption is the live proof.
boundary: {}
budgets: []
goals:
- A plan copy onto a GitHub Projects board writes each dependency link exactly once, so a plan shaped like authoring:cross-host-evidence-2026-12-09 copies with every link intact.
- A copy GitHub refuses names the link it attempted and every issue it created and took back.
spikes:
- spike: spike-refused-link
  report: board-copy-links-2026-12-09-spike-refused-link-report
  branch: nick/board-copy-links-2026-12-09/spike-refused-link
user_words:
- context: The manager had reported that copying a reviewed plan onto the plans board fails on every attempt, because GitHub refuses one dependency link as "already been taken" and the copy then deletes the issues it created.
  quote: is there any in flight fix for the problem we're facing or would pulling main help?
- context: The manager had found no in-flight fix (onetaskgraph main and the pending 0.18.4 release carry nothing for it, and pulling ai-orchestrator main changes no onetaskgraph pin), and had recommended planning an onetaskgraph fix for the refused link, adopting it here, then copying the blocked plan.
  quote: plan a fix for the refused link
what: |
  Fix, in onetaskgraph's GitHub Projects board copy, the cause the `spike-refused-link` report names. A fresh copy refused with "An error occurred while adding the blocking issue to the issue. Validation failed: Target issue has already been taken" must write each of the plan's dependency links exactly once, and so succeed with every link on the board. This must hold whatever order the plan lists its tasks in, whichever repositories each task is filed in (a task naming none included), and whichever pass of the copy (`crates/onetaskgraph-core/src/engine/copy.rs`) or request of the source (`crates/onetaskgraph-github-projects/src/lib.rs`) would otherwise send a link a second time. Fix it at the cause the report names, as a general rule of the copy: never by swallowing GitHub's refusal, and never by special-casing one plan.

  **Make the loopback board hold GitHub's rule.** The board the GitHub e2e suite copies onto (`crates/onetaskgraph-github-projects-e2e/tests/e2e/asset_board.rs`) refuses an `addBlockedBy` whose `(issueId, blockingIssueId)` pair it already holds, with GitHub's message. Every existing journey that copies onto it is then held to the rule, and a regression of the same kind cannot pass unseen. Grow the spike's harness into the journeys below, rather than writing a second one.

  **Name what a refused copy attempted.** A copy keeps taking back what it created when a write is refused, so the destination is left as it was found. Its refusal now also names:
  - the refused link's two items, by their source ids, and the destination issues each had been given;
  - every issue the copy created and took back.

  That way, a user whose copy failed can see what it attempted. The `--json` output shape and every flag of `project copy` stay as they are: ai-orchestrator's `just copy-plan` reads them.

  Update the crate documentation that states the copy's write rows (the request table in `crates/onetaskgraph-github-projects/src/lib.rs`) and the README if what a copy sends changes.

  Ignore any stale local checkout state or unrelated work of this repository; the work is only what is stated here.
why: |
  Every plan reaches its user for approval only as its copy on the plans board. While a copy's dependency link is refused, a reviewed plan with dependencies cannot be approved or launched, and each failed attempt creates and deletes real issues, which notifies their watchers and spends the shared GitHub allowance. Fixing the copy in the plan store unblocks every such plan on every host that uses it. Naming what a refused copy attempted turns the next failure of this kind into a minute's diagnosis instead of a planning run.
-->
