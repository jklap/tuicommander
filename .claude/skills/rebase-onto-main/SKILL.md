---
name: rebase-onto-main
description: >
  Rebase a long-lived branch (typically `wip`, or a feature branch like
  `fix/command-block-diagnostics`) onto an updated `main`/`origin/main` safely.
  Covers pre-flight conflict reconnaissance, deciding rebase-vs-merge-commit
  and simple-vs-hardened strategy (including an empirical check for whether
  rerere training will actually pay off), ledger-file (CHANGELOG.md/to-test.md/
  todo.md) noise handling, safety nets, conflict-resolution judgment
  (including the "silent risk" set of files both sides touched that auto-merge
  with no marker), post-resolution compile-error triage, structural + semantic
  post-rebase verification, and landing it either as a commit-by-commit rebase
  or as a single merge commit. Use whenever asked to rebase a branch onto
  main, resolve a branch's divergence from main, or bring a long-running
  branch up to date before merging/PR-splitting it.
keywords:
  - rebase
  - rebase onto main
  - merge conflict
  - git rebase
  - wip branch
  - force-with-lease
  - rerere
  - fast-forward
---

# Rebase onto main

This repo has done this several times, at increasing scale, and all are
documented case studies worth re-reading before a new attempt:
`plans/please-review-the-new-elegant-widget.md` (small: `wip` 71 ahead / 9
behind, mostly ledger noise), `plans/polymorphic-floating-feather.md` (large:
41 commits, 21 real conflicts, genuine overlapping logic on both sides), and
`plans/bubbly-swimming-dijkstra.md` (very large: 176 commits vs. 255 on main,
several architectural refactors on both sides — this is where Steps 2, 4a, and
the merge-commit landing path below came from, after a real rebase attempt
proved far more expensive than the trained-rerere plan expected). `plans/
branch-review-2026-08-27.md` is a full post-rebase commit audit that found
real defects a rebase alone didn't catch. `plans/` is gitignored and **only
exists in the main checkout** — resolve these paths against
`/Users/jason.klapste/src/external/tuicommander/plans/`, not a worktree, even
when you're doing the actual rebase work in a worktree.

The largest effort so far (440 commits replayed one by one onto a `main` whose
history had been rewritten, 2026-10-16..19) is documented in
`plans/rebase-2026-10-wip-onto-main/`: start with its `README.md` (summary,
assessment, lessons), then `post-replay-fixes.md` and `reviews.md`. Its
`binding-decisions.md` and `rebase-agent-rules.md` are reusable templates for the
agent files described under Strategy D, and `agent-final-reports/av_extract.py`
recovers truncated subagent reports from AgentsView (see Strategy D).

The 2026-10-27 re-org (`wip` 524 commits squashed by feature to ~124 on its own base, tree
byte-identical, before rebasing) is documented in the `reorg-and-rebase-onto-main` skill.

**Before you start: re-org first?** If `<branch>` has hundreds of commits over its merge base,
or ledger noise dominates (a large share of its commits touch `CHANGELOG.md`/`to-test.md`/
`docs/FEATURES.md`/`.gitignore`), run the `reorg-and-rebase-onto-main` skill first. It squashes
the branch by feature on its current base with zero conflicts and an identical tree, collapses
all ledger edits into one commit, then hands back to this skill (its Phase B) with far fewer
stops.

**Do all rebase work in a dedicated worktree, never the primary checkout.**
Use the exact worktree path for every Read/Edit/Write/Bash call once you're in
one — a stray `cd` back toward the main checkout silently propagates through
every later command and has corrupted a session before. Per this repo's
Branching rule, don't create a new branch/worktree autonomously — but the
safety-net backup ref below is a standard, expected part of *this* task, not
a separate autonomous branch creation; still, name the strategy and the
backup-ref name in your plan and get it approved before you start rewriting
history or pushing. **Only move the actual `<branch>` ref and push from the
primary checkout**, at the very end (Step 11) — everything before that stays
in the worktree.

## Step 0 — Understand the divergence

```bash
git fetch origin
git merge-base main <branch>
git log --oneline main..<branch> | wc -l     # commits only on <branch>
git log --oneline <branch>..main | wc -l     # commits only on main
git status                                    # note every untracked/modified path; don't touch anything you didn't create
```

**Do not trust the local `origin/main`.** A failed `git fetch` is "unknown", not
"nothing new". On the 2026-10 effort the only fetch failed with an access error,
nobody checked, and the whole replay targeted a 3-day-old tracking ref while the
remote `main` moved by 1,984 commits and 1,724 files (found only at the end, via
`git ls-remote`). Before anything else, and again before every landing step and
whenever a replay runs for more than a day, run

```bash
git ls-remote origin main        # live remote head, no ref is touched
git rev-parse origin/main        # what you are about to target
```

and stop if they differ: re-fetch (confirm it succeeded, including the submodule
part), re-run the recon against the real head, and tell the user how far `main`
moved before spending hours on a stale base. Quote `main`'s hash explicitly in
every verification command you save (`9110058f5..HEAD`, not `origin/main..HEAD`),
because the tracking ref changes under you the moment someone fetches.

Check for anything that needs special handling before you start:
- **Submodule pointer drift** (`plugins`). If `<branch>`'s tip has a different
  `plugins` gitlink than the pre-rebase state and you don't intend to resolve
  that as part of this rebase, `git stash push -- plugins` first and
  `git stash pop` after landing — don't let it become an accidental rebase
  conflict.
- **Untracked local scratch** (`.obsidian/`, `build.sh`, `.rsync-filter`,
  ideas/ notes, etc.) — rebase doesn't touch untracked files; leave them, but
  confirm `git status` shows only expected untracked paths before you start
  so you'd notice if something unexpected appears mid-rebase.
- **`submodule.recurse=true` set repo-wide with `plugins` uninitialized in
  this worktree** — pass `-c submodule.recurse=false` on every `rebase`,
  `reset`, and `checkout` in this session, or a partial submodule-touch
  failure can leave the worktree mid-operation.
- **`rr-cache` lives in the shared common git dir, not per-worktree.** If you
  go looking for recorded resolutions to confirm rerere trained correctly, the
  real path is `$(git rev-parse --git-common-dir)/rr-cache` — **not**
  `.git/worktrees/<name>/rr-cache`, which doesn't exist for this purpose and
  will read as empty even after a real training pass genuinely recorded
  dozens of entries. Checking the wrong path here reads as "rerere recorded
  nothing," which is alarming and wrong — `git rerere status`/`git rerere
  diff` (run from inside the worktree; they resolve the shared cache
  correctly) are the reliable way to check, not `ls`-ing a guessed path.

### When `main` was rewritten (no common ancestor)

If `git merge-base <branch> origin/main` prints nothing, `main`'s history was
rewritten (every hash changed). The merge-base with a *backup* of the old `main`
is NOT the fork point (it was `3cb194dcf`, which would have hidden about 400 of
the 453 commits that really needed replaying, on the 2026-10 effort). Find the real one by content:

```bash
# one patch-id per non-merge commit, both sides (one stream each, fast)
git log --no-merges -p --format='commit %H' <branch>       | git patch-id --stable > branch.pid
git log --no-merges -p --format='commit %H' origin/main    | git patch-id --stable > main.pid
# join on the patch-id column; ignore the all-zero id (empty commits)
```

The newest `<branch>` commit that has a twin on the rewritten `main` is the fork
point; its twin is the base to use. Then **look at what the rewrite actually
changed** with `git diff --stat <old-twin> <new-twin>`: on the 2026-10 effort it
was 25 files, +25/-578 (a scrub of other products' names from docs, comments,
README and the website), i.e. almost none of the later conflicts came from the
rewrite itself. Commits whose subject matches a main commit but whose patch-id
doesn't (ledger noise, scrub edits) are the "subject twins": treat them as
already landed, not as work to replay. Check the twin pair also by tree
(`git rev-parse <a>^{tree} <b>^{tree}` or the stat above), and note that merge
commits often have a tree equal to one parent: pair on the non-merge twin.

## Step 1 — Conflict reconnaissance (before touching history)

Never start a real rebase blind. Build a picture of the integration first —
this is what turns "45 conflicts, mostly noise" into a plan instead of a
slog, and what surfaces the commits that need combining rather than picking.

1. **Whole-branch preview.** In the worktree (or a disposable scratch clone),
   do a *throwaway* trial merge — never on the primary checkout:
   ```bash
   git merge main --no-commit --no-ff   # or: git merge-tree <merge-base> <branch> main
   ```
   This enumerates every file that actually **conflicts** (needs a human
   decision) — usually a short list even when the commit counts are large.
   Abort it (`git merge --abort`) once you've recorded the list; it's
   reconnaissance, not the real merge.
2. **The silent-risk set.** Separately, find every file **both sides
   changed** whether or not it conflicted:
   ```bash
   comm -12 <(git diff --name-only <merge-base> <branch> | sort) \
            <(git diff --name-only <merge-base> main | sort)
   ```
   Files in this list minus the ones that actually conflicted are the
   dangerous ones: they'll auto-merge with **no marker at all**, yet both
   sides may have rewritten the same function/store/handler body in
   incompatible ways that still type-check and still pass each side's own
   tests (because those tests mock the seam, not the integration). Read each
   one against both parents by hand — `git show main:<path>` vs your branch's
   version — before trusting an auto-merge. `polymorphic-floating-feather.md`
   Phase 0 Gap D (`src/stores/repoSettings.ts`) and the security review's
   `aa632a59`/`c64f9620` findings in `branch-review-2026-08-27.md` are exactly
   this failure mode: a clean, no-conflict merge that was semantically wrong
   or that silently dropped a hunk.
3. **Per-commit grep recon (for a large divergence).** For each notable
   upstream (main-only) commit, grep your branch's diff for the
   function/symbol names it touches. A zero-hit grep means that commit is
   genuinely orthogonal to your branch and should auto-merge cleanly with no
   surprises; a hit means read both sides' actual diffs (not just commit
   subjects) before deciding how they combine. `plans/origin-review.md` is a
   worked example of this pass — reuse its structure (group by subsystem,
   name the specific functions checked, state the grep command and its
   result) rather than reasoning from commit messages alone.
4. **Classify every conflicting/risky file** into a short table before you
   start rewriting anything: *pure ledger noise* (append-only doc files where
   both sides only ever add lines), *mechanical* (single-hunk, obvious
   resolution, e.g. "keep both imports"), or *needs combining* (both sides
   changed the same logic for different reasons — these need judgment, not a
   pick-a-side).
5. **Per-file touch counts on each side, for the heaviest files.** For every
   file in the "needs combining" set, count how many commits on `<branch>`
   touch it (`git log --oneline main..<branch> -- <file> | wc -l`) and check
   *how* main changed it — a plain edit, or a restructure (split into
   multiple files, a purge/reorg of an append-only ledger, a data-model
   rekey)? A file with a double-digit commit count on `<branch>` **and** a
   restructure on main (not just an edit) is the strongest available signal
   that a commit-by-commit rebase will be expensive for that file — see the
   rerere caveat in Step 2's large-divergence case before assuming the
   hardened protocol will absorb it cheaply.

## Step 2 — Choose a strategy based on what Step 1 found

There are three shapes, not two — the third (land as a single merge commit)
is easy to miss because it looks like giving up on "doing it properly," but
it is sometimes strictly the right call, and knowing that *before* sinking
hours into a rebase attempt is the whole point of this step.

A fourth shape, **Strategy D (pure commit-by-commit replay)**, applies when the user forbids
merge and squash; it is described just before Step 2.5.

**Ledger-noise-dominated, few real conflicts** (the `please-review-the-new-elegant-widget.md`
shape — e.g. 6 conflicting files, ~45 more that are pure repeated noise from
append-only files getting replayed commit-by-commit):

- Add a **local-only, uncommitted** union-merge driver for the append-only
  files so they stop conflicting on every single replay:
  ```bash
  printf 'CHANGELOG.md merge=union\nto-test.md merge=union\ntodo.md merge=union\n' > .git/info/attributes
  ```
  (Never commit `.git/info/attributes`. If it needs to be worktree-private
  rather than shared with the primary checkout — e.g. the primary checkout
  has its own `core.attributesFile` you must not disturb — set
  `extensions.worktreeConfig=true` and `git config --worktree
  core.attributesFile <worktree-private-path>` instead of writing directly
  into the shared `.git/info/attributes`.) Union merge is line-additive — it
  never conflicts, but it silently interleaves both sides' lines, including
  near-duplicates, and needs a real editorial pass afterward (Step 5).
  **Alternative for a long branch:** the `reorg-and-rebase-onto-main` skill moves every
  ledger edit into one ledgers commit before the rebase, so there is a single ledger stop to
  resolve by hand and no union driver (or its editorial pass) is needed.
- Disable rerere for the rebase itself: `git -c rerere.enabled=false rebase main`.
  With only a handful of real conflicts left after the union driver, rerere
  buys nothing and can replay a stale/wrong cached resolution from an earlier
  session — a recorded gotcha, not a hypothetical.
- Resolve the small number of real conflicts one at a time, diffing before
  staging (Step 4).

**Large divergence with genuine overlapping logic changes on both sides, where
individual commits are still reasonably atomic** (the
`polymorphic-floating-feather.md` shape — tens of commits, dozens of
both-touched files, several conflicts that are "combine, don't pick"):

- **Phase 0 — write tripwire tests before touching history.** For every seam
  Step 1 flagged as "needs combining" (both sides independently rewrote the
  same function/component/store), write a test — on the current branch tip,
  before the rebase — that pins the invariant the *merged* code must
  preserve. These are test-only commits (or one test+fix commit if the audit
  surfaces a real live bug along the way, per AGENTS.md's red-green
  convention) that rebase trivially since they touch no production code. The
  payoff: the rebase gets a tripwire instead of relying on a code review
  after the fact to catch a dropped invariant.
- **Phase 1 — derive a known-good target tree via a throwaway merge.** This
  is the single highest-leverage trick for a rebase in this shape:
  1. `git merge main --no-ff` (add `--no-ff` explicitly if `merge.ff` is set
     to `only` anywhere in your git config — a real gotcha, not
     hypothetical: it makes a plain `git merge main` refuse with "Not
     possible to fast-forward" on a repo that's otherwise a normal
     divergence) on a scratch branch/worktree, and resolve **all** conflicts
     once, carefully, using the judgment notes in Step 4.
  2. **Commit the merge.** This step is easy to skip by accident if the
     conflict-resolution work leaves you sitting at "all conflicts fixed but
     you are still merging" — `git commit` (with a real message; it may
     become the permanent landing commit, see the merge-commit path below)
     is required before the next step, not optional busywork.
  3. Run the full suite until green (Step 4a covers getting from
     "conflicts resolved" to "actually compiles" first, which is usually its
     own multi-pass effort for a rebase this size — don't skip straight to
     the test suite while the crate still has compile errors).
  4. Record the tree and tag it: `git tag rebase-target` — **but only after
     step 2's commit**. `git tag <name>` with no commit argument tags
     *current HEAD*, and if you run it while still mid-merge (conflicts
     resolved and staged, but no commit made), HEAD is still the *old,
     pre-merge* commit — the tag silently points at the wrong tree with no
     error. Verify immediately: `git rev-parse rebase-target^{tree}` must
     equal `git write-tree` run right after the commit, not before it. Also
     write down `git rev-parse HEAD^{tree}` somewhere durable — don't rely on
     the tag alone surviving, see Step 3.
  5. Set `git config rerere.autoupdate true`, then reset the scratch
     branch/worktree back to the pre-rebase tip. Don't keep the merge commit
     itself — its job was to train rerere with correct postimages for every
     conflicting hunk and to give you something to diff the real rebase
     against.
- **Phase 2 — the real rebase**, on the actual branch, with rerere now
  enabled and pre-trained: `git rebase main`.
  **Caveat, confirmed the hard way on a 176-vs-255-commit rebase: rerere
  training from one accumulated merge does NOT reliably cover a
  commit-by-commit replay's conflicts, and the gap is worst on exactly the
  files Step 1.5 flagged as heaviest.** rerere's cache is keyed on the exact
  conflict *hunk text* — the pre-image both sides produce at that exact spot.
  A single accumulated merge produces **one** conflict per file, spanning the
  *whole* accumulated diff; a commit-by-commit rebase produces a **new,
  differently-shaped** conflict at every commit that touches the file, each
  one a different slice of that same territory. These essentially never
  match the cache recorded from the single merge. On the file where this bit
  hardest (an append-only ledger main had purged/restructured while the
  branch kept accumulating on the old shape), the **very first replayed
  commit** produced a 2,400-line conflict block rerere had nothing cached
  for — and every other commit touching that file was expected to be the
  same size. Do not assume "rerere is pre-trained" means the replay will be
  mostly automatic for a file with a double-digit touch count on one side and
  a restructure on the other; expect to manually resolve it at *every*
  touching commit, same effort as Phase 1, repeated N times.
  **Given that, spot-check before committing to the full replay:** let the
  rebase run and look at the size/frequency of the first few real stops. If
  they're small and rerere is genuinely absorbing most of them, continue. If
  the first stop alone reproduces a mega-conflict like the one above, stop,
  `git rebase --abort` (nothing is lost — `rebase-target` and the backup ref
  from Step 3 are untouched), and take the finding back as a decision point:
  is preserving this branch's individual commits actually worth N more
  rounds of that cost? A branch that's mostly fix-up-on-fix-up rather than
  atomic, independently-reviewable commits (check: has it already been
  squashed/reordered once before, or does `git log` show mostly "fix again"/
  "actually fix" messages?) usually isn't — see the merge-commit landing path
  below.
- **Phase 3 — the structural check that makes this worth doing, if you
  finish the real rebase:**
  ```bash
  git diff rebase-target HEAD
  ```
  Empty diff means every intermediate replay resolution was consistent with
  the once-carefully-resolved target. Any output here is a mis-resolution
  somewhere in the commit-by-commit replay that would otherwise be invisible
  — investigate every line before proceeding to verification.

**Land as a single merge commit, not a rebase replay** — appropriate when
either Step 1.5's touch-count/restructure signal is strong, or Phase 2's
empirical spot-check above shows the per-commit conflict cost is much higher
than expected, or the branch's own commits were never atomic/independently
reviewable units to begin with (so replaying them one-by-one buys nothing a
single accumulated resolution doesn't already give you):

- Do Phase 0 and Phase 1 above exactly as written (tripwire tests, then the
  throwaway merge, resolved once and committed) — **except it isn't
  throwaway**. Run Step 4a (compile-error triage) and the full verification
  in Steps 6-9 against this commit directly, and once it's fully green, this
  commit *is* the result — there's no Phase 2/3 replay to run.
- Rewrite the commit message before landing (`git commit --amend -m ...`) to
  describe the merge for real (what was reconciled, why a merge commit
  instead of a replay, what was verified) rather than leaving whatever
  placeholder message described it as a training/throwaway pass. Confirm the
  amend didn't change the tree (`git rev-parse HEAD^{tree}` before and after
  must match) and re-point any `rebase-target`-style tag at the amended
  commit (`git tag -f rebase-target`).
- Landing mechanics differ from the rebase path — see Step 11.

If you're not sure which shape you're in, run Step 1's reconnaissance (and
1.5's touch-count check) first — it tells you directly.

### Two-stage plan for a large divergence: reconnect first, then catch up

When the branch is far behind `main`, do not start by replaying onto `main`'s
head. **Stage 1 reconnects at the equivalent of the original branch point**, which
is cheap and checkable; Stage 2 brings the connected branch to the head.

```bash
git branch <name>-base <new-twin>                       # new branch at the twin (the user asked for it, so it is allowed)
git -c submodule.recurse=false merge-tree --write-tree --name-only \
    --merge-base=<old-base> <branch> <new-twin>          # rc 0 = the whole branch merges with no conflicts: expect that
git -c submodule.recurse=false -c rerere.enabled=false rebase --onto <name>-base <old-base> <branch>
git diff --stat <pre-rebase-tip> HEAD                    # must equal the rewrite's delta (the twin diff), nothing else
```

On the 2026-10 effort Stage 1 replayed 440 commits with zero conflicts and its
tree differed from the old tip by exactly the 25-file rewrite delta. The trial
merge against `main`'s *head* (52 conflicting files, 151 more both-touched) made
the whole job look far worse than the connection step is; Stage 2 is where the
real cost lives, so size it separately (Step 1) and decide its strategy then.

### Pre-squashing `fixup!` commits (only when the user asks)

`git rebase -i --autosquash <base>` with `GIT_SEQUENCE_EDITOR=true` squashes what
it can, but moving a fixup far back across hundreds of commits conflicts when its
hunks touch code that later commits introduced. Dry-run every fixup first, then
squash the clean ones and leave the rest standalone:

```bash
# per fixup: apply it onto its target in isolation (needs the target subject in range)
git merge-tree --write-tree --merge-base="$f^" "$target" "$f" >/dev/null && echo clean || echo CONFLICT
# a GIT_SEQUENCE_EDITOR script that deletes the `fixup <hash>` line of each CONFLICT fixup and re-inserts it as
# `pick <hash>` just before the next non-fixup pick of the original order keeps it standalone at its place
```

A fixup whose target commit does not exist anywhere in history (an orphaned
`fixup!`) cannot be squashed: keep it. Autosquash reorders ledger files
(CHANGELOG, to-test) and leaves duplicated blocks: restore both from the pre-squash
tip in one explicit follow-up commit, then prove `git diff <pre-squash-tip> HEAD`
is empty. Record the fixup → target map in the effort's `plans/` directory.

The `reorg-and-rebase-onto-main` tool (`scripts/plan.py`) squashes `fixup!` commits with the
same `git merge-tree` proof, automatically: a fixup joins its target's group and moves back
only if it and everything after it still merge cleanly, else it stays in place. Ledgers are
stripped at tree level first, so the autosquash ledger reordering above does not arise.

### Strategy D — pure commit-by-commit replay (the user forbids merge and squash)

Use when the user explicitly wants every commit preserved ("rebase, not merge, not squash").
First done for `wip` (276 commits) onto a `main` that had restructured the codebase
(new crates, workspace model, split settings); it worked, but cost many sessions. Shape that held up:

- **Dedicated worktree** (`repo worktree_create` with an explicit `base_ref`), backup ref + raw hash first (Step 3),
  `git -c submodule.recurse=false -c rerere.enabled=false rebase main` with a `break` after every pick.
  Back up `git-rebase-todo` before editing it and re-verify the pick count afterwards.
- **Batches of picks resolved by a subagent** (Opus for resolution), then a **read-only reviewer on a different model**
  (Sonnet) per batch. Agents get a standing rules file (git flags, forbidden commands, logging format) and a
  **binding-decisions file**. Ask the user the architectural questions ONCE, early (hook design, policy sections,
  SSH/nested models, budgets), and record each answer as a USER DECISION that every later agent reads.
- **Dual-landed features** (both sides built the same thing): adopt MAIN's design, port only wip's genuine delta,
  and log exactly what was NOT carried over, verified against main's code and tests, not commit subjects.
  Never silently drop wip work; never resurrect what main deliberately removed.
- **"Clean" picks break about 1 in 4** (stale tests against a changed store/API, moved functions, headless-build breaks).
  Spot-compile every pick (`cargo check -p <crate>`, targeted vitest, `tsc`), not just the conflicted ones.
- **Resolve forward.** Do not skip+requeue, `reset`, `amend` or bulk `checkout --ours`/`restore`: the permission
  classifier blocks them and variations are worse. Amend only your own new picks. If a command is denied, stop and report.
- **Fix review findings as NEW fixup commits on top** (each small, red-green tested, citing the review finding), so each is
  separately reviewable and droppable. Reword messages only once, as the LAST history operation (see Step 11a).
- **Ledger files:** the union merge driver can garble DELETIONS in CHANGELOG/to-test/todo. After every pick check
  `git show --numstat` for those files and re-apply the pick's own deletions.
- **Orchestration shape that worked for 440 picks** (16 batches, ~25 picks each): one worktree means resolvers run
  strictly one after another (Opus, with RULES.md + BINDING-DECISIONS.md + the log), and each finished batch is
  reviewed in parallel with the next resolver by a read-only Sonnet reviewer that reads only **commit objects**
  (`git -C <primary> show/range-diff/grep <hash>`; never `cd` into the busy worktree, never any mutating git command).
  Pair originals and replays by position and confirm by subject. The cheap, high-yield check is the sorted multiset
  of `+`/`-` lines of `git show -U0` per pair plus the file lists: identical pairs need no further reading, the few
  that differ (moved code, deliberate resolutions) are where the findings were. Resolvers must stop at the end of their
  range even if `rebase --continue` applies further picks cleanly; they report where it stopped and verify those extra
  picks too. Spot-compile every pick individually: batching clean picks hid breakage twice.
- **Registry of known intermediate failures.** Replaying one old commit at a time reproduces mid-history states the
  original tip never had: about 15 failures (a vitest file, Rust fixtures, a doc-sync test, a lockfile not `--locked`
  buildable) existed only until a LATER original pick fixed them. Keep them in the decisions file ("fails since pick N,
  the original fixes it in <hash>"), tell resolvers not to fix them mid-replay (unless their own port caused it), and
  re-verify the whole list with the final gate: a failure still red at the end is a real regression.
- **Agent reports get truncated.** The result of a long final message reached the orchestrator cut off at ~4-5k
  characters. Ask every agent for a SHORT report (table first, under ~700 words) and ask for the remainder via
  SendMessage; do not just carry on. Every subagent is also its own archived session, so the full text is recoverable
  later: `agentsview session list --project <p> --date-from <d> --include-children --json` (45 sessions listed that
  way), then `agentsview session messages <session-id> --role assistant --json` and take the last long messages;
  `plans/rebase-2026-10-wip-onto-main/agent-final-reports/av_extract.py` does it and labels each session from its
  prompt. (The `agentsview-search-conversations` agent type needs the AgentsView MCP tools registered; if it fails
  to start, use the CLI.) Digest each review into `plans/` as the batches finish, not at the end.
- **Product/branding scrub policy.** If `main` was rewritten to scrub names, keep `main`'s neutral wording wherever a
  conflict shows it, but do NOT scrub content the picks introduce while replaying: it causes later conflicts, and
  renaming modules, test names or saved ids is a decision, not a port. Record the user's final call in the decisions file.
- **Hand-written orchestrator artefacts.** Keep, as you go and under `plans/<effort>/`: `README.md` (summary and
  assessment), `hash-map.txt` (original → replay by position, subjects checked), `rebase-log.md`, `reviews.md`,
  `post-replay-fixes.md`, `binding-decisions.md`, `rebase-agent-rules.md` and `gate-logs/`. Writing them afterwards
  from chat history, as was done in 2026-10, loses detail and needs the AgentsView recovery above.
- **Agents never disable hooks or guards.** One resolver committed a pick with `-c core.hooksPath=/dev/null`; nothing
  that the hooks cover was in that pick, but it is exactly the slip the rules forbid. Put "never `--no-verify`,
  never touch `core.hooksPath`, never write to a literal `/tmp`" in the standing rules, and read final reports for
  admissions of either.
- Keep a per-commit resolution log (`plans/<name>/rebase-log.md`: conflicted files, resolution kind, rationale,
  "wip behaviour NOT carried over") and a findings ledger; both feed Step 9.

## Step 2.5 — Pre-flight the environment (before the first pick)

Each of these silently invalidated work on the `wip` replay:

- **Do hooks actually run?** `ls -l .git/hooks/` (or the worktree's hooks path): a dangling symlink to a deleted
  worktree means pre-commit never ran, and agents' "hook passed" claims were all false. Re-run the repo's installer
  (`scripts/hooks/install-hooks.sh`) with the user's OK, then prove it with a deliberately failing commit in a scratch repo.
- **Global git config:** `git config --show-origin -l | grep -E 'merge.ff|submodule.recurse|rerere'`. `merge.ff=only`
  breaks merges and several tests; `submodule.recurse=true` breaks `git grep <ref>` (use `--no-recurse-submodules`
  or `:!plugins`) and makes tree commands touch the submodule.
- **Disk:** a long replay plus cargo builds can hit ENOSPC mid-batch and wedge every Bash call. Check `df -h` first and
  at each batch; nothing the agent did not create gets deleted to make room (ask).
  **Clean up regularly, every couple of batches, not at the point of failure.** Measured 2026-10-17/18 on a 440-commit
  replay: after ~254 picks the worktree's `src-tauri/target/debug/incremental` alone held ~132-161 GB (`debug/deps` another
  ~114 GB, so ~250 GB total) and scratch export builds held ~36 GB more; the disk hit 100% mid-batch and the batch had to
  stop with Rust checks unverified. Make this part of the loop:
  1. Run replay builds with `CARGO_INCREMENTAL=0` (the incremental cache is what grows without bound across hundreds of
     picks; the compiled dependencies in `debug/deps` are what keep rebuilds fast, so keep those).
  2. Give scratch `git archive` export builds their OWN `CARGO_TARGET_DIR` under the scratchpad, never the worktree's
     (a shared target once ran an export-built test binary in the worktree), and delete each export and its target dir as
     soon as its pick is verified.
  3. Every two or three batches (and before launching a batch if `df -h` shows under ~100 GB free) report `df -h` and
     `du -sh` of the worktree `target/debug/incremental`, the scratch exports, and the primary checkout's `target`, then
     ASK the user before deleting anything. Dirs created by earlier agents in the same session are still not yours to
     delete unasked; incremental/export caches are regenerable build output, so offer them first.
  4. Tell every batch agent to stop and report when `df -h` shows under ~20 GB free instead of hammering on with failing
     builds: ENOSPC mid-build leaves stale-timestamp exports (git archive stamps files with the commit time, so cargo
     does not rebuild a later pick extracted into an already-built folder) and produces false "verified" claims.
- **Subagent model aliases:** make sure the requested model name resolves (a Bedrock-style ID in
  `~/.claude/settings.json` made every Opus subagent fail with `model_not_found`). Test one trivial subagent first.
- **Orchestration plumbing:** a subagent spawn can fail transiently with `Failed to create teammate pane: tmux: Resource
  temporarily unavailable (os error 35)`: retry once before changing the plan. Confirm the `agentsview` CLI works (see
  Strategy D) before you need it.
- **Sandbox limits are findings, not obstacles.** A sandbox can refuse to unlink tracked files (`rebase --abort`
  failed on `.claude/agents/*.md` and left the worktree mid-rebase) and a read-only verification command was blocked
  as "Git Destructive". Do not work around it; leave the scratch worktree as is, report, and let the user restart
  without the sandbox. Start a NEW scratch worktree/branch name for the retry instead of fighting the stuck one.
- **Toolchain for the final gate:** list what `make check` needs (e.g. `meson` for tuic-dictation) and tell the user
  what is missing BEFORE the end, so the install decision is not made at the finish line.

## Step 3 — Safety net (before rewriting anything)

```bash
git branch <branch>-prerebase-<YYYYMMDD> <branch>     # e.g. wip-prerebase-20260828
```

Record the **raw commit hash** too, in scrollback or a scratch file — don't
trust the branch/tag ref alone to survive the session. A backup tag has
silently vanished mid-rebase before with no `rebase --abort` and no explicit
deletion involved (cause unconfirmed); the hash in a shell variable or a
written note is what actually held up as the real safety net that time. Every
tree-equality check in Step 6/7 should reference that literal hash, not just
the ref name.

## Step 4 — Resolving conflicts: judgment notes

At every stop, `git diff` before `git add` — never stage blind.

- **`git add -u` stages submodule drift.** A fresh worktree's `plugins` checkout can sit at an OLD pin, and `git add -u`
  at a hand-resolved stop then silently stages a DOWNGRADE of the gitlink (it happened at pick 2 of 440 and was found
  only at the end by comparing the pin at the tip). Stage by explicit path, run `git status` and confirm `plugins` is
  clean first, and after every batch check `git log --format=%h <main>..HEAD -- plugins` is empty (unless the user decided
  the pin). If it is not: record a backup ref, `git rebase -i` with `edit` on that pick, `git update-index --cacheinfo
  160000,<main's pin>,plugins`, `git commit --amend --no-edit`, `rebase --continue`, then prove the per-pick trees are
  identical apart from the gitlink and align the worktree's `plugins` checkout (`git -C plugins checkout --detach <pin>`).
- **"Keep both" is correct far more often than it looks.** Two disjoint
  additions to the same import block, the same doc section, the same enum —
  don't default to picking one side just because the diff shows a clean
  3-way marker; check whether the real resolution is literally both hunks
  concatenated.
- **Never take one side's function/struct body wholesale without diffing the
  full field set it returns or touches.** A struct rewrite that drops a field
  can compile cleanly and pass tests if the field is only exercised by an
  end-to-end path neither side's unit tests cover (mocked in the caller's own
  tests). When a function was *restructured* on one side (e.g. split into two
  composable halves, or rebuilt around a new resolver table) while the other
  side *extended the old monolith*, the right move is usually: adopt the new
  structure, then **port your side's specific additions into the
  corresponding new location** — not keep both bodies, and not blindly take
  the "bigger" side. Read the other side's commit message for *why* it
  restructured; it usually tells you exactly where your lines belong now.
- **A "new helpers collided" conflict may actually be a stale-function
  trap** — read past the diff markers to check whether one side already
  extracted/renamed what the conflict hunk is fighting over further down the
  same file, and a later commit on that side deleted the old monolith
  entirely. Losing your side's addition here is easy to miss because
  `DashMap`/`HashMap`-style `.remove()` calls on an absent key are silent
  no-ops — nothing errors, it just quietly stops doing anything. Lean on
  Phase 0's tripwire tests (or write one now) to catch it.
- **A conflict resolved by keeping "both sides" of a duplicate
  function/route/registration can leave a second, silent copy elsewhere that
  the language's own compiler never catches.** Two independent security
  fixes landed a duplicate `run_setup_script_http` handler once — Rust's
  duplicate-definition error (E0428) caught *that* immediately. But the merge
  had *also* carried over both sides' `.route("/worktrees/run-script", ...)`
  registrations in the axum router-builder file, which is not a
  compile-time duplicate (each call to `.route()` is syntactically fine on
  its own) — it only surfaced as a runtime panic ("Overlapping method
  route") the first time a test actually built the router. When you resolve
  a duplicate-definition conflict by deleting one side's copy, grep for
  every *other* place that symbol/route/table entry is referenced or
  registered, not just its own definition site — the compiler will not find
  a leftover twin for you unless the twin happens to be a second definition
  in the same namespace.
- **Append-only ledger files (`CHANGELOG.md`, `to-test.md`, `todo.md`):** a
  conflict where "ours" is empty at a given location does **not** always mean
  "this is a duplicate that the other side will re-add" — it can just as
  easily mean "this content genuinely doesn't exist yet and must be kept."
  The only safe check is to search the **already-resolved portion of the
  file so far**, plus the original commit's own diff (`git show <hash> --
  <file>`), for the exact heading text before deciding duplicate-to-drop vs.
  unique-to-keep. Getting this backwards has silently dropped a real section
  once and, in the opposite direction, kept a stale duplicate that corrupted
  two downstream commits into literal `<<<<<<< HEAD` text baked into history.
- **rerere can replay a stale, wrong resolution** once an earlier commit in
  the chain has been amended to fix a mistake mid-rebase — it matches on
  textual similarity, not semantics, and can silently apply an old cached
  resolution to a conflict that only looks the same. If you have to `rebase
  -i --edit` and amend something mid-flight to fix a discovered corruption,
  temporarily `git config rerere.enabled false` for that corrective pass and
  re-enable afterward — don't trust it blindly through a fixup.
- **A deliberate-choice conflict is not a mechanical one.** When both sides
  added semantically-equivalent-but-differently-styled code (e.g. one side
  added two explicit special cases where your side had already generalized
  the same two cases into a shared helper), the right resolution is usually
  to extend *your* generalization to cover the new cases, not to keep the
  other side's one-off special-casing. Check whether either side has its own
  cross-check test (a table/enum consistency test) that will need updating
  either way.
- **Transient `git commit`/`rebase --continue` failures** ("you have staged
  changes", a `MERGE_RR.lock` error) can come from an unrelated concurrent
  process (Sourcetree, a background `git fetch`) touching the same repo.
  Harmless — retry `git rebase --continue` (or `git commit --no-edit` then
  `--continue`).
- If a conflict shows up in a file Step 1's whole-branch preview said was
  clean, **stop and inspect** — it means something changed since recon (a
  concurrent push, a stale preview) rather than "recon was wrong"; re-run the
  preview against the current tips before proceeding.
- **Delegating a seam to a subagent produces a hypothesis, not a verified
  fact — especially across a wrapper/delegation layer.** An audit subagent
  once flagged a ref method as "missing" by checking the component that
  *would* implement it directly, without checking whether a wrapper one
  layer up (the object actually registered as the live ref) already
  delegated to a differently-named real method. The finding was plausible,
  specific, and wrong. Passing an inherited finding straight into a second
  subagent's fix instructions compounds the mistake — it reads as confirmed
  because you're the one relaying it. Before accepting (or forwarding) a
  "this is broken" claim about a symbol with more than one layer between its
  declaration and its use, check the *actual* call site's real, live
  resolution yourself (or say explicitly "verify this against the real
  consumer before touching anything").

## Step 4a — Getting from "conflicts resolved" to "it actually compiles"

For anything beyond the smallest rebase, resolving every `<<<<<<<` marker
does not mean the tree builds — expect a real, possibly multi-hour, separate
pass of iterating `cargo check`/`tsc` (or your stack's equivalent) to zero
before the full test suite is worth running at all. This phase has its own
failure shapes, distinct from Step 4's conflict-marker judgment:

- **A single dropped syntax token near the end of a heavily-edited file can
  cascade into 50-100+ unrelated-looking errors across the whole crate.** A
  file split (e.g. one monolith's test module extracted to `mod tests;` in a
  sibling file) that lost its trailing `mod tests;` declaration during
  conflict resolution — a dangling `#[cfg(test)]` attribute with nothing
  following it — poisoned the entire compilation unit. The resulting error
  count (~165 of ~220 total) looked like a huge, unrelated mess spread across
  a dozen files; the actual defect was one missing line. **When a post-merge
  error count is implausibly large and scattered across files you didn't
  expect to be affected, check for exactly this before triaging errors one at
  a time**: `git show main:<file> | tail -5` (or the equivalent for whichever
  side did the split) to compare the real, correct file ending against what's
  currently there. Fixing this class of defect can collapse the apparent
  problem size by 3-4x in a single edit.
- **A "flatten struct into subsystem-structs" refactor (or the reverse) makes
  the compiler's own suggestions do most of the mechanical work — but only
  the *singular* ones.** Rust's "help: one of the expressions' fields has a
  field of the same name" (singular "one") names an unambiguous rename and is
  safe to batch-apply — write a small script that parses every such
  diagnostic out of a `cargo check` log and applies the suggested insertion
  directly; this can fix dozens of call sites in one pass. **"help: *some*
  of the expressions' fields have a field of the same name" (plural) is not
  safe to auto-apply** — it means two *different* fields with the same short
  name exist in different subsystems (e.g. an MCP-protocol `sessions` map and
  a PTY `sessions` map, both reachable as `state.<x>.sessions`), and picking
  the wrong one compiles fine while silently reading/writing the wrong
  table. Read the field's real type and the call site's actual intent before
  choosing, every time you see the plural form.
- **This is also where genuinely dropped invariants and architectural gaps
  surface, not just renames** — a function whose helper still referenced an
  old flat field name instead of the new nested path is a real bug the
  compiler *will* catch (unlike the silent, no-marker cases Step 1's
  silent-risk list exists for); don't wave every compile error through as
  "just a mechanical rename" without reading what the line actually does.
- Re-run the scoped check (`cargo check --lib -p <crate>`, not
  `--workspace --all-targets`, which can produce spurious cross-workspace
  feature-unification errors that look real but aren't) after each batch of
  fixes to track real progress, and don't declare this phase done until both
  the library and its test target (`--lib --tests`) compile clean — a test
  module can have its own, separate set of stale signatures even after the
  library itself is fully fixed.
- For large post-merge cleanup at this stage, delegating to parallel
  subagents works well **as long as their file sets are disjoint from each
  other and from anything you're concurrently building/testing** — but a
  single "make X fully pass" task (get `tsc`/the full test suite green
  across a hundred-plus errors) can be big enough to exhaust a subagent's own
  turn budget before finishing. Don't treat "no final report yet" as "still
  working correctly" — after a long delegation returns, verify the *actual*
  current state yourself (rerun the check directly) rather than trusting the
  subagent's last message, which may describe a plan ("now let's check X")
  rather than a completed result.

## Step 5 — Post-rebase ledger reconciliation

If you used a union-merge driver (Step 2) or plain "keep both" resolutions
repeatedly on append-only files:

```bash
rm .git/info/attributes   # (or: git config --worktree --unset core.attributesFile,
                          #  if you used the worktree-private variant in Step 2)
```

Union/keep-both merging is purely additive — it can duplicate near-identical
lines or leave a section split across two now-adjacent headings (literally:
multiple `### Added`/`### Changed`/`### Fixed` sub-headings under one `##
[Unreleased]`, one per side that touched the file — consolidate back to
exactly one of each, in Keep-a-Changelog order, concatenating each side's
bullets under it in their original relative order; don't re-sort by topic).
Do one editorial commit per ledger file, diffing against **both** parents:

```bash
diff <(git show main:CHANGELOG.md) CHANGELOG.md
```

For `CHANGELOG.md` specifically: if main released a version during the
divergence window, everything that was under the base's `[Unreleased]` and
that main already shipped must end up **only** under main's version heading —
`[Unreleased]` should hold only entries unique to your branch. Verify no
entry appears in both sections. Commit as something like `chore(changelog):
reconcile Unreleased against the vX.Y.Z release`.

For `to-test.md` specifically, check whether main **purged** stale entries
during the divergence window (a curated cleanup, not just additions) — if
so, a plain union/keep-both merge will silently resurrect everything main
deliberately removed. Take main's post-purge structure as the base and
replay only your branch's entries dated after the purge (or whose subject
doesn't match one of the removed/refiled items); this needs an actual
read-through per entry, not a mechanical merge tool.

**If the branch was re-organised first** (`reorg-and-rebase-onto-main`), all ledger edits sit in
one `docs(ledgers): ...` commit and this step happens at that single stop instead of afterwards.
That commit's own diff (`git show <ledgers-commit> -- <file>`) is exactly the branch's net entries
against the old base: take `main`'s file and re-add those entries, applying the CHANGELOG and
to-test rules above (`--ours`/`--theirs` each lose one side). Take the union for `.gitignore`;
the personal `.gitignore` lines are not in it, they live in the personal commit at the tip.

## Step 6 — Full verification recipe

Every one of these has independently caught a real problem in a past rebase
on this repo — skipping any one has missed something before:

1. **Commit count** roughly matches expectation (a few fewer than naive
   arithmetic is normal — a fix-up whose entire delta is already satisfied by
   an earlier resolution gets auto-dropped as empty by git; that's expected,
   not a loss). **Not applicable if you landed as a single merge commit
   (Step 2) — skip to item 2.**
2. `git diff --name-only <backup-hash> HEAD` lists only the files you
   expected to change.
3. Per-ledger-file `diff <(sort <old>) <(sort <new>)` is empty (same lines,
   different order/section — no loss, no duplication).
4. Heading-count sanity: `grep -c '^## ' <file>` before/after, and
   `grep '^## ' <file> | sort | uniq -c` shows no entry `>1`. For a
   consolidated `[Unreleased]` section specifically, also check
   `### `-level sub-headings the same way — exactly one `### Added`, one
   `### Changed`, one `### Fixed` (Step 5).
5. `git log -p <range> | grep -nE '^\+<<<<<<<|^\+>>>>>>>'` — literally
   committed stray conflict markers, baked into a real commit. This has
   happened (a stale rerere replay), and it's otherwise invisible. **Not
   applicable to a single merge commit** (there's no per-commit range to
   grep) — instead just re-read the final diff for any leftover marker text.
6. **If you completed a full rebase replay (Step 2, Phase 2/3):** `git diff
   rebase-target HEAD` is empty.
7. A commit whose message still carries a leftover `# Conflicts: <file>`
   trailer and claims to be `test-only`/`fix-up` is worth a second look — that
   trailer is the tell that a real production hunk may have been dropped
   during conflict resolution, with only a test hunk surviving. If the
   underlying bug happens to already be fixed elsewhere, this is a
   near-miss, not a live bug — but audit the diff, don't just trust the
   commit subject.
8. **A test failure that looks like a rebase regression may be caused by
   *your own machine's* git config, not the code.** Before spending time on
   a git-behavior-dependent test failure (a synthetic-merge-conflict fixture
   that unexpectedly stays "clean", a raw-URL-vs-`git remote get-url`
   mismatch), reproduce the *exact* git operation the test performs in a
   throwaway scratch repo, outside the test harness entirely. If it fails
   the identical way there, the cause is a personal global git setting
   (`merge.ff=only`, a `url.*.insteadOf` rewrite, etc.), not a defect from
   the rebase — confirmed twice as the actual explanation in one session.
   Don't touch global git config to work around this; just document the
   finding and move on.
9. **`cargo audit`/`pnpm audit` (part of the real check gate, Step 8) can
   surface a dependency CVE that's unrelated to the rebase but still blocks a
   clean gate.** If a `cargo update -p <crate>` bump doesn't fully clear the
   advisory, check whether it only advanced to an intermediate patch version
   (other transitive constraints can cap a bare `cargo update -p <crate>`
   short of the actually-fixed release) — `cargo update -p <crate> --precise
   <fixed-version>` forces the specific version, after which re-run the
   audit to confirm it's actually clean, not just "a version changed."
10. **Orchestrator self-checks after a replay, before trusting any agent's "done":** `git rev-list --count <main>..HEAD`
    and `--merges --count` (0); no `^<<<<<<<`/`>>>>>>>` in `git log -p`; subjects equal pairwise with the originals
    (`diff <(git log --reverse --format=%s <old-base>..<old-tip>) <(git log --reverse --format=%s <main>..HEAD)`);
    the gitlink check from Step 4; a sampled per-pick tree comparison after any history rewrite
    (`git diff --stat <a> <b> -- . ':!plugins'` for picks 3, 50, 150, 300, 440 empty); disk free.

## Step 7 — Post-rebase semantic audit

Text merging cleanly does not mean it merged *correctly*. Go back to Step 1's
silent-risk list and, for each file, verify the specific invariant that made
it risky — not just that it compiles:

- Any shared registry/enum/table that both sides added entries to (an IPC
  command table, a hook-derivation map, a status-label set, a mode-resolution
  table) — confirm **both** sides' new entries are present and the
  cross-check test for that table (if one exists) is updated, not just
  passing by coincidence.
- Any symbol one side deleted/renamed while the other side kept using the old
  name — grep for the old name across the whole tree, not just the
  conflicting files.
- Any tri-state/optional/nullable field resolution order — confirm `override
  ?? default` semantics (never the reverse) survived the merge if both sides
  touched settings resolution.
- Version strings (`package.json`, `Cargo.toml`, `Cargo.lock`, doc files) — if
  main bumped a version during the divergence, confirm every file that
  states a version agrees after the rebase.
- Anything Rust-touching that needs a real running app to observe (this repo's
  `make dev` never hot-reloads Rust) — don't claim it's verified; add
  `to-test.md` entries instead, and check whether main already shipped its
  own entries for the same area that need to survive ledger reconciliation.
- This is a good phase to fan out to a few parallel read-only audit
  subagents, one per risk cluster (e.g. one per architectural seam Step 1
  identified) — explicitly tell each one to verify claims against
  `git show main:<file>`/`git show <backup-hash>:<file>` directly rather than
  trusting anything a plan document or an earlier session already asserted;
  plan documents can themselves be stale or wrong by the time you're auditing
  against the real, current tree.

## Step 8 — Run the real check gate

Use the `check-gate` skill (`./scripts/check-gate.sh` / `make check-gate`) —
**never** a scoped test filter, and never pipe its output through `tee`,
`tail`, `grep`, or anything else and trust the reported exit code (that
reports the piped-to command's exit status, not the underlying command's).
Redirect to a file and read that file's own recorded exit code, or use the
wrapper script, which handles this correctly. **This applies to every
individual verification command in this whole workflow, not just the
top-level gate script** — piping a single tool's own output through `tail`
to see the interesting part (e.g. `cargo audit -q | tail -40; echo
$?`) captures `tail`'s exit code, not the tool's, and a real failure (a live
RUSTSEC advisory, not just informational warnings) can read as a clean pass.
Redirect to a file, then check the real exit code of the command itself in
its own statement, separately from anything you do to inspect its output.

A large rebase is exactly the situation where a repo-wide consistency test
(IPC/HTTP command-table parity, a `DERIVATIONS`↔`help_text()` cross-check, a
coverage-ratchet threshold) is most likely to have silently drifted — these
only run in the full suite.

Distinguish real regressions from this repo's known pre-existing flakes
(`ChangelogModal.test.tsx`'s async-leak, the uninitialized `plugins`
submodule reporting zero tests) — `check-gate.sh` calls both out itself. A
gate step that runs commit-by-commit history checks (item 1/5/6 of Step 6)
doesn't apply if you landed as a single merge commit — see Step 2.

**When the full gate cannot run on this machine** (a build dependency is missing and the user declines to install it):
run each step of the `make check` chain individually, redirecting every step to its own log and recording its OWN exit
code (`cmd > log 2>&1; echo EXIT=$? >> log`; never read a pipeline's status), excluding the unbuildable crate
explicitly (`--exclude tuic-dictation`). Use a clean env (`env -i`, no `TUIC_*` vars). Re-run every failing test ALONE
and classify it: environment-only (identity-probe "Killed: 9", socket-path length, stale daemon socket, global git
config such as `merge.ff=only`) versus real. Treat a test that hangs only when a tool is absent from PATH as a possible
real bug (this found `tuic alias` falling through to an osascript admin prompt without tmux). State in the final report
exactly which steps were NOT verified.

**When `main` itself is red** (on 2026-10: `cargo fmt --check` fails on the vendored `patches/bm25`, `cargo audit` fails
on advisories already in `main`'s `Cargo.lock`), `make check` stops at the first red step and the later steps never run
(nextest, vitest, audits). Baseline each red step on pristine `main` instead of assuming: `git archive <main>
src-tauri/patches/bm25` into a scratch dir and run `cargo fmt --check`; `cargo audit -q --file <main's Cargo.lock>`
and diff the advisory ids; extract and run the single failing test on a main build. Then run the remaining steps
individually (a small script that records each step's own exit code and log) and compare against that baseline: the
only failures that count are the ones absent on `main`. Re-run any single failing test alone 3 times before calling
it a flake; a test that passes alone in ~1 s and fails once under the full parallel run is a load flake.

**Verification blind spots** (each produced a false "verified" or a false failure on the 2026-10 replay):
- A fresh `git archive` export does not rebuild the workspace member crates (tuic-git, tuic-cli, tuic-streamdock) unless
  every source file is touched (archive stamps files with the commit time): touch all sources before building an export.
- `git ls-files`-based guard scripts (home-gits, hardcoded-tmp, process-exec) pass VACUOUSLY in an export (empty index);
  run guards and the final gate in the real worktree, or `git init && git add` the extract first.
- `pnpm exec` in an export triggers a `pnpm install`, and a symlinked `node_modules` breaks vitest: clone it and call
  `node_modules/.bin/{tsc,vitest}`.
- `cargo fmt` does not format `include!()`-ed files (here main's split `*_tests.rs`): run `rustfmt --edition <ed> --check`
  on them directly, or they drift unseen. `clippy` as `make check` runs it does not lint test targets: run
  `cargo clippy -p <crate> --lib --tests` once at the end.
- The test temp root can be too long for unix sockets (SUN_LEN) and `with-test-tmp.sh` may root `TMPDIR` inside the
  checkout, so tests that assume a tempdir is outside a repo fail: both are environment, classify them as such.

## Step 9 (optional, for a large/long-lived rebase) — Full post-rebase branch audit

For a branch that's been diverging and accumulating fix-ups over weeks (not
a quick catch-up rebase), consider a full commit-by-commit review pass after
the rebase lands, modeled on `plans/branch-review-2026-08-27.md`: split the
commit range by theme across parallel review subagents, plus one dedicated
pass sweeping session transcripts for issues that were found and explicitly
deferred but never filed anywhere durable. This is what catches things no
single-file diff review will: a commit mislabeled as a pure formatting
fix-up that's actually a substantive fix with a false diagnosis in its own
message, a doc claim that's been stale across two later "fix stale docs"
commits, a safety-dialog default that doesn't match its own stated goal, or
a feature with zero `to-test.md` coverage despite needing a restart to
verify. Fold confirmed fixes into their own `fix-up <hash>` commits rather
than rewriting the original commits again. **Not meaningful if you landed as
a single merge commit** — there's no per-commit range to review; rely on
Step 7's file-by-file semantic audit instead.

**Dropped-behaviour audit (do this before landing a large replay).** Replay logs are written by the same agents that
might have forgotten something, so verify independently: split the original commit range into ~40-commit chunks, one
read-only Opus auditor per chunk plus one whole-tree sweep (files, Rust fns, routes, COMMAND_TABLE keys, test names,
i18n/settings keys, docs headings present in the original but absent now). Each finding is classed
(A) accidentally missing, (B) intentionally dropped (cite log line / USER DECISION), (C) replaced by main (name it, say
whether wip's extra delta survived). Gotchas: grep with `--no-recurse-submodules`; match replayed commits by subject, not
hash; subagents cannot write report files, so have them RETURN the text and save it yourself; audit claims are often
wrong in detail (about 1 in 8 were), so a second pass that verifies each dropped item against code is worth it.
Consolidate into one list with, per item: original hash, replacement hash, `git show <ref>:<path>` commands, log line
links, rationale, cost to restore, recommendation. Restore the genuinely accidental ones as small commits; put the
intentional ones in front of the user to decide before Step 10.

## Step 10 — Get explicit confirmation on how to land it

Before Step 11, confirm with the user which shape actually happened, even if
Step 2 already named a plan going in — a large rebase can (and did, once)
discover mid-flight that the cheap path costs far more than expected, which
changes the landing shape from "commit-by-commit rebase, preserving
history" to "single merge commit, history preserved only on the backup ref."
This is exactly the kind of decision only the person requesting the rebase
should make, informed by the *real*, empirically-observed cost (Step 2's
Phase 2 spot-check), not the a priori estimate from Step 1.

## Step 11 — Land it

**Step 11a — rewording stale commit messages (user-approved, LAST history operation).** After a replay plus fixups,
some messages no longer match their content. Record `PRE_TREE=$(git rev-parse HEAD^{tree})` and a backup ref
(`git update-ref refs/backup/<branch>-pre-reword <tip>`; a ref, not a branch). Reword with a non-interactive
`git rebase -i main` (`GIT_SEQUENCE_EDITOR` flips `pick`→`reword` for the mapped hashes; `GIT_EDITOR` looks up the commit by
original hash and writes the mapped message). If the pre-commit gate would block a reword (e.g. the agent-state fixture
gate on a commit that originally skipped it), do NOT bypass: write the new commit with
`git commit-tree <old>^{tree} -p <old>^ -F msg` (preserve author/committer name, email, dates via env), then
`git rebase --onto <new> <old>`; picks do not run pre-commit. Verify: tip tree equals `PRE_TREE`; commit count unchanged;
no merges; for every old/new pair the tree, author, author date and subject match (messages differ only for the mapped
commits); only the known submodule pointer shows as modified. Save an old→new hash map next to the logs, because every
hash after the first reworded commit changes and the logs cite the old ones. A `fixup!` commit whose target subject
changed stops matching `--autosquash`; note it.

**If you completed a full commit-by-commit rebase:**

```bash
git branch -f <branch> <new-tip>                  # from the primary checkout, if <branch> isn't checked out there
git stash pop                                      # restore anything stashed in Step 0 (e.g. a submodule pointer bump)
git push --force-with-lease origin <branch>        # NEVER a bare --force
```

**If you landed as a single merge commit instead:** from the primary
checkout, where `<branch>` is checked out — `git branch -f` refuses to force
a branch onto a new tip while it's the checked-out branch, so use
`git reset --hard <new-tip>` there instead (safe: it only touches tracked
files, never the untracked scratch paths Step 0 told you to leave alone).
Confirm no live dev process is running against that checkout first (`ps aux
| grep -E "tauri dev|vite"` or your stack's equivalent) before resetting it
out from under anything that might be watching the filesystem.

```bash
git reset --hard <new-tip>                         # from the primary checkout
git push --force-with-lease origin <branch>         # NEVER a bare --force
```

**Before landing a replay, tell the user about untracked-binary and submodule side effects:** a commit that untracks a
committed binary (here the sidecar `src-tauri/binaries/tuic-aarch64-apple-darwin`) makes the reset/checkout delete the
on-disk file in the primary checkout (regenerate with the repo's build script). Never stage or move the submodule
pointer unless the user decided the pin. Keep the backup refs until the push is verified, and never touch the original
branch ref until the user says to land.

Either way:

- **Re-check `main`'s remote head again** (`git ls-remote origin main` against the base you replayed onto, see Step 0)
  before reporting the work as "on the head of main". If it moved, say by how much (commits, files) and let the user
  choose between landing the connected branch as is and doing a further catch-up (a second, separately-sized stage).
- **Save the primary checkout's uncommitted edits before any `git reset --hard` there** (`git diff <path> > <patch>` in
  the scratchpad): the reset destroys them. On 2026-10 an uncommitted edit to this very skill file sat in the primary
  checkout while the branch was being landed. Also keep the user's untracked files out of it.
- **Record who actually moved the ref.** The user may land the branch themselves between your messages (here `wip` was
  moved to the replayed tip and three more commits were added on top while the orchestrator was still reporting). Read
  `git reflog` and `git branch -vv` before describing the state, and never act on a stale picture of the branch.
- **Fetch immediately before pushing** (`git fetch origin <branch>`) and
  confirm `origin/<branch>` still matches what you expect, so
  `--force-with-lease` is actually checking against current reality, not a
  fetch from hours ago.
- Get explicit confirmation before this push — it rewrites shared history for
  everyone tracking `<branch>`, and `--force-with-lease` only protects against
  someone else having pushed since your last fetch, not against a mistake in
  what you're about to publish.
- **If the push fails on SSH auth** (`sign_and_send_pubkey: signing failed
  ...`, `Permission denied (publickey)`), check `ssh-add -l` — "The agent has
  no identities" means the user's key isn't loaded, which only they can fix
  (their own passphrase/Touch ID prompt). Don't attempt a workaround (no
  `GIT_SSH_COMMAND` overrides, no switching remotes to HTTPS unasked); ask
  them to run `ssh-add <key>` themselves (suggest the `! <command>` prefix so
  it runs in their own interactive session) and retry once they confirm.
  Verify nothing was left in a bad state either way:
  `git rev-parse origin/<branch>` should still show the *old* tip after a
  failed push — a failed push never partially applies.

**Sibling branches/worktrees that are strict ancestors of `<branch>` with no
unique commits of their own are untouched by the rebase** — their refs keep
the pre-rebase commits alive, and each needs its own separate
`git rebase --onto <branch> <old-tip> <sibling-branch>` when its owner is
ready. That's a distinct, separate decision — don't do it as part of this
task unless explicitly asked.

## Case study: `wip-squashed` (139 feature commits) onto a `main` 867 commits ahead (2026-10-30)

Reorg first, then a commit-by-commit replay (Strategy D shape, one operator, no subagents). It
took ~140 stops, about 25 of them design-level. What worked and what bit:

**Commit-level dropping does not survive a squash.** The drop list for PRs upstream had integrated
"with our fixes" matched 46 commits on a flat `wip` but only 3 on `wip-squashed` (the PR commits were
folded into feature commits, so their patch-ids and subjects changed). Work at hunk level instead:
at every stop compare `base->HEAD` (what main changed) with `base->replayed` (what we changed) per
conflict hunk, and keep main's side wherever it is a superset. The per-PR net diffs
(`gh api .../pulls/N` for `base.sha`, then `git diff base refs/pull/N/head`) are still the right
yardstick for a final "is our change present, or did upstream's win?" check. If a todo line looks
like `pick <sha> # <subject> -- 9 weeks ago (author)` (`rebase.instructionFormat`), a sequence
editor that parses `pick <sha> <subject>` silently matches nothing: strip the `# ` and the age/author tail.

**Resolve each conflict hunk by what each side changed, not by which side is longer.** Dump the three
sides of the hunk (HEAD / base / replayed) and diff `base->HEAD` and `base->replayed` with
`difflib` (word level for prose rows): the answer is usually "HEAD plus these three words" or "main
already has all of ours". `git merge-file -p` run on a hunk's own three sides resolves many
doc/test hunks outright. Keep a tiny helper per mode (ours/theirs/both). **A `both` that drops lines
already present on the HEAD side also drops repeated closing braces, `});` and blank lines**: after
any `both` on code or JSON, compile or parse the file before staging (this lost an enum's closing
`}` in `state.rs`, an `if`'s in `tuic_remote.rs`, and several `});` in a test file).

**When main already landed the same fix (dual-landed): take main's file wholesale** when its version
is a superset (tunnels `manager.rs`/`supervisor.rs`, `private_scratch.rs`, the tuic-ipc socket
budget, `install.sh`), `git show HEAD:<path> > <path>`, then port only our genuine delta, and note
what was NOT carried over. Check the *behavior* before choosing: main's empty-reflog rule
(`Unknown`, because an empty reflog cannot tell a fresh branch from a merged one) is safer than our
"classify by ancestry", so main's won and our tests were rewritten to the new contract. A reorg that
also *moved* a function out of a file main kept editing (`event_type_name`/`event_payload` ->
`event_wire.rs`) needs main's new arms ported into the moved copy with a 3-way `git merge-file`
(current = our moved copy, base = old text, other = main's text).

**Both sides added a parameter to one flat signature** (main `permanent_delete`, ours
`override_busy`): thread both, in one agreed order, through Rust impl, IPC command, HTTP query,
`COMMAND_TABLE` mapping, TS wrappers, the coordinator and every test call site. The compiler finds
the Rust ones; positional TS call sites and `toHaveBeenLastCalledWith` tests are found only by running them.

**Generated files**: take main's at the stop and regenerate once at the end
(`pnpm notices`, `TUIC_UPDATE_SETTINGS_CATALOGUE=1 cargo test ... generated_typescript_matches_native_catalogue`,
`vitest transport.test.ts -u`, `TUIC_REGENERATE_ORACLES=1` after reviewing the drift: new event fields and a
few more events per capture were ours and expected). A union-merged ledger commit can place our
CHANGELOG entries in the middle of an old released section: move them under `[Unreleased]` and drop
the ones main already shipped. A ledger file deleted upstream (`todo.md`) stays deleted: say so.

**Guard scripts are ours, not main's.** Code main added after our base trips them
(`check-no-home-gits`, `check-no-hardcoded-tmp` baseline, `check-no-process-exec`, the mobile eager
import graph). Fix the code (a catalog-free module for what mobile imports, fixture paths off `/tmp`),
or allow-list with a `DEFERRED (date)` reason when a port cannot be verified here.

**`make check` stops at the first red step, and nextest fail-fast shows only one failure.** To see
everything, run the gate's own nextest command with `--no-fail-fast` and EXACTLY its flags
(`TUIC_TEST_FAKE_HOME=1`, debug profile, `--features dictation,test-fixtures` with `TUIC_FIXTURE_FEATURES=dictation,test-fixtures`; without `test-fixtures` the ACP/MCP fixture bins are not built and ~140 tests fail with "was not built"): a `--release` run produced
false failures (mcp call audit defaults on only in debug builds; no fake HOME breaks info/exclude
tests). A fresh test repo made with an empty git template has no `.git/info`: production code
writing `info/exclude` must `create_dir_all` it. Keep the personal commit last while folding fixes:
commit each fix, then `rebase -i` with a `GIT_SEQUENCE_EDITOR` script that turns it into a `fixup` of
the "reconcile" commit and moves "personal scripts" to the end.

**Environment**: `repo worktree_create` fetches its `base_ref` and fails when the ssh agent is
flaky: pass the raw hash. `cargo` rewrites `src-tauri/Cargo.lock`'s version; restore it (or commit it
in the regen commit) before `rebase --continue`. The `plugins` checkout in a fresh worktree sits at
an old pin; `git -C plugins checkout --detach <pin>` aligns it so plugin tests mean something. One
plugin test (`xlsx-preview` date) is timezone-dependent and `mdKanban.test.ts` needs the merged
plugins commit: neither is the rebase.

## Rollback

```bash
git rebase --abort                                       # mid-rebase, any time before it finishes
git reset --hard <branch>-prerebase-<YYYYMMDD>            # after a completed but wrong rebase/merge, before push
```

Keep the backup ref until the force-push is verified good on the remote —
delete it only after that.
