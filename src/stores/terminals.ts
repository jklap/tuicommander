import { batch, createMemo, createRoot, untrack } from "solid-js";
import { createStore, produce } from "solid-js/store";
import type { AgentType } from "../agents";
import type { ChoicePrompt } from "../mobile/useSessions";
import { rpc } from "../transport";
import { getRepoConnection, setSessionConnectionLookup } from "../transportRuntime";
import type { TerminalMatch } from "../types";
import { isPerfDebug } from "../utils/perfDebug";
import { buildTerminalFamily } from "../utils/terminalFamily";
import { BUSY_HOLD_MS, type SessionActivity } from "../utils/terminalVisualState";
import { appLogger } from "./appLogger";
import { CLIENT_INSTANCE_ID } from "./clientInstance";
import { activatePaneExclusively, registerPaneDeactivator, tabOrderingStore } from "./tabManager";

/** Type of input being awaited */
export type AwaitingInputType = "question" | "error" | null;

/**
 * A completed or in-progress command block detected via OSC 133 shell integration.
 *
 * `promptLine`/`commandLine`/`executionLine`/`endLine` are eviction-stable absolute
 * rows (the backend's `total_scrolled() + cursor row`) — NOT the grid-relative row
 * space `absRowToViewport`/`terminal_get_lines` expect. A block can be read long
 * after it was recorded, once real scrollback eviction has moved on; a grid-relative
 * row plateaus once the scroll-limit cap is hit, so two blocks far apart in time
 * could otherwise land on the same row. Subtract the terminal's `historyBase`
 * (`TerminalData.historyBase`, the latest frame's evicted-row count) before using
 * one of these fields as a buffer-line row; a result below 0 has been evicted.
 */
export interface CommandBlock {
	/** Prompt start marker line (OSC 133;A) */
	promptLine: number;
	/** Command text start marker line (OSC 133;B) — set when user finishes typing */
	commandLine: number | null;
	/** Execution start marker line (OSC 133;C) — set when command is submitted */
	executionLine: number | null;
	/** Command end marker line (OSC 133;D) — set when command exits */
	endLine: number | null;
	/** Exit code from OSC 133;D;exitcode */
	exitCode: number | null;
	/** Timestamp when the block started (prompt appeared) */
	startedAt: number;
	/** Timestamp when the command finished */
	endedAt: number | null;
	/**
	 * The user's submitted prompt text, from the backend's `last_prompts` —
	 * populated only for a turn-level block start (see `handleOsc133`'s "A"
	 * case). `null` for real shell blocks and for the `⏺`-heuristic fallback,
	 * neither of which has a text source. Unlike `commandLine`/`executionLine`/
	 * `endLine`, this carries text directly rather than a row to slice from
	 * the grid — the backend's 10-word gate on `last_prompts` also means
	 * short prompts leave this `null`.
	 */
	promptText: string | null;
	/**
	 * True when every row this block references was recorded while the
	 * alternate screen buffer was active. A fullscreen TUI (Claude Code's
	 * default renderer) never grows real alt-screen scrollback — its
	 * `promptLine`/`commandLine`/`executionLine`/`endLine` are transient
	 * on-screen cursor rows, not valid anchors into the durable scrollback
	 * `CanvasTerminal` actually renders. Every row-anchored feature (gutter
	 * marks, scrollbar ticks, fold, jump-nav, block-scoped search, "Copy
	 * Block Output") must skip a block where this is true. `CommandOverview`
	 * must NOT skip it — `promptText`/timestamps/`exitCode` stay meaningful
	 * either way, since they never depend on row validity.
	 */
	onAltScreen: boolean;
	/**
	 * True for a block synthesized from a Claude Code fullscreen transcript-mode
	 * `[` dump (see `synthesize_transcript_dump_block_events`), rather than a real
	 * shell block, a hook-driven turn block, or the `⏺`-heuristic fallback. Drives
	 * `handleOsc133`'s generation-prune on a repeat `[` gesture — see its "A" case.
	 */
	fromTranscriptDump: boolean;
}

/**
 * Filters out blocks recorded on the alternate screen buffer. Every
 * row-anchored consumer (gutter marks, scrollbar ticks, fold, jump-nav,
 * block-scoped search, "Copy Block Output") must read `commandBlocks`
 * through this — never directly — since a raw `onAltScreen` block has no
 * valid row to anchor to (see `CommandBlock.onAltScreen`). `CommandOverview`
 * is the one deliberate exception: it must keep reading `commandBlocks`
 * directly, since it never depends on row validity.
 */
export function rowAnchoredBlocks(blocks: readonly CommandBlock[]): CommandBlock[] {
	return blocks.filter((b) => !b.onAltScreen);
}

/** Shell activity state: null=never had output, busy=producing output, idle=waiting for input, exited=process terminated */
export type ShellState = "busy" | "idle" | "exited" | null;
/** Authoritative task lifecycle from the backend; distinct from PTY activity. */
export type TerminalViewMode = "cli" | "chat";

export interface ProviderRecovery {
	phase: "waiting" | "retrying";
	next_attempt_ms: number | null;
	attempt: number;
}

export type AgentLifecycleState = "starting" | "working" | "awaiting_input" | "idle" | "completed" | "error" | null;

const VALID_SHELL_STATES = new Set<string>(["busy", "idle", "exited"]);

/** Type guard for ShellState values received from backend */
export function isShellState(value: unknown): value is ShellState {
	return value === null || (typeof value === "string" && VALID_SHELL_STATES.has(value));
}

/** OSC 9;4 progress state. Mirrors Rust's `state::ProgressKind`. */
export type ProgressKind = "normal" | "error" | "indeterminate" | "warning";

/** Current progress indicator; `value` is ignored (always null) for "indeterminate". */
export interface ProgressInfo {
	kind: ProgressKind;
	value: number | null;
}

/** Maps a raw OSC 9;4 state digit (1=normal, 2=error, 3=indeterminate, 4=warning) to its kind, or null for an unknown/undefined state. */
export function progressKindFromState(state: number): ProgressKind | null {
	switch (state) {
		case 1:
			return "normal";
		case 2:
			return "error";
		case 3:
			return "indeterminate";
		case 4:
			return "warning";
		default:
			return null;
	}
}

/** Terminal pane data (without DOM references for serialization) */
export interface TerminalData {
	id: string;
	sessionId: string | null;
	fontSize: number;
	name: string;
	nameIsCustom: boolean; // When true, OSC/status-line title changes are ignored
	/** The name came from an explicit spawn name. OSC 0/2 titles leave it alone;
	 *  an `intent:` title and a user rename may still replace it. */
	nameFromSpawn: boolean;
	/** Ordinary menu launch title protection, until the first ready state. Never persisted. */
	launchTitlePending: boolean;
	/**
	 * Set by the tmux compatibility shim's `set-option ... window-style|
	 * pane-border-style|pane-active-border-style` (Claude Code's
	 * per-teammate `--agent-color`) — a CSS-usable color string (an ANSI
	 * keyword or `#rrggbb`). `null` means no accent. Rendered as a sidebar
	 * tab marker (`TabBar`) and a terminal pane border (`PaneTree`,
	 * `TerminalArea`'s flat view).
	 */
	accentColor: string | null;
	cwd: string | null;
	/**
	 * The registered repo that owns this terminal, resolved from `cwd`.
	 *
	 * The sidebar renders a terminal by its membership in
	 * `repos[X].workspaces[Y].terminals[]`, which made that array the ONLY record of
	 * a terminal's repo — so a wrong placement was unrecoverable and a dangling id
	 * could never be reconciled. This field is the record; the arrays are a display
	 * index derived from it.
	 *
	 * `null` means no registered repo owns the cwd. Such a terminal is parked in
	 * the active repo so it stays visible, and `reconcileTerminalOwnership` moves it
	 * home as soon as a repo claims the path.
	 */
	repoPath: string | null;
	/** Legacy backend placement metadata; never overrides cwd for tab placement or cleanup. */
	placementPath?: string | null;
	/** Question payload presence only; badges and decisions use sessionActivity. */
	awaitingInput: "question" | null;
	questionText?: string | null;
	choicePrompt?: ChoicePrompt | null;
	awaitingInputConfident: boolean; // High-confidence detection — don't clear on idle→busy
	unseen: boolean; // Terminal completed work while user wasn't viewing it
	progress: ProgressInfo | null; // OSC 9;4 progress, null when inactive
	shellState: ShellState;
	/** Monotonic local event revision; prevents a stale session snapshot from overwriting PTY state. */
	shellStateRevision: number;
	agentState: AgentLifecycleState;
	/** Backend `SessionState.activity` of the last snapshot (#3281-3a0d); the
	 *  one activity value the sidebar, tabs, dashboard and mobile render. */
	sessionActivity?: SessionActivity | null;
	providerRecovery?: ProviderRecovery | null;
	backgroundWork: boolean;
	/** Backend silence rule (SessionState.stalled): the agent claims to work but nothing moved for the stall threshold. */
	stalled?: boolean;
	abandonedSinceMs?: number | null;
	/** Claude's own hook-declared background tasks (e.g. a backgrounded Bash
	 *  call) still running, for the current turn. Deliberately separate from
	 *  `backgroundWork` (an OS process-tree observation) — see
	 *  `effectiveActivityState`'s use of it to bypass the long-lived-dev-server
	 *  idle carve-out that `backgroundWork` alone is subject to. */
	declaredBackgroundWork: boolean;
	queuedCommands: number; // Compose-panel commands waiting for the agent's next idle window
	agentType: AgentType | null; // Detected foreground agent process (e.g. "claude")
	// Command used to launch the agent, for accurate resume. Set from the run config
	// at launch (e.g. "c"), then upgraded by discovery to what the process really runs
	// (e.g. "CLAUDE_CONFIG_DIR=/Users/me/.claude-private claude --dangerously-skip-permissions"),
	// because a shell alias hides both the binary and the env that locates the session.
	agentLaunchCommand: string | null;
	agentProvider: string | null; // Model provider the agent session runs on (ego: from its session manifest); shown in the tooltip
	// Set either at restore time (a saved agent tab being brought back) or when
	// a hook-instrumented Claude session exits in a live pane — see
	// `pendingResumeSource` for which. Cleared by clicking the banner
	// (resumes), clicking its ×, or (exit-sourced only) a new agent session
	// starting in this pane. NOT auto-consumed on shell idle — despite this
	// field's name, nothing clears it just because the shell went idle.
	pendingResumeCommand: string | null;
	// The resumable session's title, shown on the resume banner alongside the
	// generic text (e.g. `Resume "file-locations" — click to resume`). `null`
	// falls back to the banner's plain text.
	pendingResumeTitle: string | null;
	// Which flow produced `pendingResumeCommand` — controls the banner's key
	// handling in CanvasTerminal: "restore" accepts Space/Enter and dismisses
	// on any other key (existing behavior); "exit" is click-only and stays up
	// until explicitly dismissed. `null` whenever `pendingResumeCommand` is null.
	pendingResumeSource: "restore" | "exit" | null;
	// The `resumable_session.session_id` already evaluated for an exit-sourced
	// resume offer, so a repeated identical `session-state-changed` push (the
	// snapshot doesn't change once taken) never re-triggers verification.
	resumeOfferedFor: string | null;
	pendingInitCommand: string | null; // Setup/run script to auto-execute on first shell idle
	usageLimit: { percentage: number; limitType: string } | null; // Claude Code usage limit
	lastDataAt: number | null; // Timestamp of last PTY output
	lastActivityAt: number | null; // Backend timestamp of last semantic session activity
	idleSince: number | null; // Timestamp when shellState transitioned to idle
	lastPrompt: string | null; // Last relevant user prompt (>= 10 words), set by Rust
	lastError?: string | null; // Agent or API error text (Rust last_error), shown in the tab tooltip
	ptyDescription: string | null; // Orchestrator-supplied description of assigned PTY work
	agentIntent: string | null; // LLM-declared intent via intent: token
	currentTask: string | null; // Current agent task from status-line parsing (e.g. "Reading files")
	currentTool: string | null; // Newest live native tool name, set by Rust from verified hook metadata
	activeSubTasks: number; // Count of running sub-agents/background tasks from ›› status line
	isRemote: boolean; // Runs on a configured remote connection, not merely created through HTTP/MCP
	connectionId?: string | null; // Owning remote connection; absent for a local terminal
	isExternallyCreated: boolean; // Backend is_remote: created by an agent (MCP/tmux-shim/raw HTTP), not by a human via the app or our own HTTP client; owns cleanup, tab decoration and completion policy
	exactAgentSessionId?: string | null; // Live backend hook evidence, never restored from persistence
	agentSessionId: string | null; // Discovered agent session ID for exact resume (claude, agy, codex, grok)
	restoredIdentity?: boolean; // Saved terminal identity; not a newly minted root.
	// True once `agentSessionId` was set from the backend's hook-reported
	// `SessionState.agent_session_id` (issue #119's residual gap: exact by
	// construction, tied to this exact pty's own OSC stream) rather than from
	// disk-discovery's pid-registry/mtime-heuristic scan. While true,
	// `detectAgentForTerminal` skips discovery entirely for this terminal —
	// running it anyway risks the heuristic overwriting a known-correct id
	// with a wrong one, or claiming an id another (non-hook) tab actually
	// needs. Reset alongside `agentSessionId` wherever that field already
	// clears on an agent-type transition.
	agentSessionIdIsAuthoritative: boolean;
	tuicSession: string | null; // Stable tab UUID — injected as TUIC_SESSION env var, persists across restarts
	suggestedActions: string[] | null; // Follow-up suggestions from suggest: token
	suggestDismissed: boolean; // true after user dismissed/selected/typed — resets on shell-state:idle
	historyBase: number; // Evicted rows in the latest grid frame; stored markers use all-time rows.
	commandBlocks: CommandBlock[]; // Completed command blocks from OSC 133
	activeBlock: CommandBlock | null; // Current in-progress block (A received, D not yet)
	lastCommandExecAt: number | null; // Timestamp of last OSC 133 "C" (real command execution); monotonic, never evicted — used to gate completion against prompt-redraw/wake false-busy
	foldedBlocks: Set<number>; // promptLine values of folded blocks
	userPromptLines: number[]; // Absolute lines where the user submitted a prompt (UserInput.line), for the green scrollbar marker
	answersOnly: boolean; // Answers-only view: output of the last turn is collapsed except 💬 answer lines. Never automatic.
	/** Which view of an agent terminal is shown. "chat" hides the grid, it never unmounts it. Never persisted. */
	viewMode: TerminalViewMode;
	alias: string | null; // Human-friendly alias from Rust (e.g. "tc-1")
	standby: boolean; // Session is SIGSTOP'd (auto-standby)
	/** PTY and agent were ended on purpose (Suspend); the tab is kept and resumes like a restored one. */
	suspended: boolean;
	parentSession: string | null; // Session or TUIC_SESSION of the agent that spawned this one (sub-agent PTY)
}

/** Fields auto-populated with defaults when creating a terminal — callers only provide the remaining fields. */
type TerminalCreateData = Omit<
	TerminalData,
	| "id"
	| "unseen"
	| "progress"
	| "shellState"
	| "shellStateRevision"
	| "agentState"
	| "backgroundWork"
	| "abandonedSinceMs"
	| "declaredBackgroundWork"
	| "queuedCommands"
	| "nameIsCustom"
	| "nameFromSpawn"
	| "launchTitlePending"
	| "accentColor"
	| "agentType"
	| "agentLaunchCommand"
	| "agentProvider"
	| "pendingResumeCommand"
	| "pendingResumeTitle"
	| "pendingResumeSource"
	| "resumeOfferedFor"
	| "pendingInitCommand"
	| "usageLimit"
	| "lastDataAt"
	| "lastActivityAt"
	| "idleSince"
	| "lastPrompt"
	| "ptyDescription"
	| "agentIntent"
	| "currentTask"
	| "currentTool"
	| "activeSubTasks"
	| "isRemote"
	| "isExternallyCreated"
	| "agentSessionId"
	| "exactAgentSessionId"
	| "agentSessionIdIsAuthoritative"
	| "tuicSession"
	| "suggestedActions"
	| "suggestDismissed"
	| "awaitingInputConfident"
	| "historyBase"
	| "commandBlocks"
	| "activeBlock"
	| "lastCommandExecAt"
	| "foldedBlocks"
	| "userPromptLines"
	| "answersOnly"
	| "viewMode"
	| "alias"
	| "standby"
	| "suspended"
	| "repoPath"
	| "parentSession"
> & {
	repoPath?: string | null;
	parentSession?: string | null;
	tuicSession?: string | null;
	alias?: string | null;
	isRemote?: boolean;
	connectionId?: string | null;
	isExternallyCreated?: boolean;
	nameIsCustom?: boolean;
	nameFromSpawn?: boolean;
	launchTitlePending?: boolean;
	accentColor?: string | null;
	agentType?: AgentType | null;
	agentSessionId?: string | null;
	agentLaunchCommand?: string | null;
	ptyDescription?: string | null;
	suspended?: boolean;
};

/** Terminal component ref interface */
export interface TerminalRef {
	fit: () => void;
	write: (data: string) => void;
	writeln: (data: string) => void;
	input: (data: string) => void;
	clear: () => void;
	refresh: () => void;
	focus: () => void;
	getSessionId: () => string | null;
	openSearch: () => void;
	closeSearch: () => void;
	toggleCompose: () => void;
	openComposeWithText: (text: string) => void;
	/** Send text through the Compose send path (queues while the agent is busy). */
	sendComposeText: (text: string) => Promise<void>;
	/** Insert text at the Compose caret (keeping the draft), opening Compose first when it is closed. */
	quoteIntoCompose: (text: string) => void;
	/** Whether the Compose panel is currently open for this terminal */
	isComposeOpen: () => boolean;
	/** Search the terminal buffer for a query string (case-insensitive) */
	searchBuffer: (query: string) => TerminalMatch[] | Promise<TerminalMatch[]>;
	/** Scroll to an absolute buffer line index (centered in viewport) */
	scrollToLine: (lineIndex: number) => void;
	/** Scroll to the nearest command block boundary in `direction` from the current viewport */
	scrollToBlock: (direction: "previous" | "next") => void;
	/** Toggle fold on the command block nearest the viewport's vertical center */
	toggleBlockFold: () => void;
	/** Toggle whether the terminal's search bar scopes matches to the current command block */
	toggleSearchBlockScope: () => void;
	getSelection: () => string;
	scrollToTop: () => void;
	scrollToBottom: () => void;
	scrollPages: (pages: number) => void;
	/** Read buffer lines between two grid-relative absolute line indices (exclusive
	 *  end — 0 = oldest line CURRENTLY in scrollback). NOT the eviction-stable space
	 *  `CommandBlock.promptLine`/etc. are stored in — subtract the terminal's
	 *  `historyBase` first when the indices come from a stored block. */
	getBufferLines: (startLine: number, endLine: number) => string[] | Promise<string[]>;
	/** Paste text into the terminal, applying bracketed paste wrapping based on terminal state */
	paste: (text: string) => void;
}

/** Combined terminal state */
export interface TerminalState extends TerminalData {
	ref?: TerminalRef;
}

/** Terminals store state */
interface TerminalsStoreState {
	terminals: Record<string, TerminalState>;
	activeId: string | null;
	/** Last non-null activeId — survives tab switches so non-terminal UI can find the right terminal. */
	lastActiveId: string | null;
	/**
	 * Distinct activated terminals, most recent first (max HISTORY_LIMIT). The single source
	 * for "return to last terminal" and history back/forward.
	 */
	history: string[];
	/** Position of the terminal currently shown within `history` (0 = most recent; >0 after stepping back). */
	historyCursor: number;
	/**
	 * A model-driven open moved the view to another repository: the cursor entry is no
	 * longer on screen, so Back returns to it first. Any terminal activation clears it.
	 */
	awayFromCursor: boolean;
	counter: number;
	/** Tabs currently detached to floating windows: tabId → window label */
	detachedWindows: Record<string, string>;
	/** Debounced busy state per terminal — stays true for BUSY_HOLD_MS after idle */
	debouncedBusy: Record<string, boolean>;
}

/** How many recently activated terminals the history keeps. */
const HISTORY_LIMIT = 10;

/** Create the terminals store */
/** The `blockFoldingEnabled` setting, read through a gate the settings store
 * registers when it is created. Importing the settings store here dragged its
 * catalogue and string table into every graph that reads terminals, and pushed
 * mobile.html over its gzip budget. */
let blockFoldingEnabled: () => boolean = () => true;

export function registerBlockFoldingGate(gate: () => boolean): void {
	blockFoldingEnabled = gate;
}

function createTerminalsStore() {
	const [state, setState] = createStore<TerminalsStoreState>({
		terminals: {},
		activeId: null,
		lastActiveId: null,
		history: [],
		historyCursor: 0,
		awayFromCursor: false,
		counter: 0,
		detachedWindows: {},
		debouncedBusy: {},
	});

	const family = createRoot(() => createMemo(() => buildTerminalFamily(Object.values(state.terminals))));

	// Reverse map: session_id → terminal_id for O(1) hot-path lookups.
	// Plain JS (not in SolidJS store) — maintained in sync with sessionId field.
	const sessionToTerminal = new Map<string, string>();

	// Session ids whose `term-alias-assigned` event arrived before the session
	// was bound to a terminal (add/register/setSessionId establish the bind).
	// The backend assigns the alias the instant the PTY spawns, while the
	// frontend still awaits session creation before binding it — so the event
	// can beat the bind. Retained here and applied the instant the bind exists.
	const pendingAliases = new Map<string, string>();

	// Last display name synced per terminal, keyed with its session and origin.
	// OSC titles repaint about once a second while an agent works; each RPC is a
	// main-thread IPC on the desktop, so an unchanged name is not re-sent.
	const syncedNames = new Map<string, string>();

	/** Apply a retained alias for `sessionId` to `termId`, if one arrived early. */
	function consumePendingAlias(termId: string, sessionId: string): void {
		const alias = pendingAliases.get(sessionId);
		if (alias === undefined) return;
		pendingAliases.delete(sessionId);
		setState("terminals", termId, "alias", alias);
	}

	// Debounced busy tracking: timers + timestamps are plain JS, the boolean state
	// lives in the SolidJS store (state.debouncedBusy) for reactivity.
	const busySinceMap = new Map<string, number>();
	const busyDurationMap = new Map<string, number>();
	const cooldownTimers = new Map<string, ReturnType<typeof setTimeout>>();
	const busyToIdleCallbacks: Array<(id: string, durationMs: number) => void> = [];
	const idleToBusyCallbacks: Array<(id: string) => void> = [];
	const onRemoveCallbacks: Array<(id: string) => void> = [];
	const shellExitCallbacks: Array<(id: string) => void> = [];
	/** Terminals whose mounted `Terminal` component currently holds a PTY exit
	 *  subscription — i.e. will run the local exit teardown itself. A tab that is
	 *  not in here (never rendered, or unmounted) has nobody watching its exit,
	 *  so `session-closed` must clean it up instead. Not reactive on purpose. */
	const ptyExitWatched = new Set<string>();
	// Tracks which terminals have completed their initial shell startup (reached idle at least once).
	// Used to distinguish "busy from .zshrc startup" from "busy from a user-launched process".
	const reachedIdleSet = new Set<string>();

	// OSC133 block-completed batching: during burst replay (e.g. session restore),
	// hundreds of D markers arrive in a single event loop tick. Buffer completed
	// blocks and flush once per animation frame to avoid N separate setState calls.
	const _osc133Pending = new Map<string, CommandBlock[]>();
	const _osc133FlushTimers = new Map<string, number>();
	const MAX_BLOCKS = 500;

	function _scheduleOsc133Flush(id: string): void {
		if (_osc133FlushTimers.has(id)) return;
		_osc133FlushTimers.set(
			id,
			requestAnimationFrame(() => {
				_osc133FlushTimers.delete(id);
				const pending = _osc133Pending.get(id);
				if (!pending?.length) return;
				_osc133Pending.delete(id);
				// Defence-in-depth: never write to a removed terminal — setState on a
				// missing key would resurrect it as a ghost entry.
				if (!(id in state.terminals)) return;
				batch(() => {
					setState("terminals", id, "commandBlocks", (prev) => {
						const next = [...prev, ...pending];
						if (next.length <= MAX_BLOCKS) return next;
						const evicted = next.slice(0, next.length - MAX_BLOCKS);
						const evictedLines = new Set(evicted.map((b) => b.promptLine));
						setState("terminals", id, "foldedBlocks", (folds) => {
							const cleaned = new Set(folds);
							for (const line of evictedLines) cleaned.delete(line);
							return cleaned;
						});
						return next.slice(-MAX_BLOCKS);
					});
				});
				appLogger.debug(
					"terminal",
					`[OSC133] ${id} flushed ${pending.length} blocks, total=${state.terminals[id]?.commandBlocks.length ?? 0}`,
				);
			}) as unknown as number,
		);
	}

	/** Guard: check terminal exists before mutating. SolidJS setState creates keys
	 *  implicitly — calling setState("terminals", id, ...) on a removed terminal
	 *  resurrects it as a ghost entry with partial data. */
	function has(id: string): boolean {
		return id in state.terminals;
	}

	/** Handle shellState transition for debounced busy tracking */
	function handleShellStateChange(id: string, prev: ShellState, next: ShellState): void {
		if (next === "busy" && prev !== "busy") {
			// Entering busy: clear any cooldown, mark busy, record start time.
			// If a cooldown was active, this is a continuation of the same busy period
			// (e.g. shell prompt redraw after agent exit) — keep the original start time.
			const existingCooldown = cooldownTimers.get(id);
			const hadCooldown = existingCooldown != null;
			if (hadCooldown) {
				clearTimeout(existingCooldown);
				cooldownTimers.delete(id);
				appLogger.debug("terminal", `[ShellDebounce] ${id} cooldown cancelled (re-entered busy)`);
			}
			setState("debouncedBusy", id, true);
			setState("terminals", id, "idleSince", null);
			if (!hadCooldown) {
				busySinceMap.set(id, Date.now());
				for (const cb of idleToBusyCallbacks) cb(id);
			}
			busyDurationMap.delete(id);
			// Question and error state are not decided here: the backend owns the
			// question rule (state.rs `question_confident`) and every snapshot
			// rewrites `awaitingInput` (#3281-3a0d).
		} else if (next === "idle" && prev !== "busy") {
			// Direct null→idle (e.g. Rust sync on tab switch) — mark startup complete
			reachedIdleSet.add(id);
			if (!state.terminals[id]?.idleSince) setState("terminals", id, "idleSince", Date.now());
		} else if (next === null && state.terminals[id]?.awaitingInput) {
			// Process exit (shellState reset to null) — clear any stuck error/question
			// badge so the next session doesn't inherit stale state from the last child.
			setState("terminals", id, "awaitingInput", null);
			setState("terminals", id, "awaitingInputConfident", false);
		} else if (next !== "busy" && prev === "busy") {
			// First idle marks shell startup as complete
			if (next === "idle") reachedIdleSet.add(id);
			setState("terminals", id, "idleSince", Date.now());
			// Leaving busy: freeze duration, start cooldown
			const since = busySinceMap.get(id);
			const duration = since != null ? Date.now() - since : 0;
			busyDurationMap.set(id, duration);
			if (isPerfDebug()) {
				appLogger.debug("terminal", `[ShellDebounce] ${id} busy→idle cooldown=${BUSY_HOLD_MS}ms dur=${duration}ms`);
			}

			const timer = setTimeout(() => {
				cooldownTimers.delete(id);
				setState("debouncedBusy", id, false);
				// Progress is a claim of the work that just ended. Its clear (OSC 9;4;0)
				// can be lost (killed process, events missed across a webview reload),
				// and nothing else removes the bar from an idle tab.
				if (state.terminals[id]?.progress != null) setState("terminals", id, "progress", null);
				appLogger.debug("terminal", `[ShellDebounce] ${id} cooldown expired`);
				for (const cb of busyToIdleCallbacks) cb(id, duration);
			}, BUSY_HOLD_MS);
			cooldownTimers.set(id, timer);
		}
	}

	// Non-reactive map for lastDataAt timestamps — avoids triggering the reactive
	// graph on every PTY output (was 1 store write per second per active terminal).
	// ActivityDashboard reads via getLastDataAt(); flushLastDataAt() syncs to store.
	const lastDataAtMap = new Map<string, number>();
	let lastDataAtFlushTimer: ReturnType<typeof setInterval> | null = null;

	function startLastDataAtFlush(): void {
		if (lastDataAtFlushTimer) return;
		lastDataAtFlushTimer = setInterval(() => {
			// Stop the interval once no terminal is pushing lastDataAt updates.
			// A fresh push via setLastDataAt() restarts it. Prevents a 5s timer from
			// ticking forever after the user closes every terminal.
			if (lastDataAtMap.size === 0) {
				if (lastDataAtFlushTimer) {
					clearInterval(lastDataAtFlushTimer);
					lastDataAtFlushTimer = null;
				}
				return;
			}
			batch(() => {
				for (const [id, ts] of lastDataAtMap) {
					if (state.terminals[id]) setState("terminals", id, "lastDataAt", ts);
				}
			});
		}, 5000);
	}

	/** Clean up debounced busy state for a removed terminal */
	function cleanupBusyState(id: string): void {
		const timer = cooldownTimers.get(id);
		if (timer != null) clearTimeout(timer);
		cooldownTimers.delete(id);
		reachedIdleSet.delete(id);
		setState(
			produce((s) => {
				delete s.debouncedBusy[id];
			}),
		);
		busySinceMap.delete(id);
		busyDurationMap.delete(id);
	}

	const actions = {
		/** Reserve presentation IDs before adopting sessions created while the document was absent. */
		reserveSnapshotIds(ids: (string | undefined)[]): void {
			const numbers = ids.map((id) => Number(id?.match(/^term-(\d+)$/)?.[1] ?? 0)).filter(Number.isSafeInteger);
			setState("counter", Math.max(state.counter, ...numbers));
		},
		/** Add a new terminal */
		add(data: TerminalCreateData, restoredId?: string): string {
			const restoredNumber = Number(restoredId?.match(/^term-(\d+)$/)?.[1] ?? 0);
			const validRestoredId = Number.isSafeInteger(restoredNumber) && restoredNumber > 0;
			const counter = validRestoredId ? Math.max(state.counter, restoredNumber) : state.counter;
			const id = validRestoredId && !state.terminals[restoredId!] ? restoredId! : `term-${counter + 1}`;
			setState("counter", Math.max(counter, Number(id.slice(5))));
			// Bind the session before the terminal exists: creating it mounts the
			// terminal component, whose mount resolves the owning connection through
			// this map. Written after, a re-adopted remote session binds to the local
			// grid channel and never paints (#3166-6e11).
			if (data.sessionId) sessionToTerminal.set(data.sessionId, id);
			setState("terminals", id, {
				id,
				unseen: false,
				progress: null,
				shellState: null,
				shellStateRevision: 0,
				agentState: null,
				backgroundWork: false,
				declaredBackgroundWork: false,
				queuedCommands: 0,
				nameIsCustom: false,
				nameFromSpawn: false,
				launchTitlePending: false,
				accentColor: null,
				agentType: null,
				agentLaunchCommand: null,
				agentProvider: null,
				pendingResumeCommand: null,
				pendingResumeTitle: null,
				pendingResumeSource: null,
				resumeOfferedFor: null,
				pendingInitCommand: null,
				usageLimit: null,
				lastDataAt: null,
				lastActivityAt: null,
				idleSince: null,
				lastPrompt: null,
				ptyDescription: null,
				agentIntent: null,
				currentTask: null,
				currentTool: null,
				activeSubTasks: 0,
				isRemote: false,
				isExternallyCreated: false,
				agentSessionId: null,
				agentSessionIdIsAuthoritative: false,
				tuicSession: null,
				suggestedActions: null,
				suggestDismissed: false,
				awaitingInputConfident: false,
				historyBase: 0,
				commandBlocks: [],
				activeBlock: null,
				lastCommandExecAt: null,
				foldedBlocks: new Set<number>(),
				userPromptLines: [],
				answersOnly: false,
				viewMode: "cli",
				alias: null,
				standby: false,
				suspended: false,
				repoPath: null,
				parentSession: null,
				...data,
			});
			if (data.sessionId) consumePendingAlias(id, data.sessionId);
			tabOrderingStore.insert(id);
			return id;
		},

		/** Register a terminal with a specific ID (used by floating windows to reconnect to existing PTY sessions) */
		register(id: string, data: TerminalCreateData): void {
			// Bind the session before the terminal exists: creating it mounts the
			// terminal component, whose mount resolves the owning connection through
			// this map. Written after, a re-adopted remote session binds to the local
			// grid channel and never paints (#3166-6e11).
			if (data.sessionId) sessionToTerminal.set(data.sessionId, id);
			setState("terminals", id, {
				id,
				unseen: false,
				progress: null,
				shellState: null,
				shellStateRevision: 0,
				agentState: null,
				backgroundWork: false,
				declaredBackgroundWork: false,
				queuedCommands: 0,
				nameIsCustom: false,
				nameFromSpawn: false,
				launchTitlePending: false,
				accentColor: null,
				agentType: null,
				agentLaunchCommand: null,
				agentProvider: null,
				pendingResumeCommand: null,
				pendingResumeTitle: null,
				pendingResumeSource: null,
				resumeOfferedFor: null,
				pendingInitCommand: null,
				usageLimit: null,
				lastDataAt: null,
				lastActivityAt: null,
				idleSince: null,
				lastPrompt: null,
				ptyDescription: null,
				agentIntent: null,
				currentTask: null,
				currentTool: null,
				activeSubTasks: 0,
				isRemote: false,
				isExternallyCreated: false,
				agentSessionId: null,
				agentSessionIdIsAuthoritative: false,
				tuicSession: null,
				suggestedActions: null,
				suggestDismissed: false,
				awaitingInputConfident: false,
				historyBase: 0,
				commandBlocks: [],
				activeBlock: null,
				lastCommandExecAt: null,
				foldedBlocks: new Set<number>(),
				userPromptLines: [],
				answersOnly: false,
				viewMode: "cli",
				alias: null,
				standby: false,
				suspended: false,
				repoPath: null,
				parentSession: null,
				...data,
			});
			if (data.sessionId) consumePendingAlias(id, data.sessionId);
		},

		/** Remove a terminal. Sets activeId to null when removing the active terminal —
		 *  the caller is responsible for selecting a same-branch replacement beforehand. */
		remove(id: string): void {
			appLogger.info("terminal", `TermStore.remove(${id})`, {
				remaining: Object.keys(state.terminals).filter((k) => k !== id),
			});
			const sessionId = state.terminals[id]?.sessionId;
			if (sessionId) sessionToTerminal.delete(sessionId);
			tabOrderingStore.remove(id);
			cleanupBusyState(id);
			lastDataAtMap.delete(id);
			syncedNames.delete(id);
			ptyExitWatched.delete(id);
			// Cancel any pending OSC 133 flush so its rAF callback can't fire after
			// removal and resurrect a ghost terminal entry via setState("terminals", id, ...).
			const osc133Raf = _osc133FlushTimers.get(id);
			if (osc133Raf != null) cancelAnimationFrame(osc133Raf);
			_osc133FlushTimers.delete(id);
			_osc133Pending.delete(id);
			for (const cb of onRemoveCallbacks) cb(id);
			setState(
				produce((s) => {
					delete s.terminals[id];
					delete s.detachedWindows[id];
					if (s.activeId === id) {
						s.activeId = null;
					}
					if (s.lastActiveId === id) {
						s.lastActiveId = null;
					}
					const at = s.history.indexOf(id);
					if (at !== -1) {
						s.history.splice(at, 1);
						if (at < s.historyCursor) s.historyCursor--;
						s.historyCursor = Math.max(0, Math.min(s.historyCursor, s.history.length - 1));
					}
				}),
			);
		},

		/** Set the active terminal (clears unread activity indicator, preserves shell state) */
		setActive(id: string | null): void {
			if (id) {
				if (!state.terminals[id]) {
					appLogger.warn("terminal", `setActive(${id}) — terminal not in store, ignoring`);
					return;
				}
			}
			const prevId = state.activeId;
			batch(() => {
				if (id) {
					// The terminal pane is now the only one showing — see
					// activatePaneExclusively. Without this, opening a terminal on top of
					// an active editor/diff/markdown tab left both panes rendered.
					activatePaneExclusively("terminals");
					setState("terminals", id, "unseen", false);
					setState("lastActiveId", id);
					setState("awayFromCursor", false);
					// Walking the history lands on the entry under the cursor: keep order.
					// Any other activation drops the forward part and moves to the front.
					if (state.history[state.historyCursor] !== id) {
						setState(
							"history",
							[id, ...state.history.slice(state.historyCursor).filter((h) => h !== id)].slice(0, HISTORY_LIMIT),
						);
						setState("historyCursor", 0);
					}
				}
				setState("activeId", id);
			});
			// The backend keys visibility by PTY session id, never by the `term-N` tab id.
			// viewerId (B.8): this client's own id, so a browser tab blurring a
			// session cannot SIGSTOP it out from under the desktop app's own
			// still-live view of the same session (or vice versa) — visibility
			// is now per-viewer, "visible" means visible to ANY of them. See
			// AppState::is_session_visible's doc comment.
			const reportVisible = (termId: string, visible: boolean) => {
				const sessionId = state.terminals[termId]?.sessionId;
				if (sessionId)
					rpc("set_session_visible", { sessionId, visible, viewerId: CLIENT_INSTANCE_ID }).catch(() => {});
			};
			if (prevId && prevId !== id) reportVisible(prevId, false);
			if (id) reportVisible(id, true);
		},

		/** Update terminal data. `{ echo: false }` suppresses the name/accent-color
		 *  echo-back to the backend below, for a purely cosmetic local write (the
		 *  auto-close countdown's "(5s)" suffix) that must never become the
		 *  session's real display name. */
		update(id: string, data: Partial<TerminalState>, options?: { echo?: boolean }): void {
			if (!state.terminals[id]) {
				appLogger.warn("terminal", `update(${id}) — terminal not in store, ignoring`);
				return;
			}
			// Captured before setState below applies `data`, so the post-update
			// echo-back guard can tell a real accent change from the backend's own
			// `session-accent-color-changed` echo of a change this store already applied.
			const prevAccentColor = state.terminals[id]?.accentColor ?? null;
			batch(() => {
				const terminal = state.terminals[id];
				const pendingCommand = "pendingInitCommand" in data ? data.pendingInitCommand : terminal.pendingInitCommand;
				if (
					terminal.launchTitlePending &&
					(data.shellState === "exited" ||
						(!pendingCommand &&
							(data.agentState === "idle" ||
								data.agentState === "awaiting_input" ||
								data.agentState === "completed" ||
								data.agentState === "error" ||
								(terminal.shellState === "busy" && data.shellState === "idle"))))
				) {
					setState("terminals", id, "launchTitlePending", false);
				}
				if ("shellState" in data) {
					const prev = state.terminals[id]?.shellState ?? null;
					const next = data.shellState ?? null;
					if (prev !== next) handleShellStateChange(id, prev, next);
					setState("terminals", id, "shellStateRevision", (revision) => revision + 1);
				}
				// Agent exited back to a plain shell (agentType set→null). Any pending
				// question/error was the agent's — a shell can't be "awaiting input" on
				// its behalf, and nothing else clears it: Ctrl+C emits no UserInput, the
				// PTY shell never "exits" (so the shellState→null clear never fires), and
				// confident questions deliberately survive idle→busy. A stale badge would
				// otherwise stick forever and hijack repo-switch routing (useGitOperations
				// prefers a tab with awaitingInput). Parallels the process-exit clear above.
				if ("agentType" in data) {
					const prevAgent = state.terminals[id]?.agentType ?? null;
					const nextAgent = data.agentType ?? null;
					if (prevAgent !== null && nextAgent === null && state.terminals[id]?.awaitingInput) {
						setState("terminals", id, "awaitingInput", null);
						setState("terminals", id, "awaitingInputConfident", false);
					}
				}
				// Keep sessionToTerminal reverse map in sync: callers that pass sessionId
				// via update() would otherwise desync the map and break plugin filtering
				// (pluginMatchesSession → getAgentTypeForSession → null → plugin starved).
				if ("sessionId" in data) {
					const prev = state.terminals[id]?.sessionId;
					if (prev) sessionToTerminal.delete(prev);
					const next = data.sessionId ?? null;
					if (next) sessionToTerminal.set(next, id);
					if (!next) {
						// Lifecycle is scoped to a live backend session. Clearing it here
						// prevents an exited agent tab from retaining a stale Working badge
						// after it can no longer appear in the next session-list snapshot.
						setState("terminals", id, "agentState", null);
						setState("terminals", id, "sessionActivity", null);
						setState("terminals", id, "backgroundWork", false);
						setState("terminals", id, "stalled", false);
						setState("terminals", id, "declaredBackgroundWork", false);
						// The backend drops the queue with the session; a lingering count
						// would offer to clear commands that no longer exist.
						setState("terminals", id, "queuedCommands", 0);
					}
				}
				setState("terminals", id, data);
			});
			// Sync display name and its origin so reconnect can distinguish a
			// user-protected rename from a transient OSC/intent title.
			//
			// This echo is for FRONTEND-ORIGINATED renames only (TabBar's rename
			// UI, ApplicationOverlays, intentTitle) — the backend's own
			// `session-renamed`/`session-accent-color-changed` events must go
			// through `applyBackendRename`/`applyBackendAccentColor` instead,
			// which pass `{ echo: false }` specifically so they never reach here.
			// Echoing a backend-pushed accent color is a real ping-pong: two
			// backend writes racing (A then B) each look like a genuine change
			// to whichever side receives them next, and `set_session_accent_color`
			// re-emits every change — forever. `set_session_name` emits
			// `session-renamed` once per real change (so other windows see a
			// rename live); echoing that back would be a redundant round trip
			// that can briefly write a stale name back over a newer one.
			// The `syncedNames` dedup below is a second, independent guard
			// against re-echoing a genuine no-op call — it does not by itself
			// stop the race above.
			const nextAccentColor = state.terminals[id]?.accentColor ?? null;
			// `{ echo: false }` skips both echoes below entirely — for a write
			// that must never round-trip to the backend regardless of whether it
			// "changed" (the auto-close countdown's cosmetic "(5s)" name suffix
			// is the motivating case: relying on `sessionId` already being
			// nulled first to suppress the echo was fragile — any reordering of
			// that write relative to this one broke it silently).
			if (options?.echo !== false) {
				if ("name" in data) {
					const sessionId = state.terminals[id]?.sessionId;
					const name = data.name ?? null;
					const isCustom = state.terminals[id]?.nameIsCustom ?? false;
					const synced = JSON.stringify([sessionId, name, isCustom]);
					if (sessionId && syncedNames.get(id) !== synced) {
						syncedNames.set(id, synced);
						rpc("set_session_name", { sessionId, name, isCustom }).catch(() => {
							// A failed sync must not suppress the next attempt.
							if (syncedNames.get(id) === synced) syncedNames.delete(id);
						});
					}
				}
				// Echo guard for the accent color: the backend's
				// `session-accent-color-changed` event (tmux
				// `set-option ... *-border-style`) flows through this same
				// `update()`, and echoing it straight back unconditionally would
				// re-trigger the backend's own emit — the ping-pong class of bug the
				// name dedup above exists to prevent.
				if ("accentColor" in data && nextAccentColor !== prevAccentColor) {
					const sessionId = state.terminals[id]?.sessionId;
					if (sessionId) {
						rpc("set_session_accent_color", {
							sessionId,
							color: nextAccentColor,
						}).catch(() => {});
					}
				}
			}
		},

		/** Update session ID */
		setSessionId(id: string, sessionId: string | null): void {
			if (!has(id)) return;
			const prev = state.terminals[id]?.sessionId;
			if (prev) sessionToTerminal.delete(prev);
			if (sessionId) sessionToTerminal.set(sessionId, id);
			batch(() => {
				setState("terminals", id, "sessionId", sessionId);
				if (sessionId) consumePendingAlias(id, sessionId);
			});
		},

		/** Apply a backend-assigned alias for a PTY session. The race-safe entry
		 *  point for `term-alias-assigned`: if the session isn't bound to a
		 *  terminal yet (setSessionId/add/register haven't run), the alias is
		 *  retained and applied the instant the bind is made, instead of being
		 *  silently dropped. Callers should use this instead of resolving the
		 *  terminal id themselves via getTerminalForSession. */
		applyAlias(sessionId: string, alias: string): void {
			const termId = sessionToTerminal.get(sessionId);
			if (termId && has(termId)) {
				setState("terminals", termId, "alias", alias);
				return;
			}
			pendingAliases.set(sessionId, alias);
		},

		/** Drop an alias retained for a session that closed before any tab bound it. */
		forgetPendingAlias(sessionId: string): void {
			pendingAliases.delete(sessionId);
		},

		/** Apply a `session-renamed` event straight from the backend. Never echoes
		 *  back via `update()`'s `set_session_name` sync — a `session-renamed`
		 *  payload IS the backend's authoritative state, so there's nothing to
		 *  round-trip. See `update()`'s echo-guard comment for the ping-pong this
		 *  prevents. This is also how a rename made in ANOTHER window/client
		 *  arrives (IPC/HTTP `set_session_name` emits once per real change), and
		 *  the originating window's own copy is a no-op here.
		 *  A `null` name means the backend cleared its explicit name (e.g. an empty
		 *  tmux `select-pane -T`): keep the tab's current label and apply only
		 *  `isCustom`, so OSC titles may take the tab over again.
		 *
		 *  One exception: a menu launch keeps its own title until the agent is
		 *  ready. An automatic title that arrives earlier is dropped, and the kept
		 *  name is sent back so the backend does not hold on to the dropped one. */
		applyBackendRename(sessionId: string, name: string | null, isCustom: boolean): void {
			const termId = sessionToTerminal.get(sessionId);
			if (!termId || !has(termId)) return;
			const terminal = state.terminals[termId];
			if (name !== null && terminal.launchTitlePending && !isCustom) {
				if (name === terminal.name) return;
				syncedNames.delete(termId);
				actions.update(termId, { name: terminal.name });
				return;
			}
			actions.update(termId, { ...(name != null ? { name } : {}), nameIsCustom: isCustom }, { echo: false });
		},

		/** Apply a `session-accent-color-changed` event straight from the backend.
		 *  Same non-echoing shape as `applyBackendRename`, for the identical
		 *  ping-pong reason — see `update()`'s echo-guard comment. */
		applyBackendAccentColor(sessionId: string, color: string | null): void {
			const termId = sessionToTerminal.get(sessionId);
			if (!termId || !has(termId)) return;
			actions.update(termId, { accentColor: color }, { echo: false });
		},

		/** Record the repo that owns this terminal (null = no registered repo does).
		 *  Set from the resolver at assignment time; never from the focused repo. */
		setRepoPath(id: string, repoPath: string | null): void {
			if (!has(id)) return;
			setState("terminals", id, "repoPath", repoPath);
		},

		/** Update last relevant user prompt */
		setLastPrompt(id: string, prompt: string | null): void {
			if (!has(id)) return;
			setState("terminals", id, "lastPrompt", prompt);
		},

		/** Update the orchestrator-supplied PTY task description. */
		setPtyDescription(id: string, description: string | null): void {
			if (!has(id)) return;
			setState("terminals", id, "ptyDescription", description);
		},

		/** Set suggested follow-up actions (timer-free — overlay handles visibility timeout) */
		setSuggestedActions(id: string, items: string[]): void {
			if (!has(id)) return;
			setState("terminals", id, "suggestedActions", items);
		},

		/** Dismiss suggested actions for a specific terminal */
		dismissSuggestedActions(id: string): void {
			if (!has(id)) return;
			setState("terminals", id, "suggestedActions", null);
			setState("terminals", id, "suggestDismissed", true);
		},

		/** OSC 133: Handle shell integration marker.
		 *  A=prompt start, B=command start, C=pre-execution, D=command finished.
		 *  `line` is the eviction-stable all-time row (total_scrolled + cursorY) when the marker was processed.
		 *  `promptText` (only ever set on "A", from the backend's turn-level idle→busy edge)
		 *  is the submitted prompt text — see `CommandBlock.promptText`.
		 *  `onAltScreen` is true when THIS marker's `line` was recorded while the
		 *  alternate screen buffer was active (see `CommandBlock.onAltScreen`).
		 *  OR'd onto the block's existing flag on "B"/"C"/"D" rather than
		 *  overwritten, so a block tainted by even one alt-screen marker stays
		 *  tainted even if a later marker for the same block lands back on the
		 *  primary screen — any one invalid row makes the whole block's
		 *  row-anchored rendering unsafe. */
		handleOsc133(
			id: string,
			type: string,
			line: number,
			exitCode?: number,
			promptText?: string | null,
			onAltScreen = false,
			fromTranscriptDump = false,
			newDumpGeneration = false,
		): void {
			const term = state.terminals[id];
			if (!term) return;
			const now = Date.now();

			switch (type) {
				case "A": {
					// `[` re-dumps Claude Code's entire transcript from scratch every
					// time it's pressed — `newDumpGeneration` marks the first block of a
					// fresh dump (see synthesize_transcript_dump_block_events's doc
					// comment), so prune every block left over from the PREVIOUS dump
					// (including a still-open activeBlock) before anything else, rather
					// than piling up a second, overlapping copy of the same blocks.
					if (newDumpGeneration) {
						setState("terminals", id, "commandBlocks", (prev) => prev.filter((b) => !b.fromTranscriptDump));
						// A completed dump-1 block can still be sitting in the RAF-batched
						// flush buffer (see _scheduleOsc133Flush) rather than already in
						// commandBlocks — pruning only the latter would let it slip through
						// once that pending flush runs, right after this prune.
						const pending = _osc133Pending.get(id);
						if (pending?.length) {
							const kept = pending.filter((b) => !b.fromTranscriptDump);
							if (kept.length) _osc133Pending.set(id, kept);
							else _osc133Pending.delete(id);
						}
					}
					// Prompt start — begin a new block. If there's already an active block
					// without a D marker (e.g. Ctrl+C), finalize it — unless it's a stale
					// dump block this generation bump just pruned, in which case it must
					// be discarded, not resurrected into commandBlocks.
					if (term.activeBlock) {
						if (newDumpGeneration && term.activeBlock.fromTranscriptDump) {
							setState("terminals", id, "activeBlock", null);
						} else {
							const completed: CommandBlock = { ...term.activeBlock, endedAt: now };
							_osc133Pending.get(id)?.push(completed) ?? _osc133Pending.set(id, [completed]);
							_scheduleOsc133Flush(id);
						}
					}
					setState("terminals", id, "activeBlock", {
						promptLine: line,
						commandLine: null,
						executionLine: null,
						endLine: null,
						exitCode: null,
						startedAt: now,
						endedAt: null,
						promptText: promptText ?? null,
						onAltScreen,
						fromTranscriptDump,
					});
					break;
				}
				case "B": {
					if (term.activeBlock) {
						setState("terminals", id, "activeBlock", {
							...term.activeBlock,
							commandLine: line,
							onAltScreen: term.activeBlock.onAltScreen || onAltScreen,
						});
					}
					break;
				}
				case "C": {
					if (term.activeBlock) {
						setState("terminals", id, "activeBlock", {
							...term.activeBlock,
							executionLine: line,
							onAltScreen: term.activeBlock.onAltScreen || onAltScreen,
						});
					}
					// Record that a real command executed (not a bare prompt redraw).
					// Monotonic and never evicted, so onBusyToIdle can tell genuine work
					// apart from sleep/wake / prompt-redraw false-busy.
					setState("terminals", id, "lastCommandExecAt", now);
					break;
				}
				case "D": {
					if (term.activeBlock) {
						const completed: CommandBlock = {
							...term.activeBlock,
							endLine: line,
							exitCode: exitCode ?? null,
							endedAt: now,
							onAltScreen: term.activeBlock.onAltScreen || onAltScreen,
						};
						_osc133Pending.get(id)?.push(completed) ?? _osc133Pending.set(id, [completed]);
						_scheduleOsc133Flush(id);
						setState("terminals", id, "activeBlock", null);
					}
					break;
				}
			}
		},

		/** Record an absolute line where the user submitted a prompt (UserInput.line
		 *  from the OSC 7770 state=prompt hook). Drives the green scrollbar marker.
		 *  Ignores negative lines (keystroke-reconstructed UserInput has no grid row)
		 *  and dedups consecutive repeats (a prompt redraw can re-fire busy on the same
		 *  row). Capped at MAX_BLOCKS, mirroring commandBlocks eviction. */
		addUserPromptLine(id: string, line: number): void {
			if (!has(id) || line < 0) return;
			setState("terminals", id, "userPromptLines", (prev) => {
				if (prev.at(-1)! === line) return prev;
				const next = [...prev, line];
				return next.length > MAX_BLOCKS ? next.slice(-MAX_BLOCKS) : next;
			});
		},

		/** Fold or unfold one command block.
		 *
		 *  The `blockFoldingEnabled` gate lives here rather than in the callers
		 *  because there are two of them — CanvasTerminal's own Cmd+Shift+.
		 *  branch and `toggleNearestCommandBlock` behind the `block-fold-toggle`
		 *  action (shortcut and command palette) — and only the first used to
		 *  check it, so the Settings toggle appeared to do nothing. One check at
		 *  the point both paths converge on cannot be forgotten by a third.
		 *
		 *  Blocks folded before the setting was turned off stay folded: this
		 *  disables the control, and silently expanding history on a settings
		 *  change is the worse surprise. */
		toggleBlockFold(id: string, promptLine: number): void {
			if (!blockFoldingEnabled()) return;
			const term = state.terminals[id];
			if (!term) return;
			const next = new Set(term.foldedBlocks);
			if (next.has(promptLine)) {
				next.delete(promptLine);
			} else {
				next.add(promptLine);
			}
			setState("terminals", id, "foldedBlocks", next);
		},

		/** Flip the answers-only view of one terminal (button / `answers-only` action). */
		toggleAnswersOnly(id: string | null = state.activeId): void {
			const term = id ? state.terminals[id] : undefined;
			if (!id || !term) return;
			setState("terminals", id, "answersOnly", !term.answersOnly);
		},

		/** Switch one terminal between its grid ("cli") and the transcript view ("chat"). */
		setViewMode(id: string, mode: TerminalViewMode): void {
			if (!has(id)) return;
			setState("terminals", id, "viewMode", mode);
		},

		/** Update agent-declared intent (via intent: token) */
		setAgentIntent(id: string, intent: string | null): void {
			if (!has(id)) return;
			setState("terminals", id, "agentIntent", intent);
		},

		/** Update font size (zoom) */
		setFontSize(id: string, fontSize: number): void {
			if (!has(id)) return;
			setState("terminals", id, "fontSize", fontSize);
		},

		/** Update question context only. Activity and badges remain snapshot-owned. */
		setAwaitingInput(id: string, type: TerminalData["awaitingInput"], confident = false): void {
			if (!has(id)) return;
			batch(() => {
				setState("terminals", id, "awaitingInput", type);
				setState("terminals", id, "awaitingInputConfident", confident);
			});
		},

		/** Clear terminal awaiting input state */
		clearAwaitingInput(id: string): void {
			if (!has(id)) return;
			batch(() => {
				setState("terminals", id, "awaitingInput", null);
				setState("terminals", id, "awaitingInputConfident", false);
			});
		},

		/** Check if any terminal is awaiting input */
		hasAwaitingInput(): boolean {
			return Object.values(state.terminals).some(
				(t) => t.sessionActivity === "question" || t.sessionActivity === "error",
			);
		},

		/** Get all terminals awaiting input */
		getAwaitingInputIds(): string[] {
			return Object.entries(state.terminals)
				.filter(([_, t]) => t.sessionActivity === "question" || t.sessionActivity === "error")
				.map(([id]) => id);
		},

		/** Get terminal by ID */
		get(id: string): TerminalState | undefined {
			return state.terminals[id];
		},

		/** Get the terminal ID for a PTY session, or null if not found */
		getTerminalForSession(sessionId: string): string | null {
			return sessionToTerminal.get(sessionId) ?? null;
		},

		/** Tag for a sub-agent PTY: the spawning agent's tab name, "external agent" when that
		 *  parent has no tab here (external caller, closed tab), null when the
		 *  terminal was not spawned by an agent. Read live, so a parent rename follows. */
		getSubAgentTag(id: string): string | null {
			const parent = state.terminals[id]?.parentSession;
			if (!parent) return null;
			const parentTerm = Object.values(state.terminals).find((t) => t.sessionId === parent || t.tuicSession === parent);
			return parentTerm?.name ?? "external agent";
		},

		/** Get the agentType for a PTY session, or null if not found */
		getAgentTypeForSession(sessionId: string): string | null {
			const termId = sessionToTerminal.get(sessionId);
			if (!termId) return null;
			return state.terminals[termId]?.agentType ?? null;
		},

		/** Get active terminal */
		getActive(): TerminalState | undefined {
			return state.activeId ? state.terminals[state.activeId] : undefined;
		},

		/** The most recently active terminal other than the current one ("return to last terminal"). */
		getPreviousActiveId(): string | null {
			return state.history.find((id) => id !== state.activeId) ?? null;
		},

		/** Terminal one step back / forward in the history, or null at the ends. */
		getHistoryTarget(direction: "back" | "forward"): string | null {
			if (direction === "back" && state.awayFromCursor) return state.history[state.historyCursor] ?? null;
			return state.history[state.historyCursor + (direction === "back" ? 1 : -1)] ?? null;
		},

		/**
		 * Record that a model-driven open (ui tab, file or markdown open) moved the view to
		 * another repository, so Back returns to the terminal that was on screen.
		 */
		noteModelNavigation(): void {
			if (state.history[state.historyCursor]) setState("awayFromCursor", true);
		},

		/**
		 * Move the history cursor one step and return the terminal to show, or null at the end.
		 * The caller then activates it; setActive recognises it as the cursor entry and keeps order.
		 */
		stepHistory(direction: "back" | "forward"): string | null {
			if (direction === "back" && state.awayFromCursor) {
				setState("awayFromCursor", false);
				return state.history[state.historyCursor] ?? null;
			}
			const step = direction === "back" ? 1 : -1;
			const id = state.history[state.historyCursor + step] ?? null;
			if (id) setState("historyCursor", state.historyCursor + step);
			return id;
		},

		/** Find the best terminal with an active PTY session: active > lastActive > any. */
		findTerminalWithSession(): { sessionId: string; agentType: string | null } | null {
			for (const id of [state.activeId, state.lastActiveId]) {
				if (!id) continue;
				const t = state.terminals[id];
				if (t?.sessionId) return { sessionId: t.sessionId, agentType: t.agentType ?? null };
			}
			for (const id of Object.keys(state.terminals)) {
				const t = state.terminals[id];
				if (t?.sessionId) return { sessionId: t.sessionId, agentType: t.agentType ?? null };
			}
			return null;
		},

		/** Get all terminal IDs */
		getIds(): string[] {
			return Object.keys(state.terminals);
		},

		/** The terminal tab driving a backend PTY session, or undefined once it
		 *  is closed. Backend events carry session ids, tabs are keyed by their
		 *  own id, so every "the backend means this tab" lookup goes through here. */
		findBySessionId(sessionId: string): string | undefined {
			return Object.keys(state.terminals).find((id) => state.terminals[id]?.sessionId === sessionId);
		},

		/** Get terminal count */
		getCount(): number {
			return Object.keys(state.terminals).length;
		},

		/** Default name for the next terminal tab */
		nextDefaultName(): string {
			return `Terminal ${Object.keys(state.terminals).length + 1}`;
		},

		/** Debounced busy: true while shellState is "busy" and for 2s after it transitions to idle */
		isBusy(id: string): boolean {
			return state.debouncedBusy[id] ?? false;
		},

		/** `isBusy` OR Claude's own hook-declared background work (`declaredBackgroundWork`) —
		 *  the same "still working despite an idle shell" signal `effectiveActivityState`
		 *  treats as authoritative over the idle-shell carve-out (see that function's doc
		 *  comment in `activitySnapshot.ts`). Any status indicator that used to derive
		 *  busy/idle from `isBusy`/`shellState` alone (sidebar dots, tab dots, the floating
		 *  terminal's status pill) must read this instead, or it
		 *  silently renders/treats a session as idle while Claude has declared it's still
		 *  waiting on background work. Deliberately does NOT also fold in the plain
		 *  OS-heuristic `backgroundWork` field: that one keeps its idle-shell carve-out (a
		 *  Codex-left-running dev server must not latch "working" forever), matching
		 *  `effectiveActivityState`. */
		isWorking(id: string): boolean {
			return (state.debouncedBusy[id] ?? false) || (state.terminals[id]?.declaredBackgroundWork ?? false);
		},

		/** True if the shell has completed its initial startup (reached idle at least once).
		 *  Used to distinguish "busy from .zshrc startup" from "busy from a user-launched process". */
		hasReachedIdle(id: string): boolean {
			return reachedIdleSet.has(id);
		},

		/** True if any terminal has a debounced busy state */
		isAnyBusy(): boolean {
			return Object.values(state.debouncedBusy).some(Boolean);
		},

		/** True if any terminal is busy per `isWorking` (debounced busy, or declared
		 *  background work despite an idle shell) — see that method's doc comment.
		 *  Callers gating something on "is any session still doing something" (e.g.
		 *  sleep prevention) should use this instead of `isAnyBusy`, or they stop
		 *  protecting a session the moment its shell goes idle even though Claude
		 *  declared it's still waiting on background work. */
		isAnyWorking(): boolean {
			return Object.keys(state.terminals).some(
				(id) => (state.debouncedBusy[id] ?? false) || (state.terminals[id]?.declaredBackgroundWork ?? false),
			);
		},

		/** Duration in ms of the current (or last) busy cycle. 0 if never busy. */
		getBusyDuration(id: string): number {
			// If currently busy (no frozen duration yet), compute live
			const since = busySinceMap.get(id);
			const frozen = busyDurationMap.get(id);
			if (frozen != null) return frozen;
			if (since != null) return Date.now() - since;
			return 0;
		},

		/** Register a callback fired when a terminal transitions from debounced-busy to idle.
		 *  Callback receives (terminalId, busyDurationMs). */
		onBusyToIdle(callback: (id: string, durationMs: number) => void): () => void {
			busyToIdleCallbacks.push(callback);
			return () => {
				const idx = busyToIdleCallbacks.indexOf(callback);
				if (idx >= 0) busyToIdleCallbacks.splice(idx, 1);
			};
		},

		/** Register a callback fired when a terminal transitions from idle to busy (debounced).
		 *  Only fires on genuine new busy cycles — not cooldown re-entries. */
		onIdleToBusy(callback: (id: string) => void): () => void {
			idleToBusyCallbacks.push(callback);
			return () => {
				const idx = idleToBusyCallbacks.indexOf(callback);
				if (idx >= 0) idleToBusyCallbacks.splice(idx, 1);
			};
		},

		/** Register a callback fired when a terminal is removed.
		 *  Used by globalWorkspaceStore to auto-unpromote without direct coupling. */
		onRemove(callback: (id: string) => void): () => void {
			onRemoveCallbacks.push(callback);
			return () => {
				const idx = onRemoveCallbacks.indexOf(callback);
				if (idx >= 0) onRemoveCallbacks.splice(idx, 1);
			};
		},

		/** Register a callback fired when a plain interactive shell (no agent) exits.
		 *  App wires this to close the tab — a dead shell shouldn't linger as a
		 *  grey "exited" dot. Agent sessions are NOT routed here; they keep the tab. */
		onShellExit(callback: (id: string) => void): () => void {
			shellExitCallbacks.push(callback);
			return () => {
				const idx = shellExitCallbacks.indexOf(callback);
				if (idx >= 0) shellExitCallbacks.splice(idx, 1);
			};
		},

		/** Record whether a mounted `Terminal` holds this tab's PTY exit
		 *  subscription (see `ptyExitWatched`). */
		setPtyExitWatched(id: string, watched: boolean): void {
			if (watched) ptyExitWatched.add(id);
			else ptyExitWatched.delete(id);
		},

		/** Whether a mounted `Terminal` will handle this tab's PTY exit itself. */
		isPtyExitWatched(id: string): boolean {
			return ptyExitWatched.has(id);
		},

		/** Fire the shell-exit callbacks for a terminal whose plain shell ended.
		 *  Called by Terminal.tsx's pty-exit handler (the single owner of local
		 *  session-exit handling). */
		notifyShellExit(id: string): void {
			for (const cb of shellExitCallbacks) cb(id);
		},

		/** Mark a tab as detached to a floating window */
		detach(tabId: string, windowLabel: string): void {
			setState("detachedWindows", tabId, windowLabel);
		},

		/** Un-mark a tab as detached (called when floating window closes) */
		reattach(tabId: string): void {
			setState(
				produce((s) => {
					delete s.detachedWindows[tabId];
				}),
			);
		},

		/** Check if a tab is currently detached */
		isDetached(tabId: string): boolean {
			return state.detachedWindows[tabId] !== undefined;
		},

		/** Get all non-detached terminal IDs */
		getAttachedIds(): string[] {
			return Object.keys(state.terminals).filter((id) => state.detachedWindows[id] === undefined);
		},

		/** Record last PTY output timestamp without triggering reactive graph */
		touchLastDataAt(id: string, ts: number): void {
			lastDataAtMap.set(id, ts);
			startLastDataAtFlush();
		},

		/** Read last PTY output timestamp (non-reactive, for ActivityDashboard) */
		getLastDataAt(id: string): number | null {
			return lastDataAtMap.get(id) ?? state.terminals[id]?.lastDataAt ?? null;
		},

		/** Revision of the last shell-state event for snapshot freshness checks. */
		getShellStateRevision(id: string): number | null {
			return state.terminals[id]?.shellStateRevision ?? null;
		},

		/** Flush all pending lastDataAt values to the reactive store */
		flushLastDataAt(): void {
			if (lastDataAtMap.size === 0) return;
			batch(() => {
				for (const [id, ts] of lastDataAtMap) {
					if (state.terminals[id]) setState("terminals", id, "lastDataAt", ts);
				}
			});
		},
	};

	return {
		state,
		family,
		...actions,
		_testCancelPendingTimers(): void {
			for (const timer of cooldownTimers.values()) clearTimeout(timer);
			cooldownTimers.clear();
			if (lastDataAtFlushTimer) {
				clearInterval(lastDataAtFlushTimer);
				lastDataAtFlushTimer = null;
			}
		},
	};
}

export const terminalsStore = createTerminalsStore();

// Terminals own a pane but don't go through createTabManager, so register the
// deactivator by hand — otherwise opening a diff/markdown/editor tab would leave
// the terminal pane active underneath it. Uses setActive(null), not a raw state
// write, so the visibility RPC for the terminal we're leaving still fires.
registerPaneDeactivator("terminals", () => terminalsStore.setActive(null));

// Adopted remote sessions carry their owning connection even outside a repo.
// For tabs without one, use the repo owner, falling back to cwd while repo
// ownership reconciliation is pending.
// `untrack` for the same reason as the repo lookup: this runs inside whichever
// effect made the call, and reading the terminal would otherwise subscribe that
// effect to it.
setSessionConnectionLookup((sessionId) =>
	untrack(() => {
		const terminalId = terminalsStore.getTerminalForSession(sessionId);
		const terminal = terminalId ? terminalsStore.get(terminalId) : undefined;
		return terminal?.connectionId ?? getRepoConnection(terminal?.repoPath ?? terminal?.cwd ?? null);
	}),
);
