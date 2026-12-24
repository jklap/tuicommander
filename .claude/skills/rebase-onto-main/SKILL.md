---
name: rebase-onto-main
description: >
  Rebase a long-lived branch (typically `wip`, or a feature branch) onto an
  updated `main`/`origin/main` safely: conflict reconnaissance, strategy
  choice, safety nets, conflict-resolution judgment (including files both sides
  changed that auto-merge with no marker), keeping wip-only overrides of main in
  flagged commits, compile-error triage, verification and landing. Use whenever
  asked to rebase a branch onto main, resolve a branch's divergence from main,
  or bring a long-running branch up to date before merging or PR-splitting it.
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

## Standing rules

- **Ask before anything is deleted:** files (including `git rm` when resolving a modify/delete
  conflict), dropped commits, branches and refs, worktrees, scratch exports, build caches. This
  applies to things you created yourself and to regenerable output.
- **Fix only failures our work causes.** A failure that also happens on pristine `main` is main's:
  report it, leave it.
- **wip may override main.** Fix direct conflicts on our branch, and keep every override of main's
  behaviour in a flagged wip-only commit (below).
- **Never land `wip` as a merge commit.** Replay it commit by commit (a squash-by-feature re-org
  first is fine). If a replay looks expensive, find a cheaper replay technique and report the cost.
- **Work in a dedicated worktree**, using its exact path in every command. Only move the real
  `<branch>` ref and push from the primary checkout, at Step 11.
- Do not create branches or worktrees on your own. Name the strategy and the backup-ref name in
  your plan, and get it approved before rewriting history or pushing.
- Never `--no-verify`, never touch `core.hooksPath`, never write to a literal `/tmp`. Put these
  rules in every subagent's brief.

## Wip-only commits

A wip-only commit holds something we keep on `wip` but do not want pushed upstream at this time,
in particular an override of main's behaviour chosen while resolving a conflict.

```
<type>(wip-only): <summary>

<what main does, what we do instead>

Upstream: no - <reason>
Squash-Group: wip-only
```

- The `Squash-Group` trailer makes the re-org keep these together instead of folding them into a
  feature commit. **Never `fixup!` override content into a feature commit.**
- When a replayed commit conflicts: resolve it so that commit keeps main's behaviour and builds,
  then add our override as its own wip-only commit (stop with `break` or `edit`). If the whole
  replayed commit is an override, add the trailers to it instead.
- A test or gate failure caused by our override or our guard scripts is ours: fix it in a
  wip-only commit.
- Before anything goes upstream, list what must be left out:
  `git log --format='%h %s' --grep='^Squash-Group: wip-only' <main>..HEAD`

## Before you start

**Re-org first?** If `<branch>` has hundreds of commits over its merge base, or many of them touch
ledger files (`CHANGELOG.md`, `docs/FEATURES.md`, `.gitignore`), run `reorg-and-rebase-onto-main`
first. It squashes by feature on the current base with an identical tree, then hands back here.

Past efforts are written up in `plans/` (gitignored, main checkout only). Read
`plans/rebase-2026-10-wip-onto-main/README.md` before another large replay; its
`binding-decisions.md` and `rebase-agent-rules.md` are reusable templates for Strategy D.

## Step 0 — Understand the divergence

```bash
git fetch origin
git merge-base main <branch>
git log --oneline main..<branch> | wc -l     # only on <branch>
git log --oneline <branch>..main | wc -l     # only on main
git status                                   # note every untracked/modified path
git ls-remote origin main                    # live remote head
git rev-parse origin/main                    # what you are about to target
```

A failed fetch means "unknown", not "nothing new". If the last two differ, re-fetch (including the
submodule part), redo the reconnaissance and tell the user how far `main` moved. Repeat this check
before every landing step and daily during a long replay. Quote main's hash, not `origin/main`, in
saved verification commands.

Also check:

- **Submodule pointer (`plugins`).** If the tip's gitlink differs and resolving it is not part of
  this rebase, `git stash push -- plugins` and `git stash pop` after landing.
- **`submodule.recurse=true` with `plugins` uninitialized:** pass `-c submodule.recurse=false` on
  every `rebase`, `reset` and `checkout`.
- **rerere cache** is shared: `$(git rev-parse --git-common-dir)/rr-cache`. Check it with
  `git rerere status`/`diff`, not `ls`.

### When `main` was rewritten (no common ancestor)

A merge base with a backup of the old `main` is not the fork point. Find it by patch-id:

```bash
git log --no-merges -p --format='commit %H' <branch>    | git patch-id --stable > branch.pid
git log --no-merges -p --format='commit %H' origin/main | git patch-id --stable > main.pid
# join on the patch-id column; ignore the all-zero id (empty commits)
```

The newest `<branch>` commit with a twin on the new `main` is the fork point; its twin is the base.
`git diff --stat <old-twin> <new-twin>` shows what the rewrite changed. Commits whose subject
matches main but whose patch-id does not are already landed, not work to replay.

## Step 1 — Conflict reconnaissance

1. **Trial merge** in the worktree or a scratch clone:
   `git merge main --no-commit --no-ff` (or `git merge-tree`), record the conflicting files, then
   `git merge --abort`.
2. **Silent-risk set:** files both sides changed, minus the ones that conflicted. They auto-merge
   with no marker and can still be wrong while each side's tests pass.
   ```bash
   comm -12 <(git diff --name-only <merge-base> <branch> | sort) \
            <(git diff --name-only <merge-base> main | sort)
   ```
   Read each against both parents.
3. **Large divergence:** grep our diff for the symbols each notable main commit touches. A hit
   means read both diffs, not just the subjects.
4. **Classify** each conflicting or risky file: ledger noise, mechanical, needs combining, or
   override of main (goes in a wip-only commit).
5. For "needs combining" files, count our commits touching each
   (`git log --oneline main..<branch> -- <file> | wc -l`) and check whether main edited or
   restructured it. Both high means the replay will be expensive for that file.

## Step 2 — Choose a strategy

**Few real conflicts, mostly ledger noise.** Union-merge the append-only files with a local,
uncommitted driver, and disable rerere (it would replay stale resolutions):

```bash
printf 'CHANGELOG.md merge=union\ntodo.md merge=union\n' > .git/info/attributes
git -c rerere.enabled=false rebase main
```

If the primary checkout must not see it, use `extensions.worktreeConfig=true` plus
`git config --worktree core.attributesFile <private path>`. Union merge duplicates and interleaves
lines (and can garble deletions), so Step 5 is required. A re-organised branch needs no driver.

**Large divergence, atomic commits, real overlapping logic:**

1. **Tripwire tests** on the current tip for each seam that needs combining (test-only commits).
2. **Target tree:** on a scratch worktree `git merge main --no-ff`, resolve everything once,
   **commit**, get the suite green, then `git tag rebase-target` and note
   `git rev-parse HEAD^{tree}`. Tagging before the commit silently tags the old HEAD.
3. `git config rerere.autoupdate true`, return to the pre-rebase tip, `git rebase main`.
4. **Check the first few stops.** A merge trains rerere on whole-file hunks, which rarely match
   per-commit hunks. If stops are large, abort and report the expected cost before going on.
5. Finish with `git diff rebase-target HEAD`: explain every line (wip-only overrides aside).

**Branch far behind: reconnect, then catch up.** First replay onto the equivalent of the original
branch point (cheap: it should have no conflicts, and the tree should differ only by what a
rewrite changed), then size the move to main's head separately:

```bash
git branch <name>-base <new-twin>          # only if the user asked for the branch
git -c submodule.recurse=false merge-tree --write-tree --name-only --merge-base=<old-base> <branch> <new-twin>
git -c submodule.recurse=false -c rerere.enabled=false rebase --onto <name>-base <old-base> <branch>
git diff --stat <pre-rebase-tip> HEAD      # must equal the twin diff
```

**Merge commit (never for `wip`).** For another branch whose commits were never reviewable units:
do steps 1-2 above, verify that commit fully (Steps 4a, 6-9), write a real merge message, and land
it. Confirm with the user first.

### Pre-squashing `fixup!` commits (only when asked)

Autosquash conflicts when a fixup moves far back. Test each one first and leave conflicting ones
in place:

```bash
git merge-tree --write-tree --merge-base="$f^" "$target" "$f" >/dev/null && echo clean || echo CONFLICT
```

Keep orphaned `fixup!`s. Autosquash duplicates ledger blocks: restore the ledgers from the
pre-squash tip in one follow-up commit, then prove `git diff <pre-squash-tip> HEAD` is empty.
`reorg-and-rebase-onto-main`'s `plan.py` does this automatically.

### Strategy D — every commit preserved (the user forbids merge and squash)

- Dedicated worktree (`repo worktree_create` with an explicit `base_ref`), backup ref first, then
  `git -c submodule.recurse=false -c rerere.enabled=false rebase main` with `break` after each
  pick. Back up `git-rebase-todo` before editing it and re-check the pick count.
- **Ask architectural questions once, early**, and record each answer in a binding-decisions file
  every agent reads.
- **Orchestration:** batches of ~25 picks. One Opus resolver at a time in the worktree; a
  read-only reviewer on a different model checks the previous batch from commit objects only
  (`git show`, `range-diff`; no `cd` into the worktree, no mutating git). Cheap check: compare the
  sorted `+`/`-` lines and file lists of each original/replayed pair; read only those that differ.
- Ask agents for short reports (under ~700 words) because long ones are truncated; full text is
  recoverable with `agentsview session messages`.
- **Features both sides built:** start from main's design, add our genuine delta, and log what was
  not carried over, checked against main's code and tests.
- **About 1 in 4 "clean" picks breaks.** Compile and test every pick
  (`cargo check -p <crate>`, targeted vitest, `tsc`).
- **Resolve forward.** No skip-and-requeue, `reset` or bulk `checkout --ours`. Amend only your own
  new picks. If a command is denied, stop and report.
- Review findings become new commits on top, one per finding.
- Keep a list of failures that exist only mid-history ("fails since pick N, fixed by <hash>"), do
  not fix them mid-replay, and re-check them at the final gate.
- Write `rebase-log.md`, `binding-decisions.md`, `reviews.md` and a hash map under
  `plans/<effort>/` as you go.

## Step 2.5 — Pre-flight the environment

- **Hooks run?** `ls -l .git/hooks/`; a dangling symlink means they never run. Reinstall with the
  user's OK and prove it with a deliberately failing commit in a scratch repo.
- **Git config:** `git config --show-origin -l | grep -E 'merge.ff|submodule.recurse|rerere'`.
  `merge.ff=only` breaks merges and some tests.
- **Disk:** a long replay plus cargo builds reaches hundreds of GB. Use `CARGO_INCREMENTAL=0`,
  give scratch exports their own `CARGO_TARGET_DIR`, check `df -h` each batch, and ask before
  removing anything. Agents stop and report under ~20 GB free (ENOSPC mid-build produces false
  "verified" results).
- **Subagents:** test that the requested model starts; retry one transient pane-spawn failure.
- **Sandbox refusals** (for example on unlinking tracked files) are findings: report them, do not
  work around them.
- **Toolchain:** list what `make check` needs (for example `meson`) and say what is missing now,
  not at the end.

## Step 3 — Safety net

```bash
git branch <branch>-prerebase-<YYYYMMDD> <branch>
git rev-parse <branch>        # write this hash down; a ref alone has vanished before
```

Use the literal hash in every tree comparison later.

## Step 4 — Resolving conflicts

Diff before every `git add`, and stage by explicit path: `git add -u` can stage a submodule
downgrade. Check `plugins` is clean, and after each batch that
`git log --format=%h <main>..HEAD -- plugins` is empty unless the user chose a new pin.

- **Resolve each hunk by what each side changed** (`base->HEAD` against `base->replayed`), not by
  which side is longer. Often the answer is "both".
- After keeping both sides of code or JSON, parse or compile before staging: repeated closing
  braces get dropped.
- **Never take a whole function or struct body** without comparing every field it returns or
  touches. If main restructured it, adopt the new structure and move our additions into it.
- **Both sides fixed the same thing:** if main's version is a superset, take it
  (`git show HEAD:<path> > <path>`), add our delta, and note what was left out. Compare behaviour;
  main's may be the safer one.
- **Both sides added a parameter:** thread both, in one order, through Rust, IPC, HTTP,
  `COMMAND_TABLE`, TS wrappers and tests. Positional TS calls only fail when run.
- **Main moved a function we had edited:** 3-way `git merge-file` into the new location.
- **Removing one side of a duplicate:** grep for other registrations too (a duplicate `.route()`
  compiles and panics at runtime).
- **Ledger files:** an empty "ours" does not mean duplicate. Search the resolved text and the
  commit's own diff for the heading before dropping anything.
- **rerere** can replay a wrong resolution after you amend an earlier commit; disable it for that
  corrective pass.
- **Generated files:** take main's at each stop and regenerate once at the end (`pnpm notices`,
  the settings-catalogue test with `TUIC_UPDATE_SETTINGS_CATALOGUE=1`,
  `vitest transport.test.ts -u`, `TUIC_REGENERATE_ORACLES=1` after reviewing the drift).
- A conflict in a file the trial merge called clean means something moved: redo Step 1.
- Transient `MERGE_RR.lock` or "staged changes" errors come from other git tools: retry.
- A subagent's "X is missing" is a hypothesis: check the real call site, including wrappers.

## Step 4a — From resolved to compiling

Expect a separate pass of `cargo check`/`tsc` to zero before the test suite is worth running.

- A huge, scattered error count often means one dropped line (for example a lost `mod tests;`).
  Compare the file ending with `git show main:<file> | tail`.
- After struct reshuffles, batch-apply only rustc's singular "one of the expressions' fields"
  hints. The plural "some" form means two different fields share a name: choose by hand.
- Use `cargo check -p <crate> --lib --tests`, not `--workspace --all-targets`.
- Parallel cleanup agents need disjoint files; re-run the check yourself when they finish.

## Step 5 — Ledger reconciliation

Remove the union driver first (ask, as for any deletion). Then, one editorial commit per ledger,
compared against both parents:

- One `[Unreleased]` with one each of `### Added`, `### Changed`, `### Fixed`.
- If main released during the divergence, entries it shipped appear only under that version.
- If main purged entries or deleted a ledger file, do not resurrect them: start from main's file
  and re-add only our own entries (`git show <ledgers-commit> -- <file>` on a re-organised branch).
- Take the union for `.gitignore`; personal lines stay in the personal commit.

## Step 6 — Verification

1. Commit count is as expected (a fixup already satisfied is dropped as empty).
2. `git diff --name-only <backup-hash> HEAD` lists only expected files.
3. `git log -p <range> | grep -nE '^\+(<<<<<<<|>>>>>>>)'` finds nothing; `git rev-list --merges
   --count <main>..HEAD` is 0.
4. No ledger lines lost or duplicated: compare sorted lines and heading counts.
5. `git diff rebase-target HEAD` is explained, if you made a target tree.
6. A commit with a leftover `# Conflicts:` trailer, or test-only hunks under a fix subject, may
   have lost a production hunk.
7. For a Strategy D replay, subjects match the originals pairwise.
8. A git-behaviour test failure may be your own git config: reproduce it in a scratch repo. Do not
   change global config.

## Step 7 — Semantic audit

For each silent-risk file, check the invariant that made it risky:

- Shared tables and registries (command table, hook derivations, status labels) contain both
  sides' entries, and their cross-check tests are updated.
- Renamed or deleted symbols: grep the whole tree for the old name.
- Tri-state settings still resolve `override ?? default`.
- Version strings agree if main bumped a version.
- Rust behaviour that needs a running app is listed as an open manual check, not claimed verified.

Parallel read-only subagents (one per seam) work well if they verify against `git show` of both
sides and not against plan documents.

## Step 8 — Check gate

Use the `check-gate` skill. Never pipe any verification command through `tail`, `tee` or `grep`
and trust the exit code: redirect to a file and record the command's own status.

- **Decide whose failure it is:** run the failing step on pristine `main` (for example extract the
  path with `git archive` into a scratch dir). Also present there: main's, report and leave it,
  including dependency advisories from main's lockfile. Absent there: ours, fix it.
- `make check` stops at the first red step. Run the remaining steps individually, and nextest with
  `--no-fail-fast` and exactly the gate's flags (`TUIC_TEST_FAKE_HOME=1`, debug profile,
  `--features dictation,test-fixtures`, `TUIC_FIXTURE_FEATURES=dictation,test-fixtures`).
- If a build dependency is missing, run the steps individually with a clean env (no `TUIC_*`),
  exclude that crate, and state what was not verified.
- Re-run any single failure alone three times before calling it a flake.
- In a `git archive` export: touch all sources before building, run `git ls-files`-based guards in
  a real index (they pass vacuously otherwise), and call `node_modules/.bin/*` directly.
- Once at the end: `rustfmt --check` on `include!()`-ed files, which `cargo fmt` skips.

## Step 9 — Audits for a large replay (optional)

- **Dropped behaviour:** split the original range into ~40-commit chunks, one read-only Opus
  auditor each plus one whole-tree sweep (files, functions, routes, `COMMAND_TABLE` keys, test
  names, settings keys, doc headings). Class each item as accidentally missing, intentionally
  dropped, or replaced by main. Verify claims against code (about 1 in 8 is wrong). Restore the
  accidental ones; put intentional ones to the user before landing.
- **Branch review:** review by theme with parallel agents, including issues found and deferred in
  session transcripts. See `plans/branch-review-2026-08-27.md`.

## Step 10 — Confirm how to land

Tell the user what actually happened (replay or merge, what was verified, the wip-only commits)
and get explicit confirmation before Step 11.

## Step 11 — Land

**11a. Rewording stale commit messages** (user-approved, the last history operation). Record
`PRE_TREE` and `git update-ref refs/backup/<branch>-pre-reword <tip>`, then reword with a scripted
`git rebase -i`. If a hook would block a reword, do not bypass it: build the commit with
`git commit-tree` (same tree, author and dates) and `git rebase --onto`. Verify the tip tree equals
`PRE_TREE`, the count is unchanged, and save an old-to-new hash map.

Before moving anything:

- Re-check main's remote head (`git ls-remote`) and `git fetch origin <branch>`.
- Read `git reflog` and `git branch -vv`: the user may have moved the branch.
- Save the primary checkout's uncommitted edits to a patch, and confirm no dev process is
  watching it.
- Warn that a commit which untracks a binary (`src-tauri/binaries/...`) will delete the file on
  disk at reset, and get confirmation.

```bash
git branch -f <branch> <new-tip>              # if <branch> is not checked out there
git reset --hard <new-tip>                    # if it is (discards uncommitted tracked edits)
git stash pop                                 # anything stashed in Step 0
git push --force-with-lease origin <branch>   # never a bare --force; confirm first
```

If the push fails on SSH auth (`ssh-add -l` shows no identities), ask the user to run `ssh-add`
themselves; do not switch remotes or override `GIT_SSH_COMMAND`. Ancestor-only sibling branches
keep the old commits; rebasing them is a separate decision.

## Rollback

```bash
git rebase --abort                                 # mid-rebase
git reset --hard <branch>-prerebase-<YYYYMMDD>     # completed but wrong, before push
```

Keep backup refs until the push is verified, and ask before removing them.

## Updating this skill

After a rebase, add only what would change what the next run does:

- **Add:** a rule or decision from the user; a command or check that was missing; a failure mode
  with its symptom and fix, when it can happen again; a change in repo facts this file relies on
  (paths, flags, scripts).
- **Do not add:** dated narratives, case studies, commit hashes, counts, timings or one-off
  conflict resolutions. Those go in `plans/<effort>/`, with a pointer here only if reusable.
- Edit the existing step instead of appending a new section, and remove what the change makes
  stale. State each rule once.
