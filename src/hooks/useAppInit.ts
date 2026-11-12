import { AGENT_TYPES, type AgentType } from "../agents";
import { t } from "../i18n";
import { invoke, listen } from "../invoke";
import { isNotificationSound } from "../notifications";
import { pluginRegistry } from "../plugins/pluginRegistry";
import { listenForWorkItemMcpRequests } from "../plugins/workItemMcpBridge";
import { presentAutomationNotice, startAutomationProfileNotices } from "../services/automationNotifications";
import { persistBackgroundSnapshot } from "../services/backgroundSnapshot";
import { listenForNativeNoticeClicks } from "../services/nativeNotificationNavigation";
import { startRemoteRepositorySync } from "../services/remoteRepositorySync";
import { activityStore } from "../stores/activityStore";
import { startAgentSettingsSync } from "../stores/agentConfigs";
import { appLogger } from "../stores/appLogger";
import { CLIENT_INSTANCE_ID } from "../stores/clientInstance";
import { type CloseRequest, closeDialogStore } from "../stores/closeDialog";
import { diffTabsStore, SESSION_SCOPE } from "../stores/diffTabs";
import { editorTabsStore } from "../stores/editorTabs";
import { githubStore } from "../stores/github";
import { globalWorkspaceStore } from "../stores/globalWorkspace";
import { keybindingsStore } from "../stores/keybindings";
import { mdTabsStore, resolveRepoForCwd } from "../stores/mdTabs";
import { notificationsStore } from "../stores/notifications";
import { paneLayoutStore } from "../stores/paneLayout";
import { type ProgressRecordedPayload, progressStore } from "../stores/progress";
import { promptLibraryStore } from "../stores/promptLibrary";
import { resumeStrandedAutoCloseTabs, scheduleRemoteAutoClose } from "../stores/remoteAutoClose";
import { remoteConnectionsStore } from "../stores/remoteConnections";
import { repoDefaultsStore } from "../stores/repoDefaults";
import { repoSettingsStore } from "../stores/repoSettings";
import {
	placementWorkspaceFor,
	repositoriesStore,
	resolveRepoOwner,
	resolveRepoPathFor,
	type WorkspaceState,
} from "../stores/repositories";
import { settingsStore } from "../stores/settings";
import { restoreNonTerminalTabsAfterReload, saveNonTerminalTabsForReload } from "../stores/tabReload";
import { reconcileTerminalOwnership } from "../stores/terminalOwnership";
import { terminalsStore } from "../stores/terminals";
import { toastsStore } from "../stores/toasts";
import { tunnelsStore } from "../stores/tunnels";
import { uiStore } from "../stores/ui";
import { savedTerminalsFor } from "../stores/workspaceIdentity";
import { applyAppTheme, listenForThemeChanges, loadThemes } from "../themes";
import { isTauri, rpc, subscribeEvents } from "../transport";
import { getRemoteBaseUrl, getSessionConnection, onRemoteConnectionChange } from "../transportRuntime";
import type { RepoChangeKind, SavedTerminal } from "../types";
import { arrangeSwarmLayout } from "../utils/arrangeTmuxLayout";
import { classifyFile, isImageFile } from "../utils/filePreview";
import { navigateToTerminal } from "../utils/navigateToTerminal";
import { assignTabToActiveGroup } from "../utils/paneTabAssign";
import { isAbsolutePath, pathStripPrefix } from "../utils/pathUtils";
import { ptyCaptureStore } from "../utils/ptyCapture";
import { sameDir, unregisteredRepoRootFor } from "../utils/repoOwnership";
import { adoptSuspendedSession, type SuspendedSession } from "../utils/suspendedSessions";
import { isSuspendingOrSuspended } from "../utils/suspendTerminal";
import { toSessionActivity } from "../utils/terminalVisualState";
import { parseTuicFilePath } from "../utils/tuicFilePath";
import { noteWarmEvent } from "./git/warmStateSeed";
import { createRevisionCoalescer } from "./revisionCoalescer";

/** PTY sessions created by THIS client (desktop or browser). Since B.4 removed
 *  the `beforeunload` auto-close, this set's only remaining purpose is to
 *  drop the create-echo for a session this client is itself mid-creating —
 *  never "sessions we might kill" (nothing in this file kills a session on
 *  unload anymore, on either transport). */
export const locallyCreatedSessions = new Set<string>();

/** Remote (MCP) sessionId → termId. Persists even after Terminal.tsx nulls sessionId
 *  on exit, so the session-closed listener can find the tab to auto-remove. */
const remoteSessionTabs = new Map<string, string>();

interface McpToastListenerState {
	generation: number;
	unlisten?: () => void;
}

interface McpToastPayload {
	title: string;
	message: string | null;
	level: string;
	sound: string | null;
	/** Absent on events from daemons older than the field; treated as normal. */
	urgency?: string;
	origin_repo_path?: string;
	origin_session_id?: string;
	__tuic_origin?: { connection: string; name?: string };
}

const MCP_TOAST_LISTENER_KEY = "__tuic_mcp_toast_listener__";

function replaceMcpToastListener(handler: (event: { payload: McpToastPayload }) => void): void {
	const globalState = globalThis as typeof globalThis & {
		[MCP_TOAST_LISTENER_KEY]?: McpToastListenerState;
	};
	const state = globalState[MCP_TOAST_LISTENER_KEY] ?? (globalState[MCP_TOAST_LISTENER_KEY] = { generation: 0 });
	const generation = ++state.generation;
	state.unlisten?.();
	state.unlisten = undefined;

	listen<McpToastPayload>("mcp-toast", handler)
		.then((unlisten) => {
			if (state.generation !== generation) {
				unlisten();
				return;
			}
			state.unlisten = unlisten;
		})
		.catch((err) => appLogger.error("app", "Failed to register mcp-toast listener", err));
}

interface SessionCreatedPayload {
	session_id: string;
	tuic_session?: string | null;
	cwd: string | null;
	agent_type?: string | null;
	display_name?: string | null;
	/** `$TUIC_SESSION` of the agent that spawned this PTY; absent for other tabs. */
	parent_session?: string | null;
	/** Agent-created (`true`) vs human-created (`false`); absent from an older backend. */
	is_remote?: boolean;
	/** Present only on an event mirrored from a remote daemon (`remote_mirror.rs`). */
	__tuic_origin?: unknown;
}

function parseAgentType(value: string | null | undefined): AgentType | null {
	return value && (AGENT_TYPES as readonly string[]).includes(value) ? (value as AgentType) : null;
}

/** Dependencies injected into initApp */
export interface AppInitDeps {
	pty: {
		listActiveSessions: () => Promise<
			Array<{
				session_id: string;
				worktree_path?: string | null;
				cwd: string | null;
				display_name?: string | null;
				pty_description?: string | null;
				alias?: string | null;
				tuic_session?: string | null;
				display_name_is_custom?: boolean;
				display_name_from_spawn?: boolean;
				is_remote?: boolean;
				connection_id?: string | null;
				/** SIGSTOP'd by auto-standby; absent when the session is running. */
				standby?: boolean;
				parent_session?: string | null;
				state?: {
					activity?: unknown;
					shell_state?: "busy" | "idle";
					agent_state?: "starting" | "working" | "awaiting_input" | "idle" | "completed";
					awaiting_input?: boolean;
					question_confident?: boolean;
					agent_type?: string | null;
					agent_intent?: string | null;
					last_prompt?: string | null;
					background_work?: boolean;
					last_activity_ms?: number;
					declared_background_work?: boolean;
				} | null;
			}>
		>;
		close: (sessionId: string) => Promise<void>;
	};
	setStatusInfo: (msg: string) => void;
	handleBranchSelect: (repoPath: string, branchName: string) => Promise<void>;
	refreshAllBranchStats: (scopeRepoPath?: string, options?: { immediate?: boolean }) => Promise<void> | void;
	handleWorktreeSetupScriptCompleted: (payload: {
		repoPath: string;
		branch: string;
		worktreePath: string;
		outcome?: "completed" | "not_configured" | "stopped";
		exitCode: number | null;
		error: string | null;
	}) => void;
	getDefaultFontSize: () => number;
	stores: {
		hydrate: () => Promise<void>;
		startPolling: () => void;
		stopPolling: () => void;
		startAutoFetch: () => void;
		startPrNotificationTimer: () => void;
		loadFontFromConfig: () => void;
		refreshDictationConfig: () => Promise<void>;
		startDictationSettingsSync: () => () => void;
		startUserActivityListening: () => void;
	};
	applyPlatformClass: () => string;
	/** Register a repository by path. Same entry point as the `tuic://open-repo`
	 *  deep link (`gitOps.addRepoByPath`), so registration has one implementation.
	 *  Init NEVER calls this on its own — only the parked-tab toast's button does,
	 *  from a click. addRepoByPath calls setActive(), and stealing the focused repo
	 *  from a background event is exactly what b7e6c360 exists to stop. */
	registerRepo: (path: string) => Promise<void>;
}

/** Collect terminal metadata from all repos/branches for persistence */
/** A prompt is persisted only to remind the user what the tab was doing; the whole
 *  text would bloat repositories.json, which is rewritten every 30s. */
const SAVED_PROMPT_MAX_CHARS = 300;

function collectTerminalSnapshots(): Map<string, Map<string, SavedTerminal[]>> {
	const snapshots = new Map<string, Map<string, SavedTerminal[]>>();

	for (const repoPath of repositoriesStore.getPaths()) {
		const repo = repositoriesStore.get(repoPath);
		if (!repo) continue;

		for (const [branchName, branch] of Object.entries(repo.workspaces)) {
			if (branch.terminals.length === 0) continue;

			const saved: SavedTerminal[] = [];
			let excluded = 0;
			for (const termId of branch.terminals) {
				const t = terminalsStore.get(termId);
				if (!t) continue;
				if (t.sessionId && !t.suspended)
					void rpc("suspended_session_action", {
						sessionId: t.sessionId,
						repoPath: t.repoPath,
						cwd: t.cwd,
						request: {
							action: "sync",
							sessionId: t.sessionId,
							metadata: {
								name: t.name,
								agentSessionId: t.agentSessionId,
								agentLaunchCommand: t.agentLaunchCommand,
								paneSlot: paneLayoutStore.getGroupForTab(termId),
							},
						},
					}).catch((error) => appLogger.warn("terminal", "Failed to sync suspend metadata", { error: String(error) }));
				// Never persist a tab that must not auto-restore: an exited tab lingers
				// in `branch.terminals` only so the user can review it, and an
				// agent-created tab (`isExternallyCreated`: MCP/tmux-shim/HTTP, e.g. a subagent or
				// teammate pane) is respawned by its lead, so restoring it yields a
				// sessionless ghost. Never-spawned restore placeholders (`sessionId`
				// null, state null) are NOT excluded — they are real tabs the user
				// simply hasn't clicked yet.
				if (t.shellState === "exited" || t.isExternallyCreated) {
					excluded++;
					continue;
				}
				saved.push({
					frontendId: t.id,
					sessionId: t.sessionId,
					name: t.name,
					cwd: t.cwd,
					fontSize: t.fontSize,
					agentType: t.agentType,
					agentSessionId: t.agentSessionId ?? null,
					tuicSession: t.tuicSession ?? null,
					agentLaunchCommand: t.agentLaunchCommand ?? null,
					alias: t.alias ?? null,
					agentIntent: t.agentIntent ?? null,
					lastPrompt: t.lastPrompt ? t.lastPrompt.slice(0, SAVED_PROMPT_MAX_CHARS) : null,
					suspended: t.suspended,
					agentSessionTitle: t.pendingResumeTitle ?? null,
				});
			}

			// An empty list is still recorded when tabs were deliberately excluded —
			// otherwise the previous snapshot (which may contain them) would survive.
			if (saved.length > 0 || excluded > 0) {
				if (!snapshots.has(repoPath)) {
					snapshots.set(repoPath, new Map());
				}
				const branchMap = snapshots.get(repoPath);
				if (branchMap) branchMap.set(branchName, saved);
			}
		}
	}

	return snapshots;
}

/** Attach a backend PTY session to the best matching repo/branch.
 * Remote sessions may use a cwd below a repo or outside every configured repo,
 * so reconnect must use the same cwd-based repository/workspace matching
 * as the live session-created path. */
function assignSessionToRepoBranch(
	sessionId: string,
	terminalId: string,
	cwd: string | null,
	registerRepo: AppInitDeps["registerRepo"],
	refreshAllBranchStats: AppInitDeps["refreshAllBranchStats"],
): void {
	const owner = resolveRepoOwner(cwd);

	// Record the resolved owner on the terminal itself, BEFORE any placement. The
	// branch arrays are a display index; this field is the truth, and it is what
	// lets reconcileTerminalOwnership move a wrongly-placed tab home later. `null`
	// means "no registered repo owns this cwd" — an honest unknown, not a guess.
	terminalsStore.setRepoPath(terminalId, owner?.repoPath ?? null);

	if (owner) {
		const branchName = placementWorkspaceFor(owner);
		if (branchName) {
			repositoriesStore.addTerminalToWorkspace(owner.repoPath, branchName, terminalId);
			return;
		}
	}

	// No registered repo owns this cwd, so there is no honest placement to make.
	//
	// This used to borrow a slot from `activeRepoPath`. That made an orchestrated
	// session's home depend on where the user happened to be standing when it
	// arrived: two sessions from the SAME unregistered repo landed under two
	// different repos, and neither was the right one. `repoOwnership.ts` exists to
	// keep `activeRepoPath` out of this answer — the fallback had simply survived
	// one level up, here in the caller.
	//
	// An unowned tab goes to the Global Workspace instead: a repo-independent
	// bucket that needs no placement and already surfaces itself in the sidebar
	// with a count. Stable and elsewhere beats visible and arbitrary. `repoPath`
	// stays null above, so `reconcileTerminalOwnership` still walks the tab home
	// the moment a repo claims its cwd.
	// `promote` always targets `MANUAL_SCOPE` (see its doc comment) regardless of
	// whatever scope is ambient, and the sidebar badge reads that scope
	// specifically too — so this parked tab's badge is always on screen, even
	// while `useWorktreeConsolidation` holds the store on a repo scope.
	terminalsStore.setRepoPath(terminalId, null);
	globalWorkspaceStore.promote(terminalId);

	// Which repo the user would have to register to fix this. Without it the
	// warning named only the symptom.
	const unregisteredRoot = unregisteredRepoRootFor(cwd);
	const registeredRoot =
		unregisteredRoot && repositoriesStore.getPaths().find((path) => sameDir(path, unregisteredRoot));
	if (registeredRoot) {
		// A just-created sibling worktree can arrive before the repo's worktree
		// list does. Refresh the registered repo and move this parked tab home
		// once the new workspace is known; registration cannot help here.
		void Promise.resolve()
			.then(() => refreshAllBranchStats(registeredRoot))
			.then(() => reconcileTerminalOwnership(terminalId))
			.catch((err) => appLogger.warn("app", `Failed to refresh worktrees for ${registeredRoot}`, err));
		return;
	}
	appLogger.warn(
		"app",
		`Session ${sessionId}: cwd "${cwd ?? "(null)"}" is owned by no registered repo${
			unregisteredRoot ? ` — register "${unregisteredRoot}" to give it a home` : ""
		} — parked in the Global Workspace until one claims it`,
	);
	if (unregisteredRoot) {
		// Repeats collapse: `hasVisible` dedups on title+message+level+repoPath, so
		// reconnecting twenty sessions from one unregistered repo raises one toast,
		// not twenty. The repoPath argument is deliberately omitted — passing the
		// active repo scoped the toast to it, so walking to another repo defeated
		// the dedup and raised the same warning again there. It is a statement about
		// a directory, not about a repo.
		//
		// The button closes the loop the message opens: naming the directory still left
		// the user to find it in the sidebar and add it by hand. Registration runs ONLY
		// from this click — the user picked the moment, so the setActive() inside
		// addRepoByPath is a repo switch they asked for, not one a background reconnect
		// imposed (b7e6c360). addRepoByPath ends in reconcileTerminalOwnership(), which
		// is what walks the parked tab home once the repo exists.
		toastsStore.add(
			"Tab parked outside your repos",
			`Nothing claims "${unregisteredRoot}". It is in the Global Workspace — register the repo and the tab moves home by itself.`,
			"warn",
			false,
			{
				label: "Register",
				onClick: () => {
					void registerRepo(unregisteredRoot).catch((err) =>
						appLogger.error("app", `Failed to register "${unregisteredRoot}" from the parked-tab toast`, err),
					);
				},
			},
		);
	}
}

let settingsSyncGeneration = 0;
const settingsSyncStops = new Set<() => void>();
function stopSettingsSync(): void {
	for (const stop of settingsSyncStops) stop();
	settingsSyncStops.clear();
}

function activeSessionId(): string | null {
	const activeId = terminalsStore.state.activeId;
	return (activeId ? terminalsStore.get(activeId)?.sessionId : null) ?? null;
}

/** Whether the user can actually be looking at this client's active terminal. */
function windowIsSeen(): boolean {
	return !document.hidden && document.hasFocus();
}

/** The local (non-remote) PTY-exit teardown `Terminal.tsx` runs for a mounted
 *  tab, for a tab with no mounted Terminal watching its exit: an agent tab stays
 *  with a grey "exited" dot, a plain shell's tab closes. */
function closeUnwatchedLocalTab(termId: string, sessionId: string): void {
	const t = terminalsStore.get(termId);
	if (!t) return;
	if (t.agentType != null) {
		terminalsStore.update(termId, {
			shellState: "exited",
			sessionId: null,
			currentTask: null,
			agentType: null,
			agentSessionId: null,
			agentSessionIdIsAuthoritative: false,
			pendingResumeCommand: null,
			pendingResumeTitle: null,
			pendingResumeSource: null,
		});
		terminalsStore.clearAwaitingInput(termId);
		pluginRegistry.notifyStateChange({ type: "agent-stopped", sessionId, terminalId: termId });
		return;
	}
	terminalsStore.update(termId, { sessionId: null });
	terminalsStore.clearAwaitingInput(termId);
	terminalsStore.notifyShellExit(termId);
}

/** Re-assert that this client still shows its active terminal's session.
 *  `terminalsStore.setActive` only asserts on a tab switch; a remote client's
 *  assertion is also what refreshes the backend's remote-activity grace
 *  (`background_mode::hidden`), so without this a tab a browser user keeps
 *  looking at could age into standby. Rides the 30 s snapshot timer.
 *
 *  Skipped while the document is hidden or the window unfocused: a minimised
 *  window or background browser tab is not being looked at, so its session must
 *  be allowed to reach standby. `wake: false` — a periodic keep-alive must
 *  never SIGCONT a parked session; only a real return (focus/visibility, a tab
 *  switch) wakes it. */
function reassertActiveSessionVisible(): void {
	if (!windowIsSeen()) return;
	const sessionId = activeSessionId();
	if (!sessionId) return;
	rpc("set_session_visible", { sessionId, visible: true, viewerId: CLIENT_INSTANCE_ID, wake: false }).catch(() => {});
}

/** Follow the window's own visibility: drop this viewer's assertion the moment
 *  the document is hidden, and assert (and wake) again when the user comes back. */
function installWindowVisibilityTracking(): () => void {
	const report = (visible: boolean) => {
		const sessionId = activeSessionId();
		if (!sessionId) return;
		rpc("set_session_visible", { sessionId, visible, viewerId: CLIENT_INSTANCE_ID }).catch(() => {});
	};
	const onVisibilityChange = () => {
		if (document.hidden) report(false);
		else if (document.hasFocus()) report(true);
	};
	const onFocus = () => {
		if (!document.hidden) report(true);
	};
	document.addEventListener("visibilitychange", onVisibilityChange);
	window.addEventListener("focus", onFocus);
	return () => {
		document.removeEventListener("visibilitychange", onVisibilityChange);
		window.removeEventListener("focus", onFocus);
	};
}

/** App initialization: hydrate stores, reconnect PTY sessions, restore state */
/** One entry of `deps.pty.listActiveSessions()`'s result. */
type ActiveSessionEntry = Awaited<ReturnType<AppInitDeps["pty"]["listActiveSessions"]>>[number];

/**
 * Adopt (or reconcile) every surviving PTY session into the store — the core
 * of B.7's fix. Extracted so the init path and its retry-after-failure path
 * run the exact same logic instead of two copies that can drift.
 *
 * `baseline` is a snapshot of each already-known terminal's shell-state
 * revision, taken BEFORE this call — it lets a session-created event that
 * inserted the terminal while this list was in flight win over a stale shell
 * snapshot from the list itself. See the call site for how it's built.
 */
function applySessionList(
	sessions: ActiveSessionEntry[],
	baseline: Map<string, { terminalId: string; shellStateRevision: number }>,
	savedFor: (session: ActiveSessionEntry) => SavedTerminal | undefined,
	deps: AppInitDeps,
): void {
	if (sessions.length === 0) return;
	appLogger.info("app", `PTY reconnect: found ${sessions.length} surviving session(s)`);
	for (const session of sessions) adoptSessionEntry(session, baseline, savedFor, deps);
	terminalsStore.setActive(terminalsStore.getIds()[0]);
}

/**
 * Adopt (or reconcile) one surviving PTY session. Shared by `applySessionList`
 * and by the adoption of a remote that connects after init. `is_remote` records
 * launch provenance; only `connection_id` identifies execution on another machine.
 */
function adoptSessionEntry(
	session: ActiveSessionEntry,
	baseline: Map<string, { terminalId: string; shellStateRevision: number }>,
	savedFor: (session: ActiveSessionEntry) => SavedTerminal | undefined,
	deps: AppInitDeps,
): void {
	const existingId = terminalsStore.getTerminalForSession(session.session_id);
	const saved = savedFor(session);
	const id =
		existingId ??
		terminalsStore.add(
			{
				sessionId: session.session_id,
				fontSize: saved?.fontSize ?? deps.getDefaultFontSize(),
				name: session.display_name || terminalsStore.nextDefaultName(),
				nameIsCustom: session.display_name_is_custom ?? false,
				ptyDescription: session.pty_description ?? null,
				isRemote: Boolean(session.connection_id),
				connectionId: session.connection_id ?? null,
				isExternallyCreated: session.is_remote ?? false,
				agentType: parseAgentType(session.state?.agent_type),
				cwd: session.cwd,
				awaitingInput: null,
				agentSessionId: saved?.agentSessionId ?? null,
				agentLaunchCommand: saved?.agentLaunchCommand ?? null,
			},
			saved?.frontendId,
		);
	// A session-created event can insert this terminal while the surviving-session
	// request is pending. Reconcile its independent lifecycle fields too, but do
	// not let the older shell snapshot overwrite a newer shell-state event.
	const sessionBaseline = baseline.get(session.session_id);
	const currentRevision = terminalsStore.getShellStateRevision(id);
	const canApplySnapshotShell =
		!existingId ||
		(sessionBaseline
			? sessionBaseline.terminalId === existingId && sessionBaseline.shellStateRevision === currentRevision
			: currentRevision === 0);
	terminalsStore.update(id, {
		...(canApplySnapshotShell && session.state?.shell_state ? { shellState: session.state.shell_state } : {}),
		isRemote: Boolean(session.connection_id),
		connectionId: session.connection_id ?? null,
		...(session.is_remote !== undefined ? { isExternallyCreated: session.is_remote } : {}),
		...(session.display_name_is_custom !== undefined ? { nameIsCustom: session.display_name_is_custom } : {}),
		// Only the row survives a reload, and only the backend knows where the
		// name came from: every OSC/intent title is synced back as non-custom.
		nameFromSpawn: session.display_name_from_spawn === true,
		// `session-standby` fires only on a transition, so a reload while a tab is parked would
		// otherwise show it as running (no pause mark, a counting age) until it next woke.
		// The snapshot is complete: absence retracts.
		standby: session.standby === true,
		parentSession: session.parent_session ?? null,
		placementPath: null,
		...(session.tuic_session ? { tuicSession: session.tuic_session } : {}),
		...(session.state?.agent_type !== undefined ? { agentType: parseAgentType(session.state.agent_type) } : {}),
		// The Context bar mounts once intent or prompt is known. Waiting for the
		// lifecycle sync shows it after the terminal has measured, and the
		// transient taller PTY height duplicates the agent's rows in history.
		// The snapshot is complete, as in useAgentPolling: absence retracts.
		agentIntent: session.state?.agent_intent ?? null,
		lastPrompt: session.state?.last_prompt ?? null,
		ptyDescription: session.pty_description ?? null,
		...(session.alias ? { alias: session.alias } : {}),
		agentState: session.state?.agent_state ?? null,
		sessionActivity: toSessionActivity(session.state?.activity),
		awaitingInput: session.state?.awaiting_input === true ? "question" : null,
		awaitingInputConfident: session.state?.question_confident === true,
		backgroundWork: session.state?.background_work ?? false,
		lastActivityAt: session.state?.last_activity_ms ?? null,
		declaredBackgroundWork: session.state?.declared_background_work ?? false,
	});
	if (session.is_remote) remoteSessionTabs.set(session.session_id, id);

	assignSessionToRepoBranch(session.session_id, id, session.cwd, deps.registerRepo, deps.refreshAllBranchStats);
}

/** Bounded retry delays for a failed initial `listActiveSessions` call (B.7). */
const SESSION_LIST_RETRY_DELAYS_MS = [1_000, 3_000, 9_000];

export async function initApp(deps: AppInitDeps) {
	const settingsGeneration = ++settingsSyncGeneration;
	stopSettingsSync();
	window.removeEventListener("beforeunload", stopSettingsSync);
	window.addEventListener("beforeunload", stopSettingsSync, { once: true });
	function ownSettingsSync(start: () => () => void): void {
		if (settingsGeneration === settingsSyncGeneration) settingsSyncStops.add(start());
	}
	listenForWorkItemMcpRequests();
	const navigation = performance.getEntriesByType("navigation")[0] as PerformanceNavigationTiming | undefined;
	appLogger.info(
		"app",
		`WebView document navigation=${navigation?.type ?? "unknown"} documentStart=${performance.timeOrigin}`,
	);
	appLogger.info("app", `initApp called — existing terminals: [${terminalsStore.getIds().join(", ")}]`);
	appLogger.debug("app", "SolidJS App mounted");
	const preInitTerminalIds = terminalsStore.getIds();

	const platform = deps.applyPlatformClass();
	appLogger.debug("app", `Platform detected: ${platform}`);

	await listen<CloseRequest>("close-dialog", (event) => {
		if (isTauri()) closeDialogStore.present(event.payload);
	});

	if (isTauri()) {
		await listen<{ request_id: string }>("snapshot-now", (event) => {
			void persistBackgroundSnapshot(
				event.payload.request_id,
				async () => {
					repositoriesStore.snapshotTerminals(collectTerminalSnapshots());
					mdTabsStore.saveForReload();
					saveNonTerminalTabsForReload();
					await Promise.all([repositoriesStore.flushSave(), paneLayoutStore.saveForBackground()]);
				},
				(requestId) => invoke("ack_background_snapshot", { requestId }),
			);
		});
	}

	// Periodic terminal snapshot — ensures savedTerminals is always fresh
	// so app restart recovers terminals even if beforeunload fails.
	const SNAPSHOT_INTERVAL_MS = 30_000;
	const stopVisibilityTracking = installWindowVisibilityTracking();
	const snapshotTimer = setInterval(() => {
		const snapshots = collectTerminalSnapshots();
		if (snapshots.size > 0) {
			repositoriesStore.snapshotTerminals(snapshots);
		}
		reassertActiveSessionVisible();
	}, SNAPSHOT_INTERVAL_MS);

	// Snapshot terminal metadata, flush pending saves, and close PTY sessions on app exit
	window.addEventListener("beforeunload", () => {
		clearInterval(snapshotTimer);
		stopVisibilityTracking();
		// Every debounced persist has to land here: the timer dies with the
		// WebView, so a preference toggled inside its window is simply lost.
		activityStore.flushSave();
		uiStore.flushSave();
		paneLayoutStore.flushSave();
		mdTabsStore.saveForReload();
		saveNonTerminalTabsForReload();

		// Snapshot terminal metadata per repo/branch before closing.
		//
		// This handler used to also close every PTY session this browser
		// client created (`for (const sid of ...) deps.pty.close(sid)`).
		// Removed (B.4): `beforeunload` fires on a plain page refresh (F5)
		// exactly like a real tab close, and `deps.pty.close` is a REAL kill
		// of the shared backend PTY process — there is no such thing as a
		// client-local "detach." A browser-created session is byte-identical
		// to a desktop-created one once it exists (`is_remote` is the only
		// structural difference), and persistent PTYs surviving a client
		// disconnect is the explicit point of the remote/PWA feature. On
		// reload the client re-adopts live sessions via `listActiveSessions`
		// (see the init path below) rather than re-spawning, so nothing
		// leaks by leaving this out — and the deliberate "close this tab"
		// user action still kills the session on both transports via its own
		// explicit call to `deps.pty.close`.
		//
		// Rejected alternatives: closing only "empty/unused" sessions
		// (unknowable client-side — a fresh agent tab that hasn't printed
		// yet is exactly the one that must not be killed); an
		// `ephemeral: true` opt-in flag (new wire surface for a behavior
		// nobody asked for, needs backend liveness tracking that doesn't
		// exist); a user-facing setting (a footgun either default is wrong
		// for someone).
		const snapshots = collectTerminalSnapshots();
		if (snapshots.size > 0) {
			repositoriesStore.snapshotTerminals(snapshots);
		}
	});

	// Hydrate all stores from Rust backend
	try {
		await deps.stores.hydrate();
	} catch (err) {
		appLogger.error("app", "Store hydration failed", err);
		deps.setStatusInfo("Warning: store(s) failed to load");
	}

	const { mcpPopupStore } = await import("../stores/mcpPopup");
	for (const start of [
		startAutomationProfileNotices,
		() => mcpPopupStore.startRemoteSync(),
		() => promptLibraryStore.startRemoteSync(),
		() => repoSettingsStore.startRemoteSync(),
		() => remoteConnectionsStore.startRemoteSync(),
		() => tunnelsStore.startRemoteSync(),
		() => uiStore.startRemoteSync(),
		startAgentSettingsSync,
		() => settingsStore.startRemoteSync(),
		() => notificationsStore.startRemoteSync(),
		() => repoDefaultsStore.startRemoteSync(),
		() => keybindingsStore.startRemoteSync(),
	])
		ownSettingsSync(start);

	// Remote machines, at startup rather than when the Settings panel opens.
	// Hydration used to be owned by RemoteMachinesPanel, so until the user walked
	// into Settings the store was empty and nothing else could tell a live machine
	// from a dead one — including the repos registered on it, whose every
	// operation fails while the sidebar still shows them as ordinary.
	// `hydrate()` is idempotent, so the panel may still call it.
	ownSettingsSync(() => startRemoteRepositorySync(deps.refreshAllBranchStats));

	// Load themes from Rust backend, then apply immediately — the createEffect
	// in App.tsx fires synchronously before this async onMount completes.
	await loadThemes();
	applyAppTheme(settingsStore.state.theme);
	void listenForThemeChanges();

	// Load .tuic.json local configs for all repos (fire-and-forget, non-blocking)
	for (const repoPath of repositoriesStore.getPaths()) {
		repoSettingsStore.loadLocalConfig(repoPath).catch(() => {});
	}

	// Only the live event presents a toast, so a reconnect can never replay
	// historical notifications. Inbox history does not present toasts.
	await subscribeEvents(
		{
			"progress-recorded": (payload) => progressStore.presentLive(payload as ProgressRecordedPayload),
			"automation-run-changed": (payload) => presentAutomationNotice(payload),
		},
		{
			onResync: () => {
				const project = progressStore.requestedProject();
				if (progressStore.dialogVisible() && project) void progressStore.refreshProject(project);
			},
		},
	).catch((err) => appLogger.error("app", "Failed to register progress-recorded listener", err));
	if (isTauri()) {
		void listenForNativeNoticeClicks()
			.then((unlisten) => window.addEventListener("beforeunload", unlisten, { once: true }))
			.catch((err) => appLogger.error("app", "Failed to register native notification click listener", err));
	}

	// Recover log entries from Rust backend (survives webview reloads)
	appLogger.hydrateFromRust().catch(() => {});

	// Restore pane layout from disk (terminal tabs will be re-linked during terminal restore)
	await paneLayoutStore.loadFromDisk();
	ownSettingsSync(() => paneLayoutStore.startRemoteSync());

	// Remove splash screen now that stores are hydrated — prevents flash of empty
	// state (e.g. "Add Repository" button) before persisted repos have loaded.
	document.getElementById("splash")?.remove();

	// Repo watchers are started by the Rust setup closure (instant with raw notify).
	// No frontend invoke needed — avoids IPC contention during hydration.

	listen<{ repo_path: string; branch: string; __tuic_origin?: unknown }>("head-changed", (event) => {
		if (event.payload.__tuic_origin !== undefined) return;
		const { repo_path, branch } = event.payload;
		const repo = repositoriesStore.get(repo_path);
		if (!repo) return;

		// Only update if branch actually changed
		if (repo.activeWorkspaceId === branch) return;

		appLogger.info("app", `HeadWatcher: ${repo_path} branch changed to ${branch}`);

		const oldBranch = repo.activeWorkspaceId;
		const oldBranchState = oldBranch ? repo.workspaces[oldBranch] : null;

		const isMainCheckout =
			oldBranch &&
			oldBranchState &&
			(oldBranchState.worktreePath === null || oldBranchState.worktreePath === repo_path);

		if (isMainCheckout) {
			// Keyed by `branch` on purpose: HEAD moved, and a row created from a
			// branch has that branch as its id — this is the identity migration's
			// minting rule, the same one `workspace_id_of_worktree` applies in Rust.
			// The lookups below therefore ask "is a row already keyed by this
			// branch", which is exactly the question a rename has to answer.
			// Main checkout (not a worktree): rename the single branch entry so
			// terminals, savedTerminals, hadTerminals etc. carry over seamlessly.
			if (!repo.workspaces[branch]) {
				// Happy path: new branch doesn't exist yet — simple rename.
				repositoriesStore.renameBranch(repo_path, oldBranch, branch);
			} else {
				// Race: refreshAllBranchStats already created the new branch entry.
				// Merge terminal state from old → new, then remove the old entry.
				repositoriesStore.mergeWorkspaceState(repo_path, oldBranch, branch);
				repositoriesStore.removeWorkspace(repo_path, oldBranch);
				repositoriesStore.setActiveWorkspace(repo_path, branch);
			}
		} else {
			// Worktree branch — just ensure target exists and activate it.
			if (!repo.workspaces[branch]) {
				repositoriesStore.setWorkspace(repo_path, branch, { branchName: branch });
			}
			repositoriesStore.setActiveWorkspace(repo_path, branch);
		}

		// Invalidate caches for this repo so next poll fetches fresh data
		invoke("clear_repo_caches", { path: repo_path }).catch((err) =>
			appLogger.debug("app", "Failed to clear repo caches", err),
		);
		// New branch may have a different PR — refresh GitHub status
		githubStore.pollRepo(repo_path);
	}).catch((err) => appLogger.error("app", "Failed to register head-changed listener", err));

	// Listen for .git/ directory changes (index, refs, etc.) to refresh panels.
	// Debounce + in-flight tracking are keyed PER REPO: a `repo-changed` event
	// names the single repo that changed, so we refresh only that repo instead
	// of re-scanning every open repo in unison (which slowed the whole system
	// as the repo count grew). Per-repo keying also means each repo's fresh
	// stats land as soon as that repo finishes — results arrive incrementally,
	// not gated on the slowest repo in a batch.
	const branchStatsTimers = new Map<string, ReturnType<typeof setTimeout>>();
	// Track the in-flight refresh per repo so we can extend that repo's debounce
	// window when another change for it arrives mid-run. FSEvents often fires a
	// burst (worktree delete hits both .git/worktrees/ and the removed dir), and
	// back-to-back refreshes would double-close terminals and thrash store
	// subscriptions. Extended debounce + the refreshGeneration guard collapse the
	// burst into a single run per repo without forcing a UI reset.
	const activeRefreshes = new Map<string, Promise<void>>();
	// Coalesce revision bumps to at most one per repo per animation frame. A real
	// change can still arrive as a same-frame burst (index + refs, or several
	// repos), and each synchronous bump fires the full ~20-effect SolidJS flush.
	// The coalescer collapses the burst WITHOUT losing bumps (each repo is flushed
	// next frame), so panels re-fetch exactly once. (Backend already skips emits
	// when git-state is unchanged; this is defense-in-depth for residual bursts.)
	const revisionCoalescer = createRevisionCoalescer((repoPath, isGitState) =>
		isGitState ? repositoriesStore.bumpGitRevision(repoPath) : repositoriesStore.bumpRevision(repoPath),
	);
	listen<{ repo_path: string; kind: RepoChangeKind; __tuic_origin?: unknown }>("repo-changed", (event) => {
		if (event.payload.__tuic_origin !== undefined) return;
		const { repo_path, kind } = event.payload;
		// No cache invalidation here: every backend producer of this event calls
		// `invalidate_repo_caches` before sending it, and `clear_repo_caches` does
		// nothing more — the round trip only ever re-cleared empty caches.
		// Reload .tuic.json (may have changed)
		repoSettingsStore.loadLocalConfig(repo_path).catch(() => {});
		// Signal panels to re-fetch on every logical change, coalesced per frame.
		// (Not folded into the branchStatsTimer below — that setTimeout is cleared
		// on each event, which would drop bumps and leave panels stale, story 1277-31a0.)
		// The kind decides how far the bump reaches: a working-tree change moves
		// only the general revision, so panels reading committed history sit still.
		revisionCoalescer.bump(repo_path, kind === "git-state");
		// Discover external worktree changes for THIS repo only. Use 500ms when
		// idle, 1000ms when this repo's refresh is already running so the next
		// scoped run doesn't race it. Only the branch-stats refresh is debounced;
		// the revision bump above is not. At most one refresh runs per repo, so
		// concurrency is bounded by the number of repos changing in the window —
		// the common single-repo case does one refresh, not N.
		const delay = activeRefreshes.has(repo_path) ? 1000 : 500;
		const existingTimer = branchStatsTimers.get(repo_path);
		if (existingTimer) clearTimeout(existingTimer);
		branchStatsTimers.set(
			repo_path,
			setTimeout(() => {
				branchStatsTimers.delete(repo_path);
				const result = deps.refreshAllBranchStats(repo_path);
				if (result && typeof (result as Promise<void>).then === "function") {
					const inflight = (result as Promise<void>).finally(() => {
						// Only clear if this is still the tracked run (a newer one may have replaced it).
						if (activeRefreshes.get(repo_path) === inflight) activeRefreshes.delete(repo_path);
					});
					activeRefreshes.set(repo_path, inflight);
				}
			}, delay),
		);
	}).catch((err) => appLogger.error("app", "Failed to register repo-changed listener", err));

	// Background copy of ignored/untracked/explicit-listed files into a freshly
	// created worktree (see `worktree_sync.rs` / `worktree::run_worktree_file_sync`).
	// Only fires when the repo actually has something configured to copy.
	listen<{ repoPath: string; branch: string }>("worktree-sync-started", (event) => {
		const { repoPath, branch } = event.payload;
		toastsStore.add(
			t("worktreeSync.started.title", "Syncing files into {branch}…", { branch }),
			"",
			"info",
			false,
			undefined,
			undefined,
			repoPath,
		);
	}).catch((err) => appLogger.error("app", "Failed to register worktree-sync-started listener", err));

	listen<{ repoPath: string; branch: string; copied: number; total: number; errors: string[] }>(
		"worktree-sync-completed",
		(event) => {
			const { repoPath, branch, copied, total, errors } = event.payload;
			const message =
				errors.length > 0
					? t("worktreeSync.completed.withSkips", "Synced {copied} of {total} files ({skipped} skipped)", {
							copied: String(copied),
							total: String(total),
							skipped: String(errors.length),
						})
					: t("worktreeSync.completed.clean", "Synced {copied} file(s)", { copied: String(copied) });
			toastsStore.add(
				t("worktreeSync.completed.title", "Finished syncing {branch}", { branch }),
				message,
				"info",
				false,
				undefined,
				undefined,
				repoPath,
			);
		},
	).catch((err) => appLogger.error("app", "Failed to register worktree-sync-completed listener", err));

	// The CoW warm of git-ignored build directories (`worktree::warm_with_events`)
	// is the FIRST step of the same background chain. It drives the sidebar row's
	// "Warming…" badge (RepoSection.tsx) rather than a toast: it can run for tens
	// of seconds, so a live per-row indicator says more than a one-shot
	// notification. Silent when warming is disabled or nothing is copied.
	//
	// Rows are matched by checkout path, never by branch (a branch can back two
	// workspaces), and only an EXISTING row is updated: `setWorkspace` would
	// otherwise fabricate one if a warm event outran `worktree-created`, whose
	// handler is the one that builds the row with real data.
	const updateWarmState = (repoPath: string, worktreePath: string, warmState: WorkspaceState["warmState"]) => {
		// From now on the events own this row's badge, not the (cached) worktree list.
		noteWarmEvent(worktreePath);
		const workspaces = repositoriesStore.get(repoPath)?.workspaces;
		if (!workspaces) return;
		const row = Object.values(workspaces).find((w) => w.worktreePath != null && sameDir(w.worktreePath, worktreePath));
		if (!row) return;
		repositoriesStore.setWorkspace(repoPath, row.workspaceId, { warmState });
	};

	listen<{ repoPath: string; branch: string; worktreePath: string; total: number }>(
		"worktree-warm-started",
		(event) => {
			const { repoPath, worktreePath, total } = event.payload;
			updateWarmState(repoPath, worktreePath, { status: "warming", copied: 0, total });
		},
	).catch((err) => appLogger.error("app", "Failed to register worktree-warm-started listener", err));

	listen<{
		repoPath: string;
		branch: string;
		worktreePath: string;
		copied: number;
		total: number;
		current: string | null;
	}>("worktree-warm-progress", (event) => {
		const { repoPath, worktreePath, copied, total, current } = event.payload;
		updateWarmState(repoPath, worktreePath, { status: "warming", copied, total, current: current ?? undefined });
	}).catch((err) => appLogger.error("app", "Failed to register worktree-warm-progress listener", err));

	listen<{ repoPath: string; branch: string; worktreePath: string; warmed: number; warnings: string[] }>(
		"worktree-warm-completed",
		(event) => {
			const { repoPath, worktreePath, warnings } = event.payload;
			if (warnings.length > 0) appLogger.warn("git", "Worktree warm finished with warnings", event.payload);
			updateWarmState(repoPath, worktreePath, null);
		},
	).catch((err) => appLogger.error("app", "Failed to register worktree-warm-completed listener", err));

	// The setup script (if configured) runs after the sync above, in the same
	// background chain (see `worktree::spawn_worktree_setup_chain`) — its
	// outcome arrives here instead of a synchronous response from worktree
	// creation. The backend sends this once per chain whatever its end
	// (`outcome`: completed / not_configured / stopped).
	listen<{
		repoPath: string;
		branch: string;
		worktreePath: string;
		outcome?: "completed" | "not_configured" | "stopped";
		exitCode: number | null;
		error: string | null;
	}>("worktree-setup-script-completed", (event) => {
		deps.handleWorktreeSetupScriptCompleted(event.payload);
	}).catch((err) => appLogger.error("app", "Failed to register worktree-setup-script-completed listener", err));

	// Listen for MCP toast notifications from the Rust backend
	// The native navigation guard cannot tell a real iframe click from a script.
	// Give users a visible fallback while keeping the actual browser open behind
	// the tab menu's explicit action. Browser mode has no Tauri navigation guard.
	if (isTauri()) {
		void listen<string>("navigation-blocked", () => {
			toastsStore.add(
				"External link blocked",
				"This embedded page cannot open external links here. Use Open in Browser from its tab menu.",
				"warn",
				false,
				undefined,
				10000,
				undefined,
				undefined,
				false,
			);
		}).catch((err) => appLogger.error("app", "Failed to register navigation guard listener", err));
	}

	replaceMcpToastListener((event) => {
		const {
			title,
			message,
			level,
			sound,
			urgency,
			origin_repo_path,
			origin_session_id,
			__tuic_origin: origin,
		} = event.payload;
		if (origin && (typeof title !== "string" || (message !== null && typeof message !== "string"))) {
			appLogger.debug("app", "Discarding malformed mirrored MCP toast");
			return;
		}
		const safeLevel = level === "warn" || level === "error" ? level : "info";
		// Backend notifications stay in the bell. Urgent notices always add a card;
		// automatic cards surface normal notices only on their active origin terminal.
		// Only a registered repo may scope a bell item.
		// MCP callers bind with TUIC_SESSION; PTY events use the live session id.
		const originatingTerminal = () =>
			Object.values(terminalsStore.state.terminals).find(
				(terminal) =>
					origin_session_id &&
					terminal.sessionId &&
					(terminal.sessionId === origin_session_id || terminal.tuicSession === origin_session_id) &&
					(!origin || getSessionConnection(terminal.sessionId) === origin.connection),
			);
		const terminalId = originatingTerminal()?.id;
		const repoPath = origin
			? ((terminalId ? repositoriesStore.getRepoPathForTerminal(terminalId) : undefined) ?? undefined)
			: (resolveRepoForCwd(origin_repo_path) ?? undefined);
		const visibleTitle = origin ? `[${origin.name ?? origin.connection}] ${title}` : title;
		const visibleMessage = message ?? "";
		const action = origin_session_id
			? {
					label: "Open terminal",
					available: () => originatingTerminal() !== undefined,
					onClick: () => {
						const terminal = originatingTerminal();
						if (terminal) navigateToTerminal(terminal.id);
					},
				}
			: undefined;
		const noticeId = toastsStore.addToBell(
			visibleTitle,
			visibleMessage,
			safeLevel,
			repoPath,
			action,
			origin_session_id,
			origin?.connection,
		);
		const viewingOrigin = terminalId !== undefined && terminalId === terminalsStore.state.activeId;
		const automaticCard = notificationsStore.state.autoToastCards && viewingOrigin;
		if (noticeId !== -1 && (urgency === "urgent" || automaticCard))
			toastsStore.add(
				visibleTitle,
				visibleMessage,
				safeLevel,
				false,
				action,
				undefined,
				repoPath,
				origin_session_id,
				false,
			);
		if (noticeId !== -1 && isNotificationSound(sound))
			void notificationsStore.play(sound, { originSessionId: origin_session_id });
	});

	const savedTabs = repositoriesStore
		.getPaths()
		.flatMap((repoPath) =>
			Object.entries(repositoriesStore.get(repoPath)?.workspaces ?? {}).flatMap(([workspaceId, branch]) =>
				savedTerminalsFor(branch).map((tab) => ({ repoPath, workspaceId, tab })),
			),
		);
	terminalsStore.reserveSnapshotIds(savedTabs.map(({ tab }) => tab.frontendId));
	const savedBySession = new Map(
		savedTabs.filter(({ tab }) => tab.sessionId).map((entry) => [entry.tab.sessionId, entry.tab]),
	);
	const savedByTuic = new Map(
		savedTabs.filter(({ tab }) => tab.tuicSession).map((entry) => [entry.tab.tuicSession, entry.tab]),
	);
	// A watched Claude Code session's transcript changed — flag its open
	// Session Diff Review tab (if any, and if it's not the active tab) as
	// having unseen content. See `diffTabsStore.markSessionReviewUnseen`.
	listen<{ repo_path: string; session_id: string }>("session-review-changed", (event) => {
		const { repo_path, session_id } = event.payload;
		diffTabsStore.markSessionReviewUnseen(repo_path, session_id);
	}).catch((err) => appLogger.error("app", "Failed to register session-review-changed listener", err));

	// The live watcher observed the first edit of a Claude Code session since
	// it started being watched — offer (or automatically open) Session Diff
	// Review for it, per the `sessionDiffAutoOpen` setting ("off"|"ask"|"auto").
	listen<{ tuic_session_id: string | null; claude_session_id: string; repo_path: string }>(
		"agent-edit-observed",
		(event) => {
			const { tuic_session_id, claude_session_id, repo_path } = event.payload;
			const mode = settingsStore.state.sessionDiffAutoOpen;
			if (mode === "off") return;
			const alreadyOpen = diffTabsStore
				.getForRepo(repo_path)
				.some((tab) => tab.scope === SESSION_SCOPE && tab.sessionId === claude_session_id);
			if (alreadyOpen) return;
			if (mode === "auto") {
				diffTabsStore.addSessionReview(repo_path, claude_session_id, false);
				return;
			}
			// "ask": the user opted into being ASKED, so — unlike other backend
			// notices, which stay bell-only (see the MCP toast listener above) — this
			// one is also a transient toast (user decision, dropped-items #41). It
			// still honours #1397's constraints: transient cards are anchored above
			// the terminal input (never over it) and bursts collapse into at most two
			// cards. The bell item is always added (not left to the "Keep toasts in
			// the bell" setting), so the offer outlives the toast.
			const title = "Session made changes";
			const message = "A Claude Code session edited files in this repo.";
			const action = {
				label: "Open Session Diff",
				onClick: () => diffTabsStore.addSessionReview(repo_path, claude_session_id),
			};
			const sessionId = tuic_session_id ?? undefined;
			toastsStore.addToBell(title, message, "info", repo_path, action, sessionId);
			toastsStore.add(title, message, "info", false, action, undefined, repo_path, sessionId, false);
		},
	).catch((err) => appLogger.error("app", "Failed to register agent-edit-observed listener", err));

	// Listen for sessions created/closed by remote clients (browser UI or other Tauri windows)
	listen<SessionCreatedPayload>("session-created", (event) => {
		const { session_id, tuic_session, cwd, agent_type, display_name, parent_session, is_remote } = event.payload;
		const parsedAgentType = parseAgentType(agent_type);
		// Default to true when the backend omits the field (older backend/test
		// payload) — matches this listener's historical hardcoded behavior.
		const externallyCreated = is_remote ?? true;
		// A mirrored event describes a session on ANOTHER machine. It is stamped
		// `__tuic_origin` by `remote_mirror.rs`; building a tab for it attaches the
		// local transport to a PTY this machine does not run. The mirrored session
		// is already visible as a session-list row carrying its connection id.
		// (The desktop window never hears this name from a mirror at all; the SSE
		// transport carries the whole stream, so the guard lives here too.)
		if (event.payload.__tuic_origin !== undefined) return;
		// Skip if this session was created by this client itself (either
		// transport — see `locallyCreatedSessions`'s doc comment) or is
		// already tracked.
		if (locallyCreatedSessions.has(session_id)) return;
		const existing = terminalsStore.getIds().find((id) => terminalsStore.get(id)?.sessionId === session_id);
		if (existing) return;
		const suspended = terminalsStore.getIds().find((id) => {
			const tab = terminalsStore.get(id);
			return tab?.suspended && !!tuic_session && tab.tuicSession === tuic_session;
		});
		if (suspended) {
			terminalsStore.setSessionId(suspended, session_id);
			terminalsStore.update(suspended, { suspended: false });
			return;
		}

		appLogger.info("app", `Remote session created: ${session_id}`);
		// `activeId` is null whenever the user is looking at a non-terminal tab, not
		// only when no terminal exists: terminals.ts registers a pane deactivator that
		// clears it. Read the count instead, before the add — reading `activeId` below
		// would pull the user off the panel they opened and onto a worker tab.
		const hadNoTerminals = terminalsStore.getCount() === 0;
		const saved = savedBySession.get(session_id);
		const id = terminalsStore.add(
			{
				sessionId: session_id,
				tuicSession: tuic_session ?? null,
				fontSize: saved?.fontSize ?? deps.getDefaultFontSize(),
				name:
					display_name ||
					(externallyCreated && !parsedAgentType
						? `PTY: Session ${terminalsStore.getCount() + 1}`
						: `Session ${terminalsStore.getCount() + 1}`),
				// A spawn-assigned display name is pinned like a manual rename: neither
				// an intent title nor the agent's OSC title may replace it.
				nameIsCustom: Boolean(display_name),
				nameFromSpawn: Boolean(display_name),
				cwd: cwd ?? null,
				awaitingInput: null,
				isRemote: false,
				isExternallyCreated: externallyCreated,
				agentType: parsedAgentType,
				ptyDescription: null,
				parentSession: parent_session ?? null,
			},
			saved?.frontendId,
		);
		remoteSessionTabs.set(session_id, id);

		assignSessionToRepoBranch(session_id, id, cwd, deps.registerRepo, deps.refreshAllBranchStats);

		// Dock agent-spawned tabs so swarm workers show up in the tab strip.
		// Only for agent_type (MCP agent spawn), not for manually created
		// sessions. The tab is docked but never selected: an MCP spawn must
		// not take over the pane the user is working in.
		if (agent_type) {
			toastsStore.addToBell(
				"Agent started",
				display_name || agent_type,
				"info",
				resolveRepoForCwd(cwd ?? "") ?? undefined,
				{
					label: "Open terminal",
					onClick: () => navigateToTerminal(id),
				},
				session_id,
			);
			// In split mode, ensure there is an active group so assignTabToActiveGroup
			// doesn't silently no-op and leave the tab invisible.
			if (paneLayoutStore.isSplit() && !paneLayoutStore.state.activeGroupId) {
				const leafIds = paneLayoutStore.getAllGroupIds();
				if (leafIds.length > 0) {
					paneLayoutStore.setActiveGroup(leafIds[0]);
				}
			}
			assignTabToActiveGroup(id, "terminal", false, { agent: true });
			// Only steal focus when the app had no terminals at all.
			if (hadNoTerminals) {
				terminalsStore.setActive(id);
			}
		}
	}).catch((err) => appLogger.error("app", "Failed to register session-created listener", err));

	listen<{ session_id: string; description?: string | null }>("pty-description-changed", (event) => {
		const termId = terminalsStore.getTerminalForSession(event.payload.session_id);
		if (termId) terminalsStore.setPtyDescription(termId, event.payload.description ?? null);
	}).catch((err) => appLogger.error("app", "Failed to register pty-description listener", err));

	// A backend rename (MCP, tmux, OSC title) or another window's rename is
	// applied here without an IPC echo; `set_session_name` emits only on a real
	// change, so even an echo could not loop.
	listen<{ session_id: string; name: string | null; is_custom: boolean }>("session-renamed", (event) => {
		// Never echoed back to the backend — a `session-renamed` payload IS the
		// backend's authoritative state. Carries backend renames (MCP, tmux, OSC
		// titles) AND renames made in another window/client; `name: null` is a
		// cleared name. See `applyBackendRename`'s doc comment.
		const { session_id, name, is_custom } = event.payload;
		terminalsStore.applyBackendRename(session_id, name, is_custom);
	}).catch((err) => appLogger.error("app", "Failed to register session-renamed listener", err));

	listen<{ record: SuspendedSession; __tuic_origin?: unknown }>("session-suspended", (event) => {
		if (event.payload.__tuic_origin !== undefined) return;
		const record = event.payload.record;
		const id = adoptSuspendedSession(record, deps.getDefaultFontSize());
		assignSessionToRepoBranch(record.session_id, id, record.cwd, deps.registerRepo, deps.refreshAllBranchStats);
	}).catch((err) => appLogger.error("app", "Failed to register session-suspended listener", err));

	listen<{ session_id: string; alias: string; __tuic_origin?: unknown }>("term-alias-assigned", (event) => {
		// A mirrored alias names a session on another machine: no tab here ever
		// binds it, so retaining it would only grow the pending-alias map.
		if (event.payload.__tuic_origin !== undefined) return;
		const { session_id, alias } = event.payload;
		// applyAlias is race-safe: it retains the alias if this event beats
		// setSessionId's binding of session_id to a terminal, and applies it
		// the instant that binding is made — see terminals.ts.
		terminalsStore.applyAlias(session_id, alias);
	}).catch((err) => appLogger.error("app", "Failed to register term-alias-assigned listener", err));

	// The tmux compatibility shim's `set-option ... window-style|
	// pane-border-style|pane-active-border-style` (Claude Code's per-teammate
	// `--agent-color`) resolves to this — see `mcp_http::tmux_routes`. Never
	// echoed back, for the same reason `session-renamed` above isn't — see
	// `applyBackendAccentColor`'s doc comment.
	listen<{ session_id: string; color?: string | null }>("session-accent-color-changed", (event) => {
		const { session_id, color } = event.payload;
		terminalsStore.applyBackendAccentColor(session_id, color ?? null);
	}).catch((err) => appLogger.error("app", "Failed to register session-accent-color-changed listener", err));

	// The tmux compatibility shim's `select-layout tiled`/`main-vertical`
	// resolves to this — arrange the swarm window's teammate sessions into
	// an actual split view. Sidebar tab list is unaffected: each teammate
	// remains its own independent tab, this only changes what's visible in
	// the terminal area's current split arrangement.
	listen<{ session_ids: string[]; layout: string }>("tmux-window-layout-requested", (event) => {
		const { session_ids, layout } = event.payload;
		// The backend's payload carries raw PTY session ids, but
		// arrangeSessionsAsLayout operates on terminal TAB ids — translate
		// first, same as every other session-keyed listener above. Skipping
		// this made the call a permanent no-op: none of the raw session ids
		// ever matched a real tab, so arrangeSessionsAsLayout's "don't
		// clobber a split it doesn't own" guard always treated the app's own
		// default group as unrelated and bailed out silently.
		const termIds = session_ids
			.map((sessionId) => terminalsStore.getTerminalForSession(sessionId))
			.filter((id): id is string => id !== null);
		if (termIds.length === 0) return;
		arrangeSwarmLayout(termIds, layout);
	}).catch((err) => appLogger.error("app", "Failed to register tmux-window-layout-requested listener", err));

	// A hardware controller (StreamDock macropad, etc.) asking the UI to
	// focus a session's tab — see `AppEvent::SessionFocusRequested`'s doc
	// comment (state.rs). `navigateToTerminal` is the one full focus path
	// (repo/workspace context, pane group, keyboard focus), the same one a
	// notification click uses.
	listen<{ session_id: string }>("session-focus-requested", (event) => {
		const termId = terminalsStore.getTerminalForSession(event.payload.session_id);
		if (termId) navigateToTerminal(termId);
	}).catch((err) => appLogger.error("app", "Failed to register session-focus-requested listener", err));

	listen<{ session_id: string; standby: boolean }>("session-standby", (event) => {
		const { session_id, standby } = event.payload;
		const termId = terminalsStore.getTerminalForSession(session_id);
		if (termId) terminalsStore.update(termId, { standby });
	}).catch((err) => appLogger.error("app", "Failed to register session-standby listener", err));

	// Live tab-bar "recording" badge — pushed regardless of whether the
	// diagnostics-capture tap was toggled via this window, another window,
	// or a raw curl POST to /diagnostics/capture from outside the app.
	listen<{ enabled: boolean; session_filter?: string | null }>("pty-capture-changed", (event) => {
		ptyCaptureStore.applyStatus(event.payload);
	}).catch((err) => appLogger.error("app", "Failed to register pty-capture-changed listener", err));

	// Listen for UI tab open/update requests from MCP tools
	listen<{
		id: string;
		title: string;
		html: string;
		pinned: boolean;
		url?: string;
		focus?: boolean;
		origin_repo_path?: string;
		opener_tuic_session?: string;
	}>("ui-tab", (event) => {
		const { id, title, html, pinned, focus, origin_repo_path, opener_tuic_session } = event.payload;
		// The inline file:// reader reads UTF-8 text and fails on a binary image.
		// Route a file:// image through the tuic://open image branch instead.
		const rawUrl = event.payload.url;
		const url =
			rawUrl?.startsWith("file://") && isImageFile(rawUrl) ? `tuic://open/${rawUrl.slice("file://".length)}` : rawUrl;

		// Intercept tuic:// protocol URLs — handle as commands, not iframe src
		if (url?.startsWith("tuic://")) {
			try {
				const parsed = new URL(url);
				const cmd = parsed.hostname; // "open", "edit", "terminal"
				const filePath = parseTuicFilePath(parsed.pathname);
				if (!filePath && cmd !== "terminal") return;

				const activeRepoPath = repositoriesStore.state.activeRepoPath;
				const callerRepoPath = resolveRepoForCwd(origin_repo_path);
				const fallbackRepoPath = callerRepoPath ?? activeRepoPath;
				// The calling session's repo wins: a file owned by another registered
				// repo is opened by absolute path under the caller's repo, like a file
				// outside every repo. Without a caller, the file's owner decides.
				let repoPath: string | null = null;
				let relPath = filePath;
				if (isAbsolutePath(filePath)) {
					const owner = resolveRepoPathFor(filePath);
					repoPath = owner && (!callerRepoPath || owner === callerRepoPath) ? owner : null;
					if (repoPath) relPath = pathStripPrefix(filePath, repoPath)!;
				} else {
					repoPath = fallbackRepoPath ?? null;
				}

				// A focused native file tab must be visible in the tab bar. File tabs
				// are repo-scoped, so opening a file owned by another registered repo
				// without switching context creates a ghost: its content is active but
				// its tab is filtered out by the current repo. Keep background opens in
				// their repo, but move focused opens to their owning repo first.
				const tabRepoPath = repoPath ?? (isAbsolutePath(filePath) ? fallbackRepoPath : null);
				if (focus !== false && tabRepoPath && tabRepoPath !== activeRepoPath) {
					terminalsStore.noteModelNavigation();
					repositoriesStore.setActive(tabRepoPath);
				}

				// A background open must also stay in the background. Activating it
				// produces the same ghost from the other direction: the repo was
				// deliberately not switched, so an active tab in another repo has its
				// own tab button filtered out of the bar.
				const background = focus === false;

				if (cmd === "open" && isImageFile(filePath)) {
					// The preview tab serves images through the asset protocol, in or out
					// of a repo. The editor cannot read them as UTF-8.
					editorTabsStore.closeMcpFile(id);
					mdTabsStore.closeMcpFile(id);
					mdTabsStore.closeUiTab(id);
					if (repoPath) mdTabsStore.addMcpHtmlPreview(id, repoPath, relPath, pinned, background);
					else mdTabsStore.addMcpHtmlPreview(id, fallbackRepoPath ?? "", filePath, pinned, background);
				} else if (cmd === "open" && repoPath) {
					editorTabsStore.closeMcpFile(id);
					mdTabsStore.closeUiTab(id);
					mdTabsStore.addMcpFile(id, repoPath, relPath, pinned, background, opener_tuic_session);
				} else if (cmd === "open" && isAbsolutePath(filePath)) {
					if (classifyFile(filePath) === "markdown") {
						editorTabsStore.closeMcpFile(id);
						mdTabsStore.closeUiTab(id);
						mdTabsStore.addMcpFile(id, fallbackRepoPath ?? "", filePath, pinned, background, opener_tuic_session);
					} else {
						mdTabsStore.closeMcpFile(id);
						mdTabsStore.closeUiTab(id);
						editorTabsStore.addMcpFile(id, fallbackRepoPath ?? "", filePath, undefined, pinned, {
							externalEditable: false,
							background,
						});
					}
				} else if (cmd === "edit") {
					const line = parseInt(parsed.searchParams.get("line") || "0", 10);
					const col = parseInt(parsed.searchParams.get("col") || "0", 10);
					if (repoPath) {
						mdTabsStore.closeMcpFile(id);
						mdTabsStore.closeUiTab(id);
						editorTabsStore.addMcpFile(id, repoPath, relPath, line || undefined, pinned, {
							externalEditable: false,
							initialCol: col || undefined,
							background,
						});
					} else if (isAbsolutePath(filePath)) {
						mdTabsStore.closeMcpFile(id);
						mdTabsStore.closeUiTab(id);
						editorTabsStore.addMcpFile(id, fallbackRepoPath ?? "", filePath, line || undefined, pinned, {
							externalEditable: true,
							initialCol: col || undefined,
							background,
						});
					} else {
						appLogger.warn("app", `tuic://edit relative path without active repo: ${filePath}`);
					}
				} else {
					appLogger.warn("app", `tuic:// unhandled: cmd=${cmd} path=${filePath} repo=${repoPath}`);
				}
			} catch (err) {
				appLogger.warn("app", `tuic:// URL parse error: ${url}`, err);
			}
			return;
		}

		mdTabsStore.closeMcpFile(id);
		editorTabsStore.closeMcpFile(id);
		mdTabsStore.openUiTab(id, title, html, pinned, url, focus ?? false, origin_repo_path);
	}).catch((err) => appLogger.error("app", "Failed to register ui-tab listener", err));

	// An agent opened a Browser tab (`browser open`): show it in the background.
	listen<{ tabId: string; repoPath?: string; url: string }>("browser-tab-opened", (event) => {
		const { tabId, repoPath, url } = event.payload;
		const known = mdTabsStore.state.tabs
			? Object.values(mdTabsStore.state.tabs).some((tab) => tab.type === "browser" && tab.attachId === tabId)
			: false;
		if (!known) mdTabsStore.addBrowserBackground(url, repoPath, tabId);
	}).catch((err) => appLogger.error("app", "Failed to register browser-tab-opened listener", err));

	// Keep remoteSessionTabs consistent if the user closes a remote tab manually
	// before the backend session-closed event arrives.
	terminalsStore.onRemove((termId) => {
		const term = terminalsStore.get(termId);
		if (term?.suspended)
			void rpc("suspended_session_action", {
				repoPath: term.repoPath,
				cwd: term.cwd,
				request: { action: "forget", tuicSession: term.tuicSession },
			}).catch((error) => appLogger.warn("terminal", "Failed to remove suspended record", { error: String(error) }));
		for (const [sid, tid] of remoteSessionTabs) {
			if (tid === termId) remoteSessionTabs.delete(sid);
		}
	});

	listen<{ session_id: string; agent_type?: string; __tuic_origin?: { connection: string } }>(
		"session-closed",
		(event) => {
			const { session_id, agent_type, __tuic_origin: origin } = event.payload;
			if (origin !== undefined) {
				for (const id of terminalsStore.getIds()) {
					const tab = terminalsStore.get(id);
					if (
						tab?.isRemote &&
						tab.connectionId === origin?.connection &&
						tab.sessionId === session_id &&
						!isSuspendingOrSuspended(id)
					) {
						terminalsStore.remove(id);
					}
				}
				return;
			}
			// An alias retained for a session no tab ever bound (a desktop-created PTY
			// seen from a browser) is dead once the session is.
			terminalsStore.forgetPendingAlias(session_id);
			// Prefer the persistent remoteSessionTabs map: Terminal.tsx's pty-exit
			// handler resets a NON-remote tab's sessionId on exit (a remote tab's
			// sessionId is left alone for this listener, see below), so the store's
			// reverse map can already be gone by the time this fires for those.
			const termId = remoteSessionTabs.get(session_id) ?? terminalsStore.getTerminalForSession(session_id);
			if (!termId) return;

			remoteSessionTabs.delete(session_id);

			// Countdown + auto-remove, and all shellState/sessionId teardown below, is
			// only for an externally created tab (agent-created: backend `is_remote`) — this
			// listener is that tab's sole owner (Terminal.tsx's pty-exit handler
			// explicitly skips its own mutations for one, see that file). A UI-created
			// tab is owned entirely by Terminal.tsx instead — applying the rename here
			// would leave the name stuck forever because the ticker's isExternallyCreated guard
			// aborts on the first tick and the setTimeout's isExternallyCreated guard skips removal.
			const t0 = terminalsStore.get(termId);
			if (!t0) return;
			// A suspended tab ended its PTY on purpose and must stay, restorable.
			if (isSuspendingOrSuspended(termId)) return;
			if (!t0.isExternallyCreated) {
				// Owned by its mounted Terminal component — unless none is mounted. A
				// human-created tab seen from ANOTHER window/client is `isExternallyCreated: false`
				// too, and if it was never rendered there nobody would ever run its exit
				// teardown, leaving a dead tab open (Batch 47 review).
				if (!terminalsStore.isPtyExitWatched(termId)) closeUnwatchedLocalTab(termId, session_id);
				return;
			}

			// Read from the backend event's OWN agent_type (for the autoCloseMs timer
			// further down), not the store's current value — deliberately a different
			// signal from `hadAgent` below.
			const parsedAgentType = parseAgentType(agent_type);
			// Mirrors Terminal.tsx's own (non-remote) pty-exit teardown for an agent
			// tab — this listener is now the sole owner of that teardown for a remote
			// one (Terminal.tsx explicitly skips it), so the agentType/resume-banner
			// fields it used to clear locally must be cleared here instead, or a
			// remote agent tab's `agentType` would stay stuck forever once its
			// sessionId goes null and polling has nothing left to detect against.
			// Reads the STORE's current agentType (not parsedAgentType above) to
			// mirror Terminal.tsx's own hadAgent convention exactly.
			const hadAgent = t0?.agentType != null;
			terminalsStore.update(termId, {
				shellState: "exited",
				sessionId: null,
				...(hadAgent
					? {
							currentTask: null,
							agentType: null,
							agentSessionId: null,
							agentSessionIdIsAuthoritative: false,
							pendingResumeCommand: null,
							pendingResumeTitle: null,
							pendingResumeSource: null,
						}
					: {}),
			});
			// Mirrors Terminal.tsx's own non-remote branches, which clear this
			// unconditionally on any exit (agent or plain shell) — only the plugin
			// notification is agent-specific.
			terminalsStore.clearAwaitingInput(termId);
			if (hadAgent) {
				pluginRegistry.notifyStateChange({ type: "agent-stopped", sessionId: session_id, terminalId: termId });
			}

			// Agent-spawned sessions get a shorter grace period. Keyed off the PARSED
			// type, not the raw field's truthiness — an unrecognized agent name string
			// must not accidentally pick the short timer. Passed explicitly because the
			// store's own `agentType` may have just been cleared above (the `hadAgent`
			// branch) by the time this runs.
			scheduleRemoteAutoClose(termId, parsedAgentType);
		},
	).catch((err) => appLogger.error("app", "Failed to register session-closed listener", err));

	// Close HTML tabs whose creator session has exited
	listen<{ tab_ids: string[] }>("close-html-tabs", (event) => {
		for (const pluginId of event.payload.tab_ids) {
			mdTabsStore.closeUiTab(pluginId);
		}
	}).catch((err) => appLogger.error("app", "Failed to register close-html-tabs listener", err));

	listen<{ state: "hidden" | "unloaded" | "visible" }>("background-mode-changed", (event) => {
		appLogger.debug("app", `Desktop background state: ${event.payload.state}`);
	}).catch((error) => appLogger.error("app", "Failed to register background state listener", error));

	// Screenshot capture: MCP ui(action=screenshot) → capture iframe → respond
	listen<{ id: string; request_id: string }>("screenshot-request", async (event) => {
		const { id, request_id } = event.payload;
		try {
			const container = document.querySelector(`[data-plugin-id="${CSS.escape(id)}"]`);
			const iframe = container?.querySelector("iframe") as HTMLIFrameElement | null;
			if (!iframe) {
				await invoke("screenshot_response", { requestId: request_id, data: null });
				return;
			}
			const { captureIframeAsWebp } = await import("../utils/captureIframe");
			const base64 = await captureIframeAsWebp(iframe);
			await invoke("screenshot_response", { requestId: request_id, data: base64 });
		} catch (err) {
			appLogger.error("app", `Screenshot capture failed for panel '${id}'`, err);
			await invoke("screenshot_response", { requestId: request_id, data: null });
		}
	}).catch((err) => appLogger.error("app", "Failed to register screenshot-request listener", err));

	// Check for surviving PTY sessions (persists across Vite HMR reloads)
	const survivingSessionBaseline = new Map<string, { terminalId: string; shellStateRevision: number }>();
	for (const terminalId of terminalsStore.getIds()) {
		const terminal = terminalsStore.get(terminalId);
		const shellStateRevision = terminalsStore.getShellStateRevision(terminalId);
		if (terminal?.sessionId && shellStateRevision !== null) {
			survivingSessionBaseline.set(terminal.sessionId, { terminalId, shellStateRevision });
		}
	}
	// Tri-state: distinguish "call succeeded, authoritative list (possibly
	// empty)" from "call failed, unknown state" (B.7). Only the former may run
	// the removal loop below — on failure, `survivingSessions` staying `[]`
	// must NOT be read as "authoritatively zero sessions", or a network blip
	// or auth failure wipes every pre-init terminal for nothing.
	const savedFor = (session: ActiveSessionEntry) =>
		savedBySession.get(session.session_id) ?? savedByTuic.get(session.tuic_session);
	let survivingSessions: ActiveSessionEntry[] = [];
	let sessionListFetchFailed = false;
	try {
		survivingSessions = await deps.pty.listActiveSessions();
	} catch (err) {
		sessionListFetchFailed = true;
		appLogger.error("app", "Failed to list active sessions (server unreachable or auth failure)", err);
	}

	const adoptSurvivingSession = (session: ActiveSessionEntry) =>
		adoptSessionEntry(session, survivingSessionBaseline, savedFor, deps);
	if (!sessionListFetchFailed) {
		// Clear only terminal IDs that existed before initialization. A session-created
		// event may have added a valid remote tab while listActiveSessions was pending.
		for (const id of preInitTerminalIds) {
			terminalsStore.remove(id);
		}
		applySessionList(survivingSessions, survivingSessionBaseline, savedFor, deps);
	} else {
		// Leave every pre-init terminal untouched and skip the eager
		// adopt-and-place loop entirely — there is nothing authoritative to
		// adopt from yet. Still place any surviving terminal that already has
		// a sessionId: normalizeLoadedRepo already blanked branch.terminals on
		// hydrate, so without this it would be created but unreachable until
		// a retry succeeds (which, per B.6, now lands in the Global Workspace
		// rather than being silently dropped either way).
		for (const terminalId of preInitTerminalIds) {
			const terminal = terminalsStore.get(terminalId);
			if (terminal?.sessionId) {
				assignSessionToRepoBranch(
					terminal.sessionId,
					terminalId,
					terminal.cwd ?? null,
					deps.registerRepo,
					deps.refreshAllBranchStats,
				);
			}
		}

		// Bounded retry: on first success, run the EXACT same adopt-and-prune
		// logic the init path runs above, so a transient blip self-heals
		// without a manual reload. Not a fresh call to initApp — this project
		// stays within the current one, and later init steps (repo/branch
		// restore, polling) have already run by the time a delayed retry
		// lands, so this only recovers TAB EXISTENCE, not the cosmetic
		// active-terminal-in-branch selection those later steps performed.
		void (async () => {
			for (const delayMs of SESSION_LIST_RETRY_DELAYS_MS) {
				await new Promise((resolve) => setTimeout(resolve, delayMs));
				try {
					const retrySessions = await deps.pty.listActiveSessions();
					// Same unconditional removal the immediate-success path uses —
					// an authoritative list finally arrived, so every pre-init id
					// (including one the immediate-failure fallback above
					// provisionally re-placed) is superseded by what this fresh
					// list actually confirms.
					for (const id of preInitTerminalIds) {
						terminalsStore.remove(id);
					}
					applySessionList(retrySessions, survivingSessionBaseline, savedFor, deps);
					appLogger.info("app", `PTY reconnect recovered after a retry (${delayMs}ms)`);
					return;
				} catch (err) {
					appLogger.warn("app", `Retry of listActiveSessions failed (waited ${delayMs}ms)`, err);
				}
			}
			appLogger.error("app", "Failed to list active sessions after all retries — giving up");
			toastsStore.add("Couldn't reach the backend", "Some terminal tabs may be missing until you reload.", "error");
		})();
	}

	// A remote that connects after this point has live sessions nobody adopted:
	// the list above only holds remotes connected at boot. Adopt them when the
	// connection comes up, with the same rules. Its saved tabs are not recreated
	// (see createBranchSelectionCoordinator): the remote daemon cannot know an
	// identity this desktop saved, so a restored create would be refused.
	const connectedRemotes = new Set<string>();
	const remoteReads = new Map<string, symbol>();
	const refreshRemoteSessions = async (connectionId: string, seeded: boolean) => {
		if (!getRemoteBaseUrl(connectionId)) return;
		const read = Symbol();
		remoteReads.set(connectionId, read);
		try {
			const sessions = await deps.pty.listActiveSessions();
			if (remoteReads.get(connectionId) !== read || !getRemoteBaseUrl(connectionId)) return;
			const owned = sessions.filter((session) => session.connection_id === connectionId);
			for (const session of owned) {
				if (!terminalsStore.getTerminalForSession(session.session_id)) adoptSurvivingSession(session);
			}
			if (!seeded) return;
			const live = new Set(owned.map((session) => session.session_id));
			for (const id of terminalsStore.getIds()) {
				const tab = terminalsStore.get(id);
				if (
					tab?.isRemote &&
					tab.connectionId === connectionId &&
					tab.sessionId &&
					!live.has(tab.sessionId) &&
					!isSuspendingOrSuspended(id)
				) {
					terminalsStore.remove(id);
				}
			}
		} catch (err) {
			appLogger.warn("app", "Failed to adopt sessions of a connected remote", { connectionId, err });
		} finally {
			if (remoteReads.get(connectionId) === read) remoteReads.delete(connectionId);
		}
	};
	onRemoteConnectionChange((connectionId) => {
		if (!getRemoteBaseUrl(connectionId)) {
			connectedRemotes.delete(connectionId);
			remoteReads.delete(connectionId);
			return;
		}
		if (connectedRemotes.has(connectionId)) return;
		connectedRemotes.add(connectionId);
		if (!remoteReads.has(connectionId)) void refreshRemoteSessions(connectionId, false);
	});
	await listen<{ __tuic_origin?: { connection: string } }>("remote-session-list-changed", ({ payload }) => {
		const connectionId = payload.__tuic_origin?.connection;
		if (connectionId) void refreshRemoteSessions(connectionId, true);
	}).catch((err) => appLogger.error("app", "Failed to register remote session list listener", err));

	// A suspended tab has no live PTY to discover, even without live siblings.
	for (const { repoPath, workspaceId, tab } of savedTabs) {
		if (!tab.suspended) continue;
		const alreadyRestored = terminalsStore
			.getIds()
			.some(
				(id) => id === tab.frontendId || (tab.tuicSession && terminalsStore.get(id)?.tuicSession === tab.tuicSession),
			);
		if (!alreadyRestored) {
			const id = terminalsStore.add(
				{
					...tab,
					sessionId: null,
					suspended: true,
					awaitingInput: null,
				},
				tab.frontendId,
			);
			terminalsStore.setRepoPath(id, repoPath);
			repositoriesStore.addTerminalToWorkspace(repoPath, workspaceId, id);
		}
		// Consume this snapshot so a later lazy branch restore cannot duplicate it.
		const workspace = repositoriesStore.get(repoPath)?.workspaces[workspaceId];
		// Every client's key (B.5): `savedTerminalsFor` hands out the stored objects.
		const byClient = workspace?.savedTerminalsByClient;
		if (byClient) {
			repositoriesStore.setWorkspace(repoPath, workspaceId, {
				savedTerminalsByClient: Object.fromEntries(
					Object.entries(byClient).map(([client, entry]) => [
						client,
						{ ...entry, terminals: entry.terminals.filter((saved) => saved !== tab) },
					]),
				),
			});
		}
	}

	try {
		const records = await rpc<Record<string, SuspendedSession>>("suspended_session_action", {
			request: { action: "list" },
		});
		for (const record of Object.values(records ?? {})) {
			const id = adoptSuspendedSession(record, deps.getDefaultFontSize());
			assignSessionToRepoBranch(record.session_id, id, record.cwd, deps.registerRepo, deps.refreshAllBranchStats);
		}
	} catch (error) {
		appLogger.error("app", "Failed to restore suspended sessions", error);
	}

	// Ensure non-git repos have a shell branch (migration for repos persisted
	// before the shell-branch feature existed, or added via external paths).
	for (const repoPath of repositoriesStore.getPaths()) {
		const repo = repositoriesStore.get(repoPath);
		if (repo && repo.isGitRepo === false && Object.keys(repo.workspaces).length === 0) {
			const shellBranch = "shell";
			repositoriesStore.setWorkspace(repoPath, shellBranch, {
				worktreePath: repoPath,
				isMain: true,
				isShell: true,
			});
			repositoriesStore.setActiveWorkspace(repoPath, shellBranch);
		}
	}

	// Sessions were attached before the shell-branch migration above ran, so a
	// non-git repo had no branch to claim its own terminals and they were parked
	// elsewhere. Ask again now that every repo can answer.
	reconcileTerminalOwnership();

	// Self-heal: a remote tab can be sitting here already `shellState: "exited"`
	// with no countdown ever having run (an exit-detection path that doesn't
	// call `scheduleRemoteAutoClose`, or one whose countdown timer died with a
	// previous page reload/HMR before it finished) — see
	// `resumeStrandedAutoCloseTabs`'s own doc comment for why a fresh sweep is
	// the fix rather than trying to resume a persisted deadline.
	resumeStrandedAutoCloseTabs();

	// Refresh git stats for persisted repos
	deps.refreshAllBranchStats();

	// Start batch PR/CI polling for all repos
	deps.stores.startPolling();

	// Start per-repo auto-fetch timers
	deps.stores.startAutoFetch();

	// Start PR notification focus timer (auto-dismiss after 5 min focused)
	deps.stores.startPrNotificationTimer();

	// Load font preference from Rust config (single source of truth)
	deps.stores.loadFontFromConfig();

	// Load dictation config from disk
	void deps.stores.refreshDictationConfig().then(() => {
		ownSettingsSync(deps.stores.startDictationSettingsSync);
	});

	// Start tracking user activity (click/keydown) for PR display timeouts
	deps.stores.startUserActivityListening();

	try {
		// Restore active repo/branch from persisted state
		const repoPaths = repositoriesStore.getPaths();
		if (repoPaths.length > 0) {
			// Use persisted active repo, falling back to first
			const persistedActive = repositoriesStore.state.activeRepoPath;
			const firstPath = persistedActive && repoPaths.includes(persistedActive) ? persistedActive : repoPaths[0];
			const firstRepo = repositoriesStore.get(firstPath);
			repositoriesStore.setActive(firstPath);
			if (firstRepo?.activeWorkspaceId) {
				if (survivingSessions.length > 0) {
					const branch = firstRepo.workspaces[firstRepo.activeWorkspaceId];
					const validTerminals = branch?.terminals.filter((id) => terminalsStore.getIds().includes(id)) || [];
					if (validTerminals.length > 0) {
						const remembered = branch?.lastActiveTerminal;
						const target = remembered && validTerminals.includes(remembered) ? remembered : validTerminals[0];
						appLogger.info(
							"terminal",
							`initApp RESTORE activeTerminal=${target} (remembered=${remembered}, valid=${JSON.stringify(validTerminals)})`,
						);
						terminalsStore.setActive(target);
					} else {
						await deps.handleBranchSelect(firstPath, firstRepo.activeWorkspaceId);
					}
				} else {
					// Eagerly restore terminals when a pane layout was loaded from disk —
					// the layout references terminal IDs that must exist for panes to render.
					// Without this, the split layout shows empty boxes after a fresh start.
					await deps.handleBranchSelect(firstPath, firstRepo.activeWorkspaceId);
				}
			}
		}
	} finally {
		try {
			mdTabsStore.restoreAfterReload();
		} finally {
			restoreNonTerminalTabsAfterReload();
		}
	}

	// Lazy restore: don't create terminals on startup.
	// Terminals are restored when user clicks a branch in the sidebar.
}
