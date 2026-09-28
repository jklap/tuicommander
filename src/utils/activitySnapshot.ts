import { globalWorkspaceStore } from "../stores/globalWorkspace";
import { rateLimitStore } from "../stores/ratelimit";
import { repositoriesStore } from "../stores/repositories";
import { terminalsStore } from "../stores/terminals";
import { getSessionConnection } from "../transportRuntime";
import { displayTask } from "./displayTask";
import { isWorkingActivity, type SessionActivity } from "./terminalVisualState";

/** Extract project name (last path segment) from cwd */
export function projectName(cwd: string | null): string | null {
	if (!cwd) return null;
	const segments = cwd.replace(/\/+$/, "").split("/");
	return segments.at(-1)! || null;
}

/** Use the same repository display name as tabs and the owning workspace's branch. */
export function terminalProjectName(id: string, cwd: string | null): string | null {
	const repoName = repositoriesStore.getRepoForTerminal(id);
	if (!repoName) return projectName(cwd);
	const owner = repositoriesStore.findOwnerForTerminal(id);
	const workspace = owner ? repositoriesStore.get(owner.repoPath)?.workspaces[owner.workspaceId] : undefined;
	return workspace?.kind === "worktree" ? `${repoName} · ${workspace.branchName}` : repoName;
}

/** Map the backend activity value to the dashboard badge. */
export function terminalStatusLabel(
	activity: SessionActivity | null | undefined,
	classNames: { error: string; waiting: string; working: string; background: string; idle: string },
): { label: string; className: string } {
	if (activity === "error") return { label: "Error", className: classNames.error };
	if (activity === "question") return { label: "Waiting for input", className: classNames.waiting };
	if (activity === "stalled") return { label: "Stalled", className: classNames.waiting };
	if (activity === "background") return { label: "Background", className: classNames.background };
	if (activity === "busy") return { label: "Working", className: classNames.working };
	if (activity === "completed") return { label: "Completed", className: classNames.idle };
	if (activity === "idle") return { label: "Idle", className: classNames.idle };
	return { label: "—", className: classNames.idle };
}

/** Reconcile a persistent display spine with the current terminal set, then return
 *  ids partitioned working-first / idle-second. The working group stays in spine
 *  (first-seen) order. The idle group, when `idleSortKey` is given, is sorted by that
 *  key descending (most-recently-active first), `null` keys last, ties broken by spine
 *  order (`Array.prototype.sort` is stable) — otherwise it also stays in spine order.
 *
 *  Mutates `spine` in place: drops removed terminals (preserving order), appends
 *  newly-seen ones at the end. A terminal's rendered position is a pure function of
 *  (working, spine-index, idleSortKey) — so a row moves ONLY when it crosses the
 *  working/idle boundary or its idle key changes, never on a bare recency/timestamp
 *  tick with nothing actually changed. `idleSortKey` is meant to be backed by a value
 *  like `idleSince` that is written once on the busy→idle transition and held constant
 *  for as long as the row stays idle (see stores/terminals.ts's `handleShellStateChange`)
 *  — so the sort key does not itself drift while a row sits in the idle group. This is
 *  what keeps the dashboard from reshuffling avanti-e-indietro on every poll. */
export function reconcileActivityOrder(
	spine: string[],
	ids: string[],
	isWorking: (id: string) => boolean,
	idleSortKey?: (id: string) => number | null,
): string[] {
	const present = new Set(ids);
	for (let i = spine.length - 1; i >= 0; i--) {
		if (!present.has(spine[i])) spine.splice(i, 1);
	}
	for (const id of ids) if (!spine.includes(id)) spine.push(id);
	const working: string[] = [];
	const idle: string[] = [];
	for (const id of spine) (isWorking(id) ? working : idle).push(id);
	if (idleSortKey) {
		idle.sort((a, b) => {
			const ka = idleSortKey(a);
			const kb = idleSortKey(b);
			if (ka === null && kb === null) return 0;
			if (ka === null) return 1;
			if (kb === null) return -1;
			return kb - ka;
		});
	}
	return [...working, ...idle];
}

export interface ActivityTerminalRow {
	project: string | null;
	id: string;
	name: string;
	activity: SessionActivity;
	sessionId: string | null;
	connectionId?: string | null;
	agentType: string | null;
	agentIntent: string | null;
	currentTask: string | null;
	lastPrompt: string | null;
	activeSubTasks: number;
	cwd: string | null;
	lastDataAt: number | null;
	idleSince: number | null;
	isActive: boolean;
	isPromoted: boolean;
	subAgentTag: string | null;
	lastError?: string | null;
	canContinue?: boolean;
	isBackground?: boolean;
}

export interface ActivitySnapshot {
	terminals: ActivityTerminalRow[];
}

// Persistent display spine for the detached/serialized snapshot. Module-level so
// it survives across the 1s serialize ticks — keeps rows from reshuffling while
// their working/idle state is unchanged. The inline overlay keeps its own spine.
const snapshotSpine: string[] = [];

export function buildActivitySnapshot(): ActivitySnapshot {
	const ids = terminalsStore.getAttachedIds();
	const rowById = new Map<string, ActivityTerminalRow>();
	for (const id of ids) {
		const t = terminalsStore.get(id);
		rowById.set(id, {
			id,
			name: t?.name ?? "",
			project: terminalProjectName(id, t?.cwd ?? null),
			activity: t?.sessionActivity ?? "unknown",
			sessionId: t?.sessionId ?? null,
			connectionId: t?.sessionId ? (getSessionConnection(t.sessionId) ?? null) : null,
			agentType: t?.agentType ?? null,
			agentIntent: t?.agentIntent ?? null,
			currentTask: displayTask(t?.currentTask, t?.agentType),
			lastPrompt: t?.lastPrompt ?? null,
			activeSubTasks: t?.activeSubTasks ?? 0,
			cwd: t?.cwd ?? null,
			lastDataAt: terminalsStore.getLastDataAt(id),
			idleSince: t?.idleSince ?? null,
			isActive: terminalsStore.state.activeId === id,
			isPromoted: globalWorkspaceStore.isPromoted(id),
			subAgentTag: terminalsStore.getSubAgentTag(id),
			lastError: t?.lastError,
			canContinue: Boolean(t?.sessionId && !t.suspended && t.shellState !== "exited"),
			isBackground: t?.sessionActivity === "background",
		});
	}
	const isWorking = (id: string): boolean => {
		const r = rowById.get(id);
		return isWorkingActivity(r?.activity);
	};
	const idleSortKey = (id: string): number | null => rowById.get(id)?.idleSince ?? null;
	const order = reconcileActivityOrder(snapshotSpine, ids, isWorking, idleSortKey);
	return { terminals: order.map((id) => rowById.get(id)).filter((r): r is ActivityTerminalRow => !!r) };
}

/** One attached terminal, as summarized for a removal-confirmation dialog. */
export interface BranchActivityTerminal {
	id: string;
	agentType: string | null;
	label: string;
}

/** Whether a branch's worktree has anything attached, and what it's doing.
 *
 *  `isBusy` is true whenever any attached terminal is not known to have
 *  exited, not only when one is actively working — the 2026-08-26 incident's
 *  worktree was deleted while an idle plain shell sat in it, not a busy
 *  agent. An id missing from terminalsStore entirely still counts as busy
 *  (conservative — better to over-warn than delete a worktree with a
 *  terminal we can't yet see); only an id we CAN see and know has
 *  `shellState === "exited"` is excluded, so an agent-owned terminal/session
 *  that exited on its own (its tab may still linger in the UI) doesn't keep
 *  a branch "busy" forever. `terminals` gives a removal dialog something
 *  more specific to show than a bare count. */
export interface BranchActivitySummary {
	terminalCount: number;
	isBusy: boolean;
	terminals: BranchActivityTerminal[];
}

const REMOVAL_DIALOG_CLASS_NAMES = { error: "", waiting: "", working: "", background: "", idle: "" };

/** Build a [`BranchActivitySummary`] for `terminalIds` (a branch's attached
 *  terminal ids, i.e. `BranchState.terminals`). Labels come from the same
 *  `sessionActivity` + `terminalStatusLabel` pair the dashboard uses, so the
 *  removal-confirmation gate, the sidebar, and the Worktree Manager can never
 *  disagree about what a terminal is doing. */
export function branchActivitySummary(terminalIds: string[]): BranchActivitySummary {
	const terminals: BranchActivityTerminal[] = [];
	let anyLive = false;
	for (const id of terminalIds) {
		const t = terminalsStore.get(id);
		// Conservative by design: an id missing from terminalsStore entirely
		// (e.g. a load-order race) still counts as busy, same as before — better
		// to over-warn than delete a worktree with a terminal we can't yet see.
		// Only a terminal we CAN see and know has exited is excluded, so an
		// agent-owned terminal/session that exited on its own (Terminal.tsx,
		// useAppInit.ts's session-closed handler) doesn't keep a branch "busy"
		// forever just because its tab is still lingering in the UI.
		if (t == null || t.shellState !== "exited") anyLive = true;
		// terminalStatusLabel has no "exited" case of its own (it falls through to
		// the generic "—" it also uses for a genuinely unknown/missing id) — that's
		// the right call for the Activity Dashboard's existing, tested contract,
		// but in a removal dialog a present, exited terminal deserves a clearer
		// label than a bare dash, so it's overridden locally here rather than by
		// changing the shared dashboard label function.
		// Rate limiting is not a SessionActivity on main, but it is what a user most
		// needs to know before removing an agent's checkout, so it wins over activity.
		const label =
			t != null && t.shellState === "exited"
				? "Exited"
				: t?.sessionId && rateLimitStore.isRateLimited(t.sessionId)
					? "Rate limited"
					: terminalStatusLabel(t?.sessionActivity, REMOVAL_DIALOG_CLASS_NAMES).label;
		terminals.push({ id, agentType: t?.agentType ?? null, label });
	}
	return {
		terminalCount: terminalIds.length,
		isBusy: anyLive,
		terminals,
	};
}
