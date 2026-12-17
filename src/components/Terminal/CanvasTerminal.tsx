import { type Component, createEffect, createSignal, onCleanup, onMount, Show, untrack } from "solid-js";
import { usePty } from "../../hooks/usePty";
import { lastMenuActionTime } from "../../menuDedup";
import { isLinkModifier, isMacOS, isWindows } from "../../platform";
import { pluginRegistry } from "../../plugins/pluginRegistry";
import { uploadAttachment } from "../../services/uploadAttachment";
import { appLogger } from "../../stores/appLogger";
import { designModeBrowsers } from "../../stores/designMode";
import { initLinkModifier, linkModifierHeld } from "../../stores/linkModifier";
import { settingsStore } from "../../stores/settings";
import { reclaimParkedTerminal } from "../../stores/terminalOwnership";
import { rowAnchoredBlocks, terminalsStore } from "../../stores/terminals";
import { toastsStore } from "../../stores/toasts";
import { isTauri } from "../../transport";
import { getSessionConnection } from "../../transportRuntime";
import { findBlockAtViewport, findFoldTargetAtViewport, foldRange } from "../../utils/blockFold";
import { pickBlock } from "../../utils/blockNav";
import { filterMatchesToBlock, resolveScopedBlock } from "../../utils/blockSearchFilter";
import { pasteToPty } from "../../utils/bracketedPaste";
import { writeClipboard, writeClipboardAsync } from "../../utils/clipboard";
import { isHandlerLink } from "../../utils/handlerLink";
import { ensureKeyboardViewportTracking, keyboardOcclusion } from "../../utils/keyboardViewport";
import { handleOpenUrl, openConfirmedLink } from "../../utils/openUrl";
import { assignTabToActiveGroup } from "../../utils/paneTabAssign";
import { isImagePaste, pastedImageFiles } from "../../utils/pastedImage";
import { isPerfDebug } from "../../utils/perfDebug";
import { markPerf, noteFrameRequest } from "../../utils/perfTrace";
import { getShellFamily, sendCommand, shouldAutoSubmitSuggestion } from "../../utils/sendCommand";
import { stripAnswerMarkers } from "../../utils/stripAnswerMarkers";
import { escapeTerminalPath } from "../../utils/terminalPath";
import { applyPinchFontDelta } from "../../utils/terminalZoom";
import { formatElapsedShort } from "../../utils/time";
import { askAiAboutText } from "../AIChatPanel/contextMenuActions";
import { ContextMenu, createContextMenu } from "../ContextMenu/ContextMenu";
import { AnswersPanel } from "./AnswersPanel";
import { type AnswersTurn, newTurnCache, readAnswersHistory, readTurnRows, sameAnswersHistory } from "./answersTurn";
import { createCanvasTerminalBindings } from "./canvasTerminalBindings";
import { type ClickCounterState, classifyClick, decideMousedownSelection } from "./canvasTerminalGestures";
import { canToggleFold, gutterMarkKind, gutterZoneAt } from "./canvasTerminalGutter";
import { canvasToGrid as canvasToViewport, lastGridColForRect, sgrMouseSequence } from "./canvasTerminalInputGeometry";
import {
	createCanvasLinkController,
	createLinkPressTracker,
	isOverSpan,
	linkCovers,
	linkModifierEffectDecision,
	linkVisuals,
	shouldOpenOnClick,
	shouldResolveLinkHoverOnMove,
	shouldSkipMouseReportForLink,
	spanAt,
} from "./canvasTerminalLinks";
import {
	cachedMarkerSnapshot,
	createCanvasMarkerPlanner,
	MARKER_LOOKBACK_ROWS,
	MARKER_PREFIX_BUDGET,
	type MarkerPlan,
	markerPromptReadAction,
	markerPromptStart,
	type PromptBoundary,
	readMarkerPromptBoundary,
} from "./canvasTerminalMarkers";
import { paintCursor, paintSearchHighlights, paintSelection, syncImePosition, thumbFor } from "./canvasTerminalPaint";
import { createCanvasScrollController, gestureAccelFactor, ROW_CACHE_CHUNK } from "./canvasTerminalScroll";
import {
	buildSmartSelectionWindow,
	commitSelectionCopy,
	createCanvasSearchController,
	createCanvasSelectionController,
	createWordBoundaryResolver,
	extendSelectionDrag,
	type SelectionPoint,
	selectionRowToGridRow,
	selectionRowToViewport,
	shouldValidateSelectionSnapshot,
	viewportRowToSelectionRow,
	type WordBoundaryFn,
	wordBoundsAt,
} from "./canvasTerminalSelection";
import {
	getLocalSelectionText,
	type HoveredLink,
	hoverSignature,
	logicalCellToStringOffset,
	logicalRows,
	logicalStringSpanToCells,
	readProjectedSelectionText,
	rowStringSpanToCells,
	underlinedText,
	underlinedTextAt,
} from "./canvasTerminalText";
import { installTouchHandlers } from "./canvasTerminalTouch";
import { createTransport, type TerminalTransport, toBinaryPayload } from "./canvasTerminalTransport";
import {
	type CellMetrics,
	type CursorShape,
	cellText,
	clampRowRangeToViewport,
	createFrameStarvationWatchdog,
	createHiddenAckThrottle,
	createLeadingThrottle,
	type DecodedFrame,
	type DecodedRow,
	decideFrameGrid,
	decideSizeReclaim,
	decodeBinaryFrame,
	decodeStyledRange,
	GUTTER_PX,
	gridDimsForBox,
	HIDDEN_ACK_INTERVAL_MS,
	installFrameRows,
	motionReportButton,
	reconcileDelay,
	rowText,
	type StyledRange,
	shouldFireReconcile,
	shouldForwardMouseGesture,
	snapLineHeight,
	textSpanToCellRanges,
	utf16SpanToCellRange,
} from "./canvasTerminalUtils";
import {
	createWheelNotchState,
	quantizeWheelNotches,
	resetWheelNotch,
	WHEEL_GESTURE_END_MS,
	wheelDeltaToPixels,
} from "./canvasTerminalWheel";
import { installFrameTimingDebugHook, isFrameTimingEnabled, recordFrameTiming, resetFrameTiming } from "./frameTiming";
import {
	dumpFrameWorkload,
	isFrameWorkloadEnabled,
	recordWorkloadArrival,
	recordWorkloadPaint,
	recordWorkloadVisibility,
} from "./frameWorkload";
import { acquireCache, getSharedMetrics, invalidateGlyphCache, releaseCache } from "./glyphCache";
import { createGridRenderer, type GridRenderer } from "./gridRenderer";
import { ImageLayer, type ImagePlacement } from "./imageLayer";
import { modifiedKeySequence } from "./kittyKeyboard";
import { filePathRegex, fileUrlRegex, matchWebUrls } from "./linkProvider";
import { buildScrollbarMarksHtml, scrollbarMarksKey, shouldShowScrollbar } from "./scrollbarMarks";
import { trackClickOffset } from "./scrollbarThumb";
import { findSmartMatches, SMART_SELECTION_RADIUS, type SmartMatch } from "./smartSelection";
import {
	type BackgroundCommandOutcome,
	backgroundFailureMessage,
	runSmartSelectionAction,
	type SmartSelectionActionDeps,
} from "./smartSelectionActions";
import { resolveSmartSelectionRules } from "./smartSelectionDefaults";
import { pickLinkClickRule, selectMenuMatches, typesIntoTerminal } from "./smartSelectionMenu";
import type { SmartSelectionAction as SmartSelectionActionType } from "./smartSelectionTypes";
import {
	ANSWER_MARKER_RE,
	answerOverlayKey,
	INTENT_HIGHLIGHT_RE,
	paintOverlayBlocks,
	SUGGEST_ANCHOR_RE,
} from "./suggestOverlay";
import {
	altSequenceFromCode,
	createCompositionState,
	isGlobalShortcutPassthrough,
	isPointerInsideRect,
	keyToSequence,
	shouldReportMouseUp,
} from "./terminalInput";
import { cssColorToRgb, publishTerminalPalette } from "./terminalPalette";
import { openTerminalPathLink } from "./terminalPathLink";
import { queueTerminalScroll } from "./terminalScrollQueue";
import { ViewportProjection } from "./viewportProjection";
import { latestIntersectionVisibility, retryUntilMeasured, SIZE_RETRY_MAX_FRAMES } from "./visibilityLifecycle";

// Re-export for external consumers
export type { CellMetrics, CursorShape, DecodedFrame };

export interface CanvasTerminalRef {
	focus: () => void;
	refresh: () => void;
	resubscribe: () => Promise<void>;
	/** True when another instance of this session has taken the grid channel. */
	lostGrid: () => boolean;
	getSelectionText: () => string;
	searchFind: (query: string, blockScope?: boolean) => Promise<{ index: number; count: number; truncated?: boolean }>;
	searchNext: () => { index: number; count: number };
	searchPrev: () => { index: number; count: number };
	searchClear: () => void;
	/** Paste text with correct bracketed paste wrapping based on current terminal state */
	paste: (text: string) => void;
	/** Run a wheel event that landed outside the canvas (the CLI | Chat switch) through the canvas's own wheel path. */
	wheel: (e: WheelEvent) => void;
	/** Scroll the viewport to the nearest command block boundary in `direction`. */
	scrollToBlock: (direction: "previous" | "next") => void;
	/** Toggle fold on the command block nearest the viewport's vertical center. */
	toggleBlockFoldAtViewport: () => void;
}

export interface CanvasTerminalProps {
	ownsSessionEvents?: () => boolean;
	sessionId: string;
	terminalId: string;
	onOpenFilePath?: (path: string, line?: number, col?: number, openingRepoPath?: string) => void;
	onSearchOpen?: () => void;
	onSearchClose?: () => void;
	searchVisible?: boolean;
	onResume?: () => void;
	onResumeDismiss?: () => void;
	hasPendingResume?: boolean;
	/** True for an exit-sourced resume banner: click-only, stays until
	 *  dismissed — keys pass straight through, none of the Space/Enter-accept
	 *  or any-other-key-dismisses handling below applies. False (or absent)
	 *  for the restore-time banner, which keeps that existing behavior. */
	pendingResumeIsClickOnly?: boolean;
	onCwdChange?: (id: string, cwd: string) => void;
	onFocus?: () => void;
	onRef?: (ref: CanvasTerminalRef) => void;
	onBell?: () => void;
}

/** Shortest gap between two runs of the open search.
 *  A redrawing TUI emits frames far faster than a regex sweep over the whole
 *  scrollback is worth running, so the sweep is bounded to one per window —
 *  bounded, not postponed: waiting for the frames to stop meant never running. */
const SEARCH_REFRESH_THROTTLE_MS = 150;

const CanvasTerminal: Component<CanvasTerminalProps> = (props) => {
	let canvasRef!: HTMLCanvasElement;
	let overlayCanvasRef!: HTMLCanvasElement;
	let keyInputRef!: HTMLInputElement;
	let scrollbarRef!: HTMLDivElement;
	let scrollThumbRef!: HTMLDivElement;
	let overlayRef!: HTMLDivElement;
	let containerRef!: HTMLDivElement;
	// Smooth-scroll stage: wraps base + overlay canvases and gets a transient
	// translateY during a scroll gesture (snaps back to 0 on a line boundary).
	let stageRef!: HTMLDivElement;
	// Wraps the stage; gets a translateY to slide ONLY this terminal up so the
	// cursor stays visible above the on-screen keyboard on touch devices. Clipped
	// by containerRef's overflow:hidden; independent of the stage's scroll transform.
	let kbLiftRef!: HTMLDivElement;
	// Behind the base canvas: paints only the one row above and one below the
	// viewport, revealed as the stage slides. Never used for hit-testing.
	let overscanCanvasRef!: HTMLCanvasElement;
	// Inline images (color-tools plan, Phase 5 + z-order compositing): the
	// above-text layer (imageCanvasRef, z>=0 — iTerm2 always, Kitty by
	// default) sits between the glyph/background canvas and the cursor/
	// selection overlay, so an image occludes text underneath it but never
	// the overlay drawn on top. belowTextImageCanvasRef + glyphCanvasRef only
	// get painted into once `usesSplitCompositing` flips true (a session
	// registers its first z<0 placement) — see `switchToSplitCompositingIfNeeded`.
	// See `imageLayer.ts`'s doc comment for the full z-band design and scope.
	let imageCanvasRef!: HTMLCanvasElement;
	let ictx!: CanvasRenderingContext2D;
	let belowTextImageCanvasRef!: HTMLCanvasElement;
	let bictx: CanvasRenderingContext2D | null = null;
	let glyphCanvasRef!: HTMLCanvasElement;
	let gctx: CanvasRenderingContext2D | null = null;
	let glyphRenderer: GridRenderer | null = null;
	let imageLayer: ImageLayer | null = null;
	// Flips once (never back) the first time a placement with zIndex<0 is
	// seen — switches canvasRef from the fused bg+glyph paint to a
	// background-only paint, with glyphs moving to glyphCanvasRef and
	// belowTextImageCanvasRef painted in between. Cost of the split (two
	// canvas paints instead of one, two extra mostly-empty layers) is only
	// paid by sessions that actually use Kitty z<0 placements.
	let usesSplitCompositing = false;
	let ctx!: CanvasRenderingContext2D;
	let octx!: CanvasRenderingContext2D;
	let octxOverscan: CanvasRenderingContext2D | null = null;
	let overscanRenderer: GridRenderer | null = null;
	// Client-side styled-row cache for smooth scroll, keyed by the backend's
	// eviction-stable absolute row index (`historyBase + grid-relative`, where
	// historyBase counts lines already dropped from the history top). A physical line
	// keeps its key for life — even once the scrollback cap rotates — so a cached row
	// can never alias onto a different line and ghost/duplicate during a scroll.
	// `requestedChunks` dedupes background range prefetches.
	const scroll = createCanvasScrollController();
	const rowCache = scroll.rowCache;
	const requestedChunks = scroll.requestedChunks;
	// Per-gesture pixel accumulator for the app-forwarded wheel path (handleWheel below).
	// Lives for the pane's lifetime; reset on gesture-end, direction reversal, blur, and
	// primary/alternate screen swap — see the reset points next to its usages.
	const wheelNotch = createWheelNotchState();
	// Base-grid renderer (the canvas2d paint implementation). Created in onMount
	// once ctx exists.
	let gridRenderer!: GridRenderer;

	const [metrics, setMetrics] = createSignal<CellMetrics | null>(null);
	const [focused, setFocused] = createSignal(false);
	const isTouchDevice = navigator.maxTouchPoints > 0 || "ontouchstart" in window;
	let currentFrame: DecodedFrame | null = null;
	let lastDisplayOffset = -1;
	let lastAltScreen = false;
	let screenGeneration = 0;
	let lastScreenRows = -1;
	let lastScreenCols = -1;
	const search = createCanvasSearchController();
	// Live search query, kept so incoming frames can re-run it. Search matches are
	// anchored to ABSOLUTE rows, but a TUI (ink agents, vim, lazygit) rewrites the
	// live screen rows in place: the text under a highlight changes while the
	// highlight stays pinned, painting an orange box over cells that no longer
	// match. Rewritten rows drop their matches immediately; this re-search restores
	// the ones that still hit.
	let searchQuery = "";
	let searchBlockScope = false;
	/** The block "Search in Block" is actually scoped to, for `paintSearchScopeIndicator`
	 *  (issue #4) — resolved silently before this, with nothing telling the user which
	 *  block a block-scoped search landed on. */
	let scopedSearchBlock: import("../../utils/blockSearchFilter").BlockRange | null = null;
	/** Leading-edge, so a continuously redrawing TUI still refreshes the search.
	 *  A trailing debounce reset its timer on every frame and so never fired. */
	const searchRefresh = createLeadingThrottle(() => {
		// Nobody awaits this one, so it needs its own catch: the backend read
		// can reject (a closed session over HTTP, a failed blocking-pool task),
		// and an unhandled rejection from a timer is invisible until it isn't.
		// The matches simply stay as they were until the next frame retriggers.
		runSearchQuery(false).catch((e) => {
			appLogger.warn("terminal", "search refresh failed", { error: String(e) });
		});
	}, SEARCH_REFRESH_THROTTLE_MS);
	let cursorBlinkOn = true;
	let blinkInterval: ReturnType<typeof setInterval> | undefined;
	let blinkResetAt = 0;
	let unsubscribe: (() => void) | undefined;
	let resizeObserver: ResizeObserver | undefined;
	let visibilityObserver: IntersectionObserver | undefined;
	let lastResizeCols = 0;
	let lastResizeRows = 0;
	// Scrollbar track height (= canvas logical height), cached at remeasure so the
	// per-frame scroll path never reads scrollbarRef.clientHeight (a layout-forcing
	// read — same class as the documented getBoundingClientRect-per-frame P1).
	let scrollbarTrackHeight = 0;
	let transport: TerminalTransport | undefined;
	let invokeRef: ((cmd: string, args: Record<string, unknown>) => Promise<unknown>) | undefined;
	let rafId: number | undefined;
	// Render-scheduling stamp: when a repaint is first requested, the gap to the rAF
	// callback is the "sched" metric — scheduling latency under CPU load (0 = no
	// pending request). Gated by isFrameTimingEnabled().
	let mainDirtySince = 0;
	let resizeDebounce: ReturnType<typeof setTimeout> | undefined;
	// Disposer for the frame loop waiting on an unsized pane (see remeasure).
	let cancelSizeRetry: (() => void) | undefined;
	let dprMediaQuery: MediaQueryList | undefined;
	let dprChangeHandler: (() => void) | undefined;
	let cleanupTouch: (() => void) | undefined;
	let alive = true;
	const bindings = createCanvasTerminalBindings();
	const ipcErr = (cmd: string) => (e: unknown) =>
		appLogger.debug("terminal", `${cmd} failed`, { sessionId: props.sessionId, error: e });

	// Selection rows use eviction-stable indices (historyBase + grid-relative row)
	// so output cannot alias a selected line onto its replacement at the scrollback cap.
	const selection = createCanvasSelectionController();
	let selectionScrollTimer: ReturnType<typeof setInterval> | null = null;
	let selectionScrollDelta = 0;
	// Selection-drag coalescing (#9b13): cache the canvas rect once per drag and
	// collapse the repaint burst into one paint per frame via rAF — mirrors the
	// scroll/resize coalescing so raw mousemoves don't force a gBCR + full paint each.
	let selectionDragRect: DOMRect | null = null;
	let selectionRafId: number | undefined;
	let lastSelectionEvent: MouseEvent | null = null;

	// Link detection
	const linkController = createCanvasLinkController();
	const linkCache = linkController.rowCache;
	const STALE = Symbol("stale link lookup");
	let hoveredLink: HoveredLink | null = null;
	/** What the hovered link underlined when the probe resolved it; see pressSpanAt. */
	let hoveredSignature = "";
	const detectedLinks = linkController.detectedSpans;
	// Keep verified link identities across unrelated damage, not just their pixels.
	// Each accepted frame projects them onto its current logical rows before painting.
	const wrappedLinkSpans = linkController.wrappedSpans;
	type WrappedLinkSource = { startRow: number; index: number; text: string; before: string; after: string };
	let wrappedLinkSources: WrappedLinkSource[] = [];
	function clearDetectedLinks() {
		linkController.clearDetected();
		wrappedLinkSources = [];
	}
	// Last document-level mousemove seen while checking link hover — replayed by
	// the modifier-held effect below so pressing Cmd/Ctrl reveals the link under
	// the cursor immediately, without requiring the mouse to move.
	let lastLinkHoverEvent: MouseEvent | null = null;
	/** Which link decorations (dashed/solid underline, pointer cursor) apply right now. */
	function currentLinkVisuals() {
		return linkVisuals(settingsStore.state.linkActivation, linkModifierHeld());
	}

	// Link context menu: right-clicking a detected link offers Open / Copy link.
	// TUIC is UI-first — opening a link (e.g. a markdown file) is a primary action,
	// so plain left-click still opens; this menu adds a non-destructive way to copy
	// the target without opening it.
	type LinkTarget = { path: string; line?: number; col?: number };
	const linkMenu = createContextMenu();
	const [linkMenuTarget, setLinkMenuTarget] = createSignal<LinkTarget | null>(null);
	/** Every smart-selection rule match under the last right-click (best
	 *  first) — each rule's actions are merged into the same link-menu popup
	 *  as its own labelled group (see the JSX below and the "contextmenu"
	 *  listener). Cleared whenever the menu closes so a stale rule's actions
	 *  can't linger into an unrelated right-click. */
	const [smartMenuMatches, setSmartMenuMatches] = createSignal<ResolvedSmartMatch[]>([]);
	/** What the menu actually lists and underlines: built-in Copy-only groups are
	 *  dropped once anything more specific (another rule, or the link) is on offer. */
	const visibleSmartMenuMatches = () => selectMenuMatches(smartMenuMatches(), linkMenuTarget() !== null);

	const openLink = (link: LinkTarget) => {
		if (link.path.startsWith("http://") || link.path.startsWith("https://")) {
			handleOpenUrl(link.path);
		} else if (isHandlerLink(link.path)) {
			// An OSC 8 network or custom-scheme link: the owner confirms it before a handler opens it.
			void openConfirmedLink(link.path);
		} else {
			const path = link.path.startsWith("file://") ? link.path.slice(7) : link.path;
			if (!invokeRef) return;
			const termId = terminalsStore.getTerminalForSession(props.sessionId);
			const terminal = termId ? terminalsStore.get(termId) : undefined;
			const openingRepoPath = terminal?.repoPath ?? undefined;
			void openTerminalPathLink(
				path,
				terminal?.cwd || "",
				invokeRef,
				(absolutePath, line, col) => props.onOpenFilePath?.(absolutePath, line, col, openingRepoPath),
				link.line,
				link.col,
			);
		}
	};

	// The press claimed a span; what it opens is resolved now, at the pointer, by its
	// own lookup — neither `hoveredLink` nor the hover probe's staleness check.
	const linkPress = createLinkPressTracker();
	async function openLinkAt(row: number, col: number) {
		const link = await resolveLinkAt(row, col, () => !alive);
		if (link === STALE) {
			appLogger.debug("terminal", "link click: lookup went stale", { row, col });
		} else if (!link) {
			appLogger.debug("terminal", "link click: nothing resolved under the pointer", { row, col });
		} else if (!linkCovers(link, row, col)) {
			appLogger.debug("terminal", "link click: resolved link does not cover the pointer", { row, col, link });
		} else {
			appLogger.debug("terminal", "link click: opening", { row, col, path: link.path });
			openLink(link);
		}
	}
	/**
	 * The span a press at the cell belongs to: the dashed underline, or the link the hover
	 * probe resolved under the pointer (OSC 8 text, a path wrapped over rows) that the
	 * dashed underline does not cover. The hover is what showed the pointer cursor.
	 */
	function pressSpanAt(row: number, col: number): { colStart: number; colEnd: number } | undefined {
		const underlined = spanAt(detectedLinks.get(row), col);
		if (underlined || !hoveredLink || !linkCovers(hoveredLink, row, col)) return underlined;
		// An in-place redraw leaves the hover standing; it only counts while it underlines what it did.
		if (hoverSignature(rowMap, hoveredLink) !== hoveredSignature) return undefined;
		return (hoveredLink.spans ?? [hoveredLink]).find((sp) => sp.row === row && col >= sp.colStart && col < sp.colEnd);
	}
	const copyLink = (link: LinkTarget) => {
		const text = link.path.startsWith("file://") ? link.path.slice(7) : link.path;
		writeClipboard(text).catch(() => {});
	};

	const pty = usePty();

	function currentTerminalCwd(): string {
		const termId = terminalsStore.getTerminalForSession(props.sessionId);
		return (termId ? terminalsStore.get(termId)?.cwd : null) ?? "";
	}

	/** Real `SmartSelectionActionDeps` for this terminal — each a thin wrapper
	 *  around an existing utility, bound to the current session. Built fresh
	 *  per dispatch (cheap closures, not a hot path). */
	function smartSelectionActionDeps(): SmartSelectionActionDeps {
		return {
			copyToClipboard: (text) => writeClipboard(text),
			openUrl: handleOpenUrl,
			openFile: (pathSpec) => {
				// Optional trailing ":line" / ":line:col" — e.g. the dev-file-line-col rule's match.
				const parsed = /^(.+?)(?::(\d+))?(?::(\d+))?$/.exec(pathSpec);
				const path = parsed?.[1] ?? pathSpec;
				const line = parsed?.[2] ? Number(parsed[2]) : undefined;
				const col = parsed?.[3] ? Number(parsed[3]) : undefined;
				props.onOpenFilePath?.(path, line, col);
			},
			sendText: async (text, autoSubmitAllowed) => {
				const agentType = terminalsStore.getAgentTypeForSession(props.sessionId);
				const shellFamily = await getShellFamily(props.sessionId);
				const submit = autoSubmitAllowed && shouldAutoSubmitSuggestion(agentType, text);
				await sendCommand(
					async (data) => {
						await invokeRef?.("write_pty", { sessionId: props.sessionId, data });
					},
					text,
					agentType,
					shellFamily,
					submit,
					props.sessionId,
				);
			},
			runBackground: async (command, cwd, env) => {
				try {
					const outcome = (await invokeRef?.("run_background_command", {
						command,
						cwd: cwd || null,
						// A command with no placeholders has nothing to pass.
						env: Object.keys(env).length > 0 ? env : undefined,
						// The same shell a new terminal gets; null means the default.
						shell: settingsStore.state.shell ?? null,
					})) as BackgroundCommandOutcome | undefined;
					const problem = outcome ? backgroundFailureMessage(outcome) : null;
					if (problem) toastsStore.add("Command failed", problem, "warn");
				} catch (error) {
					toastsStore.add("Couldn't run command", error instanceof Error ? error.message : String(error), "warn");
				}
			},
			newTerminalShell: async () => {
				try {
					// The backend alone knows `$SHELL`, so a null setting ("use the default") is answered there.
					const answer = (await invokeRef?.("run_command_shell_support", {
						shell: settingsStore.state.shell ?? null,
					})) as { shell: string; supported: boolean } | undefined;
					if (answer && typeof answer.supported === "boolean") return answer;
				} catch (error) {
					appLogger.warn("terminal", "Could not check the shell for Run Command", { error });
				}
				// No answer means no assurance: refuse rather than type into a shell we know nothing about.
				return { shell: "your shell", supported: false };
			},
			onUnsupportedNewTerminalShell: (shell) => {
				toastsStore.add(
					"Can't run in a new terminal",
					`Run Command types its command line into the new terminal, which isn't safe to do for ${shell}. ` +
						"Choose “In the background” for this rule, or use bash, zsh, ksh, dash or sh as your shell.",
					"warn",
				);
			},
			onNewTerminalRefused: (reason) => {
				toastsStore.add(
					"Can't run in a new terminal",
					reason === "control_bytes"
						? "The text this rule uses contains a control character, which a terminal's line editor would act on instead of typing. Choose “In the background” for this rule."
						: "The command line is too long to type into a new terminal reliably. Choose “In the background” for this rule, or shorten the command.",
					"warn",
				);
			},
			runInNewTerminal: async (text) => {
				const canSpawn = await pty.canSpawn();
				if (!canSpawn) {
					toastsStore.add("Can't run in a new terminal", "Max sessions reached (50)", "warn");
					return;
				}
				const id = terminalsStore.add({
					sessionId: null,
					fontSize: settingsStore.state.defaultFontSize,
					name: terminalsStore.nextDefaultName(),
					cwd: currentTerminalCwd() || null,
					awaitingInput: null,
				});
				assignTabToActiveGroup(id, "terminal");
				terminalsStore.update(id, { pendingInitCommand: text });
				terminalsStore.setActive(id);
			},
			// Main's AI Chat (ego over ACP) is bound to a repository, not this terminal,
			// and connects lazily — so, like "Explain with AI", draft the text rather than send it.
			// Refuses (with a toast) while AI Chat is disabled.
			askAi: (text) => {
				askAiAboutText(text);
			},
			onBlockedUrl: (url) => {
				toastsStore.add("Blocked URL", `Disallowed scheme: ${url.slice(0, 80)}`, "warn");
			},
		};
	}

	/** A `SmartMatch` with its text-offset span already mapped to grid coordinates. */
	type ResolvedSmartMatch = SmartMatch & { startCoord: SelectionPoint; endCoord: SelectionPoint };

	/** Dispatch a smart-selection rule's action — Alt+double-click's default
	 *  action, or a context-menu item for any of a matched rule's actions. */
	function runSmartAction(action: SmartSelectionActionType, match: ResolvedSmartMatch): void {
		runSmartSelectionAction(
			action,
			{
				matchText: match.text,
				groups: match.groups,
				cwd: currentTerminalCwd(),
				user: undefined,
				host: undefined,
			},
			smartSelectionActionDeps(),
		).catch((error) => appLogger.warn("terminal", "Smart selection action failed", { error }));
	}

	// Cached CSS custom properties (re-read on remeasure, not every frame)
	let cachedBgDefault = "#1e1e1e";
	let cachedNeutralSurface = cachedBgDefault;
	let cachedFgDefault = "#d4d4d4";

	// Tracks cumulative gesture distance (px) to ramp the scroll acceleration factor.
	// Row index → row data lookup (persistent, updated incrementally)
	const rowMap = new Map<number, DecodedFrame["rows"][0]>();
	let viewportProjection = new ViewportProjection(rowMap);
	let projectedDisplayOffset = 0;
	function canvasToGrid(...args: Parameters<typeof canvasToViewport>) {
		const point = canvasToViewport(...args);
		let row = Math.min(viewportProjection.backendRow(point.row), Math.max(0, lastResizeRows - 1));
		while (row > 0 && viewportProjection.hidden.has(row)) row--;
		return { row, col: Math.min(viewportProjection.backendCol(row, point.col), Math.max(0, lastResizeCols - 1)) };
	}
	// Rows that arrived in the latest onFrame batch (drives incremental repaint)
	const pendingDirtyRows = new Set<number>();
	// When true, next paint must redraw everything (scroll, resize, clear)
	let fullRepaintNeeded = true;
	// When true, rows the marker plan reads above the viewport changed (a landed
	// lookback chunk or a raced prompt-boundary read): the next paint re-plans
	// markers instead of trusting the dirty-row prefilter. Pixels are not forced.
	let markerPlanStale = false;
	// A repaint requested this cycle with no dirty rows and no `keepPixels` keeps
	// its historical meaning: redraw the whole grid.
	let wholeRepaintRequested = false;
	let hidden = true;
	let lastHistorySize = -1;
	let lastHistoryBase = -1;
	let awaitingFullFrame = false;
	// How many grid frames this transport has delivered. The ack echoes it so Rust
	// can tell "the frontend caught up" from "a late ack for a frame the ticker
	// already gave up on" — without an id, the second one reopened the gate and
	// sent a burst at exactly the moment the frontend was behind. Reset with the
	// channel: (re)subscribing gives Rust a fresh gate counting from zero.
	let framesReceived = 0;

	function ackFrame() {
		transport?.ackFrame(framesReceived);
	}

	// The gate must reopen on this ack, not on the ticker deciding the frontend is
	// stuck. The margin that buys is in HIDDEN_ACK_INTERVAL_MS — do not inline it.
	const hiddenAck = createHiddenAckThrottle(ackFrame, HIDDEN_ACK_INTERVAL_MS);

	/**
	 * Rebuild this terminal's grid subscription. Shared by the reattach path
	 * (`onRef.resubscribe`) and the starvation watchdog below.
	 */
	async function resubscribeGrid() {
		// A pending hidden ack would report the old channel's receipt count
		// against the fresh gate Rust installs on resubscribe.
		hiddenAck.cancel();
		framesReceived = 0;
		awaitingFullFrame = false;
		await transport?.resubscribe();
		// A fresh (re)subscribe only carries new placements from here on —
		// re-fetch the full set the same way the initial mount does.
		imageLayer?.hydrate().then(() => {
			const m = metrics();
			if (!m) return;
			switchToSplitCompositingIfNeeded(m);
			if (currentFrame) repaintImages(currentFrame, m);
		});
	}

	// A visible terminal that asked for a frame and got nothing back has a dead
	// grid channel (Rust sends into a callback the webview no longer has, and
	// nothing on either side reports it). Rebuild the subscription instead of
	// sitting on a blank canvas forever. See createFrameStarvationWatchdog.
	const frameWatchdog = createFrameStarvationWatchdog({
		getReceived: () => framesReceived,
		onStarved: () => {
			if (!alive || hidden) return;
			appLogger.warn("terminal", "No grid frame after a frame request — resubscribing", {
				sessionId: props.sessionId,
			});
			return resubscribeGrid().catch((e) =>
				appLogger.error("terminal", "Grid resubscribe after frame starvation failed", {
					sessionId: props.sessionId,
					error: String(e),
				}),
			);
		},
		onGiveUp: () =>
			appLogger.error("terminal", "Grid channel still silent after resubscribing — giving up", {
				sessionId: props.sessionId,
			}),
	});

	function writePtyNoScroll(data: string) {
		invokeRef?.("write_pty", { sessionId: props.sessionId, data }).catch((e) => {
			appLogger.warn("terminal", "PTY write failed", { sessionId: props.sessionId, error: e });
		});
	}

	// The backend frame carries the size the child sees; when another viewer took
	// it, this viewer (the one in use) asks for its own back (story 2131-aa75).
	let reclaimAskedFor = "";
	function reclaimSize() {
		if (!currentFrame || !invokeRef) return;
		const mine = { rows: lastResizeRows, cols: lastResizeCols };
		const d = decideSizeReclaim(currentFrame, mine, reclaimAskedFor);
		reclaimAskedFor = d.askedFor;
		if (!d.send) return;
		if (isPerfDebug())
			appLogger.diag.info("terminal", `resize_pty reclaim canvas ${mine.rows}x${mine.cols}`, {
				sessionId: props.sessionId,
				caller: "canvas-reclaim",
				viewer: isTauri() ? "desktop" : "browser",
				...mine,
				childRows: currentFrame.screenRows,
				childCols: currentFrame.screenCols,
			});
		invokeRef("resize_pty", { sessionId: props.sessionId, ...mine }).catch(ipcErr("resize_pty"));
	}

	/** Relative grid scroll, applied after every earlier one of this session. */
	function scrollGrid(delta: number) {
		const invoke = invokeRef;
		if (!invoke) return;
		const sessionId = props.sessionId;
		queueTerminalScroll(sessionId, () => invoke("terminal_scroll", { sessionId, delta })).catch(
			ipcErr("terminal_scroll"),
		);
	}

	function writePty(data: string) {
		reclaimSize();
		// Typing jumps to the bottom — abandon any in-flight smooth scroll gesture so
		// its transient transform/cache render doesn't fight the programmatic jump.
		resetSmoothScroll();
		if (currentFrame && currentFrame.displayOffset > 0) {
			scrollGrid(-currentFrame.displayOffset);
		}
		writePtyNoScroll(data);
	}

	/**
	 * Paint on the next animation frame. With no dirty rows pending, the paint
	 * redraws the whole grid, unless every request this cycle passed `keepPixels`:
	 * then it repaints only the slots whose projection changed (renderer layout diff).
	 */
	function scheduleRepaint(keepPixels = false) {
		// A smooth-scroll gesture owns the base canvas (rendered locally from cache);
		// don't let backend-frame repaints fight it until the gesture settles.
		if (scroll.position != null) {
			scheduleSmoothRender();
			return;
		}
		if (!keepPixels) wholeRepaintRequested = true;
		if (rafId !== undefined) return;
		if (hidden) {
			return;
		}
		if (!alive) return;
		// Stamp the first repaint request of this cycle ("sched" — see decl).
		if (mainDirtySince === 0 && isFrameTimingEnabled()) {
			mainDirtySince = performance.now();
		}
		rafId = requestAnimationFrame(() => {
			rafId = undefined;
			if (!alive || hidden) return;
			// Ownership may change after this repaint was queued but before it runs.
			if (scroll.position != null) {
				scheduleSmoothRender();
				return;
			}
			const m = metrics();
			if (currentFrame && m) {
				const dirty = pendingDirtyRows.size > 0 || !wholeRepaintRequested ? new Set(pendingDirtyRows) : undefined;
				pendingDirtyRows.clear();
				wholeRepaintRequested = false;
				const timing = isFrameTimingEnabled();
				// "sched": request->rAF-callback delay — scheduling latency / vsync rAF priority.
				if (timing && mainDirtySince) {
					recordFrameTiming(props.sessionId, "sched", performance.now() - mainDirtySince);
				}
				// "paint": the base grid paint cost.
				const paintT0 = timing ? performance.now() : 0;
				paintFrame(currentFrame, m, dirty);
				if (timing) recordFrameTiming(props.sessionId, "paint", performance.now() - paintT0);
			}
			mainDirtySince = 0;
		});
	}

	function startSelectionScroll(delta: number) {
		if (selectionScrollTimer !== null && selectionScrollDelta === delta) return;
		stopSelectionScroll();
		selectionScrollDelta = delta;
		const speed = Math.min(Math.abs(delta), 5);
		const interval = Math.max(20, 80 - speed * 12);
		selectionScrollTimer = setInterval(() => {
			if (!selection.selecting || !selection.start || !currentFrame || !invokeRef) {
				stopSelectionScroll();
				return;
			}
			const scrollDir = delta > 0 ? 1 : -1;
			scrollGrid(scrollDir);
			const edgeRow = scrollDir > 0 ? 0 : (currentFrame.screenRows || lastResizeRows) - 1;
			const absRow = viewportRowToAbs(
				Math.min(viewportProjection.backendRow(edgeRow), (currentFrame.screenRows || lastResizeRows) - 1),
			);
			if (absRow !== null) {
				selection.end = { col: scrollDir > 0 ? 0 : 9999, row: absRow + scrollDir };
				scheduleRepaint();
			}
		}, interval);
	}

	function stopSelectionScroll() {
		if (selectionScrollTimer !== null) {
			clearInterval(selectionScrollTimer);
			selectionScrollTimer = null;
			selectionScrollDelta = 0;
		}
	}

	function viewportRowToAbs(viewportRow: number): number | null {
		if (!currentFrame) return null;
		return viewportRowToSelectionRow(
			{ ...currentFrame, displayOffset: projectedDisplayOffset, screenRows: currentFrame.screenRows || lastResizeRows },
			viewportRow,
		);
	}

	/**
	 * Measure the pane and apply its geometry to the metrics, canvas layers and
	 * the PTY. Returns false when there was no usable box to measure — the pane
	 * has not been laid out yet, or is still too small to hold one cell — in
	 * which case nothing here has run and the measurement is still owed.
	 */
	function measureNow(): boolean {
		if (hidden || !ctx) return false;
		const rect = containerRef.getBoundingClientRect();
		if (rect.width <= 0 || rect.height <= 0) return false;

		const dpr = window.devicePixelRatio || 1;
		const perTerminalSize = terminalsStore.state.terminals[props.terminalId]?.fontSize;
		const fontSize = perTerminalSize ?? settingsStore.state.defaultFontSize;
		const fontFamily = settingsStore.getFontFamily();
		const fontWeight = settingsStore.state.fontWeight;
		const m = getSharedMetrics(fontSize, fontFamily, dpr, snapLineHeight(fontSize), fontWeight);
		setMetrics(m);

		cachedBgDefault = getComputedStyle(canvasRef).getPropertyValue("--bg-secondary").trim() || "#1e1e1e";
		cachedFgDefault = getComputedStyle(canvasRef).getPropertyValue("--fg-primary").trim() || "#d4d4d4";
		cachedNeutralSurface = getComputedStyle(canvasRef).getPropertyValue("--bg-tertiary").trim() || cachedBgDefault;
		gridRenderer.setTheme(cachedBgDefault, cachedFgDefault, cachedNeutralSurface);

		// The emulator answers OSC 10/11/12 from these. It has no other way to
		// know the theme, and staying silent makes a probing agent retry forever
		// (see terminalPalette.ts). Cursor reuses the foreground: that is what the
		// overlay actually paints it with (octx.strokeStyle = cachedFgDefault).
		const bgRgb = cssColorToRgb(cachedBgDefault);
		const fgRgb = cssColorToRgb(cachedFgDefault);
		if (bgRgb && fgRgb) publishTerminalPalette(fgRgb, bgRgb, fgRgb);

		const { rows, cols } = gridDimsForBox(rect.width, rect.height, m.cellWidth, m.cellHeight);
		if (cols <= 0 || rows <= 0) return false;
		// A resize invalidates the smooth-scroll geometry (cell metrics, overscan,
		// row cache). Cancel any in-flight gesture so the new geometry takes over
		// cleanly. Cheap no-op when no gesture is active (scrollPosF already null).
		resetSmoothScroll();
		const logicalW = cols * m.cellWidth + GUTTER_PX;
		const logicalH = rows * m.cellHeight;
		// Cache the scrollbar track height here (resize time) so the per-frame path
		// uses this instead of reading scrollbarRef.clientHeight every frame.
		scrollbarTrackHeight = logicalH;
		canvasRef.width = logicalW * dpr;
		canvasRef.height = logicalH * dpr;
		ctx.scale(dpr, dpr);
		ctx.translate(GUTTER_PX, 0);
		canvasRef.style.width = `${logicalW}px`;
		canvasRef.style.height = `${logicalH}px`;
		overlayCanvasRef.width = logicalW * dpr;
		overlayCanvasRef.height = logicalH * dpr;
		overlayCanvasRef.style.width = `${logicalW}px`;
		overlayCanvasRef.style.height = `${logicalH}px`;
		octx.scale(dpr, dpr);
		octx.translate(GUTTER_PX, 0);
		if (ictx) {
			imageCanvasRef.width = logicalW * dpr;
			imageCanvasRef.height = logicalH * dpr;
			imageCanvasRef.style.width = `${logicalW}px`;
			imageCanvasRef.style.height = `${logicalH}px`;
			ictx.setTransform(1, 0, 0, 1, 0, 0);
			ictx.scale(dpr, dpr);
			ictx.translate(GUTTER_PX, 0);
		}
		// Split-compositing layers (z<0 image band + separated glyph canvas) —
		// sized identically regardless of whether split mode is active yet, so
		// switching mid-session (see `switchToSplitCompositingIfNeeded`) never
		// needs a resize to catch up.
		if (bictx) {
			belowTextImageCanvasRef.width = logicalW * dpr;
			belowTextImageCanvasRef.height = logicalH * dpr;
			belowTextImageCanvasRef.style.width = `${logicalW}px`;
			belowTextImageCanvasRef.style.height = `${logicalH}px`;
			bictx.setTransform(1, 0, 0, 1, 0, 0);
			bictx.scale(dpr, dpr);
			bictx.translate(GUTTER_PX, 0);
		}
		if (gctx) {
			glyphCanvasRef.width = logicalW * dpr;
			glyphCanvasRef.height = logicalH * dpr;
			glyphCanvasRef.style.width = `${logicalW}px`;
			glyphCanvasRef.style.height = `${logicalH}px`;
			gctx.setTransform(1, 0, 0, 1, 0, 0);
			gctx.scale(dpr, dpr);
			gctx.translate(GUTTER_PX, 0);
		}

		// Overscan canvas (smooth scroll): one extra row above and below the viewport.
		// Positioned -cellHeight so its drawing y=0 maps to the row just above the
		// viewport; the row below is drawn at (rows+1)*cellHeight.
		if (overscanCanvasRef) {
			const overscanH = logicalH + 2 * m.cellHeight;
			overscanCanvasRef.width = logicalW * dpr;
			overscanCanvasRef.height = overscanH * dpr;
			overscanCanvasRef.style.width = `${logicalW}px`;
			overscanCanvasRef.style.height = `${overscanH}px`;
			overscanCanvasRef.style.top = `${-m.cellHeight}px`;
			if (!octxOverscan) {
				octxOverscan = overscanCanvasRef.getContext("2d", { alpha: true });
				if (octxOverscan) {
					overscanRenderer = createGridRenderer(octxOverscan, {
						fontWeight: () => settingsStore.state.fontWeight,
						getFontFamily: () => settingsStore.getFontFamily(),
					});
				}
			}
			if (octxOverscan && overscanRenderer) {
				octxOverscan.setTransform(1, 0, 0, 1, 0, 0);
				octxOverscan.scale(dpr, dpr);
				octxOverscan.translate(GUTTER_PX, 0);
				overscanRenderer.setTheme(cachedBgDefault, cachedFgDefault, cachedNeutralSurface);
			}
			scroll.clearCache();
		}
		if (
			cols > 0 &&
			rows > 0 &&
			logicalW > 0 &&
			logicalH > 0 &&
			invokeRef &&
			(cols !== lastResizeCols || rows !== lastResizeRows)
		) {
			lastResizeCols = cols;
			lastResizeRows = rows;

			// Do NOT clear rowMap/detectedLinks here. resize_pty is async — the new
			// geometry's frame is still in flight — and painting from an emptied
			// rowMap below flashes a blank grid for one frame. The canvas bitmap was
			// already reset above, so leaving rowMap alone repaints the STALE old
			// content into the new size instead, which is what actually stays on
			// screen until the new frame's geomChanged handling clears and
			// repopulates rowMap for real (see the decideFrameGrid handling below).
			fullRepaintNeeded = true;
			lastDisplayOffset = -1;
			// Several viewers share one PTY and the last resize wins: this line records
			// which viewer asked for which grid from which box (story 2128-153a). The
			// backend logs every applied size and its origin without this gate.
			if (isPerfDebug())
				appLogger.diag.info("terminal", `resize_pty request canvas ${rows}x${cols}`, {
					sessionId: props.sessionId,
					caller: "canvas",
					viewer: isTauri() ? "desktop" : "browser",
					rows,
					cols,
					boxWidth: rect.width,
					boxHeight: rect.height,
					cellWidth: m.cellWidth,
					cellHeight: m.cellHeight,
				});
			invokeRef("resize_pty", {
				sessionId: props.sessionId,
				rows,
				cols,
				// Device pixels (already dpr-scaled), matching what other terminals
				// themselves report via TIOCGWINSZ — retina-aware image tools
				// (mpv, blackcat) expect this, not CSS pixels.
				cellWidthPx: Math.round(m.scaledCellWidth),
				cellHeightPx: Math.round(m.scaledCellHeight),
			}).catch(ipcErr("resize_pty"));
		}

		if (currentFrame) {
			fullRepaintNeeded = true;
			paintFrame(currentFrame, m);
		}
		return true;
	}

	/**
	 * Measure the pane now, or as soon as it has a box to measure.
	 *
	 * A full page reload mounts every terminal before layout runs, so the first
	 * measurement of a mount routinely lands on a 0x0 pane. Dropping it left the
	 * canvas at its mount-time geometry — a small box in the corner of the pane,
	 * the rest black — until a window resize ran the measurement again (#716-031e).
	 */
	function remeasure() {
		cancelSizeRetry?.();
		cancelSizeRetry = undefined;
		// A hidden pane has no layout box by design. The visibility observer
		// remeasures on show, so only visible panes need the bounded retry.
		if (hidden || !containerRef.isConnected || measureNow()) return;
		cancelSizeRetry = retryUntilMeasured(measureNow, () => {
			if (hidden || !containerRef.isConnected) return;
			appLogger.warn(
				"terminal",
				`Pane stayed unsized for ${SIZE_RETRY_MAX_FRAMES} frames — canvas geometry not applied for ${props.terminalId}`,
			);
		});
	}

	function paintFrame(frame: DecodedFrame, m: CellMetrics, dirtyIndices?: Set<number>) {
		// A wrapped suggest may start above the first frame a client received.
		// Fetch its bounded lookback rather than leaving an orphaned tail visible.
		const top = frame.historyBase + frame.historySize - frame.displayOffset;
		for (
			let chunk = Math.floor(Math.max(frame.historyBase, top - MARKER_LOOKBACK_ROWS) / ROW_CACHE_CHUNK);
			chunk < Math.ceil(top / ROW_CACHE_CHUNK);
			chunk++
		) {
			if (requestedChunks.has(chunk)) continue;
			requestedChunks.add(chunk);
			void fetchChunk(chunk);
		}
		const markers = planViewportMarkers(frame, dirtyIndices);
		projectedDisplayOffset = frame.displayOffset;
		const projection = new ViewportProjection(rowMap, markers.hidden, markers.answerMarkers);
		const projectionChanged = projection.key !== viewportProjection.key;
		viewportProjection = projection;
		const workloadStart = isFrameWorkloadEnabled() ? performance.now() : 0;
		const paintOptions = {
			fullRepaint: fullRepaintNeeded,
			viewportTop: frame.historyBase + frame.historySize - frame.displayOffset,
			projection: viewportProjection,
			dirtyIndices:
				dirtyIndices &&
				withToggledRows(
					withToggledRows(dirtyIndices, paintedHiddenRows, markers.hidden),
					paintedAnswerMarkers,
					markers.answerMarkers,
				),
			hiddenRows: markers.hidden,
			hiddenAnswerMarkers: markers.answerMarkers,
		};
		if (isFrameWorkloadEnabled())
			recordWorkloadPaint(props.sessionId, rowMap, {
				metrics: { ...m },
				fontFamily: settingsStore.getFontFamily(),
				fontWeight: settingsStore.state.fontWeight,
				width: canvasRef.width,
				height: canvasRef.height,
				background: cachedBgDefault,
				foreground: cachedFgDefault,
				neutral: cachedNeutralSurface,
				hidden,
				fullRepaint: paintOptions.fullRepaint,
				viewportTop: paintOptions.viewportTop,
				projectionChanged,
				dirtyIndices: paintOptions.dirtyIndices ? [...paintOptions.dirtyIndices] : undefined,
				hiddenRows: [...markers.hidden],
				answerMarkers: [...markers.answerMarkers],
			});
		if (usesSplitCompositing && glyphRenderer) {
			gridRenderer.paintGridBackground(rowMap, m, paintOptions);
			glyphRenderer.paintGridGlyphs(rowMap, m, paintOptions);
		} else {
			gridRenderer.paintGrid(rowMap, m, paintOptions);
		}
		if (workloadStart && performance.now() - workloadStart > 200) {
			void dumpFrameWorkload("long-grid-paint", true).catch(ipcErr("save_frame_workload"));
		}
		paintedHiddenRows = markers.hidden;
		paintedAnswerMarkers = markers.answerMarkers;
		fullRepaintNeeded = false;

		// Overlay (cursor/selection/search/links/scrollbar/suggest) always stays on main.
		repaintOverlay(frame, m);

		updateScrollbar(frame);
		updateSuggestOverlay(m, markers);
		// answersOnly() too: a first refresh that found no frame left the view null, and only a paint can retry it.
		if (answersOnly()) scheduleAnswersRefresh();

		// An ordinary text overwrite of a placement's cells has no dedicated
		// wire signal (no spare bit in the grid frame) — re-verify any
		// placement whose rows overlap this update's dirty rows instead (see
		// imageLayer.ts's Overwrite Detection doc). Full repaints (resize,
		// scroll-triggered redraw) don't need this: they aren't caused by a
		// content overwrite, and hydration already covers the cases that do
		// send a dedicated signal (alt-screen switch, Kitty a=d).
		if (imageLayer && imageLayer.size > 0 && dirtyIndices && dirtyIndices.size > 0 && !paintOptions.fullRepaint) {
			const base = frame.historyBase + frame.historySize - frame.displayOffset;
			const dirtyAbsRows = new Set<number>();
			for (const idx of dirtyIndices) dirtyAbsRows.add(base + idx);
			imageLayer.verifyOverlapping(dirtyAbsRows, frame).then((changed) => {
				if (changed && currentFrame) {
					const mm = metrics();
					if (mm) repaintImages(currentFrame, mm);
				}
			});
		}
	}

	function repaintImages(frame: DecodedFrame, m: CellMetrics) {
		if (!imageLayer) return;
		if (ictx) {
			ictx.clearRect(-GUTTER_PX, 0, imageCanvasRef.width / m.dpr, imageCanvasRef.height / m.dpr);
			imageLayer.paintAboveText(ictx, frame, m);
		}
		if (usesSplitCompositing && bictx) {
			bictx.clearRect(-GUTTER_PX, 0, belowTextImageCanvasRef.width / m.dpr, belowTextImageCanvasRef.height / m.dpr);
			imageLayer.paintBelowText(bictx, frame, m);
		}
	}

	/** One-way switch (color-tools plan, full z-order compositing): the first
	 * time this session's `imageLayer` reports a `z<0` placement, move from
	 * the fused single-canvas fast path to the background/glyph split so
	 * that placement can actually render behind text. Cheap to call
	 * whenever placements might have changed — a no-op once already split,
	 * or while there's still nothing negative to composite. */
	function switchToSplitCompositingIfNeeded(m: CellMetrics): void {
		if (usesSplitCompositing || !imageLayer || !imageLayer.hasNegativeZ()) return;
		if (!bictx || !gctx) return; // canvases not mounted yet — resize() will size them once they are
		if (!glyphRenderer) {
			glyphRenderer = createGridRenderer(gctx, {
				fontWeight: () => settingsStore.state.fontWeight,
				getFontFamily: () => settingsStore.getFontFamily(),
			});
			glyphRenderer.setTheme(cachedBgDefault, cachedFgDefault);
		}
		usesSplitCompositing = true;
		fullRepaintNeeded = true;
		if (currentFrame) paintFrame(currentFrame, m);
	}

	function repaintOverlay(frame: DecodedFrame, m: CellMetrics) {
		repaintImages(frame, m);
		octx.clearRect(-GUTTER_PX, 0, overlayCanvasRef.width / m.dpr, overlayCanvasRef.height / m.dpr);
		paintSelection(
			selection,
			selectionAbsRowToViewport,
			overlayScrollOffset,
			rowCache,
			rowMap,
			octx,
			m,
			viewportProjection,
		);
		paintSearchHighlights(search, absRowToViewport, octx, m, viewportProjection);
		paintSearchScopeIndicator(m);
		paintLinkUnderline(frame, m);
		paintGutterMarkers(m);
		paintFoldChevrons(m);
		paintBlockTimestamps(m);
		paintFoldedBlocks(m);
		paintCursor(
			focused,
			cursorBlinkOn,
			octx,
			cachedFgDefault,
			rowMap,
			gridRenderer,
			cachedBgDefault,
			keyInputRef,
			{ ...frame, displayOffset: overlayScrollOffset ?? frame.displayOffset },
			m,
			viewportProjection,
		);
	}

	function paintLinkUnderline(frame: DecodedFrame, m: CellMetrics) {
		// Link spans belong to rowMap's backend viewport, while smooth scrolling
		// paints cached text at a newer offset. Use the same row projection as search
		// before applying marker layout, including each row of a wrapped hover.
		const linkRowToViewport = (row: number) => absRowToViewport(frame.historySize - frame.displayOffset + row);
		const visuals = currentLinkVisuals();
		octx.strokeStyle = cachedFgDefault;
		octx.lineWidth = 1;

		// Dashed underline for all detected links
		if (visuals.dashed && detectedLinks.size > 0) {
			octx.globalAlpha = 0.4;
			octx.setLineDash([2, 3]);
			octx.beginPath();
			for (const [sourceRow, spans] of detectedLinks) {
				const row = linkRowToViewport(sourceRow);
				if (row === null) continue;
				const displayRow = viewportProjection.displayRow(row);
				if (displayRow === null) continue;
				const y = displayRow * m.cellHeight + m.cellHeight - 1 + 0.5;
				for (const span of spans) {
					octx.moveTo(viewportProjection.displayCol(row, span.colStart) * m.cellWidth, y);
					octx.lineTo(viewportProjection.displayCol(row, span.colEnd) * m.cellWidth, y);
				}
			}
			octx.stroke();
			octx.setLineDash([]);
			octx.globalAlpha = 1;
		}

		// Solid underline for hovered link
		if (visuals.solid && hoveredLink) {
			const rowSpans = hoveredLink.spans || [
				{ row: hoveredLink.row, colStart: hoveredLink.colStart, colEnd: hoveredLink.colEnd },
			];
			for (const span of rowSpans) {
				const viewportRow = linkRowToViewport(span.row);
				if (viewportRow !== null) {
					const row = viewportProjection.displayRow(viewportRow);
					if (row === null) continue;
					const start = viewportProjection.displayCol(viewportRow, span.colStart);
					const end = viewportProjection.displayCol(viewportRow, span.colEnd);
					const x = start * m.cellWidth;
					const w = (end - start) * m.cellWidth;
					const y = row * m.cellHeight + m.cellHeight - 1 + 0.5;
					octx.beginPath();
					octx.moveTo(x, y);
					octx.lineTo(x + w, y);
					octx.stroke();
				}
			}
		}

		// Solid underline for the smart-selection match under an open right-click
		// menu — same visual as the Ctrl/Cmd-hover underline above (independent of
		// `visuals.solid`/modifier state), so opening the menu confirms which text
		// its actions will operate on.
		const maxRow = currentFrame?.screenRows || lastResizeRows;
		for (const match of visibleSmartMenuMatches()) {
			// Spans are viewport rows; project them like the hovered-link underline.
			for (const span of smartMenuMatchSpans(match)) {
				// A match scrolled (partly) out of the viewport yields rows outside it.
				if (span.row < 0 || span.row >= maxRow) continue;
				const row = viewportProjection.displayRow(span.row);
				if (row === null) continue;
				const start = viewportProjection.displayCol(span.row, span.colStart);
				const end = viewportProjection.displayCol(span.row, span.colEnd);
				const x = start * m.cellWidth;
				const w = (end - start) * m.cellWidth;
				const y = row * m.cellHeight + m.cellHeight - 1 + 0.5;
				octx.beginPath();
				octx.moveTo(x, y);
				octx.lineTo(x + w, y);
				octx.stroke();
			}
		}
	}

	/** Converts a match's start/end coords into per-viewport-row
	 *  underline spans, the same shape `hoveredLink.spans` uses — mirrors
	 *  `paintSelection`'s row iteration/multi-row handling for a match that
	 *  spans a soft-wrap boundary. The coords are eviction-stable selection rows
	 *  (`trySmartMatch` is fed `viewportRowToAbs`), so they map back through
	 *  `selectionAbsRowToViewport` and index `rowCache` directly, exactly like
	 *  `paintSelection`. */
	function smartMenuMatchSpans(match: ResolvedSmartMatch): { row: number; colStart: number; colEnd: number }[] {
		const absStartRow = Math.min(match.startCoord.row, match.endCoord.row);
		const absEndRow = Math.max(match.startCoord.row, match.endCoord.row);
		const startFirst = match.startCoord.row <= match.endCoord.row;
		const startCol = startFirst ? match.startCoord.col : match.endCoord.col;
		const endCol = startFirst ? match.endCoord.col : match.startCoord.col;
		const spans: { row: number; colStart: number; colEnd: number }[] = [];
		for (let absRi = absStartRow; absRi <= absEndRow; absRi++) {
			const vpRow = selectionAbsRowToViewport(absRi);
			if (vpRow === null) continue;
			const row = overlayScrollOffset != null ? rowCache.get(absRi) : rowMap.get(vpRow);
			if (!row) continue;
			if (absStartRow === absEndRow) {
				spans.push({ row: vpRow, colStart: startCol, colEnd: endCol + 1 });
			} else if (absRi === absStartRow) {
				spans.push({ row: vpRow, colStart: startCol, colEnd: row.count });
			} else if (absRi === absEndRow) {
				spans.push({ row: vpRow, colStart: 0, colEnd: endCol + 1 });
			} else {
				spans.push({ row: vpRow, colStart: 0, colEnd: row.count });
			}
		}
		return spans;
	}

	function scrollToMatch(match: { row: number; col_start: number; col_end: number }) {
		if (!currentFrame || !invokeRef) return;
		const viewportTop = currentFrame.historySize - currentFrame.displayOffset;
		const screenLines = currentFrame.screenRows || lastResizeRows;
		const viewportBottom = viewportTop + screenLines;
		const visible = match.row >= viewportTop && match.row < viewportBottom;
		if (visible && scroll.position === null && scroll.pendingOffset === null && !scroll.inFlight) return;
		const targetOffset = visible
			? currentFrame.displayOffset
			: currentFrame.historySize - match.row + Math.floor(screenLines / 2);
		// Explicit search navigation takes ownership from the wheel/cache renderer.
		// Cancel its queued target too, then use the same latest-wins anchor path:
		// a relative delta can be applied to a newer backend offset than this frame.
		resetSmoothScroll(false);
		scroll.pendingOffset = Math.max(0, Math.min(targetOffset, currentFrame.historySize));
		scheduleScrollFlush();
	}

	/** Run `searchQuery` against the backend grid and adopt the result.
	 *
	 *  Shared by the `searchFind` ref method and by the frame-driven refresh, so a
	 *  live TUI redraw re-derives matches through exactly the same path as a fresh
	 *  find — no second copy of the block-scope / viewport-anchoring rules. */
	async function runSearchQuery(
		scrollToActive: boolean,
		preserveActiveByValue = true,
	): Promise<{ index: number; count: number; truncated?: boolean }> {
		if (!searchQuery || !invokeRef) {
			search.clear();
			return { index: -1, count: 0 };
		}
		const generation = screenGeneration;
		const query = searchQuery;
		const found = (await invokeRef("terminal_search", {
			sessionId: props.sessionId,
			query,
		})) as { matches: { row: number; col_start: number; col_end: number }[]; truncated: boolean };
		let matches = found.matches;
		// The query can be cleared or replaced while the sweep is in flight, and
		// neither bumps `screenGeneration`. Cancelling the refresh throttle stops
		// the timer, not a request already out — so without this the stale answer
		// resurrects highlights the user just cleared, or overwrites the newer
		// query's matches with the older query's.
		if (generation !== screenGeneration || query !== searchQuery) return { index: -1, count: 0 };
		scopedSearchBlock = null;
		if (searchBlockScope && currentFrame) {
			const term = terminalsStore.get(props.terminalId);
			if (term) {
				// Alt-screen blocks have no valid row to anchor to (CommandBlock.onAltScreen).
				const allBlocks = rowAnchoredBlocks(
					term.activeBlock ? [...term.commandBlocks, term.activeBlock] : term.commandBlocks,
				);
				const viewTop = currentFrame.historySize - currentFrame.displayOffset;
				const viewCenter = viewTop + Math.floor(currentFrame.screenRows / 2);
				scopedSearchBlock = resolveScopedBlock(allBlocks, viewCenter, currentFrame.historyBase) ?? null;
				matches = filterMatchesToBlock(matches, allBlocks, viewCenter, currentFrame.historyBase);
			}
		}
		const activeMatch = search.replace(
			matches,
			currentFrame
				? {
						historySize: currentFrame.historySize,
						displayOffset: currentFrame.displayOffset,
						screenRows: currentFrame.screenRows || lastResizeRows,
					}
				: undefined,
			preserveActiveByValue,
		);
		// Only a user-driven find/next/prev may move the viewport. A refresh triggered
		// by the agent repainting must never yank the screen out from under the user.
		if (scrollToActive && activeMatch) scrollToMatch(activeMatch);
		fullRepaintNeeded = true;
		scheduleRepaint();
		return { index: search.activeIndex, count: matches.length, truncated: found.truncated };
	}

	/** Coalesce the re-search: a redrawing TUI emits frames far faster than a
	 *  regex sweep over the whole scrollback is worth running. */
	function scheduleSearchRefresh(): void {
		if (!searchQuery) return;
		searchRefresh.trigger();
	}

	function clearSearchState(): void {
		searchQuery = "";
		searchRefresh.cancel();
		scopedSearchBlock = null;
		search.clear();
	}

	function absRowToViewport(absRow: number): number | null {
		if (!currentFrame) return null;
		// During a smooth-scroll gesture the base is cache-rendered at overlayScrollOffset
		// (the backend frame lags), so map overlay rows against that same offset.
		const offset = overlayScrollOffset ?? projectedDisplayOffset;
		const viewportTop = currentFrame.historySize - offset;
		const viewportRow = absRow - viewportTop;
		if (viewportRow < 0 || viewportRow >= (currentFrame.screenRows || lastResizeRows)) return null;
		return viewportRow;
	}

	function selectionAbsRowToViewport(absRow: number): number | null {
		if (!currentFrame) return null;
		const offset = overlayScrollOffset ?? projectedDisplayOffset;
		return selectionRowToViewport(
			{ ...currentFrame, displayOffset: offset, screenRows: currentFrame.screenRows || lastResizeRows },
			absRow,
		);
	}

	function clearSelectionIfEvicted(frame: DecodedFrame): void {
		if (
			(selection.start && selectionRowToGridRow(frame, selection.start.row) === null) ||
			(selection.end && selectionRowToGridRow(frame, selection.end.row) === null)
		) {
			selection.clear();
			stopSelectionScroll();
		}
	}

	function paintAbsRowToViewport(absRow: number): number | null {
		const row = absRowToViewport(absRow);
		return row === null ? null : viewportProjection.displayRow(row);
	}

	/** Projects a clamped viewport range through `viewportProjection` (rows hidden
	 *  from display, e.g. suggestion rows, shift everything below them). Returns the
	 *  first/last displayed rows inside the range, or null if every row is hidden. */
	function projectViewportRange(range: { startVp: number; endVp: number }): { startVp: number; endVp: number } | null {
		let start = range.startVp;
		while (start <= range.endVp && viewportProjection.displayRow(start) === null) start++;
		let end = range.endVp;
		while (end >= start && viewportProjection.displayRow(end) === null) end--;
		if (start > end) return null;
		return { startVp: viewportProjection.displayRow(start)!, endVp: viewportProjection.displayRow(end)! };
	}

	/**
	 * Clamps an absolute-row range `[startRow, endRow)` to the rows currently in
	 * the viewport, returning viewport-relative start/end (inclusive), or `null`
	 * if the range doesn't overlap the viewport at all. A multi-row range needs
	 * this rather than calling `absRowToViewport` on each edge separately: when
	 * BOTH edges have scrolled past the viewport (one above, one below — a fold
	 * or search-scoped block taller than the screen), each edge individually
	 * maps to `null`, which is indistinguishable from "this range doesn't
	 * overlap the viewport at all" unless the caller checks the overlap itself
	 * first. Two real bugs shipped from exactly that ambiguity: `paintFoldedBlocks`
	 * skipped drawing its opaque hide-rect entirely whenever the fold's start
	 * row scrolled off the top (even with part of the fold still visible below —
	 * making the "hide the text" fix from issue #1 leave it fully visible in that
	 * scroll position), and `paintSearchScopeIndicator` used to fall back to
	 * `?? 0`/`?? lastResizeRows - 1` unconditionally, drawing a full-viewport-height
	 * bar once the scoped block scrolled fully off-screen in either direction.
	 */
	/** Same offset math as `absRowToViewport` (including the smooth-scroll
	 *  `overlayScrollOffset` override) — the shared bounds callers of
	 *  `clampRowRangeToViewport` need. Expressed in eviction-stable absolute rows
	 *  (`historyBase + grid-relative`), the same space command-block lines use. */
	function currentViewportBounds(): { viewTop: number; viewBottom: number } | null {
		if (!currentFrame) return null;
		const offset = overlayScrollOffset ?? currentFrame.displayOffset;
		const viewTop = currentFrame.historyBase + currentFrame.historySize - offset;
		const viewBottom = viewTop + (currentFrame.screenRows || lastResizeRows);
		return { viewTop, viewBottom };
	}

	/**
	 * Issue #4: "Search in Block" used to resolve its target block silently —
	 * nothing told the user which one they were searching. Draws a thin accent
	 * bar (the same `#e8984c` used for the active search match below) along the
	 * left edge of the scoped block's row range, clamped to whatever's currently
	 * in the viewport.
	 */
	function paintSearchScopeIndicator(m: CellMetrics) {
		if (!searchBlockScope || !scopedSearchBlock) return;
		const bounds = currentViewportBounds();
		if (!bounds) return;
		// endLine ?? Infinity: an open block's indicator should extend to the bottom
		// of the viewport, same as a closed block would if it ran past it.
		const clamped = clampRowRangeToViewport(
			scopedSearchBlock.promptLine,
			scopedSearchBlock.endLine ?? Number.POSITIVE_INFINITY,
			bounds.viewTop,
			bounds.viewBottom,
		);
		if (!clamped) return; // scrolled fully off-screen — draw nothing, not a full-height bar
		const projected = projectViewportRange(clamped);
		if (!projected) return;
		const { startVp, endVp } = projected;
		octx.fillStyle = "#e8984c";
		octx.fillRect(0, startVp * m.cellHeight, 2, (endVp - startVp + 1) * m.cellHeight);
	}

	/** Exit-status colors for the gutter mark — GitHub-style red/green. `canvasTerminalMarks.ts`'s
	 *  scrollbar ticks use blue for "not a failure" (a different surface with a different
	 *  question: prompt-submission ticks there are their own dedicated green), so this mark's
	 *  green is deliberately its own choice, not a value borrowed from that module. */
	const GUTTER_MARK_COLOR = { success: "#3fb950", failure: "#f85149" } as const;

	function paintGutterMarkers(m: CellMetrics) {
		const term = terminalsStore.get(props.terminalId);
		if (!term) return;
		const blocks = rowAnchoredBlocks(term.commandBlocks);
		if (blocks.length === 0) return;
		for (const block of blocks) {
			const kind = gutterMarkKind(block);
			if (!kind) continue;
			const vpRow = paintAbsRowToViewport(block.promptLine - (currentFrame?.historyBase ?? 0));
			if (vpRow === null) continue;
			octx.fillStyle = GUTTER_MARK_COLOR[kind];
			octx.fillRect(-GUTTER_PX, vpRow * m.cellHeight, 3, m.cellHeight);
		}
	}

	/** Fold/unfold chevron on each foldable block's header row (`executionLine ?? promptLine`,
	 *  same row `gutterZoneAt` treats as the fold zone for a gutter click). Drawn for every
	 *  closed block regardless of fold state — issue #6's split-zone gutter click needs a
	 *  visible target, and it doubles as the "is this block folded" indicator that used to be
	 *  a blue bar in `paintFoldedBlocks` easily mistaken for a status mark (issue #7). */
	function paintFoldChevrons(m: CellMetrics) {
		if (!settingsStore.state.blockFoldingEnabled) return;
		const term = terminalsStore.get(props.terminalId);
		if (!term || term.commandBlocks.length === 0) return;
		const fontFamily = settingsStore.getFontFamily();
		octx.font = `${Math.round(m.cellHeight * 0.7)}px ${fontFamily}`;
		octx.fillStyle = "rgba(150,150,150,0.8)";
		for (const block of rowAnchoredBlocks(term.commandBlocks)) {
			const folded = term.foldedBlocks.has(block.promptLine);
			if (!folded && !foldRange(block)) continue; // nothing to fold, don't imply otherwise
			const headerRow = block.executionLine ?? block.promptLine;
			const vpRow = paintAbsRowToViewport(headerRow - (currentFrame?.historyBase ?? 0));
			if (vpRow === null) continue;
			const y = vpRow * m.cellHeight;
			octx.fillText(folded ? "▸" : "▾", -GUTTER_PX + 4, y + m.cellHeight * 0.8);
		}
	}

	function paintFoldedBlocks(m: CellMetrics) {
		const term = terminalsStore.get(props.terminalId);
		if (!term || term.foldedBlocks.size === 0) return;
		const fontFamily = settingsStore.getFontFamily();
		const painted = new Set<number>();
		for (const promptLine of term.foldedBlocks) {
			if (painted.has(promptLine)) continue;
			painted.add(promptLine);
			const block = term.commandBlocks.find((b) => b.promptLine === promptLine);
			if (!block || block.onAltScreen) continue;
			const range = foldRange(block);
			if (!range) continue;
			const { foldStart, foldedCount } = range;
			const foldEnd = foldStart + foldedCount;
			const bounds = currentViewportBounds();
			const clamped = bounds ? clampRowRangeToViewport(foldStart, foldEnd, bounds.viewTop, bounds.viewBottom) : null;
			const projected = clamped ? projectViewportRange(clamped) : null;
			if (!projected) continue;
			const { startVp, endVp } = projected;
			const y = startVp * m.cellHeight;
			const h = (endVp - startVp + 1) * m.cellHeight;
			// Fully opaque, and reserves the folded rows' original height rather than
			// removing it (true row-remapping collapse is a larger follow-up — see
			// docs/user-guide/terminals.md). Issue #1: this used to be globalAlpha=0.85,
			// which left 15% of the folded text visibly bleeding through — "N lines
			// folded" while still being able to read those N lines. The overlay canvas
			// paints on top of the base canvas (see the JSX: overlay is later in the
			// DOM, same stacking context, no explicit z-index), so opaque here is
			// sufficient to fully hide the text underneath without touching the grid
			// renderer's own paint path.
			octx.fillStyle = cachedBgDefault;
			octx.fillRect(-GUTTER_PX, y, overlayCanvasRef.width / m.dpr, h);
			const label = `  ··· ${foldedCount} lines folded ···`;
			octx.font = `${Math.round(m.cellHeight * 0.7)}px ${fontFamily}`;
			octx.fillStyle = "rgba(150,150,150,0.6)";
			octx.fillText(label, 4, y + m.cellHeight * 0.75);
		}
	}

	let blockTimestampsVisible = false;

	function paintBlockTimestamps(m: CellMetrics) {
		const mode = settingsStore.state.blockTimestampMode;
		if (mode === "off") return;
		if (mode === "modifier" && !blockTimestampsVisible) return;
		const term = terminalsStore.get(props.terminalId);
		if (!term) return;
		const all = rowAnchoredBlocks(term.activeBlock ? [...term.commandBlocks, term.activeBlock] : term.commandBlocks);
		if (all.length === 0) return;
		const fontFamily = settingsStore.getFontFamily();
		const fontSize = Math.round(m.cellHeight * 0.7);
		octx.font = `${fontSize}px ${fontFamily}`;
		octx.fillStyle = "rgba(150,150,150,0.5)";
		const canvasW = overlayCanvasRef.width / m.dpr;
		let lastLabelBottom = -Infinity;
		for (const block of all) {
			const vpRow = paintAbsRowToViewport(block.promptLine - (currentFrame?.historyBase ?? 0));
			if (vpRow === null) continue;
			const y = vpRow * m.cellHeight;
			if (y < lastLabelBottom) continue;
			const label = formatElapsedShort(Date.now() - block.startedAt);
			const tw = octx.measureText(label).width;
			octx.fillText(label, canvasW - tw - 8, y + m.cellHeight * 0.75);
			lastLabelBottom = y + m.cellHeight;
		}
	}

	// --- Scrollbar ---

	function updateScrollbar(frame: DecodedFrame) {
		if (!scrollbarRef || !scrollThumbRef) return;
		const total = frame.historySize + (frame.screenRows || lastResizeRows || 24);

		const term = terminalsStore.get(props.terminalId);
		const showScrollbar = shouldShowScrollbar({
			historySize: frame.historySize,
			// Same gating as paintScrollbarMarks: `showScrollbarMarks` is the master toggle.
			showBlockMarks: settingsStore.state.showScrollbarMarks && settingsStore.state.showBlockMarks,
			showPromptMarks: settingsStore.state.showScrollbarMarks && settingsStore.state.showPromptMarks,
			blocks: term ? rowAnchoredBlocks(term.commandBlocks) : [],
			promptLines: term?.userPromptLines ?? [],
		});
		if (!showScrollbar) {
			scrollbarRef.style.display = "none";
			return;
		}
		scrollbarRef.style.display = "block";

		if (frame.historySize === 0) {
			// Nothing to scroll, but there are marks to show: collapse the thumb to
			// fill the track (no drag affordance) rather than sizing it from the
			// cached track height as if there were scrollable content.
			scrollThumbRef.style.height = "100%";
			scrollThumbRef.style.transform = "translateY(0px)";
		} else {
			const thumb = thumbFor(scrollbarTrackHeight, lastResizeRows, frame);
			scrollThumbRef.style.height = `${thumb.height}px`;
			scrollThumbRef.style.transform = `translateY(${thumb.top}px)`;
		}

		paintScrollbarMarks(total);
	}

	let scrollbarMarksContainer: HTMLDivElement | null = null;
	let lastScrollbarMarksKey = "";

	// Force an immediate scrollbar-marks repaint on toggle — paintScrollbarMarks
	// is otherwise only invoked from the frame-decode/scroll path. If a future
	// mark type gets its own setting, it needs tracking here too, alongside its
	// own branch in paintScrollbarMarks's memo key — the two must stay in sync.
	createEffect(() => {
		settingsStore.state.showScrollbarMarks;
		settingsStore.state.showBlockMarks;
		settingsStore.state.showPromptMarks;
		untrack(() => {
			if (currentFrame) updateScrollbar(currentFrame);
		});
	});

	function paintScrollbarMarks(totalRows: number) {
		if (!scrollbarRef) return;
		const term = terminalsStore.get(props.terminalId);
		if (!term) return;

		// The mark settings gate the HISTORY markers only — block boundaries and
		// user-prompt ticks — not the search hits below. Command history is a display
		// preference; a search hit is the live result of something the user just did,
		// and a Cmd+F that silently draws nothing because of a terminal display
		// setting is not a preference being honoured, it is a broken search.
		//
		// Gated on the two PERSISTED per-category settings, not the transient
		// Ctrl+Cmd hold (blockTimestampsVisible) — marks stay visible without
		// holding the modifier. Folded into the paint inputs rather than returned
		// on early, which also fixes turning a setting OFF: an early return above
		// the key computation left the last-painted marks on screen forever,
		// because the repaint that would clear them never ran. `showScrollbarMarks`
		// stays the master toggle main's Terminal settings tab exposes. The flags are also
		// part of the memo key (`scrollbarMarksKey`) so a toggle flip always
		// invalidates the cache. Block and prompt rows stay eviction-stable;
		// `historyBase` converts them to grid rows inside the builder and is part
		// of the key, so eviction alone repaints.
		const marksOn = settingsStore.state.showScrollbarMarks;
		const marksInput = {
			showBlockMarks: marksOn && settingsStore.state.showBlockMarks,
			showPromptMarks: marksOn && settingsStore.state.showPromptMarks,
			blocks: rowAnchoredBlocks(term.commandBlocks),
			promptLines: term.userPromptLines,
			historyBase: currentFrame?.historyBase ?? 0,
			matchRows: search.matches.map((m) => m.row),
			totalRows,
		};

		const key = scrollbarMarksKey(marksInput);
		if (key === lastScrollbarMarksKey) return;
		lastScrollbarMarksKey = key;

		if (!scrollbarMarksContainer) {
			scrollbarMarksContainer = document.createElement("div");
			scrollbarMarksContainer.style.cssText =
				"position:absolute;top:0;left:0;width:100%;height:100%;pointer-events:none";
			scrollbarRef.appendChild(scrollbarMarksContainer);
		}

		scrollbarMarksContainer.innerHTML = buildScrollbarMarksHtml({
			...marksInput,
			trackH: scrollbarTrackHeight,
		});
	}

	// --- Suggest / Intent overlay ---

	// Cached answer overlay state to avoid full DOM rebuild
	let lastSuggestOverlayKey = "";

	// Prompt ends use all-time rows, not viewport coordinates. Cache them independently
	// of scroll rows so a long prompt does not need to stay in the 6000-row paint cache.
	const markerPromptEnds = new Map<number, PromptBoundary>();
	const markerPromptReads = new Set<number>();
	let markerPromptGeneration = -1;
	const cachedPlanCanvasMarkers = createCanvasMarkerPlanner();
	const markerSnapshot = cachedMarkerSnapshot(rowText, (row, end) => utf16SpanToCellRange(row, 0, end)[1]);
	const NO_MARKERS: MarkerPlan = { hidden: new Set(), answerMarkers: new Set(), key: "", blocks: [] };
	let lastMarkerPlan: MarkerPlan = NO_MARKERS;
	/** The hidden set the main canvas was last painted with. */
	let paintedHiddenRows: ReadonlySet<number> = NO_MARKERS.hidden;
	let paintedAnswerMarkers: ReadonlySet<number> = NO_MARKERS.answerMarkers;

	/** `dirty` plus every viewport row whose hidden state differs between `before` and `after`. */
	function withToggledRows(dirty: Set<number>, before: ReadonlySet<number>, after: ReadonlySet<number>): Set<number> {
		if (before === after) return dirty;
		const out = new Set(dirty);
		for (const idx of before) if (idx >= 0 && !after.has(idx)) out.add(idx);
		for (const idx of after) if (idx >= 0 && !before.has(idx)) out.add(idx);
		return out;
	}

	/**
	 * Classify the screen rows (plus one overscan row below, and a lookback above
	 * the viewport) by `getRow`. The plan covers `rows + 1` so the overscan row
	 * below the viewport is classified too.
	 */
	function planMarkers(
		rows: number,
		base: number,
		getRow: (i: number) => { text: string; isWrapped: boolean } | null,
	): MarkerPlan {
		const generation = scroll.cacheGeneration;
		if (markerPromptGeneration !== generation) {
			markerPromptGeneration = generation;
			markerPromptEnds.clear();
			markerPromptReads.clear();
		}
		const historyBase = currentFrame?.historyBase ?? 0;
		const prompts = (terminalsStore.get(props.terminalId)?.userPromptLines ?? []).filter((row) => row >= historyBase);
		for (const start of markerPromptEnds.keys()) if (!prompts.includes(start)) markerPromptEnds.delete(start);
		const prior = markerPromptStart(prompts, base);
		const known = prior === undefined ? undefined : markerPromptEnds.get(prior);
		const boundary =
			known && (known.resolved || known.end >= base + rows + 1) ? { ...known, end: known.end - base } : undefined;
		const plan = cachedPlanCanvasMarkers(
			rows,
			getRow,
			prompts.map((row) => row - base),
			boundary,
			{ base, generation },
		);
		if (prior !== undefined && plan.promptBoundary)
			markerPromptEnds.set(prior, { ...plan.promptBoundary, end: plan.promptBoundary.end + base });
		if (plan.pendingPrompt !== undefined) {
			const start = base + plan.pendingPrompt;
			if (!markerPromptReads.has(start)) {
				markerPromptReads.add(start);
				const liveEpoch = scroll.liveEpoch;
				void readMarkerPromptBoundary(
					known && !known.resolved ? Math.max(start, known.end - 1) : start,
					base + rows + 1,
					(from, to) => readTurnRows(fetchStyledRange, from, to),
					MARKER_PREFIX_BUDGET,
				).then((result) => {
					if (!alive || !scroll.isCacheGenerationCurrent(generation)) return;
					markerPromptReads.delete(start);
					// As with scroll-row fetches, a read that raced a history commit is stale.
					const action = markerPromptReadAction(result, scroll.liveEpoch !== liveEpoch, base + rows + 1);
					if (action === "drop") return;
					if (action === "retry") {
						// Re-plan on the next paint so the read restarts, without forcing pixels:
						// a forced repaint here looped at IPC rate while output streamed.
						markerPlanStale = true;
						if (scroll.position !== null) scheduleSmoothRender();
						else scheduleRepaint(true);
						return;
					}
					markerPromptEnds.set(start, result!);
					if (action === "continue") {
						// Continue in bounded IPC tasks, not one full canvas repaint per prefix chunk.
						planMarkers(rows, base, getRow);
						return;
					}
					fullRepaintNeeded = true;
					if (scroll.position !== null) scheduleSmoothRender();
					else scheduleRepaint();
				});
			}
		}
		return plan;
	}

	/** Marker plan of the live frame; a dirty-row prefilter skips the scan on screens that never had a marker. */
	function planViewportMarkers(frame: DecodedFrame, dirtyIndices?: Set<number>): MarkerPlan {
		if (dirtyIndices && !fullRepaintNeeded && !markerPlanStale && lastMarkerPlan.key === "") {
			let touchesMarker = false;
			for (const idx of dirtyIndices) {
				const row = rowMap.get(idx);
				if (!row) continue;
				const text = rowToText(row);
				// A wrapped row can complete a marker whose anchor row did not change.
				if (
					rowMap.get(idx - 1)?.wrapped ||
					SUGGEST_ANCHOR_RE.test(text) ||
					INTENT_HIGHLIGHT_RE.test(text) ||
					ANSWER_MARKER_RE.test(text)
				) {
					touchesMarker = true;
					break;
				}
			}
			if (!touchesMarker) return lastMarkerPlan;
		}
		const base = frame.historyBase + frame.historySize - frame.displayOffset;
		const wrappedAbove = (i: number) => (i > 0 ? rowMap.get(i - 1) : rowCache.get(base + i - 1))?.wrapped ?? false;
		markerPlanStale = false;
		lastMarkerPlan = planMarkers(frame.screenRows || lastResizeRows || 24, base, (i) => {
			const row = i >= 0 ? rowMap.get(i) : rowCache.get(base + i);
			return row ? markerSnapshot(row, wrappedAbove(i)) : null;
		});
		return lastMarkerPlan;
	}

	const rowToText = rowText;

	function updateSuggestOverlay(m: CellMetrics, plan: MarkerPlan) {
		if (!overlayRef) return;
		const blocks = plan.blocks.flatMap((block) => {
			const row = viewportProjection.displayRow(block.row);
			return row === null ? [] : [{ ...block, row }];
		});
		const key = answerOverlayKey(
			`${plan.key}:${m.cellWidth}`,
			m.cellHeight,
			blocks.map((block) => block.row),
		);
		if (key === lastSuggestOverlayKey) return;
		lastSuggestOverlayKey = key;
		paintOverlayBlocks(overlayRef, blocks, m.cellHeight, m.cellWidth);
	}

	function startBlink() {
		if (blinkInterval != null) return;
		cursorBlinkOn = true;
		blinkResetAt = performance.now();
		blinkInterval = setInterval(() => {
			const elapsed = performance.now() - blinkResetAt;
			const phase = Math.floor(elapsed / 700) % 2 === 0;
			if (cursorBlinkOn !== phase) {
				cursorBlinkOn = phase;
				if (rafId === undefined) {
					rafId = requestAnimationFrame(() => {
						rafId = undefined;
						if (!alive || hidden) return;
						const m = metrics();
						if (currentFrame && m) repaintCursorOnly(currentFrame, m);
					});
				}
			}
		}, 700);
	}

	function stopBlink() {
		if (blinkInterval != null) {
			clearInterval(blinkInterval);
			blinkInterval = undefined;
		}
	}

	function resetBlink() {
		cursorBlinkOn = true;
		blinkResetAt = performance.now();
		if (blinkInterval == null) startBlink();
	}

	function repaintCursorOnly(frame: DecodedFrame, m: CellMetrics) {
		repaintOverlay(frame, m);
	}

	function repaintCursorIfNeeded() {
		const m = metrics();
		if (currentFrame && m) repaintCursorOnly(currentFrame, m);
	}

	// Coalesced scroll: handlers compute the next absolute display offset
	// (latest-wins) and a single rAF flush sends it to the backend, with at most
	// one IPC in flight. Decouples input rate from IPC and avoids delta desync.
	let scrollRafId = 0;

	function scheduleScrollFlush() {
		if (!scrollRafId) scrollRafId = requestAnimationFrame(flushScroll);
	}
	function flushScroll() {
		scrollRafId = 0;
		if (scroll.pendingOffset == null) return;
		if (scroll.inFlight) {
			scheduleScrollFlush(); // retry next frame, keep pending
			return;
		}
		const target = scroll.pendingOffset;
		scroll.pendingOffset = null;
		scroll.inFlight = true;
		const frame = currentFrame;
		if (!frame) {
			scroll.inFlight = false;
			return;
		}
		const anchor = target === 0 ? null : frame.historyBase + frame.historySize - target;
		invokeRef?.("terminal_scroll_to_anchor", { sessionId: props.sessionId, anchor })
			.catch(ipcErr("terminal_scroll_to_anchor"))
			.finally(() => {
				scroll.inFlight = false;
			});
	}

	// --- Smooth (sub-line) scroll, main renderer only ---
	// `scrollPosF` is the desired fractional display offset (in lines). The
	// integer part is committed to the backend (above); the fractional remainder
	// is shown as a transient translateY of the stage, with the adjacent overscan
	// row sliding into view. On gesture end it animates to the nearest line.
	// At rest (scrollPosF === null) the transform is identity → geometry unchanged.
	let smoothRafId = 0;
	let overlaysHiddenForScroll = false;
	// When non-null, the overlay (selection/cursor/search) is painted against this
	// integer display offset + the row cache instead of the live backend frame, so
	// it stays aligned with the cache-rendered base during a smooth-scroll gesture.
	let overlayScrollOffset: number | null = null;
	// True only while a gesture is actively producing deltas; false at rest (incl.
	// a fractional rest where scrollPosF stays non-integer — we never snap to a line).
	// We only ever hand off to normal rendering at the bottom (offset 0). Until the
	// backend frame reaches `settlePending` we keep cache-rendering it (no jump).

	// Full-frame reconciliation: partial frames (only the rows alacritty marked
	// dirty) merge into rowMap by index, so if the grid shifts content the canvas
	// can strand stale rows (duplicate/triplicate or vanished blocks) while the grid
	// itself stays correct. After an output burst settles, request one full frame so
	// the next onFrame does a fullReplace and rebuilds rowMap from the grid — a
	// self-heal that can't drift. Gated to at-rest, following-output (offset 0).
	let reconcileTimer: ReturnType<typeof setTimeout> | undefined;
	// First schedule of the current reschedule burst — bounds the total deferral
	// (reconcileDelay caps the trailing debounce at RECONCILE_MAX_WAIT_MS, so
	// sustained partial-frame output can't starve the self-heal forever).
	let reconcileBurstStart: number | null = null;
	// [dup] desync detector (perfDebug only): set when scheduleReconcile fires a
	// forced full-frame request, consumed by the next full frame in onFrame to diff
	// the partial-accumulated rowMap against the authoritative grid. See onFrame.
	let reconcileHealPending = false;
	function scheduleReconcile() {
		const now = Date.now();
		if (reconcileBurstStart == null) reconcileBurstStart = now;
		if (reconcileTimer) clearTimeout(reconcileTimer);
		reconcileTimer = setTimeout(
			() => {
				reconcileTimer = undefined;
				reconcileBurstStart = null;
				const off = currentFrame?.displayOffset ?? -1;
				const fire = shouldFireReconcile({
					alive,
					hidden,
					isScrolling: scroll.scrolling,
					scrollPosF: scroll.position,
					displayOffset: off,
				});
				if (!fire) {
					return;
				}
				// [dup] arm the desync detector: the frame this request pulls back is a
				// full grid snapshot at rest, so the next full frame's diff against the
				// partial-accumulated rowMap reveals any stranded stale rows.
				if (isPerfDebug()) reconcileHealPending = true;
				invokeRef?.("terminal_request_frame", { sessionId: props.sessionId }).catch(ipcErr("terminal_request_frame"));
			},
			reconcileDelay(now, reconcileBurstStart),
		);
	}

	function clearSettlePending() {
		scroll.settleTarget = null;
	}

	function scheduleSmoothRender() {
		if (!smoothRafId)
			smoothRafId = requestAnimationFrame(() => {
				smoothRafId = 0;
				renderSmooth();
			});
	}

	// Repaint the base canvas + the partial rows above/below locally from the row
	// cache for integer display offset `intOffset` — no backend round-trip, so it
	// keeps up at 60fps regardless of scroll speed.
	function renderCachedBase(intOffset: number, m: CellMetrics, rows: number, hist: number) {
		const cacheRow = (abs: number): DecodedRow | null => rowCache.get(abs) ?? null;
		projectedDisplayOffset = intOffset;
		const tempMap = new Map<number, DecodedRow>();
		for (let r = 0; r < rows; r++) {
			const cached = cacheRow(hist - intOffset + r);
			if (cached) tempMap.set(r, cached.index === r ? cached : { ...cached, index: r });
		}
		// Classify from the cache at this offset so the marker rows track the scrolling
		// content instead of the lagging backend frame (no flicker, no raw marker).
		const markers = planMarkers(rows, hist - intOffset, (i) => {
			const cached = cacheRow(hist - intOffset + i);
			if (!cached) return null;
			return markerSnapshot(cached, cacheRow(hist - intOffset + i - 1)?.wrapped ?? false);
		});
		const projectionRows = new Map(tempMap);
		for (const index of [-1, rows]) {
			const cached = cacheRow(hist - intOffset + index);
			if (cached) projectionRows.set(index, { ...cached, index });
		}
		viewportProjection = new ViewportProjection(projectionRows, markers.hidden, markers.answerMarkers);
		// Every slot is a candidate: the renderer copies retained pixels by viewportTop
		// (the same all-time space as paintFrame) and repaints only rows that differ,
		// so a wheel frame costs the rows it exposes, not the whole viewport (2778).
		gridRenderer.paintGrid(tempMap, m, {
			fullRepaint: fullRepaintNeeded,
			viewportTop: hist - intOffset,
			dirtyIndices: new Set(Array.from({ length: rows }, (_, r) => r)),
			projection: viewportProjection,
			hiddenRows: markers.hidden,
			hiddenAnswerMarkers: markers.answerMarkers,
		});
		paintedHiddenRows = markers.hidden;
		paintedAnswerMarkers = markers.answerMarkers;
		lastMarkerPlan = markers;
		fullRepaintNeeded = false;
		if (octxOverscan && overscanRenderer) {
			const ch = m.cellHeight;
			const w = overscanCanvasRef.width / m.dpr;
			octxOverscan.clearRect(-GUTTER_PX, 0, w, overscanCanvasRef.height / m.dpr);
			const above = cacheRow(hist - intOffset - 1);
			const below = cacheRow(hist - intOffset + rows);
			if (above) {
				octxOverscan.fillStyle = cachedBgDefault;
				octxOverscan.fillRect(-GUTTER_PX, 0, w, ch);
				const display = viewportProjection.projectRow({ ...above, index: -1 });
				if (display) overscanRenderer.paintRow(display, (display.index + 1) * ch, m);
			}
			if (below) {
				const y = (rows + 1) * ch;
				octxOverscan.fillStyle = cachedBgDefault;
				octxOverscan.fillRect(-GUTTER_PX, y, w, ch);
				const display = viewportProjection.projectRow({ ...below, index: rows });
				if (display && display.index === rows) overscanRenderer.paintRow(display, y, m);
			}
		}
		ensureCacheBand(intOffset, rows, hist);
		if (currentFrame) updateSuggestOverlay(m, markers);
	}

	function renderSmooth() {
		// A queued smooth-render RAF can fire after unmount; the row cache it reads
		// is released by then, so bail before touching it.
		if (!alive || scroll.position == null || !currentFrame) return;
		const m = metrics();
		if (!m) return;
		const ch = m.cellHeight;
		const rows = lastResizeRows || 24;
		// All-time top-of-history index: cache keys live in this eviction-stable space.
		const hist = currentFrame.historyBase + currentFrame.historySize;
		const intOffset = Math.floor(scroll.position);
		renderCachedBase(intOffset, m, rows, hist);
		// Advancing across an omitted row moves no visible content.
		const frac = viewportProjection.hidden.has(-1) ? 0 : (scroll.position - intOffset) * ch;
		// Repaint the selection/cursor/search overlay aligned to the cached offset so the
		// highlight tracks the content while scrolling (the overlay canvas is inside the
		// stage, so the fractional translate below keeps it pixel-aligned with the base).
		overlayScrollOffset = intOffset;
		repaintOverlay(currentFrame, m);
		overlayScrollOffset = null;
		stageRef.style.transform = `translate3d(0, ${frac}px, 0)`;
		// Track the scrollbar thumb live against the fractional position (paintFrame,
		// which normally drives it, is suppressed during the gesture).
		updateScrollbar({ ...currentFrame, displayOffset: scroll.position });
	}

	// Background-fetch any missing 64-row chunks in a one-screen band around the
	// viewport so fast scrolling always has cached rows ready to paint.
	function ensureCacheBand(intOffset: number, rows: number, hist: number) {
		if (!invokeRef) return;
		const lo = Math.max(0, hist - intOffset - rows);
		const hi = hist - intOffset + 2 * rows;
		const firstChunk = Math.floor(lo / ROW_CACHE_CHUNK);
		const lastChunk = Math.floor(hi / ROW_CACHE_CHUNK);
		for (let chunk = firstChunk; chunk <= lastChunk; chunk++) {
			if (chunk < 0 || requestedChunks.has(chunk)) continue;
			requestedChunks.add(chunk);
			void fetchChunk(chunk);
		}
	}

	async function fetchChunk(chunk: number) {
		if (!invokeRef) return;
		const start = chunk * ROW_CACHE_CHUNK;
		const cacheGeneration = scroll.cacheGeneration;
		const liveEpoch = scroll.liveEpoch;
		// First all-time row that was still a live screen row when the fetch began.
		const liveFromAbs = currentFrame ? currentFrame.historyBase + currentFrame.historySize : 0;
		scroll.beginChunkFetch(chunk);
		try {
			const res = await invokeRef("terminal_styled_rows", {
				sessionId: props.sessionId,
				start,
				count: ROW_CACHE_CHUNK,
			});
			// Unmounted during the await: the row cache is released, so don't
			// repopulate it or schedule a render against it.
			if (!alive || !scroll.isCacheGenerationCurrent(cacheGeneration)) return;
			// Both transports deliver raw bytes; the shape still gets checked so a
			// non-binary answer is dropped rather than decoded as an empty chunk.
			const buffer = toBinaryPayload(res);
			if (!buffer) return;
			const decoded = decodeStyledRange(buffer);
			if (!decoded) {
				// Leave the range uninstalled and release its request key so the next
				// cache-band pass can fetch it again. A live full frame is the normal
				// synchronization barrier and also guarantees another render pass.
				requestedChunks.delete(chunk);
				invokeRef?.("terminal_request_frame", { sessionId: props.sessionId }).catch(ipcErr("terminal_request_frame"));
				return;
			}
			if (!scroll.cacheFetchedRows(decoded.rows, liveEpoch, liveFromAbs)) requestedChunks.delete(chunk);
			if (scroll.position != null) scheduleSmoothRender();
			else {
				// The live paint draws from rowMap, not this cache: a landed chunk can only
				// change the marker plan (lookback rows above the viewport). Re-plan it and
				// let the renderer's layout diff repaint the slots whose projection moved;
				// forcing a full repaint redrew the whole grid on every streaming frame.
				markerPlanStale = true;
				scheduleRepaint(true);
			}
		} catch (e) {
			if (!scroll.isCacheGenerationCurrent(cacheGeneration)) return;
			requestedChunks.delete(chunk);
			ipcErr("terminal_styled_rows")(e);
		} finally {
			scroll.endChunkFetch(chunk);
		}
	}

	// --- Answers-only view ---
	// A panel above the canvas listing every user prompt of the session, each with the
	// 💬 answers of its turn, read from the backend grid (scrollback included) through the same
	// `terminal_styled_rows` reader as the scroll row cache. The PTY and the grid
	// are untouched; closing the panel returns to the live terminal as it was.
	const [answersView, setAnswersView] = createSignal<AnswersTurn[] | null>(null, {
		equals: sameAnswersHistory,
	});
	const answersCache = newTurnCache();
	let answersGeneration = 0;
	let answersTimer: ReturnType<typeof setTimeout> | undefined;
	const answersOnly = () => terminalsStore.get(props.terminalId)?.answersOnly === true;

	async function fetchStyledRange(start: number, count: number): Promise<StyledRange | null> {
		if (!invokeRef) return null;
		try {
			const buffer = toBinaryPayload(
				await invokeRef("terminal_styled_rows", { sessionId: props.sessionId, start, count }),
			);
			return buffer ? decodeStyledRange(buffer) : null;
		} catch (e) {
			ipcErr("terminal_styled_rows")(e);
			return null;
		}
	}

	// DEFERRED (2026-10-17) — Answers-only refresh still classifies the running turn in full.
	// Bounding it needs a lazy history/copy contract; canvas viewport planning does not change that contract.
	async function refreshAnswers() {
		const frame = currentFrame;
		if (!alive || !frame) return;
		const generation = ++answersGeneration;
		const endAbs = frame.historyBase + frame.historySize + frame.screenRows;
		const turns = await readAnswersHistory(
			fetchStyledRange,
			terminalsStore.get(props.terminalId)?.userPromptLines ?? [],
			frame.historyBase,
			endAbs,
			answersCache,
		);
		// A newer refresh, the toggle going off, or unmount during the await wins.
		if (!turns || generation !== answersGeneration || !alive || !answersOnly()) return;
		setAnswersView(turns);
	}

	/** New output while the panel is open: re-read the turn, at most every 400 ms. */
	function scheduleAnswersRefresh() {
		if (answersTimer) return;
		answersTimer = setTimeout(() => {
			answersTimer = undefined;
			void refreshAnswers();
		}, 400);
	}

	createEffect(() => {
		if (answersOnly()) {
			untrack(() => void refreshAnswers());
		} else {
			answersGeneration++;
			setAnswersView(null);
		}
	});

	// During a gesture the cursor/selection canvas is hidden (those are anchored to
	// the backend frame and we're not selecting while scrolling). The suggest/intent
	// masks (overlayRef) stay visible — they're rebuilt from the cache and scroll
	// with the content, so they neither flicker nor uncover the raw suggest text.
	function setScrollOverlaysHidden(hidden: boolean) {
		if (overlaysHiddenForScroll === hidden) return;
		overlaysHiddenForScroll = hidden;
		if (overlayCanvasRef) overlayCanvasRef.style.visibility = hidden ? "hidden" : "";
	}

	// Wipe the overscan canvas. The above/below rows are only meaningful mid-gesture
	// while the stage slides; at rest the (opaque) base canvas covers the viewport but
	// the overscan's below-row strip peeks out beneath it. Leaving the last gesture's
	// row there shows it as a ghost line below the viewport, so clear on every return
	// to rest.
	function clearOverscan() {
		if (!octxOverscan || !overscanCanvasRef) return;
		const dpr = metrics()?.dpr ?? window.devicePixelRatio ?? 1;
		octxOverscan.clearRect(-GUTTER_PX, 0, overscanCanvasRef.width / dpr, overscanCanvasRef.height / dpr);
	}

	// Leave smooth-scroll mode: restore the overlays and repaint the base from the
	// real backend frame at its committed offset.
	function endSmoothScroll() {
		setScrollOverlaysHidden(false);
		if (stageRef) stageRef.style.transform = "";
		clearOverscan();
		const m = metrics();
		if (currentFrame && m) {
			fullRepaintNeeded = true;
			paintFrame(currentFrame, m);
		}
	}

	// Cancel an in-flight smooth gesture and restore the resting state. Self-contained:
	// also cancels the wheel gesture-end timer so a late resetScrollGesture can't fire
	// after we've handed control to another scroll path (scrollbar, programmatic jump).
	function resetSmoothScroll(repaint = true) {
		clearTimeout(scrollGestureEndTimer);
		// That timer is what clears the forwarded wheel's sub-notch residual
		// (onWheelGestureEnd), so cancelling it must clear the residual too: typing,
		// a resize or a scrollbar drag would otherwise leave it to the next gesture.
		resetWheelNotch(wheelNotch);
		if (scrollRafId) {
			cancelAnimationFrame(scrollRafId);
			scrollRafId = 0;
		}
		if (smoothRafId) {
			cancelAnimationFrame(smoothRafId);
			smoothRafId = 0;
		}
		const hadSmoothPosition = scroll.position != null;
		clearSettlePending();
		scroll.cancel();
		if (hadSmoothPosition && repaint) {
			endSmoothScroll();
		} else if (!repaint) {
			setScrollOverlaysHidden(false);
			if (stageRef) stageRef.style.transform = "";
			clearOverscan();
		}
	}

	// Seed the cache with the current viewport's rows so the first frame of a gesture
	// has content to paint immediately (the band prefetch fills the rest).
	function seedCacheFromCurrentFrame() {
		if (!currentFrame) return;
		const base = currentFrame.historyBase + currentFrame.historySize - currentFrame.displayOffset;
		scroll.cacheRows(Array.from(rowMap, ([r, row]) => ({ abs: base + r, row })));
	}

	function applySmoothScroll(deltaLines: number) {
		if (scroll.position == null) {
			// Entering a gesture: rebuild the cache from the current era (drops rows
			// staled by scrollback eviction). The overlay is NOT hidden — renderSmooth
			// repaints it from the cache so the selection highlight survives the scroll.
			scroll.clearCache();
			seedCacheFromCurrentFrame();
		}
		clearSettlePending();
		const hist = currentFrame?.historySize ?? 0;
		const position = scroll.applyDelta(deltaLines, currentFrame?.displayOffset ?? 0, hist);
		// Commit the integer floor so the backend display tracks the cache base.
		scheduleScrollFlush();
		// Reached the bottom — hand off to normal rendering (resume following output)
		// once the backend frame arrives at offset 0. No motion: 0 has no fractional part.
		if (position === 0) {
			scroll.settleTarget = 0;
		}
		scheduleSmoothRender();
	}

	// Gesture ended. Snap to the nearest line and hand off to normal (backend-frame)
	// rendering so the resting state always has scrollPosF === null. The old no-snap
	// behavior left scrollPosF at a fractional rest indefinitely; scheduleRepaint()
	// bails while scrollPosF != null, so the base canvas would never repaint again →
	// BLACK on the next resize / repo-switch / split-move (only on terminals that had
	// been scrolled, hence the history-size correlation). Snapping settles scrollPosF
	// back to null so repaints resume by construction.
	function resetScrollGesture() {
		const target = scroll.snap();
		if (target == null) return;
		scheduleScrollFlush();
		if (currentFrame && currentFrame.displayOffset === target) {
			// Backend already sits on the snapped line — no new frame will arrive to
			// trigger the onFrame handoff, so commit to normal rendering right now.
			clearSettlePending();
			scroll.position = null;
			endSmoothScroll();
			return;
		}
		// Otherwise keep cache-rendering the snapped line until the backend frame
		// reaches `target` (onFrame settle handler).
		scroll.settleTarget = target;
		scheduleSmoothRender();
	}

	// Forwarded-wheel gesture went idle: drop the pixel accumulator (a trailing
	// sub-notch residual must not leak into the next, unrelated gesture) and let any
	// in-flight scrollback gesture settle the normal way. resetScrollGesture is a
	// no-op when there is no smooth-scroll position, so this is safe to call even when
	// the wheel was being forwarded to the app the whole time.
	function onWheelGestureEnd() {
		resetWheelNotch(wheelNotch);
		resetScrollGesture();
	}

	// Apply one wheel/touch delta (raw pixels) with gesture acceleration → smooth
	// sub-line scroll. The acceleration ramp is capped (gestureAccelFactor) and resets
	// on direction reversal (accumulateGesture) so a long momentum fling can't ramp
	// past a 2x ceiling or keep accelerating a scroll-back after the gesture reverses.
	function handleScrollDelta(dy: number) {
		const m = metrics();
		const ch = m?.cellHeight ?? 20;
		const screenPx = ch * (lastResizeRows || 24);
		const distance = scroll.accumulateGesture(dy);
		applySmoothScroll((dy * gestureAccelFactor(distance, screenPx)) / ch);
	}

	// The transport normalizes every payload shape (see toBinaryPayload) and drops
	// the ones that are not binary, so a frame arrives here as bytes or not at all.
	function onFrame(buffer: ArrayBuffer) {
		// Freeze-investigation: a frame storm starving the rAF loop breadcrumbs here.
		markPerf("term.onFrame");

		// Frame receipt ordering: ack FIRST (the ack only reopens the delivery gate;
		// the ticker sends the next frame on its own schedule, so ack must never wait
		// on decode/paint), then decode (cheap) which keeps rowMap + currentFrame alive
		// for the overlay (cursor/selection/links/search/scrollbar) and input semantics.
		//
		// Desktop visibility admission stops grid delivery while hidden. A frame
		// already queued before hide can still arrive; acknowledge it on the
		// trailing timer. Browser sockets keep their independent frame stream.
		framesReceived++;
		if (hidden) hiddenAck.schedule();
		else ackFrame();
		recordWorkloadArrival(props.sessionId, buffer, hidden);
		const timing = isFrameTimingEnabled();
		const decodeT0 = timing ? performance.now() : 0;
		// rowMap is the merge base for partial rows (see ROW_PARTIAL_FLAG): they
		// carry only their damaged columns and take the rest of the line from what
		// is already on screen.
		const frame = decodeBinaryFrame(buffer, rowMap);
		if (frame && terminalsStore.get(props.terminalId)?.historyBase !== frame.historyBase) {
			terminalsStore.update(props.terminalId, { historyBase: frame.historyBase });
		}
		if (timing) recordFrameTiming(props.sessionId, "decode", performance.now() - decodeT0);
		if (!frame) {
			// The only way to land here is a buffer shorter than the 26-byte header:
			// declared row/trailer truncation returns an empty frame with
			// needsFullFrame instead. The backend never sends an undersized header, so
			// this is a wire-format bug and must not be silent.
			// DEFERRED (2026-08-18) — no resync request on this path. The rows of a
			// dropped frame are gone (damage was consumed backend-side), but asking
			// for a full frame on a stream that is producing malformed buffers turns
			// one bad frame into a request loop at IPC rate. Revisit if this log is
			// ever seen in the wild — then we know the real failure mode.
			appLogger.error("terminal", "grid frame too short to decode", {
				sessionId: props.sessionId,
				byteLength: buffer.byteLength,
			});
			return;
		}

		// Bells are delivered by the backend session event, independently of frames.
		// Everything below paints, scans links or fills the scroll cache for a
		// viewport that is not on screen.
		if (hidden) return;

		// Grid decision: geom/scroll/full-replace/scroll-wait for the rowMap.
		const decision = decideFrameGrid(
			{
				lastScreenRows,
				lastScreenCols,
				lastDisplayOffset,
				lastHistorySize,
				lastHistoryBase,
				lastAltScreen,
				awaitingFullFrame,
			},
			frame,
			lastResizeRows,
		);
		const { geomChanged, scrollChanged, screenChanged } = decision;

		// A primary/alternate swap replaces the entire absolute-row universe. Reset
		// every stateful consumer as one transaction. A partial first frame cannot
		// inherit either rows or interaction state from the previous screen era.
		if (screenChanged) {
			screenGeneration++;
			resetSmoothScroll(false);
			scroll.clearCache();
			resetWheelNotch(wheelNotch);
			selection.clear();
			stopSelectionScroll();
			clearSearchState();
			rowMap.clear();
			pendingDirtyRows.clear();
			clearDetectedLinks();
			linkMenu.close();
			hoveredLink = null;
			canvasRef.style.cursor = "text";
			if (reconcileTimer) clearTimeout(reconcileTimer);
			reconcileTimer = undefined;
			reconcileBurstStart = null;
			reconcileHealPending = false;
			fullRepaintNeeded = true;
		}

		// When geometry changes, viewport is entirely different — must clear and repaint
		if (geomChanged) {
			// Interim old-frame paints can refill ownership after the resize request.
			// Accepting reflow must invalidate those boundaries and in-flight reads too.
			scroll.clearCache();
			selection.clear();
			stopSelectionScroll();
			rowMap.clear();
			clearDetectedLinks();
			fullRepaintNeeded = true;
		}

		if (decision.holdPreviousFrame) {
			// Same-generation viewport shifts retain the last coherent frame until its
			// replacement arrives. Screen-era and geometry changes are hard boundaries:
			// keep currentFrame null so pointer/copy paths cannot act on stale coordinates.
			if (screenChanged || geomChanged) {
				currentFrame = null;
				if (screenChanged) lastAltScreen = frame.altScreen;
				if (geomChanged) {
					lastScreenRows = frame.screenRows;
					lastScreenCols = frame.screenCols;
				}
			}
			awaitingFullFrame = true;
			if (decision.requestFullFrame) {
				const request = invokeRef?.("terminal_request_frame", { sessionId: props.sessionId });
				if (!request) {
					awaitingFullFrame = false;
				} else {
					request.catch((error) => {
						// Keep the coherent frame, but let the next delta retry the pull.
						awaitingFullFrame = false;
						ipcErr("terminal_request_frame")(error);
					});
				}
			}
			return;
		}
		awaitingFullFrame = false;
		// Purged history cannot acknowledge a gesture that still targets a removed row.
		if (scroll.position != null && scroll.position > frame.historySize) resetSmoothScroll(false);

		if (scrollChanged || geomChanged || screenChanged) {
			if (hoveredLink) {
				hoveredLink = null;
				canvasRef.style.cursor = "text";
			}
		}
		// Lines that scrolled into history since the last accepted frame, in the
		// eviction-stable all-time space. Geometry and screen changes start a new era.
		const historyGrowth =
			screenChanged || geomChanged ? 0 : frame.historyBase + frame.historySize - (lastHistoryBase + lastHistorySize);
		// The rows that just left the live screen carry their final content only now.
		if (historyGrowth > 0) {
			const liveTop = lastHistoryBase + lastHistorySize;
			scroll.commitLiveRows(liveTop, liveTop + historyGrowth);
		} else if (historyGrowth < 0) {
			// History rewound: the resize-repaint dedupe removed rows (or the scrollback
			// was erased). Every row newer than the removed ones now has a lower all-time
			// index, and the frame does not say where they were, so no cached row or
			// chunk in flight can be trusted (#1264-89c8). This frame reseeds the viewport.
			scroll.clearCache();
		}
		// These describe the merge origin for the next frame even when history and
		// display offset advanced together and left the visible all-time top stable.
		lastDisplayOffset = frame.displayOffset;
		lastHistorySize = frame.historySize;
		lastHistoryBase = frame.historyBase;
		lastScreenRows = frame.screenRows;
		lastScreenCols = frame.screenCols;
		lastAltScreen = frame.altScreen;

		// [dup] desync detector (perfDebug): if this full frame is the one pulled by a
		// reconcile at rest (no scroll/geom change), snapshot the partial-accumulated
		// rowMap BEFORE it's replaced. Any viewport row that differs from the grid below
		// was stale on the canvas — a stranded row the partial frames never carried
		// (alacritty damage under-report on in-place TUI redraws). Logged after the merge.
		let dupHealSnapshot: Map<number, string> | null = null;
		if (reconcileHealPending && decision.fullReplace && !decision.geomChanged && !decision.scrollChanged) {
			dupHealSnapshot = new Map();
			for (const [idx, row] of rowMap) dupHealSnapshot.set(idx, rowToText(row));
		}

		// When backend sends all screen rows, replace rowMap to discard stale entries
		if (decision.fullReplace) {
			reconcileHealPending = false;
			if (scrollChanged) clearDetectedLinks();
			// A full wire replacement is not a canvas invalidation. The renderer
			// can retain matching pixels; geometry/screen/theme changes invalidate separately.
		}
		// Damage can include unchanged text (cursor, colours, or a full redraw).
		// Compare before installing the new rows: clearing those matches while the
		// asynchronous search refresh is pending makes every highlight blink.
		const rewrittenSearchRows = new Set<number>();
		if (searchQuery) {
			const viewportTop = frame.historySize - frame.displayOffset;
			for (const row of frame.rows) {
				const previous = rowMap.get(row.index);
				if (scrollChanged || !previous || rowToText(previous) !== rowToText(row)) {
					rewrittenSearchRows.add(viewportTop + row.index);
				}
			}
		}
		const linkRows = new Set([...wrappedLinkSpans.keys(), ...frame.rows.map((row) => row.index)]);
		installFrameRows(rowMap, frame, decision);
		refreshWrappedLinkSpans();
		if (hoveredLink && hoverSignature(rowMap, hoveredLink) !== hoveredSignature) {
			hoveredLink = null;
			canvasRef.style.cursor = "text";
		}
		for (const row of frame.rows) pendingDirtyRows.add(row.index);
		for (const row of linkRows) scanRowForLinks(row);
		for (const row of detectedLinks.keys()) {
			if (!rowMap.has(row)) detectedLinks.delete(row);
		}

		// A partial row arrived for a line we do not hold — it was dropped rather
		// than painted with holes, so pull the whole screen back. Self-limiting:
		// terminal_request_frame forces full damage, and a full frame repopulates
		// every row, so the next frame cannot land here again for the same reason.
		if (frame.needsFullFrame) {
			fullRepaintNeeded = true;
			invokeRef?.("terminal_request_frame", { sessionId: props.sessionId }).catch(ipcErr("terminal_request_frame"));
		}

		// Invalidate only changed text; unchanged rows keep their decorations until
		// the backend refresh adopts the next result. Changed rows still clear now
		// so a highlight cannot linger over text that no longer matches.
		if (searchQuery && frame.rows.length > 0) {
			search.dropRows(rewrittenSearchRows);
			scheduleSearchRefresh();
		}

		// [dup] desync detector: diff the pre-heal snapshot against the now-authoritative
		// rowMap. Diverging rows were stale on the canvas until this reconcile healed them.
		if (dupHealSnapshot) {
			const diverged: number[] = [];
			for (const [idx, oldText] of dupHealSnapshot) {
				const nr = rowMap.get(idx);
				const newText = nr ? rowToText(nr) : "";
				if (oldText !== newText) diverged.push(idx);
			}
			if (diverged.length > 0) {
				const sample = diverged.slice(0, 5).map((i) => {
					const nr = rowMap.get(i);
					return `#${i}: "${(dupHealSnapshot?.get(i) ?? "").slice(0, 40)}" => "${(nr ? rowToText(nr) : "").slice(0, 40)}"`;
				});
				appLogger.warn("terminal", `[dup] canvas desync healed: ${diverged.length} stale viewport row(s)`, {
					sessionId: props.sessionId,
					divergedRows: diverged,
					sample,
				});
			}
		}

		currentFrame = frame;
		// A frame at our own size confirms the reclaim: release the once-per-foreign-size latch.
		if (frame.screenRows === lastResizeRows && frame.screenCols === lastResizeCols) reclaimAskedFor = "";
		clearSelectionIfEvicted(frame);

		// Re-anchor the soft-keyboard lift to the new cursor row (touch + keyboard
		// open only; a cheap no-op otherwise). currentFrame is a plain ref, so the
		// keyboard effect can't track cursor moves — this is the cursor-move trigger.
		updateKeyboardLift();

		// Partial frames merge by index and can strand stale rows (grid stays correct,
		// canvas drifts → duplicate/vanished blocks). A full frame already rebuilt the
		// rowMap, so only reconcile after partial frames; the debounce coalesces bursts.
		if (!decision.fullReplace) scheduleReconcile();

		// Smooth scroll: seed the client-side row cache from each frame's rows, keyed
		// by the eviction-stable absolute index `historyBase + historySize -
		// displayOffset + index`. `historyBase` (lines evicted from the history top)
		// climbs by exactly what the grid-relative coordinate loses on eviction, so a
		// physical line keeps its key for life — no stale row aliases onto a new one
		// after the scrollback cap rotates. Also pump a live render if a gesture is active.
		//
		// Seed on every frame, also while the backend trails the gesture: a row is keyed
		// by its eviction-stable absolute index, so a lagging frame still says what
		// each of its rows holds NOW. Skipping it left the rows an agent rewrites in
		// place (spinner, status, live region) painting their old text for as long
		// as the gesture ran (#1264-89c8).
		// The gesture offset is relative to the history bottom: move it with the
		// output first, so the cache render and the seed below stay on the same lines.
		if (scroll.followHistory(historyGrowth, frame.historySize, frame.displayOffset)) scheduleScrollFlush();
		const base = frame.historyBase + frame.historySize - frame.displayOffset;
		scroll.cacheRows(frame.rows.map((row) => ({ abs: base + row.index, row })));
		if (scroll.acceptSettledFrame(frame.displayOffset)) {
			// Backend reached the snapped line — hand off to normal rendering
			// seamlessly (the cache render already shows this exact frame).
			clearSettlePending();
			endSmoothScroll();
		} else if (scroll.scrolling) {
			// Active gesture: re-render against the freshly seeded cache.
			scheduleSmoothRender();
		} else if (scroll.position == null && stageRef?.style.transform) {
			// At rest on a line: clear any stray transform. (Gesture end always
			// snaps to a line and settles scrollPosF → null, so there is no
			// lingering fractional rest to keep a transform alive.)
			stageRef.style.transform = "";
			clearOverscan();
		}

		// Only compare content when the selection is fully on-screen — off-screen rows return empty
		// strings from getLocalSelectionText() causing spurious mismatches that clear the selection.
		if (shouldValidateSelectionSnapshot(selection, decision.fullReplace, selectionAbsRowToViewport)) {
			const nowText = getLocalSelectionText(selection, selectionAbsRowToViewport, rowMap);
			if (nowText !== selection.localSnapshot) selection.clear();
		}

		scheduleRepaint();
		scheduleFileLinkVerification();
	}

	// --- Link detection ---

	const FILE_PATH_RE = filePathRegex();
	const FILE_URL_RE = fileUrlRegex();

	// Per-session cache: cwd + candidate identities → verified spans (null = checked, none exist)
	const fileLinkCache = linkController.fileCache;
	const FILE_LINK_RECHECK_MS = 3_000;
	const FILE_LINK_CACHE_MAX = 500;

	function refreshWrappedLinkSpans() {
		wrappedLinkSpans.clear();
		wrappedLinkSources = wrappedLinkSources.filter((source) => {
			const rows = logicalRows(rowMap, source.startRow);
			const text = rows
				.map(({ row }) => {
					let text = "";
					for (let col = 0; col < row.count; col++) {
						if (row.codepoints[col] !== 0) text += cellText(row, col);
					}
					return text;
				})
				.join("")
				.trimEnd();
			const end = source.index + source.text.length;
			if (
				text.slice(source.index, end) !== source.text ||
				text.slice(Math.max(0, source.index - 1), source.index) !== source.before ||
				text.slice(end, end + 1) !== source.after
			)
				return false;
			const spans = logicalStringSpanToCells(rowMap, source.startRow, text, source.index, end);
			if (spans.length < 2) return false;
			for (const span of spans) {
				const existing = wrappedLinkSpans.get(span.row) ?? [];
				existing.push({ colStart: span.colStart, colEnd: span.colEnd });
				wrappedLinkSpans.set(span.row, existing);
			}
			return true;
		});
	}

	function fileCandidates(rowIndex: number, text: string) {
		const candidates: { colStart: number; colEnd: number; raw: string }[] = [];
		for (const [regex, fileUrl] of [
			[FILE_PATH_RE, false],
			[FILE_URL_RE, true],
		] as const) {
			regex.lastIndex = 0;
			let match: RegExpExecArray | null;
			while ((match = regex.exec(text)) !== null) {
				const index = fileUrl ? match.index : text.indexOf(match[1], match.index);
				const end = fileUrl ? match.index + match[0].length : index + match[1].length;
				const cells = rowStringSpanToCells(rowMap, rowIndex, index, end);
				if (cells) candidates.push({ colStart: cells[0], colEnd: cells[1], raw: match[1] });
			}
		}
		return candidates;
	}

	// Decorations depend on candidate text and cell positions, not a spinner elsewhere
	// on the same row. Include cwd because the same relative path can resolve differently.
	function fileCacheKey(candidates: ReturnType<typeof fileCandidates>) {
		return JSON.stringify([terminalsStore.get(props.terminalId)?.cwd ?? "", candidates]);
	}

	function scanRowForLinks(rowIndex: number) {
		const row = rowMap.get(rowIndex);
		if (!row) {
			detectedLinks.delete(rowIndex);
			return;
		}
		const text = rowToText(row);
		const spans: { colStart: number; colEnd: number }[] = [];

		for (const url of matchWebUrls(text)) {
			const cells = rowStringSpanToCells(rowMap, rowIndex, url.index, url.index + url.text.length);
			if (cells) spans.push({ colStart: cells[0], colEnd: cells[1] });
		}

		// File paths: only underline if previously verified to exist
		const cached = fileLinkCache.get(fileCacheKey(fileCandidates(rowIndex, text)));
		if (cached?.spans) {
			spans.push(...cached.spans);
		}

		// Spans from links that span soft-wrapped rows (web + file://) — invisible
		// from this single row's text, so merged from the wrapped-link map that
		// verifyVisibleFileLinks() builds via terminal_get_logical_line.
		const wrapped = wrappedLinkSpans.get(rowIndex);
		if (wrapped) spans.push(...wrapped);

		if (spans.length > 0) detectedLinks.set(rowIndex, spans);
		else detectedLinks.delete(rowIndex);
	}

	function scheduleFileLinkVerification() {
		linkController.scheduleVerification(verifyVisibleFileLinks);
	}

	async function verifyVisibleFileLinks() {
		const ref = invokeRef;
		if (!ref || !alive) return;
		const generation = screenGeneration;
		const maxRow = currentFrame?.screenRows || lastResizeRows;
		const now = Date.now();
		const toCheck: { key: string; candidates: { colStart: number; colEnd: number; raw: string }[] }[] = [];

		for (let i = 0; i < maxRow; i++) {
			const row = rowMap.get(i);
			if (!row) continue;
			const text = rowToText(row);

			const candidates = fileCandidates(i, text);
			const key = fileCacheKey(candidates);
			const cached = fileLinkCache.get(key);
			if (cached) {
				if (cached.spans !== null) continue;
				if (now - cached.ts < FILE_LINK_RECHECK_MS) continue;
			}

			if (candidates.length > 0) toCheck.push({ key, candidates });
		}

		const termId = terminalsStore.getTerminalForSession(props.sessionId);
		const termData = termId ? terminalsStore.get(termId) : undefined;
		const cwd = termData?.cwd || "";
		let anyFound = false;

		// Single-row verification
		// One call for the whole screen. This used to be one IPC per candidate,
		// awaited row by row, so a screen with links on twenty rows cost twenty
		// serial round trips — each one a filesystem-resolving hop for a single
		// string. The backend answers positionally, so the flat result is sliced
		// back onto the rows it came from.
		if (toCheck.length > 0) {
			const flat = toCheck.flatMap((item) => item.candidates.map((c) => c.raw));
			let resolved: (unknown | null)[];
			try {
				resolved = (await ref("resolve_terminal_paths", { cwd, candidates: flat })) as (unknown | null)[];
			} catch (e) {
				appLogger.debug("terminal", "resolve_terminal_paths failed", { count: flat.length, error: e });
				resolved = [];
			}
			if (!alive || generation !== screenGeneration) return;

			let at = 0;
			for (const item of toCheck) {
				const verified: { colStart: number; colEnd: number }[] = [];
				for (const c of item.candidates) {
					if (resolved[at]) verified.push({ colStart: c.colStart, colEnd: c.colEnd });
					at++;
				}
				if (fileLinkCache.size >= FILE_LINK_CACHE_MAX) {
					const oldest = fileLinkCache.keys().next().value;
					if (oldest !== undefined) fileLinkCache.delete(oldest);
				}
				fileLinkCache.set(item.key, { spans: verified.length > 0 ? verified : null, ts: Date.now() });
				if (verified.length > 0) anyFound = true;
			}
		}

		// Multi-row pass: detect web (http/https) + file:// URLs spanning
		// soft-wrapped rows. Each full-width row is a wrap candidate; the joined
		// logical line is scanned and any match that crosses a row boundary has
		// its per-row spans recorded in wrappedLinkSpans (merged by scanRowForLinks
		// so they survive the per-frame rebuild). Rebuilt fresh each pass.
		const nextWrappedSources: WrappedLinkSource[] = [];
		// Publish the next verification atomically; never expose an empty map while IPC awaits.
		const recordWrappedSpans = (startRow: number, text: string, matchIndex: number, matchEnd: number) => {
			nextWrappedSources.push({
				startRow,
				index: matchIndex,
				text: text.slice(matchIndex, matchEnd),
				before: text.slice(Math.max(0, matchIndex - 1), matchIndex),
				after: text.slice(matchEnd, matchEnd + 1),
			});
		};
		const spansMultipleRows = (startRow: number, text: string, matchIndex: number, matchEnd: number) =>
			logicalStringSpanToCells(rowMap, startRow, text, matchIndex, matchEnd).length > 1;

		// Candidate rows: full-width rows that might be part of a soft-wrapped
		// web/file:// URL. Collected up front (no IPC) so every logical-line
		// lookup below can fire concurrently instead of one row at a time.
		const wrapCandidateRows: number[] = [];
		for (let i = 0; i < maxRow; i++) {
			const row = rowMap.get(i);
			if (!row) continue;
			const text = rowToText(row);
			if (!row.wrapped) continue;
			if (!text.includes("file://") && !/https?:\/\//.test(text)) continue;
			wrapCandidateRows.push(i);
		}

		if (wrapCandidateRows.length > 0) {
			// One terminal_get_logical_line per candidate row, all in flight at once —
			// this used to await them one row at a time, so a screen with N wrap
			// candidates cost N serial round trips before any of it resolved.
			const logicalLines = await Promise.all(
				wrapCandidateRows.map(async (i) => {
					try {
						const [startRow, logicalText] = (await ref("terminal_get_logical_line", {
							sessionId: props.sessionId,
							row: i,
						})) as [number, string];
						return { i, startRow, logicalText };
					} catch {
						return null; // terminal_get_logical_line not available on this backend
					}
				}),
			);
			if (!alive || generation !== screenGeneration) return;

			const checkedLogicalStarts = new Set<number>();
			// file:// candidates across every logical line, resolved in ONE call —
			// the same batching the single-row pass above already does.
			const fileCandidates: { startRow: number; logicalText: string; index: number; matchEnd: number; raw: string }[] =
				[];

			for (const result of logicalLines) {
				if (!result) continue;
				const { i, startRow, logicalText } = result;
				const row = rowMap.get(i);
				if (!row) continue;
				if (startRow === i && logicalText === rowToText(row)) continue; // single row
				if (checkedLogicalStarts.has(startRow)) continue;
				checkedLogicalStarts.add(startRow);

				// Web URLs — no path resolution needed.
				for (const url of matchWebUrls(logicalText)) {
					const matchEnd = url.index + url.text.length;
					if (!spansMultipleRows(startRow, logicalText, url.index, matchEnd)) continue;
					recordWrappedSpans(startRow, logicalText, url.index, matchEnd);
					anyFound = true;
				}

				// file:// URLs — underline only once resolved to a real path.
				FILE_URL_RE.lastIndex = 0;
				let m: RegExpExecArray | null;
				while ((m = FILE_URL_RE.exec(logicalText)) !== null) {
					const matchEnd = m.index + m[0].length;
					if (!spansMultipleRows(startRow, logicalText, m.index, matchEnd)) continue;
					fileCandidates.push({ startRow, logicalText, index: m.index, matchEnd, raw: m[1] });
				}
			}

			if (fileCandidates.length > 0) {
				let resolved: (unknown | null)[];
				try {
					resolved = (await ref("resolve_terminal_paths", {
						cwd,
						candidates: fileCandidates.map((c) => c.raw),
					})) as (unknown | null)[];
				} catch (e) {
					appLogger.debug("terminal", "resolve_terminal_paths failed", {
						count: fileCandidates.length,
						error: e,
					});
					resolved = [];
				}
				if (!alive || generation !== screenGeneration) return;
				fileCandidates.forEach((c, idx) => {
					if (resolved[idx]) {
						recordWrappedSpans(c.startRow, c.logicalText, c.index, c.matchEnd);
						anyFound = true;
					}
				});
			}
		}

		if (generation !== screenGeneration) return;
		const hadWrapped = wrappedLinkSources.length > 0;
		wrappedLinkSources = nextWrappedSources;
		refreshWrappedLinkSpans();
		if (anyFound || hadWrapped) {
			for (let i = 0; i < maxRow; i++) scanRowForLinks(i);
			scheduleRepaint();
		}
	}

	let linkThrottle: ReturnType<typeof setTimeout> | undefined;

	/** Hover probe: the link under the cell becomes `hoveredLink`; a newer probe supersedes this one. */
	async function checkLinksAtRow(row: number, col: number) {
		if (!invokeRef || !alive) return;
		const gen = linkController.beginCheck();
		const found = await resolveLinkAt(row, col, () => !linkController.isCurrent(gen));
		if (found === STALE) return;
		hoveredLink = found;
		hoveredSignature = found ? hoverSignature(rowMap, found) : "";
		canvasRef.style.cursor = hoveredLink && currentLinkVisuals().pointer ? "pointer" : "text";
		if (currentFrame) {
			const m = metrics();
			if (m) repaintOverlay(currentFrame, m);
		}
	}

	/** The link under the cell, or `STALE` when `isStale` turned true while resolving. Touches no hover state. */
	async function resolveLinkAt(
		row: number,
		col: number,
		isStale: () => boolean,
	): Promise<HoveredLink | null | typeof STALE> {
		const ref = invokeRef;
		if (!ref || !alive) return STALE;

		// OSC 8 hyperlinks take priority — the program explicitly tagged this cell
		try {
			const span = (await ref("terminal_hyperlink_span", {
				sessionId: props.sessionId,
				row,
				col,
			})) as [number, number, string] | null;
			if (span) {
				const [colStart, colEnd, uri] = span;
				let resolvedPath = uri;
				if (!uri.startsWith("http://") && !uri.startsWith("https://")) {
					const raw = uri.startsWith("file://") ? uri.slice(7) : uri;
					const termId = terminalsStore.getTerminalForSession(props.sessionId);
					const termData = termId ? terminalsStore.get(termId) : undefined;
					const cwd = termData?.cwd || "";
					try {
						const r = (await ref("resolve_terminal_path", { cwd, candidate: raw })) as {
							absolute_path: string;
							is_directory: boolean;
						} | null;
						if (r) resolvedPath = r.absolute_path;
					} catch {
						/* resolve failed — use raw URI */
					}
				}
				if (!alive || isStale()) return STALE;
				return { row, colStart, colEnd, path: resolvedPath };
			}
		} catch {
			/* ignore — command may not exist on older backend */
		}
		if (!alive || isStale()) return STALE;

		let rowText: string;
		try {
			rowText = (await ref("terminal_get_row_text", {
				sessionId: props.sessionId,
				row,
			})) as string;
		} catch {
			return STALE;
		}
		if (!alive || isStale()) return STALE;

		const cacheKey = `${row}:${rowText}`;
		let links = linkCache.get(cacheKey);
		if (links === undefined) {
			const fpRe = FILE_PATH_RE;
			const fuRe = FILE_URL_RE;
			const fileMatches: { text: string; candidate: string; index: number }[] = [];
			const urlMatches: { text: string; path: string; index: number }[] = [];
			let match: RegExpExecArray | null;

			// Web URLs (no resolution needed). A URL that reaches the row's right
			// edge may be soft-wrapped onto the next row — defer it to the
			// logical-line pass below so the FULL url is captured, not the
			// truncated single-row prefix (e.g. http://127.0.0.1:8090 wrapping to
			// ".../8" + "090" must not open as http://127.0.0.1:8).
			for (const url of matchWebUrls(rowText)) {
				if (url.index + url.text.length >= rowText.length) continue;
				urlMatches.push({ text: url.text, path: url.text, index: url.index });
			}

			// File paths
			fpRe.lastIndex = 0;
			while ((match = fpRe.exec(rowText)) !== null) {
				const idx = rowText.indexOf(match[1], match.index);
				fileMatches.push({ text: match[1], candidate: match[1], index: idx });
			}
			fuRe.lastIndex = 0;
			while ((match = fuRe.exec(rowText)) !== null) {
				fileMatches.push({ text: match[0], candidate: match[1], index: match.index });
			}

			if (fileMatches.length === 0 && urlMatches.length === 0) {
				linkCache.set(cacheKey, null);
				if (linkCache.size > 200) {
					const oldest = linkCache.keys().next().value;
					if (oldest !== undefined) linkCache.delete(oldest);
				}
				links = null;
			} else {
				// Resolve file paths
				const termId = terminalsStore.getTerminalForSession(props.sessionId);
				const termData = termId ? terminalsStore.get(termId) : undefined;
				const cwd = termData?.cwd || "";
				const resolvedFiles = await Promise.all(
					fileMatches.map(async (m) => {
						try {
							const r = (await ref("resolve_terminal_path", { cwd, candidate: m.candidate })) as {
								absolute_path: string;
								is_directory: boolean;
							} | null;
							if (!r) return null;
							let line: number | undefined;
							let col: number | undefined;
							const lc = m.candidate.match(/:(\d+)(?::(\d+))?$/);
							if (lc) {
								line = parseInt(lc[1], 10);
								if (lc[2]) col = parseInt(lc[2], 10);
							}
							return { text: m.text, path: r.absolute_path, line, col, index: m.index };
						} catch (e) {
							appLogger.debug("terminal", "resolve_terminal_path failed", { candidate: m.candidate, error: e });
							return null;
						}
					}),
				);
				const validFiles = resolvedFiles.filter(Boolean) as {
					text: string;
					path: string;
					line?: number;
					col?: number;
					index: number;
				}[];
				const allLinks = [...validFiles, ...urlMatches];
				links = allLinks.length > 0 ? allLinks : null;
				// A file that did not resolve may be written a moment later (the tool
				// call line prints before the file exists). Caching that miss would keep
				// the name dead on click after the 3 s re-verification underlines it.
				if (validFiles.length === fileMatches.length) {
					if (linkCache.size > 200) {
						const oldest = linkCache.keys().next().value;
						if (oldest !== undefined) linkCache.delete(oldest);
					}
					linkCache.set(cacheKey, links);
				}
			}
		}

		let found: HoveredLink | null = null;
		const decodedRow = rowMap.get(row);
		if (links) {
			for (const link of links) {
				const start = link.index ?? 0;
				const end = start + link.text.length;
				const cells = decodedRow
					? textSpanToCellRanges([{ index: row, row: decodedRow }], rowText, start, end)?.[0]
					: null;
				if (cells && col >= cells.colStart && col < cells.colEnd) {
					found = {
						row,
						colStart: cells.colStart,
						colEnd: cells.colEnd,
						path: link.path,
						line: link.line,
						col: link.col,
					};
					break;
				}
			}
		}

		// A web URL that reaches the row's right edge was deferred above (it may be
		// soft-wrapped); force the logical-line pass so it's re-detected on the
		// joined line even when the row happens not to be wrapped.
		const rowHasEdgeUrl = matchWebUrls(rowText).some((url) => url.index + url.text.length >= rowText.length);

		// If no single-row link found, try logical line (joins soft-wrapped rows)
		if (!found && ref) {
			try {
				const [startRow, logicalText] = (await ref("terminal_get_logical_line", {
					sessionId: props.sessionId,
					row,
				})) as [number, string];
				if (!alive || isStale()) return STALE;
				if (startRow !== row || logicalText !== rowText || rowHasEdgeUrl) {
					const logicalOffset = logicalCellToStringOffset(rowMap, startRow, logicalText, row, col);
					const fuRe = FILE_URL_RE;
					const fpRe = FILE_PATH_RE;
					const logicalMatches: { text: string; candidate: string; index: number; isUrl: boolean }[] = [];

					fuRe.lastIndex = 0;
					let m: RegExpExecArray | null;
					while ((m = fuRe.exec(logicalText)) !== null) {
						logicalMatches.push({ text: m[0], candidate: m[1], index: m.index, isUrl: false });
					}
					fpRe.lastIndex = 0;
					while ((m = fpRe.exec(logicalText)) !== null) {
						const idx = logicalText.indexOf(m[1], m.index);
						logicalMatches.push({ text: m[1], candidate: m[1], index: idx, isUrl: false });
					}
					for (const url of matchWebUrls(logicalText)) {
						logicalMatches.push({ text: url.text, candidate: url.text, index: url.index, isUrl: true });
					}

					for (const lm of logicalMatches) {
						const matchEnd = lm.index + lm.text.length;
						if (logicalOffset !== null && logicalOffset >= lm.index && logicalOffset < matchEnd) {
							let resolvedPath = lm.candidate;
							if (!lm.isUrl) {
								const termId = terminalsStore.getTerminalForSession(props.sessionId);
								const termData = termId ? terminalsStore.get(termId) : undefined;
								const cwd = termData?.cwd || "";
								const r = (await ref("resolve_terminal_path", { cwd, candidate: lm.candidate })) as {
									absolute_path: string;
									is_directory: boolean;
								} | null;
								if (!alive || isStale()) return STALE;
								if (!r) break;
								resolvedPath = r.absolute_path;
							}
							const spans = logicalStringSpanToCells(rowMap, startRow, logicalText, lm.index, matchEnd);
							if (spans.length === 0) break;
							const firstSpan = spans[0];
							found = {
								row: firstSpan.row,
								colStart: firstSpan.colStart,
								colEnd: firstSpan.colEnd,
								path: resolvedPath,
								spans,
							};
							break;
						}
					}
				}
			} catch {
				/* terminal_get_logical_line not available */
			}
		}

		return found;
	}

	let scrollGestureEndTimer: ReturnType<typeof setTimeout> | undefined;

	let streamToastId: number | undefined;

	function clearStreamNotice(): void {
		if (streamToastId !== undefined) toastsStore.remove(streamToastId);
		streamToastId = undefined;
	}

	function showStreamNotice(title: string, message: string, level: "warn" | "error"): void {
		if (!alive) return;
		clearStreamNotice();
		const name = terminalsStore.get(props.terminalId)?.name;
		streamToastId = toastsStore.add(
			name ? `${title} — ${name}` : title,
			message,
			level,
			false,
			undefined,
			0,
			undefined,
			props.sessionId,
			false,
		);
	}

	function showStreamError(error: unknown): void {
		showStreamNotice("Terminal stream failed", error instanceof Error ? error.message : String(error), "error");
	}

	onMount(async () => {
		initLinkModifier();
		const overlayCtx = overlayCanvasRef.getContext("2d");
		if (!overlayCtx) {
			appLogger.error("terminal", "Failed to acquire overlay 2D context");
			return;
		}
		octx = overlayCtx;

		const imageCtx = imageCanvasRef.getContext("2d", { alpha: true });
		if (imageCtx) ictx = imageCtx;

		// Split-compositing canvases (color-tools plan, full z-order
		// compositing): acquired unconditionally at mount, same as every
		// other overlay canvas, but only ever painted into once
		// `switchToSplitCompositingIfNeeded` flips `usesSplitCompositing`.
		bictx = belowTextImageCanvasRef.getContext("2d", { alpha: true });
		gctx = glyphCanvasRef.getContext("2d", { alpha: true });

		const baseCtx = canvasRef.getContext("2d", { alpha: false });
		if (!baseCtx) {
			appLogger.error("terminal", "Failed to acquire canvas 2D context");
			return;
		}
		ctx = baseCtx;
		gridRenderer = createGridRenderer(ctx, {
			fontWeight: () => settingsStore.state.fontWeight,
			getFontFamily: () => settingsStore.getFontFamily(),
		});
		installFrameTimingDebugHook();
		acquireCache();

		// Session events FIRST — before the font load below, not after the whole
		// setup. These are fire-and-forget pushes: an OSC 133 prompt marker or a
		// watcher line that lands while its listener is missing is gone, and the
		// shell prints its first prompt as soon as the PTY spawns, while
		// `document.fonts.load` may still have a cold-cache round trip to make.
		// The grid subscription stays below: frames replay on subscribe.
		// A session on a remote machine streams from that machine's WebSocket, not
		// from this origin — so the owner is resolved here rather than assumed local.
		transport = createTransport(props.sessionId, getSessionConnection(props.sessionId));
		invokeRef = (cmd, args) => transport!.invoke(cmd, args);
		imageLayer = new ImageLayer(props.sessionId, invokeRef, () => {
			const m = metrics();
			if (currentFrame && m) repaintImages(currentFrame, m);
		});
		// Teardown covering what exists right now: unmounting during the font load
		// below must not leave these listeners attached. Widened to the DOM
		// listeners further down, once those exist.
		unsubscribe = () => transport?.unsubscribe();
		try {
			// One shape on both transports: the Tauri event and the WS frame both
			// carry `{ cwd }`, so there is nothing to normalise here.
			transport.onStreamError?.((error) => {
				showStreamNotice(
					"Terminal stream reconnecting",
					error instanceof Error ? error.message : String(error),
					"warn",
				);
			});
			transport.onStreamReconnecting?.((attempt, maxAttempts) => {
				showStreamNotice("Terminal stream reconnecting", `Reconnecting ${attempt}/${maxAttempts}`, "warn");
			});
			transport.onStreamRecovered?.(clearStreamNotice);
			transport.onStreamExhausted?.((maxAttempts) => {
				showStreamError(new Error(`Reconnect failed after ${maxAttempts} attempts`));
			});
			await transport.onEvent("bell", () => {
				if (props.ownsSessionEvents?.() !== false) props.onBell?.();
			});
			await transport.onEvent("cwd", (payload) => {
				if (props.ownsSessionEvents?.() === false) return;
				const { cwd } = payload as { cwd: string };
				terminalsStore.update(props.terminalId, { cwd });
				// A cd does NOT re-home an owned tab — it stays in the repo it was
				// opened in. This only settles a tab still parked with no owner.
				reclaimParkedTerminal(props.terminalId);
				props.onCwdChange?.(props.terminalId, cwd);
			});
			await transport.onEvent("osc133", (payload) => {
				if (props.ownsSessionEvents?.() === false) return;
				const { marker, line, exit_code, on_alt_screen } = payload as {
					marker: string;
					line: number;
					exit_code: number | null;
					on_alt_screen?: boolean;
				};
				// `on_alt_screen` is captured with `line` in the backend's OSC 133 handler:
				// a marker recorded on the alternate screen has no valid scrollback row, so
				// its block must be skipped by every row-anchored consumer (rowAnchoredBlocks).
				terminalsStore.handleOsc133(
					props.terminalId,
					marker,
					line,
					exit_code ?? undefined,
					null,
					on_alt_screen === true,
				);
			});
			// Lines assembled by the Rust reader, carrying the ids it already
			// matched. No raw stream is scanned here any more.
			await transport.onEvent("watcher-lines", (payload) => {
				if (props.ownsSessionEvents?.() === false) return;
				const { lines } = payload as { lines: Array<{ text: string; matched_ids: string[] }> };
				pluginRegistry.handleWatcherLines(props.sessionId, lines);
			});
			// Inline images (color-tools plan, Phase 5). Field names match on
			// both transports (desktop Tauri event payload and the WS JSON
			// frame) — see `mcp_http/session.rs`'s `grid_ws_frame`.
			await transport.onEvent("image-placement", (payload) => {
				imageLayer?.upsert(payload as ImagePlacement);
				const m = metrics();
				if (!m) return;
				switchToSplitCompositingIfNeeded(m);
				if (currentFrame) repaintImages(currentFrame, m);
			});
			await transport.onEvent("image-placements-cleared", () => {
				imageLayer?.clearAndRehydrate().then(() => {
					const m = metrics();
					if (!m) return;
					switchToSplitCompositingIfNeeded(m);
					if (currentFrame) repaintImages(currentFrame, m);
				});
			});
			// A Kitty image finished deferred decode (color-tools plan: decode
			// moved off the vt_log lock, so a placement can be known before its
			// bytes are ready). Invalidate any cached fetch failure for this
			// image id and retry — see `ImageLayer.invalidateImage`'s own doc
			// comment for why this is needed even though the race it covers is
			// normally tiny.
			await transport.onEvent("image-decoded", (payload) => {
				const { imageId } = payload as { imageId: number };
				imageLayer?.invalidateImage(imageId);
				const m = metrics();
				if (m && currentFrame) repaintImages(currentFrame, m);
			});
		} catch (e) {
			appLogger.error("terminal", "Failed to subscribe to terminal session events", {
				sessionId: props.sessionId,
				error: e,
			});
		}
		if (!alive) {
			transport.unsubscribe();
			return;
		}

		const fontFamily = settingsStore.getFontFamily();
		const fontSize = settingsStore.state.defaultFontSize;
		const fontWeight = settingsStore.state.fontWeight;
		await Promise.all([
			document.fonts.load(`${fontWeight} ${fontSize}px ${fontFamily}`, "M"),
			// The 2nd arg is not decorative: fonts.load() only schedules the faces
			// covering the characters in it — "" matches nothing and downloads
			// nothing. Canvas 2D never pulls a webfont in by itself, so without a
			// real powerline glyph here U+E0B0 & co. render with a system fallback.
			document.fonts.load(`400 ${fontSize}px "Symbols Nerd Font Mono"`, "\ue0b0"),
		]).catch(() => document.fonts.ready);
		// Unmounted while the fonts were loading. onCleanup has already run — it
		// tore down the transport, the only thing installed at that point — and
		// everything below installs observers and document listeners, then
		// overwrites `unsubscribe` with a disposer nobody will call again. Without
		// this the disposed component is retained for the page lifetime and its
		// callbacks keep firing. Font loading is exactly the window a repo switch
		// or a fast tab close lands in.
		if (!alive) return;

		resizeObserver = new ResizeObserver(() => {
			clearTimeout(resizeDebounce);
			resizeDebounce = setTimeout(() => remeasure(), 100);
		});
		resizeObserver.observe(containerRef);

		// Flow control: ack on a trailing timer when hidden, request full frame on show
		visibilityObserver = new IntersectionObserver(
			(entries) => {
				const isVisible = latestIntersectionVisibility(entries);
				if (isVisible && hidden) {
					hidden = false;
					recordWorkloadVisibility(props.sessionId, false);
					transport?.setVisible?.(true);
					awaitingFullFrame = false;
					// Back to full rate: clear the gate now instead of waiting out the
					// hidden interval, so the frame requested below is not queued behind it.
					hiddenAck.cancel();
					ackFrame();
					fullRepaintNeeded = true;
					lastDisplayOffset = -1;
					// Freeze-investigation: hidden→visible is the repo-switch show path.
					// Breadcrumb + burst note expose the un-staggered thundering herd.
					markPerf("term.show", { sessionId: props.sessionId });
					// Don't clear rowMap/currentFrame here — keep showing the
					// last painted content until the fresh frame arrives.
					// onFrame() replaces rowMap when a full frame arrives
					// (rows.length >= screenRowCount), so stale data is
					// naturally discarded without a blank flash.
					remeasure();
					if (focused()) startBlink();
					// Tauri publishes visibility before requesting its authoritative frame.
					// WS has no visibility publication, so this component owns its request.
					const requestShowFrame = () => {
						// Either path expects a frame back; a dead grid channel never sends one.
						frameWatchdog.arm();
						if (transport?.setVisible) return;
						noteFrameRequest();
						invokeRef?.("terminal_request_frame", { sessionId: props.sessionId }).catch(
							ipcErr("terminal_request_frame"),
						);
					};
					// Retry layout after display:none → display:block even when the
					// transport owns the frame request.
					const rect = containerRef.getBoundingClientRect();
					if (rect.width <= 0 || rect.height <= 0) {
						requestAnimationFrame(() => {
							remeasure();
							requestShowFrame();
						});
					} else {
						requestShowFrame();
					}
				} else if (!isVisible && !hidden) {
					hidden = true;
					cancelSizeRetry?.();
					cancelSizeRetry = undefined;
					recordWorkloadVisibility(props.sessionId, true);
					transport?.setVisible?.(false);
					frameWatchdog.cancel();
					stopBlink();
					resetSmoothScroll(false);
					// Release every pixel layer; remeasure restores the geometry on show.
					// Includes the inline-image and split-compositing layers, which
					// remeasure() also re-sizes on show.
					for (const canvas of [
						overscanCanvasRef,
						canvasRef,
						belowTextImageCanvasRef,
						glyphCanvasRef,
						imageCanvasRef,
						overlayCanvasRef,
					]) {
						canvas.width = 1;
						canvas.height = 1;
					}
					// Keep the last viewport rows: remeasure() repaints them on show
					// while the authoritative frame is in flight. Only the canvas
					// backing stores need reclaiming, not the viewport-sized row map.
					fileLinkCache.clear();
				}
			},
			{ threshold: 0 },
		);
		visibilityObserver.observe(containerRef);

		// DPR change: browser zoom or external monitor switch
		dprChangeHandler = () => {
			dprMediaQuery?.removeEventListener("change", dprChangeHandler!);
			dprMediaQuery = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
			dprMediaQuery.addEventListener("change", dprChangeHandler!);
			remeasure();
		};
		dprMediaQuery = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
		dprMediaQuery.addEventListener("change", dprChangeHandler);

		// Keyboard input is routed through keyInputRef (a hidden <input>) so that
		// macOS dead-key composition and IME work correctly. Canvas elements in
		// WKWebView don't fully participate in the macOS text input system, so dead
		// keys (quotes, accents, etc.) fail when keydown listeners live on the canvas.
		// When the canvas gains focus, we redirect to keyInputRef.
		bindings.listen(canvasRef, "focus", () => {
			keyInputRef.focus({ preventScroll: true });
		});

		// iOS/iPadOS soft keyboards stop auto-repeating Backspace once the focused
		// field is empty, so holding Delete erased only a single character. Keep a
		// small space buffer in the hidden input on touch devices so
		// each key-repeat tick has something to delete and keeps firing
		// deleteContent* events. Desktop keeps the field empty so macOS dead-key
		// composition (which needs an empty input) is unaffected.
		const INPUT_BUFFER = "   ";
		const resetInputBuffer = () => {
			if (isTouchDevice) {
				keyInputRef.value = INPUT_BUFFER;
				try {
					keyInputRef.setSelectionRange(INPUT_BUFFER.length, INPUT_BUFFER.length);
				} catch {
					// setSelectionRange can throw on a hidden/detached input — harmless
				}
			} else {
				keyInputRef.value = "";
			}
		};

		bindings.listen(keyInputRef, "focus", () => {
			setFocused(true);
			startBlink();
			props.onFocus?.();
			reclaimSize();
			resetInputBuffer();
			if (currentFrame?.focusReporting) writePtyNoScroll("\x1b[I");
		});
		bindings.listen(keyInputRef, "blur", () => {
			setFocused(false);
			stopBlink();
			repaintCursorIfNeeded();
			if (currentFrame?.focusReporting) writePtyNoScroll("\x1b[O");
			// A wheel gesture that was mid-flight when focus left this pane must not
			// resume it on refocus.
			resetWheelNotch(wheelNotch);
		});

		// Text from input methods that don't emit usable keydown events — iOS/
		// iPadOS soft keyboard, dictation, and predictive/autocorrect — arrives
		// only as `input` events (keydown fires with key "Unidentified", so
		// keyToSequence returns null and never preventDefaults). On desktop,
		// printable keys are handled in keydown with preventDefault(), so no
		// `input` event fires for them; anything that reaches here is mobile-style
		// text we must forward to the PTY ourselves. During composition the input
		// must hold the in-progress text or compositionend will never resolve, so
		// leave it untouched in that case.
		// DEFERRED (2026-06-27) — verify iOS dictation interim/replacement edge
		// cases on a real iPad: with autocorrect off the common path is
		// incremental insertText, but some iOS versions emit insertReplacementText
		// which could double-write. Needs device testing to confirm.
		bindings.listen(keyInputRef, "input", (e) => {
			const ie = e as InputEvent;
			if (ie.isComposing) return;
			switch (ie.inputType) {
				case "deleteContentBackward":
					writePty("\x7f");
					break;
				case "deleteContentForward":
					writePty("\x1b[3~");
					break;
				case "insertLineBreak":
				case "insertParagraph":
					writePty("\r");
					break;
				default:
					// insertText, insertReplacementText, insertFromDictation, …
					if (ie.data) writePty(ie.data);
			}
			resetInputBuffer();
		});

		// --- Keyboard ---
		const composition = createCompositionState();
		bindings.listen(keyInputRef, "compositionstart", () => {
			const m = metrics();
			if (currentFrame && m) {
				const point = viewportProjection.toDisplay(currentFrame.cursorRow, currentFrame.cursorCol);
				if (point) syncImePosition(keyInputRef, point.row, point.col, m);
			}
		});
		bindings.listen(keyInputRef, "compositionend", (e) => {
			const data = composition.onCompositionEnd(e.data);
			if (data) writePty(data);
			queueMicrotask(() => {
				resetInputBuffer();
			});
		});

		let leftOptionHeld = false;

		bindings.listen(keyInputRef, "keydown", (e: KeyboardEvent) => {
			if (composition.shouldSuppressKeydown(e.isComposing, e.key)) {
				e.preventDefault();
				return;
			}
			resetBlink();

			if (settingsStore.state.blockTimestampMode === "modifier" && e.ctrlKey && e.metaKey && !blockTimestampsVisible) {
				blockTimestampsVisible = true;
				fullRepaintNeeded = true;
				scheduleRepaint();
			}

			// Arrow Down with no modifiers: snap to bottom when scrolled up
			if (
				e.key === "ArrowDown" &&
				!e.shiftKey &&
				!e.ctrlKey &&
				!e.metaKey &&
				!e.altKey &&
				currentFrame &&
				currentFrame.displayOffset > 0
			) {
				e.preventDefault();
				scrollGrid(-currentFrame.displayOffset);
				return;
			}

			// Force re-render: clear accumulated buffer and request fresh frame from Rust
			if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === "l" && !e.altKey) {
				e.preventDefault();

				rowMap.clear();
				clearDetectedLinks();
				fullRepaintNeeded = true;
				currentFrame = null;
				awaitingFullFrame = false;
				lastDisplayOffset = -1;
				remeasure();
				invokeRef?.("terminal_request_frame", { sessionId: props.sessionId }).catch(ipcErr("terminal_request_frame"));
				return;
			}

			if ((e.metaKey || e.ctrlKey) && e.key === "f" && !e.altKey && !e.shiftKey) {
				e.preventDefault();
				props.onSearchOpen?.();
				return;
			}

			// Escape closes search when visible
			if (e.key === "Escape" && props.searchVisible) {
				e.preventDefault();
				props.onSearchClose?.();
				return;
			}

			// Resume banner: Space/Enter accept, other keys dismiss. Exit-sourced
			// banners are click-only — this whole branch is skipped for them, so
			// every key falls through to normal terminal input handling below
			// while the banner stays up until explicitly clicked/dismissed.
			if (props.hasPendingResume && !props.pendingResumeIsClickOnly) {
				if (e.key === " " || e.key === "Enter") {
					e.preventDefault();
					props.onResume?.();
				} else if (e.key.length === 1) {
					// preventDefault stops the hidden key-input from also emitting an
					// `input` event for this printable key — without it the char is
					// written twice (keydown + input), e.g. "c" → "cc" (issue: resume
					// banner double-echo). Mirrors the normal printable path below.
					e.preventDefault();
					props.onResumeDismiss?.();
					// Let the keystroke pass through to PTY
					// macOS Right Option: send composed char directly, skip ESC prefix
					if (isMacOS() && e.altKey && !leftOptionHeld) {
						writePty(e.key);
					} else {
						const seq = keyToSequence(e, currentFrame?.appCursorKeys ?? false);
						if (seq !== null) writePty(seq);
					}
				} else if (e.key === "Escape" || e.key === "Backspace" || e.key === "Delete" || e.key === "Tab") {
					e.preventDefault();
					props.onResumeDismiss?.();
				}
				return;
			}

			// Cmd+Enter: don't send \r to PTY — let document-level keybinding handle
			if (e.metaKey && e.key === "Enter") {
				return;
			}

			// Copy selection with the platform copy modifier (Cmd on macOS, Ctrl on Win/Linux).
			// On macOS Ctrl+C is the interrupt key — distinct from Cmd+C — so it must NOT be
			// hijacked into copy here; it falls through to the Emacs Ctrl+letter path → \x03.
			// Also fires when coords were cleared by mouseup (auto-copy) but cache is still warm.
			const copyModifier = isMacOS() ? e.metaKey : e.ctrlKey;
			if (copyModifier && e.key.toLowerCase() === "c" && ((selection.start && selection.end) || selection.cachedText)) {
				e.preventDefault();
				e.stopPropagation();
				// Skip if the native Edit > Copy accelerator (menu.rs CmdOrCtrl+C) already fired for
				// this same keypress — otherwise we writeText() twice in <200ms, which macOS DeepL
				// reads as a double-Cmd+C and pops up its translation overlay. Same guard as
				// useKeyboardShortcuts.ts. The menu path (copyFromTerminal) handles the copy.
				if (Date.now() - lastMenuActionTime < 200) return;
				copySelection();
				return;
			}

			// Windows Ctrl+V paste
			if (isWindows() && e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && (e.key === "v" || e.key === "V")) {
				e.preventDefault();
				navigator.clipboard
					.readText()
					.then((text) => {
						if (text) {
							writePty(pasteToPty(text, currentFrame?.bracketedPaste));
						}
					})
					.catch(ipcErr("clipboard_read"));
				return;
			}

			// Any keypress clears selection — full repaint to remove ghost highlights.
			// Skip modifier keys and Cmd+C/V so the chord completes before selection is dropped.
			// Include cachedSelectionText so a stale warm cache (coords already null) gets cleared
			// too — otherwise it sticks until a resize and keeps swallowing Ctrl+C into copy.
			if (
				(selection.start || selection.cachedText) &&
				e.key !== "Meta" &&
				e.key !== "Control" &&
				e.key !== "Alt" &&
				e.key !== "Shift" &&
				!((e.ctrlKey || e.metaKey) && (e.key.toLowerCase() === "c" || e.key.toLowerCase() === "v"))
			) {
				selection.clear();
				fullRepaintNeeded = true;
				scheduleRepaint();
			}

			// Key-encoding modes the program negotiated (Kitty flags, xterm
			// modifyOtherKeys); modifiedKeySequence applies them below.
			// DEFERRED (2026-10-31) — ego accepts BusySteer but does not negotiate Kitty yet.
			// Keep only its Ctrl+Enter exception until ego enables the Reedline protocol guard.
			const egoCtrlEnter = e.key === "Enter" && e.ctrlKey && terminalsStore.get(props.terminalId)?.agentType === "ego";
			const keyModes = {
				kittyFlags: (currentFrame?.keyboardFlags ?? 0) | (egoCtrlEnter ? 1 : 0),
				modifyOtherKeys: currentFrame?.modifyOtherKeys ?? 0,
			};

			// Shift+Enter → ESC CR (multi-line for Claude Code, Ink, etc.)
			// Must run BEFORE Kitty block — CC expects \x1b\r, not CSI 13;2 u.
			// A program that asked for modifyOtherKeys without Kitty gets the
			// xterm form it asked for instead.
			const xtermModifiedKeys = !(keyModes.kittyFlags & 1) && keyModes.modifyOtherKeys > 0;
			if (e.key === "Enter" && e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey && !xtermModifiedKeys) {
				e.preventDefault();
				writePty("\x1b\r");
				return;
			}

			// Shift+Tab: send CSI Z but prevent browser focus navigation
			if (e.key === "Tab" && e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey) {
				e.preventDefault();
				writePty("\x1b[Z");
				return;
			}

			// macOS WebKit Emacs keybindings: Ctrl+A/D/E/K etc. intercepted by native
			// text system before our handler. Use e.code for reliable mapping.
			if (isMacOS() && e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey) {
				const cm = e.code.match(/^Key([A-Z])$/);
				if (cm) {
					const ctrl = String.fromCharCode(cm[1].charCodeAt(0) - 0x40);
					e.preventDefault();
					writePty(ctrl);
					return;
				}
			}

			// Kitty keyboard protocol (flag 1) or xterm modifyOtherKeys: encode modified special keys.
			{
				const seq = modifiedKeySequence(e, keyModes);
				if (seq !== null) {
					e.preventDefault();
					writePty(seq);
					return;
				}
			}

			// macOS Alt/Option key handling
			// Left Option → ESC sequences (word-jump, backward-kill-word, etc.)
			// Right Option → compose characters (~ @ # [ ] { } on international keyboards)
			if (isMacOS() && e.altKey && !e.metaKey && !e.ctrlKey) {
				if (e.code === "AltLeft") {
					leftOptionHeld = true;
					return;
				}
				if (leftOptionHeld) {
					const altSeq = altSequenceFromCode(e);
					if (altSeq) {
						e.preventDefault();
						writePty(altSeq);
						return;
					}
				}
				// Right Option: send the composed character directly (e.g. ~ @ # [ ])
				if (!leftOptionHeld && e.key.length === 1) {
					e.preventDefault();
					writePty(e.key);
					return;
				}
			}
			if (!e.altKey) leftOptionHeld = false;

			// Ctrl+Shift+. is the Windows/Linux form of the global block-fold-toggle
			// shortcut (Cmd+Shift+. on macOS, where e.metaKey already short-circuits
			// keyToSequence below). Without this, the printable-character fallback
			// would swallow it as a literal "." keystroke instead of letting it
			// bubble to the document-level shortcut listener.
			if (isGlobalShortcutPassthrough(e)) {
				return;
			}

			// Default: legacy VT100 encoding (SS3 cursor keys under DECCKM)
			const seq = keyToSequence(e, currentFrame?.appCursorKeys ?? false);
			if (seq !== null) {
				e.preventDefault();
				e.stopPropagation();
				writePty(seq);
			}
		});

		// Track Alt key release for macOS left-option state
		bindings.listen(keyInputRef, "keyup", (e: KeyboardEvent) => {
			if (e.code === "AltLeft") leftOptionHeld = false;
			if (blockTimestampsVisible && (!e.ctrlKey || !e.metaKey)) {
				blockTimestampsVisible = false;
				fullRepaintNeeded = true;
				scheduleRepaint();
			}
		});

		const pasteRemoteImage = async (image: File) => {
			const sessionId = props.sessionId;
			try {
				const receipt = await uploadAttachment(image, { kind: "pty", id: sessionId });
				if (receipt.notice) toastsStore.add("Attachment access", receipt.notice, "warn", true);
				if (props.sessionId !== sessionId) return;
				const path = escapeTerminalPath(receipt.path);
				writePty(currentFrame?.bracketedPaste ? `\x1b[200~${path}\x1b[201~` : path);
			} catch (err) {
				appLogger.warn("terminal", "Remote image paste failed", { sessionId, error: err });
				toastsStore.add("Image not pasted", err instanceof Error ? err.message : String(err), "error");
			}
		};

		bindings.listen(keyInputRef, "paste", (e: ClipboardEvent) => {
			const text = e.clipboardData?.getData("text");
			// A copied file (a Finder .mov, a PDF) reaches WebKit with no text and no
			// path. Cmd+V then forwards Ctrl+V as for a screenshot, so the agent reads
			// the host pasteboard itself instead of the paste vanishing.
			if (isImagePaste(e) || !text) {
				e.preventDefault();
				// Ctrl+V makes the agent read the pasteboard of the machine it runs on.
				// A remote agent cannot see this machine's pasteboard, so upload the
				// image to its host and paste the path instead: every agent reads a path.
				const remoteImage = getSessionConnection(props.sessionId) ? pastedImageFiles(e)[0] : undefined;
				if (remoteImage) {
					void pasteRemoteImage(remoteImage);
					return;
				}
				writePty("\x16");
				return;
			}
			writePty(pasteToPty(text, currentFrame?.bracketedPaste));
			e.preventDefault();
		});

		// --- Mouse selection ---
		const clickCounter: ClickCounterState = { count: 0, lastClickTime: 0 };
		/** Buttons this canvas reported down, so their release is owed to the app. */
		const reportedDown = new Set<number>();
		// Set alongside selection.mode at mousedown (word/line/smart respectively);
		// the fixed span flushSelectionDrag must keep fully included no matter which
		// way the drag goes. Only read while selection.mode says to read them, so
		// staleness across gestures can't leak in.
		let wordAnchor: { row: number; left: number; right: number } | null = null;
		let lineAnchorRow: number | null = null;
		let smartAnchor: { start: SelectionPoint; end: SelectionPoint } | null = null;

		/** Bumped by every press and every context menu request; a menu lookup older than the counter is stale. */
		let pressSeq = 0;

		// Rebuilt only when the underlying settings actually change (regex mode
		// recompiles every alternate) — cheap key comparison on every call
		// otherwise. Falls back to the plain `wordBoundsAt` import when the user
		// is on "characters" mode with the default separator string, so the
		// zero-configuration case pays no indirection cost either.
		let cachedWordResolverKey = "";
		let cachedWordResolver: WordBoundaryFn = wordBoundsAt;
		function getWordBoundaryResolver(): WordBoundaryFn {
			const mode = settingsStore.state.wordSelectionMode;
			const separators = mode === "characters" ? settingsStore.state.wordSeparators : "";
			const regexAlternates = mode === "regex" ? settingsStore.state.wordSelectionRegex : "";
			const key = `${mode}\u0000${separators}\u0000${regexAlternates}`;
			if (key !== cachedWordResolverKey) {
				cachedWordResolverKey = key;
				cachedWordResolver = createWordBoundaryResolver({ mode, separators, regexAlternates });
			}
			return cachedWordResolver;
		}

		/** Row accessor for `buildSmartSelectionWindow` — selection row → viewport row → rowMap. */
		function getRowByAbs(absRow: number): DecodedRow | null {
			const vpRow = selectionAbsRowToViewport(absRow);
			return vpRow !== null ? (rowMap.get(vpRow) ?? null) : null;
		}

		/** Try smart-selection matching at a click position; null if no rules
		 *  configured/enabled, or nothing matched (caller falls back to
		 *  word-boundary selection in every case). Always attempted — there is
		 *  no master on/off switch; "Double-click performs" only controls
		 *  what double-click itself does, not quad-click or the context menu. */
		function trySmartMatch(absRow: number, col: number): ResolvedSmartMatch | null {
			return trySmartMatches(absRow, col)[0] ?? null;
		}

		/** Every rule matching at the click position, best first — what the
		 *  right-click menu lists. Gestures (double/quad-click, Alt+double-click)
		 *  use only the winner via `trySmartMatch`. */
		function trySmartMatches(absRow: number, col: number): ResolvedSmartMatch[] {
			const win = buildSmartSelectionWindow(absRow, col, SMART_SELECTION_RADIUS, getRowByAbs);
			if (win.targetOffset < 0) return [];
			const rules = resolveSmartSelectionRules(settingsStore.state.smartSelectionRules);
			// Map each match's text-offset span back to grid coordinates via the
			// window's per-character coordinate map.
			return findSmartMatches(win.text, win.targetOffset, rules).map((match) => ({
				...match,
				startCoord: win.coords[match.startOffset],
				endCoord: win.coords[match.endOffset - 1],
			}));
		}

		bindings.listen(canvasRef, "mousedown", (e: MouseEvent) => {
			// Keep the shared input focused: the default canvas focus runs AFTER this
			// handler and briefly blurs it, which can dismiss the soft keyboard. Cancel before
			// any grid/link early return, while preserving native context-menu presses.
			if (e.button === 0 && !(isMacOS() && e.ctrlKey)) e.preventDefault();
			pressSeq++;
			keyInputRef.focus({ preventScroll: true });
			{
				const at = canvasToGrid(metrics, canvasRef, e);
				// A press only claims a link it would open under the "Open links on" setting,
				// so a press withheld from claiming is still reported to a mouse-reporting app.
				const span = shouldOpenOnClick(settingsStore.state.linkActivation, isLinkModifier(e))
					? pressSpanAt(at.row, at.col)
					: undefined;
				linkPress.begin(e.button, at.row, span, underlinedText(rowMap, at.row, span));
			}
			if (currentFrame && currentFrame.mouseMode > 0 && !e.shiftKey) {
				const pos = canvasToGrid(metrics, canvasRef, e);
				// A press on a detected link → let the link handlers fire (click opens,
				// contextmenu shows Open / Copy link), even while an app has mouse
				// reporting on. The underline promises the click opens, and Claude
				// Code's fullscreen mode reports the mouse, so forwarding the press left
				// every underlined path dead. In WKWebView, preventDefault on a
				// right-button mousedown suppresses the contextmenu event, so over a link
				// we neither forward nor preventDefault: the app loses this one press,
				// but the link works — UI-first (see #57). Shift bypasses reporting.
				// Which presses are withheld follows the "Open links on" setting — see
				// shouldSkipMouseReportForLink: right-click always, left only when it opens.
				const onLink = pressSpanAt(pos.row, pos.col) !== undefined;
				if (shouldSkipMouseReportForLink(settingsStore.state.linkActivation, e.button, isLinkModifier(e), onLink)) {
					// A leftover Shift-drag selection would make the click bail as a drag.
					if (linkPress.isClaimed() && selection.hasRange()) {
						selection.clear();
						fullRepaintNeeded = true;
						scheduleRepaint();
					}
					return;
				}
				if (currentFrame.sgrMouse) {
					writePtyNoScroll(sgrMouseSequence(e.button, pos.col, pos.row, true, e));
					reportedDown.add(e.button);
				}
				e.preventDefault();
				return;
			}
			if (e.button !== 0) return;
			const pos = canvasToGrid(metrics, canvasRef, e);
			const absRow = viewportRowToAbs(pos.row);
			if (absRow === null) return;
			// cachedText belongs to the last completed/copied range. A new gesture
			// must not compare its evolving range against that previous snapshot.
			selection.invalidateSnapshot();

			// Gutter click: fold chevron zone toggles fold, the rest of the block's
			// gutter run selects its output for copying (issue #6 — there used to be
			// no fold gesture here at all; this is the split that adds one without
			// taking away the existing copy behavior).
			{
				const rect = canvasRef.getBoundingClientRect();
				const rawX = e.clientX - rect.left;
				if (rawX < GUTTER_PX) {
					const term = terminalsStore.get(props.terminalId);
					const historyBase = currentFrame?.historyBase;
					const gridRow = currentFrame ? selectionRowToGridRow(currentFrame, absRow) : null;
					if (term && historyBase !== undefined && gridRow !== null) {
						const allBlocks = rowAnchoredBlocks(
							[...term.commandBlocks, term.activeBlock].filter(
								Boolean,
							) as import("../../stores/terminals").CommandBlock[],
						);
						const block = findBlockAtViewport(allBlocks, absRow, 0);
						if (block) {
							// Only treat the header row as a fold target when folding is
							// enabled — otherwise it falls through to the copy behavior
							// below, same as it did before this row had a fold zone at all.
							if (settingsStore.state.blockFoldingEnabled && gutterZoneAt(absRow, block) === "fold") {
								toggleFoldForBlock(block);
								e.preventDefault();
								return;
							}
							const startRow = Math.max(historyBase, (block.executionLine ?? block.promptLine) + 1);
							const endRow = (block.endLine ?? absRow) - 1;
							if (endRow >= startRow) {
								selection.start = { row: startRow, col: 0 };
								selection.end = { row: endRow, col: lastResizeCols - 1 };
								selection.selecting = false;
								fullRepaintNeeded = true;
								scheduleRepaint();
								e.preventDefault();
								return;
							}
						}
					}
				}
			}

			const absPos = { col: pos.col, row: absRow };

			// Shift+click: extend selection from existing anchor
			if (e.shiftKey && selection.start) {
				selection.end = absPos;
				selection.selecting = true;
				selection.mode = "char";
				smartAnchor = null;
				fullRepaintNeeded = true;
				scheduleRepaint();
				return;
			}

			const { kind: clickKind } = classifyClick(Date.now(), clickCounter);

			// Double-click tries smart selection first when the user has opted in
			// ("smart" double-click action); quad-click always tries it. Either
			// way, no match falls through to the same word/line logic as before —
			// see decideMousedownSelection's doc comment.
			const tryingSmart =
				(clickKind === "double" && settingsStore.state.doubleClickAction === "smart") || clickKind === "quad";
			const smartMatch = tryingSmart ? trySmartMatch(absRow, pos.col) : null;

			if (smartMatch) {
				selection.start = smartMatch.startCoord;
				selection.end = smartMatch.endCoord;
				// Always "smart" mode, even for a single-row match: reusing "word"
				// mode's wordAnchor here used to union the match against a *plain*
				// word boundary recomputed at the live mouse position on every
				// mousemove (including pointer jitter during the double-click
				// itself). A path/URL's plain word boundary at any point inside it
				// is narrower than the full match (e.g. "/" splits it), so that
				// union's "dragging forward" branch blindly replaced the anchor's
				// right edge with the narrower plain-word bound — collapsing the
				// whole path down to just the sub-word under the cursor almost
				// immediately. "smart" mode's row+col anchor (below) keeps the full
				// match intact until the drag genuinely moves past its edges.
				selection.mode = "smart";
				wordAnchor = null;
				smartAnchor = { start: smartMatch.startCoord, end: smartMatch.endCoord };
				// Alt/Option+double-click runs the match's default action, if it has
				// one — checked here (mousedown) rather than the eventual `click`
				// event, since a double-click's 2nd mousedown is what carries the
				// click count to "double" in the first place.
				if (e.altKey && clickKind === "double") {
					const defaultAction = smartMatch.rule.actions.find((a) => a.isDefault);
					if (defaultAction) runSmartAction(defaultAction, smartMatch);
				}
			} else {
				const vpRow = selectionAbsRowToViewport(absRow);
				const row = vpRow !== null ? rowMap.get(vpRow) : null;
				const wordBounds = clickKind === "double" && row ? getWordBoundaryResolver()(row, pos.col) : null;
				const maxCol =
					clickKind === "triple" || clickKind === "quad"
						? lastGridColForRect(metrics, canvasRef.getBoundingClientRect())
						: 0;
				const decision = decideMousedownSelection({ clickKind, absPos, wordBounds, maxCol });
				selection.start = decision.start;
				selection.end = decision.end;
				selection.mode = decision.mode;
				wordAnchor = decision.wordAnchor;
				smartAnchor = null;
				if (decision.lineAnchorRow !== null) lineAnchorRow = decision.lineAnchorRow;
			}
			selection.selecting = true;
			// Cache the canvas rect for the whole drag — its position doesn't move
			// while selecting (auto-scroll shifts content offset, not the element).
			selectionDragRect = canvasRef.getBoundingClientRect();
			fullRepaintNeeded = true;
			scheduleRepaint();
		});

		// Coalesced selection-drag processing: runs at most once per frame with the
		// latest mouse position (#9b13). Uses the cached drag rect (no per-move gBCR).
		const flushSelectionDrag = () => {
			selectionRafId = undefined;
			const e = lastSelectionEvent;
			if (!e || !selection.selecting || !selection.start) return;
			const rect = selectionDragRect ?? canvasRef.getBoundingClientRect();
			const m = metrics();
			if (m) {
				const yAbove = rect.top - e.clientY;
				const yBelow = e.clientY - rect.bottom;
				if (yAbove > 0) {
					startSelectionScroll(Math.ceil(yAbove / m.cellHeight));
				} else if (yBelow > 0) {
					startSelectionScroll(-Math.ceil(yBelow / m.cellHeight));
				} else {
					stopSelectionScroll();
				}
			}
			const pos = canvasToGrid(metrics, canvasRef, e, rect);
			const absRow = viewportRowToAbs(pos.row);
			if (absRow === null) return;

			// Word/line drag extension: re-derive the boundary at the live drag
			// position each frame and union it with whichever edge of the
			// mousedown anchor (word or line) sits away from the drag direction —
			// see extendSelectionDrag's doc comment for why.
			const vpRow = selectionAbsRowToViewport(absRow);
			const dragRow = vpRow !== null ? rowMap.get(vpRow) : null;
			const dragBounds = dragRow ? getWordBoundaryResolver()(dragRow, pos.col) : null;
			const extended = extendSelectionDrag(
				selection.mode,
				{ wordAnchor, lineAnchorRow, smartAnchor },
				{ row: absRow, col: pos.col, bounds: dragBounds, maxCol: lastGridColForRect(metrics, rect) },
				selection.start ?? { row: absRow, col: pos.col },
			);
			selection.start = extended.start;
			selection.end = extended.end;
			scheduleRepaint();
		};

		// Always remember the position so the modifier-held effect can resolve it
		// instantly on keydown, even when this move itself skipped resolution
		// (see shouldResolveLinkHoverOnMove).
		const scheduleLinkProbe = (e: MouseEvent) => {
			lastLinkHoverEvent = e;
			clearTimeout(linkThrottle);
			if (!shouldResolveLinkHoverOnMove(settingsStore.state.linkActivation, linkModifierHeld())) {
				if (hoveredLink) {
					hoveredLink = null;
					hoveredSignature = "";
					canvasRef.style.cursor = "text";
					const m = metrics();
					if (currentFrame && m) repaintOverlay(currentFrame, m);
				}
				return;
			}
			linkThrottle = setTimeout(() => {
				const pos = canvasToGrid(metrics, canvasRef, e);
				checkLinksAtRow(pos.row, pos.col);
			}, 100);
		};

		const onMouseMove = (e: MouseEvent) => {
			// The listener is on document, so this fires for every terminal on every
			// move. A hidden one has a 1x1 canvas and canvasToGrid clamps, so without
			// this it reported cell (0,0) into a PTY the pointer never touched.
			if (hidden) return;
			// A gesture already claimed for local selection (mousedown decided this
			// one wasn't forwarded — see below) stays local for its whole lifetime,
			// even if the app's mouse-reporting mode flips mid-drag. Without this,
			// a long-enough drag could straddle a mode change and have its tail end
			// silently forwarded instead of extending the selection.
			if (
				currentFrame &&
				shouldForwardMouseGesture({
					selecting: selection.selecting,
					mouseMode: currentFrame.mouseMode,
					shiftKey: e.shiftKey,
				})
			) {
				// The app owns click/motion semantics once it has enabled mouse
				// reporting — our own gutter hover affordance (and its cursor
				// styling) doesn't apply, and every early return below this
				// bypasses the gutter code that would otherwise keep the cursor in
				// sync. Force the plain text-beam back so a gutter "pointer" set
				// moments earlier doesn't freeze there for the rest of the app's
				// session — the root cause behind a Claude Code prompt showing a
				// stuck hand cursor after the mouse had merely drifted over the
				// gutter. A hovered link is left alone: links stay live under mouse
				// reporting (the link probe below owns that pointer and clears it).
				if (!hoveredLink) canvasRef.style.cursor = "text";
				const rect = canvasRef.getBoundingClientRect();
				if (!isPointerInsideRect(e, rect)) return;
				// Keep probing links: the press over one is claimed from the app
				// (mousedown), and the click only opens what this probe found.
				if (!selection.selecting) scheduleLinkProbe(e);
				// Motion tracking (mode 3, ?1003h) reports EVERY move, drag-tracking
				// (mode 2, ?1002h) only while a button is held. Either way, the report
				// must carry which button (if any) is actually down — SGR button code 3
				// ("no button") is reserved for a bare hover. Hardcoding 3 here for every
				// motion event, regardless of e.buttons, told the app "nothing is
				// pressed" for the entire duration of a real drag: an app tracking its
				// own click-drag selection (as Claude Code does) never saw the held
				// button in the motion stream, so it had no way to tell a drag from a
				// hover and the selection never extended.
				// A claimed link press was never reported down, so no button is held as far as the app knows.
				const held = linkPress.isClaimed() ? 0 : e.buttons;
				const motionButton = motionReportButton(currentFrame.mouseMode, held);
				if (motionButton !== null) {
					const pos = canvasToGrid(metrics, canvasRef, e, rect);
					writePtyNoScroll(sgrMouseSequence(32 + motionButton, pos.col, pos.row, true, e));
				}
				return;
			}

			// Gutter hover (issue #2): pointer cursor over the click-to-copy/fold
			// strip, with an early return so the "no link hovered" branch below can't
			// immediately clobber it back to "text".
			if (!selection.selecting) {
				const rect = canvasRef.getBoundingClientRect();
				const rawX = e.clientX - rect.left;
				if (rawX < GUTTER_PX && isPointerInsideRect(e, rect)) {
					if (hoveredLink) {
						hoveredLink = null;
						const m = metrics();
						if (currentFrame && m) repaintOverlay(currentFrame, m);
					}
					canvasRef.style.cursor = "pointer";
					return;
				}
				// Left the gutter (or never entered it this move): reset the
				// baseline immediately when nothing else is claiming the pointer
				// cursor, rather than waiting on the throttled link-hover check
				// below — that check only clears a *hoveredLink*, not a bare
				// gutter-hover pointer style, and is debounced up to 100ms behind a
				// fast-moving mouse. Without this, moving out of the gutter onto a
				// command's prompt row leaves a hand cursor showing until the
				// mouse happens to settle.
				if (!hoveredLink) canvasRef.style.cursor = "text";
			}

			// Selection drag: coalesce into one rAF/frame with the latest position.
			if (selection.selecting && selection.start) {
				lastSelectionEvent = e;
				if (selectionRafId === undefined) {
					selectionRafId = requestAnimationFrame(flushSelectionDrag);
				}
			}

			// Link detection (throttled) — see shouldResolveLinkHoverOnMove. Always
			// remember the position so the modifier-held effect below can resolve
			// it instantly on keydown, even when this move itself skipped resolution.
			// The listener is on document (see comment above), so without a rect
			// test every visible pane runs checkLinksAtRow on every move — up to 3
			// IPC round trips each — for panes the pointer never touched.
			if (!selection.selecting && isPointerInsideRect(e, canvasRef.getBoundingClientRect())) {
				scheduleLinkProbe(e);
			}
		};

		const onMouseUp = (e: MouseEvent) => {
			// A release we owe the application outlives the reasons to stay quiet:
			// hiding the terminal or dragging off it mid-gesture would otherwise
			// leave the button logically held with nothing left to retract it.
			const rect = canvasRef.getBoundingClientRect();
			// A claimed link press was never reported down, so its release is not owed either.
			const reportUp =
				!linkPress.isClaimed() && shouldReportMouseUp(reportedDown, e.button, isPointerInsideRect(e, rect));
			const owed = reportedDown.delete(e.button);
			if (hidden && !owed) return;
			// Route by how the press was handled, not by Shift now: a release owed to the
			// app is reported even if Shift is down, and a Shift selection gesture is
			// finished here even if Shift was let go before the button.
			if (
				owed ||
				(currentFrame &&
					shouldForwardMouseGesture({
						selecting: selection.selecting,
						mouseMode: currentFrame.mouseMode,
						shiftKey: e.shiftKey,
					}))
			) {
				if (!currentFrame) return;
				if (!reportUp) return;
				// canvasToGrid clamps to the grid, so a release outside the canvas
				// reports the edge cell — what a terminal does for a drag-out.
				const pos = canvasToGrid(metrics, canvasRef, e, rect);
				if (currentFrame.sgrMouse) {
					writePtyNoScroll(sgrMouseSequence(e.button, pos.col, pos.row, false, e));
				}
				return;
			}
			stopSelectionScroll();
			if (selection.selecting && selection.start && selection.end) {
				if (selection.hasRange()) {
					// "Copy on Select" (Settings > Terminal) gates ONLY
					// this auto-copy-on-drag path — the selection itself is always made
					// regardless, and Cmd+C (below) always copies it manually regardless of
					// this setting.
					if (settingsStore.state.copyOnSelect) {
						copySelection();
					}
				} else {
					selection.start = null;
					selection.end = null;
					fullRepaintNeeded = true;
					scheduleRepaint();
				}
			}
			selection.selecting = false;
			// End the coalesced drag: drop the cached rect + any pending frame.
			selectionDragRect = null;
			lastSelectionEvent = null;
			if (selectionRafId !== undefined) {
				cancelAnimationFrame(selectionRafId);
				selectionRafId = undefined;
			}
		};

		bindings.listen(document, "mousemove", onMouseMove);
		bindings.listen(document, "mouseup", onMouseUp);

		// Link click — plain click opens, skip if user was selecting text
		bindings.listen(canvasRef, "click", (e: MouseEvent) => {
			const at = canvasToGrid(metrics, canvasRef, e);
			const claimed = linkPress.release(at.row, at.col, underlinedTextAt(rowMap, pressSpanAt, at.row, at.col));
			// "Open links on": the click's own modifier is the source of truth at activation time.
			if (!shouldOpenOnClick(settingsStore.state.linkActivation, isLinkModifier(e))) return;
			// The first click of a double-click already opened it.
			if (!claimed || e.detail > 1 || selection.hasRange()) {
				// Only a click on something the user sees as a link is worth a line.
				if (claimed || isOverSpan(detectedLinks.get(at.row), at.col)) {
					appLogger.debug("terminal", "link click: not opened", {
						row: at.row,
						col: at.col,
						claimed: claimed !== null,
						detail: e.detail,
						hasRange: selection.hasRange(),
					});
				}
				return;
			}
			// A rule of the user's that matches the link wins over the built-in open:
			// run its default action. With no such rule, fall back to the link open.
			const absRow = viewportRowToAbs(at.row);
			// Not with Alt held: a real Alt+double-click delivers a click BEFORE its second
			// mousedown, and the Alt+double-click gesture (mousedown handler) already runs the
			// default action, so doing it here too would run it twice.
			const matches = absRow !== null && !e.altKey ? trySmartMatches(absRow, at.col) : [];
			const agentRunning = terminalsStore.getAgentTypeForSession(props.sessionId) !== null;
			const rule = pickLinkClickRule(matches, { agentRunning });
			// A rule that types is only safe to run from one click when the shell itself is at the
			// prompt. The agent check above only sees a DETECTED agent; vim, a REPL, ssh, a pager and an
			// agent that has only just started would take the text as input, so ask the backend.
			if (rule && !agentRunning && typesIntoTerminal(rule.action)) {
				const sessionId = props.sessionId;
				void (async () => {
					let shellAtPrompt = false;
					try {
						// The foreground process's name when it is not a shell, else null.
						shellAtPrompt = (await invokeRef?.("has_foreground_process", { sessionId })) === null;
					} catch (error) {
						// Unknown is treated as busy: typing into the wrong program is the worse mistake.
						appLogger.debug("terminal", "link click: could not tell what runs in the foreground", { error });
					}
					const chosen = shellAtPrompt ? rule : pickLinkClickRule(matches, { agentRunning: true });
					if (chosen) runSmartAction(chosen.action, chosen.match);
					else void openLinkAt(at.row, at.col);
				})();
				return;
			}
			if (rule) {
				appLogger.debug("terminal", "link click: running smart-selection rule", {
					row: at.row,
					col: at.col,
					rule: rule.match.rule.id,
				});
				runSmartAction(rule.action, rule.match);
				return;
			}
			void openLinkAt(at.row, at.col);
		});

		// Right-click on a detected link and/or a smart-selection rule match
		// (with actions — iTerm2's "actionRequired" mode) → context menu. Only
		// when at least one of the two applies; elsewhere the default is left
		// alone. Rule actions surface here regardless of `linkActivation` —
		// "never" only disables click-to-open, not the right-click menu.
		bindings.listen(canvasRef, "contextmenu", async (e: MouseEvent) => {
			// Any menu request retires a pending lookup, also one off every link (Menu key, Shift+F10).
			const seq = ++pressSeq;
			const pos = canvasToGrid(metrics, canvasRef, e);
			const onLink = pressSpanAt(pos.row, pos.col) !== undefined;
			const absRow = viewportRowToAbs(pos.row);
			// A rule with no actions has nothing to offer, so it gets no group.
			const smartMatches = (absRow !== null ? trySmartMatches(absRow, pos.col) : []).filter(
				(match) => match.rule.actions.length > 0,
			);
			const hasSmartActions = smartMatches.length > 0;
			if (!onLink && !hasSmartActions) return;
			e.preventDefault();
			// Stop the App-level terminal context menu (#terminal-panes onContextMenu)
			// from also opening and covering our menu.
			e.stopPropagation();
			setSmartMenuMatches(smartMatches);
			// Clear any stale target from a previous right-click so a smart-only menu
			// can't also show a leftover Open/Copy-link pair.
			setLinkMenuTarget(null);
			if (onLink) {
				// Suppression is synchronous; the target is resolved again here, so a link whose
				// hyperlink changed or vanished under the same text opens what is there now, or no menu.
				// The lookup's own answer, never the shared hover: a newer probe for another cell owns that.
				const link = await resolveLinkAt(pos.row, pos.col, () => !alive || pressSeq !== seq);
				if (link === STALE) return;
				if (link && linkCovers(link, pos.row, pos.col)) {
					setLinkMenuTarget({ path: link.path, line: link.line, col: link.col });
				}
			}
			if (!linkMenuTarget() && !hasSmartActions) return;
			const m = metrics();
			if (currentFrame && m) repaintOverlay(currentFrame, m);
			linkMenu.openAt(e.clientX, e.clientY);
		});

		// --- Scroll ---

		function handleWheel(e: WheelEvent) {
			e.preventDefault();
			e.stopPropagation();
			// While dragging the scrollbar thumb, ignore wheel input — otherwise it would
			// re-enter smooth-scroll (scrollPosF != null) and re-freeze repaints mid-drag.
			if (scrollDragging) return;
			// Forward the wheel to the app whenever it has mouse reporting enabled —
			// it owns the viewport and wants to drive its own scroll. This covers
			// both the alternate screen (vim, lazygit, htop) AND inline fullscreen
			// TUIs in the main buffer (e.g. `grok --no-alt-screen`, which scrolls its
			// own conversation on SGR wheel events — verified against grok 0.2.67).
			// We deliberately do NOT gate on historySize === 0: grok emits `\x1b[24S`
			// at startup, creating scrollback, so that proxy left grok's wheel dead
			// (TUIC scrolled its own history instead of forwarding to grok).
			// Shift+wheel always scrolls the TUIC scrollback, never the app — the
			// escape hatch matching the click/motion handlers' `!e.shiftKey` bypass.
			// (wheelScrollDelta inside quantizeWheelNotches/wheelDeltaToPixels also
			// corrects for macOS/WebKit reporting Shift+wheel on deltaX instead of
			// deltaY — without that, this escape hatch does nothing until Shift is
			// released and the momentum tail lands back on deltaY.)
			if (currentFrame && currentFrame.mouseMode > 0 && !e.shiftKey) {
				const ch = metrics()?.cellHeight ?? 20;
				const rows = lastResizeRows || 24;
				// Quantize to whole notches the way a native terminal does: macOS
				// delivers a wheel event for the entire momentum tail after a flick
				// (60-120 events/s of decaying deltas), and forwarding one SGR notch
				// per event — as this used to — turns one flick into dozens of
				// notches sent to the app.
				const notches = quantizeWheelNotches(wheelNotch, e, ch, rows);
				clearTimeout(scrollGestureEndTimer);
				scrollGestureEndTimer = setTimeout(onWheelGestureEnd, WHEEL_GESTURE_END_MS);
				if (notches === 0) return;
				const pos = canvasToGrid(metrics, canvasRef, e as unknown as MouseEvent);
				const btn = notches < 0 ? 64 : 65;
				const seq = sgrMouseSequence(btn, pos.col, pos.row, true, e as unknown as MouseEvent);
				// One write_pty per DOM event instead of one per notch — the sequence
				// is stateless, so repeating it is byte-identical to N separate writes.
				writePtyNoScroll(seq.repeat(Math.abs(notches)));
				return;
			}
			const dy = wheelDeltaToPixels(e, metrics()?.cellHeight ?? 20, lastResizeRows || 24);
			const atBottom =
				currentFrame && currentFrame.displayOffset === 0 && (scroll.position == null || scroll.position <= 0);
			const atTop =
				currentFrame &&
				currentFrame.displayOffset >= currentFrame.historySize &&
				(scroll.position == null || scroll.position >= currentFrame.historySize);
			if ((atBottom && dy > 0) || (atTop && dy < 0)) return;

			handleScrollDelta(dy);

			clearTimeout(scrollGestureEndTimer);
			// Same handler as the forwarded branch: this timer replaced that one, so it must
			// also drop any forwarded sub-notch residual or it leaks into the next gesture.
			scrollGestureEndTimer = setTimeout(onWheelGestureEnd, WHEEL_GESTURE_END_MS);
		}
		bindings.listen(canvasRef, "wheel", handleWheel, { passive: false });
		bindings.listen(scrollbarRef, "wheel", handleWheel, { passive: false });

		// Scrollbar drag
		let scrollDragging = false;
		let scrollDragStartY = 0;
		// Thumb travel already applied to the gesture, in lines. The drag feeds the
		// smooth-scroll gesture only the change since the last move, so output landing
		// mid-drag moves the gesture through followHistory instead of being dropped by
		// an offset anchored to the frame the drag started on (#1265-8b16).
		let scrollDragAppliedDelta = 0;

		// Scrollbar track click: jump to position
		bindings.listen(scrollbarRef, "mousedown", (e: MouseEvent) => {
			if (e.target === scrollThumbRef) return; // thumb has its own handler
			if (!currentFrame || currentFrame.historySize === 0) return;
			e.preventDefault();
			// Cancel any in-flight/settling smooth gesture (scrollPosF non-null
			// suppresses normal repaints, and the wheel gesture-end timer would
			// otherwise re-settle over this jump) so the terminal_scroll jump below
			// actually repaints the view.
			resetSmoothScroll();
			// Same geometry as the paint (cached track height, thumb travel range), so
			// the repainted thumb lands centred under the pointer.
			const thumb = thumbFor(scrollbarTrackHeight, lastResizeRows, currentFrame);
			const clickY = e.clientY - scrollbarRef.getBoundingClientRect().top;
			// Coalesced absolute jump (latest-wins, back-pressured) — same path as wheel/touch.
			scroll.pendingOffset = trackClickOffset(thumb, clickY, currentFrame.historySize);
			scheduleScrollFlush();
		});

		bindings.listen(scrollThumbRef, "mousedown", (e: MouseEvent) => {
			e.preventDefault();
			e.stopPropagation();
			// Cancel any in-flight/settling smooth gesture first; otherwise scrollPosF
			// stays non-null and scheduleRepaint bails, freezing the view while we drag
			// the thumb. (resetSmoothScroll also cancels the wheel gesture-end timer.)
			resetSmoothScroll();
			scrollDragging = true;
			scrollDragStartY = e.clientY;
			scrollDragAppliedDelta = 0;
		});

		const onScrollDragMove = (e: MouseEvent) => {
			if (!scrollDragging || !currentFrame) return;
			const historySize = currentFrame.historySize;
			if (historySize === 0) return;
			const scrollRange = thumbFor(scrollbarTrackHeight, lastResizeRows, currentFrame).range;
			if (scrollRange <= 0) return;

			const dy = e.clientY - scrollDragStartY;
			const offsetDelta = Math.round((dy / scrollRange) * historySize);
			// Same gesture path as the wheel: position is distance from the history
			// bottom, rebased by followHistory when output lands, and clamped there.
			applySmoothScroll(offsetDelta - scrollDragAppliedDelta);
			scrollDragAppliedDelta = offsetDelta;
		};

		const onScrollDragUp = () => {
			if (!scrollDragging) return;
			scrollDragging = false;
			resetScrollGesture();
		};

		bindings.listen(document, "mousemove", onScrollDragMove);
		bindings.listen(document, "mouseup", onScrollDragUp);

		// Widen the cleanup NOW, before the transport.subscribe() await below. If the
		// component unmounts mid-await, onCleanup runs while `unsubscribe` would
		// otherwise still cover only the transport — leaking all four document
		// listeners for the page lifetime.
		const detachDomListeners = () => {
			bindings.dispose();
			if (scrollRafId) cancelAnimationFrame(scrollRafId);
			if (selectionRafId !== undefined) cancelAnimationFrame(selectionRafId);
			resetSmoothScroll();
			stopSelectionScroll();
		};
		unsubscribe = () => {
			detachDomListeners();
			transport?.unsubscribe();
		};

		// Touch input (mobile/tablet)
		cleanupTouch = installTouchHandlers(canvasRef, keyInputRef, {
			onScrollPixels: (dy) => {
				// Touch is direct manipulation: the content must follow the finger,
				// the OPPOSITE of the wheel convention handleScrollDelta expects
				// (positive dy = toward newer/bottom). Negate so swipe-up reveals
				// newer lines and swipe-down reveals older scrollback, matching
				// native iOS scrolling.
				handleScrollDelta(-dy);
			},
			onScrollEnd: resetScrollGesture,
			onFontSizeChange: (delta) => {
				// Per-terminal, like every keyboard/menu/palette zoom: the global
				// default is persisted config, and the renderer reads the terminal's
				// own size first, so writing the default changed everything except
				// the terminal being pinched.
				applyPinchFontDelta(props.terminalId, delta, settingsStore.state.defaultFontSize);
			},
			onSelectionMode: () => {
				/* future: enter selection UI */
			},
		});

		// Subscribe to the grid channel. The transport and its session-event
		// listeners already exist — installed before the font load above.
		try {
			// Rust installs a fresh delivery gate on subscribe, so the echoed receipt
			// count has to start from zero with it.
			hiddenAck.cancel();
			framesReceived = 0;
			awaitingFullFrame = false;
			await transport.subscribe((data) => onFrame(data));
			if (!alive) {
				// Unmounted while subscribe() was in flight. onCleanup already ran and
				// tore down what existed then — but the grid subscription only became
				// live on the line above and would leak. Tear it down here.
				transport.unsubscribe();
				return;
			}
			// WS needs an initial frame even for an idle session. Desktop visibility
			// publication already owns its authoritative frame request.
			if (!transport.setVisible) {
				noteFrameRequest();
				invokeRef?.("terminal_request_frame", { sessionId: props.sessionId }).catch(ipcErr("terminal_request_frame"));
			}
			if (!hidden) frameWatchdog.arm();
			// Hydrate any placements that existed before this listener attached —
			// the live "image-placement" event only carries new ones from here on.
			imageLayer?.hydrate().then(() => {
				const m = metrics();
				if (!m) return;
				switchToSplitCompositingIfNeeded(m);
				if (currentFrame) repaintImages(currentFrame, m);
			});
		} catch (e) {
			appLogger.error("terminal", "Failed to subscribe to terminal grid channel", {
				sessionId: props.sessionId,
				error: e,
			});
			showStreamError(e);
			// Keep the transport: a WebSocket transport has already scheduled its own
			// reconnect, and unsubscribing here would cancel it and leave the tab
			// blank for good (remote tabs after a reload). Unmount still unsubscribes.
		}

		function scrollToBlock(direction: "previous" | "next") {
			const term = terminalsStore.get(props.terminalId);
			if (!term || !currentFrame) return;
			const active = term.activeBlock;
			// Block lines are eviction-stable all-time rows; anything below
			// `historyBase` has been evicted and can no longer be scrolled to.
			// Alt-screen blocks have no valid row at all (CommandBlock.onAltScreen).
			const historyBase = currentFrame.historyBase;
			const allPromptLines = rowAnchoredBlocks(active ? [...term.commandBlocks, active] : term.commandBlocks)
				.map((b) => b.promptLine)
				.filter((line) => line >= historyBase);
			if (allPromptLines.length === 0) return;
			const currentViewLine = historyBase + currentFrame.historySize - currentFrame.displayOffset;
			const targetLine = pickBlock(allPromptLines, currentViewLine, direction);
			if (targetLine === undefined) {
				// No further block ahead: land at the live tail, matching the old
				// behavior of falling back to scrollToBottom() on "next".
				if (direction === "next" && currentFrame.displayOffset > 0) {
					invokeRef?.("terminal_scroll", { sessionId: props.sessionId, delta: -currentFrame.displayOffset }).catch(
						ipcErr("terminal_scroll"),
					);
				}
				return;
			}
			invokeRef?.("terminal_scroll_to", {
				sessionId: props.sessionId,
				line: targetLine - historyBase,
			}).catch(ipcErr("terminal_scroll_to"));
		}

		/** Shared by the gutter click's fold zone and the `Cmd+Shift+.` shortcut below —
		 *  toggle fold state for a specific, already-resolved block. */
		function toggleFoldForBlock(block: import("../../stores/terminals").CommandBlock) {
			if (!settingsStore.state.blockFoldingEnabled) return;
			const term = terminalsStore.get(props.terminalId);
			const alreadyFolded = term?.foldedBlocks.has(block.promptLine) ?? false;
			// Never fold ON a block with nothing to fold yet (still running, or a
			// degenerate empty block) — unfolding is always safe, but folding a
			// still-open block would silently pre-fold it before it ever appears in
			// commandBlocks, so it renders pre-folded the instant it closes with no
			// action from the user at that point.
			if (!canToggleFold(alreadyFolded, foldRange(block) !== null)) return;
			terminalsStore.toggleBlockFold(props.terminalId, block.promptLine);
			fullRepaintNeeded = true;
			scheduleRepaint();
		}

		function toggleBlockFoldAtViewport() {
			if (!settingsStore.state.blockFoldingEnabled) return;
			const term = terminalsStore.get(props.terminalId);
			if (!term || !currentFrame) return;
			const viewTop = currentFrame.historyBase + currentFrame.historySize - currentFrame.displayOffset;
			const blocks = rowAnchoredBlocks(
				[...term.commandBlocks, term.activeBlock].filter(Boolean) as import("../../stores/terminals").CommandBlock[],
			);
			const current = findFoldTargetAtViewport(blocks, currentFrame.historyBase, viewTop, lastResizeRows >> 1);
			if (!current) return;
			toggleFoldForBlock(current);
		}

		props.onRef?.({
			wheel: handleWheel,
			focus: () => keyInputRef.focus({ preventScroll: true }),
			scrollToBlock,
			toggleBlockFoldAtViewport,
			getSelectionText: () => stripAnswerMarkers(selection.cachedText),
			refresh: () => {
				rowMap.clear();
				clearDetectedLinks();
				fullRepaintNeeded = true;
				currentFrame = null;
				awaitingFullFrame = false;
				lastDisplayOffset = -1;
				lastResizeCols = 0;
				lastResizeRows = 0;
				remeasure();
				invokeRef?.("terminal_request_frame", { sessionId: props.sessionId }).catch(ipcErr("terminal_request_frame"));
			},
			resubscribe: resubscribeGrid,
			lostGrid: () => transport?.lostGrid?.() ?? false,
			searchFind: async (query: string, blockScope?: boolean) => {
				if (!query || !invokeRef) {
					clearSearchState();
					fullRepaintNeeded = true;
					scheduleRepaint();
					return { index: -1, count: 0 };
				}
				// A genuinely new/different query must not inherit "active" from an old
				// match that coincidentally lands at the same row/col — only a re-run of
				// the SAME query (e.g. toggling block scope) should preserve it by value.
				const preserveActiveByValue = query === searchQuery;
				searchQuery = query;
				searchBlockScope = blockScope ?? false;
				return runSearchQuery(true, preserveActiveByValue);
			},
			searchNext: () => {
				const match = search.next();
				if (!match) return { index: -1, count: 0 };
				scrollToMatch(match);
				fullRepaintNeeded = true;
				scheduleRepaint();
				return { index: search.activeIndex, count: search.matches.length };
			},
			searchPrev: () => {
				const match = search.previous();
				if (!match) return { index: -1, count: 0 };
				scrollToMatch(match);
				fullRepaintNeeded = true;
				scheduleRepaint();
				return { index: search.activeIndex, count: search.matches.length };
			},
			searchClear: () => {
				clearSearchState();
				fullRepaintNeeded = true;
				scheduleRepaint();
			},
			paste: (text: string) => {
				writePty(pasteToPty(text, currentFrame?.bracketedPaste));
			},
		});
	});

	// On-screen keyboard handling (touch only): slide THIS terminal up just enough
	// to reveal the CURSOR ROW above the virtual keyboard, without resizing the app
	// layout or the PTY (no reflow/SIGWINCH). The lift is anchored to the cursor —
	// NOT the pane's bottom edge — so a freshly-started agent whose input sits near
	// the TOP of the grid isn't shifted off-screen (the mirror of the original
	// occlusion bug). It's a pure transform on kbLiftRef (wraps the stage), clipped
	// by containerRef's overflow:hidden. Only the focused terminal lifts.
	function updateKeyboardLift() {
		const occ = keyboardOcclusion();
		const isFocused = focused();
		const m = metrics();
		if (!isTouchDevice || !kbLiftRef) return;
		const frame = currentFrame;
		// Clear when unfocused, keyboard closed, no frame/metrics yet, or scrolled
		// back into history (frame.displayOffset > 0 → cursor isn't on screen).
		if (!isFocused || occ <= 0 || !frame || !m || frame.displayOffset > 0) {
			kbLiftRef.style.transform = "";
			return;
		}
		// containerRef doesn't move (only its child kbLiftRef is transformed), so its
		// top is the stable viewport origin for the cursor's untransformed Y. Lift by
		// how far the cursor row's bottom sits below the keyboard's top edge — zero
		// when the cursor is already above the keyboard, so a top-anchored input never
		// gets pushed up. Anchoring to the cursor bottom self-clamps: the cursor can't
		// overshoot above containerRef.top.
		const keyboardTop = window.innerHeight - occ;
		const cursorBottomY =
			containerRef.getBoundingClientRect().top +
			((viewportProjection.displayRow(frame.cursorRow) ?? frame.cursorRow) + 1) * m.cellHeight;
		const lift = Math.max(0, Math.round(cursorBottomY - keyboardTop));
		kbLiftRef.style.transform = lift > 0 ? `translateY(${-lift}px)` : "";
	}
	if (isTouchDevice) {
		ensureKeyboardViewportTracking();
		// React to keyboard open/close, focus, and metrics (font) changes. Cursor
		// movement is driven separately from the frame-decode path, since currentFrame
		// is a plain ref, not a signal.
		createEffect(() => {
			updateKeyboardLift();
		});
	}

	createEffect(() => {
		terminalsStore.state.terminals[props.terminalId]?.fontSize;
		settingsStore.state.defaultFontSize;
		settingsStore.state.font;
		settingsStore.state.fontWeight;
		if (!alive) return;
		settingsStore.state.theme;
		invalidateGlyphCache();
		gridRenderer?.invalidateCaches();
		fullRepaintNeeded = true;
		// remeasure() paints and reads focus and block signals: untracked, so only the
		// font and theme reads above re-run this effect.
		untrack(remeasure);
	});

	// Same reasoning as the scrollbar-marks repaint effect (next to
	// paintScrollbarMarks), for the gutter-overlay
	// settings: paintBlockTimestamps/paintFoldChevrons are only invoked from the
	// frame-decode/scroll path, so toggling the timestamp mode or block folding
	// on an otherwise-idle terminal wouldn't take visible effect until the next
	// unrelated repaint.
	createEffect(() => {
		settingsStore.state.blockTimestampMode;
		settingsStore.state.blockFoldingEnabled;
		if (!alive || !currentFrame) return;
		const m = metrics();
		if (m) repaintOverlay(currentFrame, m);
	});

	// React to link-activation mode changes and (in "modifier" mode) to the
	// Cmd/Ctrl hold itself — see linkModifierEffectDecision. Link underlines
	// are overlay-only, so a repaint suffices; no fullRepaintNeeded.
	createEffect(() => {
		const mode = settingsStore.state.linkActivation;
		const held = linkModifierHeld();
		if (!alive) return;
		const decision = linkModifierEffectDecision(mode, held, lastLinkHoverEvent !== null);
		if (decision.clearHover) {
			hoveredLink = null;
			canvasRef.style.cursor = "text";
		}
		if (currentFrame) {
			const m = metrics();
			if (m) repaintOverlay(currentFrame, m);
		}
		if (decision.recheckHover && lastLinkHoverEvent) {
			const pos = canvasToGrid(metrics, canvasRef, lastLinkHoverEvent);
			checkLinksAtRow(pos.row, pos.col);
		}
	});

	async function copySelection() {
		const setStatus = (window as unknown as Record<string, unknown>).__tuic_setStatusInfo as
			| ((msg: string) => void)
			| undefined;
		try {
			const textPromise: Promise<string> = (async () => {
				// Always prefer the Rust path: it unwraps soft-wrapped logical lines via the
				// WRAPLINE flag. The snapshot base lets Rust rebase the grid-relative rows
				// under the same lock that reads them, so eviction cannot alias replacements.
				const startRow =
					currentFrame && selection.start ? selectionRowToGridRow(currentFrame, selection.start.row) : null;
				const endRow = currentFrame && selection.end ? selectionRowToGridRow(currentFrame, selection.end.row) : null;
				const historyBase = currentFrame?.historyBase;
				if (
					invokeRef &&
					selection.start &&
					selection.end &&
					startRow !== null &&
					endRow !== null &&
					historyBase !== undefined
				) {
					// Read recorded cell rows rather than filtering copied prose: only
					// the marker projection knows which physical rows are omitted.
					const start = { ...selection.start };
					const end = { ...selection.end };
					const first = Math.min(start.row, end.row);
					const last = Math.max(start.row, end.row);
					const viewportTop = historyBase + currentFrame!.historySize - (overlayScrollOffset ?? projectedDisplayOffset);
					let copyRows = new Map<number, DecodedRow>();
					for (let index = viewportTop - MARKER_LOOKBACK_ROWS; index < viewportTop; index++) {
						const row = rowCache.get(index);
						if (row) copyRows.set(index, row);
					}
					for (const [index, row] of rowMap) copyRows.set(viewportTop + index, row);
					if (first < viewportTop || last >= viewportTop + currentFrame!.screenRows) {
						const from = Math.max(historyBase, first - MARKER_LOOKBACK_ROWS);
						const range = await fetchStyledRange(from, last - from + 1 + MARKER_LOOKBACK_ROWS);
						if (!range?.rows.some(({ abs }) => abs === first) || !range.rows.some(({ abs }) => abs === last)) {
							throw new Error("selection rows are no longer retained");
						}
						copyRows = new Map(range.rows.map(({ abs, row }) => [abs, row]));
					}
					const text = await readProjectedSelectionText(
						start,
						end,
						copyRows,
						async (start, end) =>
							(await invokeRef!("terminal_get_selection_text", {
								sessionId: props.sessionId,
								startRow: start.row - historyBase,
								startCol: start.col,
								endRow: end.row - historyBase,
								endCol: end.col,
								historyBase,
							})) as string,
					);
					// An all-hidden range is intentionally empty; never restore raw rows.
					return text;
				}
				return selection.cachedText || getLocalSelectionText(selection, selectionAbsRowToViewport, rowMap);
			})();
			// writeClipboardAsync must be called synchronously — not awaited first — so the
			// Clipboard API call itself isn't delayed by the round-trip above: in browser
			// mode it calls navigator.clipboard.write() immediately (while the user
			// activation is still live) with textPromise as the deferred data, so an HTTP
			// round-trip over a slow/remote connection (Tailscale, not just localhost) can
			// resolve after activation would otherwise have expired. See its doc comment in
			// utils/clipboard.ts. An expired selection rejects textPromise, so the write
			// fails and nothing is copied. Its rejection is observed only when the copy
			// commits (`await writeDone` below) — the no-op handler keeps the expired/empty
			// outcomes from surfacing as an unhandled rejection.
			const writeDone = writeClipboardAsync(textPromise.then(stripAnswerMarkers));
			writeDone.catch(() => {});
			const result = await commitSelectionCopy(
				() => textPromise,
				async (text) => {
					// Cached as soon as the text is known, independent of whether the
					// write that is already in flight succeeds.
					selection.cachedText = text;
					selection.localSnapshot = getLocalSelectionText(selection, selectionAbsRowToViewport, rowMap);
					await writeDone;
				},
			);
			if (result.kind === "copied") {
				setStatus?.("Copied to clipboard");
			} else if (result.kind === "expired") {
				selection.clear();
				stopSelectionScroll();
				const m = metrics();
				if (currentFrame && m) repaintOverlay(currentFrame, m);
				setStatus?.("Selection expired — text left scrollback");
			}
		} catch (e) {
			appLogger.warn("terminal", "Clipboard write failed", { error: e });
			setStatus?.("Copy failed — clipboard unavailable");
		}
	}

	onCleanup(() => {
		alive = false;
		clearStreamNotice();
		clearTimeout(answersTimer);
		stopBlink();
		if (rafId !== undefined) {
			cancelAnimationFrame(rafId);
			rafId = undefined;
		}
		// The smooth-scroll RAF can outlive unmount and use the released row cache.
		if (smoothRafId) {
			cancelAnimationFrame(smoothRafId);
			smoothRafId = 0;
		}
		clearSettlePending();
		hiddenAck.cancel();
		frameWatchdog.cancel();
		if (reconcileTimer) clearTimeout(reconcileTimer);
		clearTimeout(resizeDebounce);
		cancelSizeRetry?.();
		cancelSizeRetry = undefined;
		resizeObserver?.disconnect();
		visibilityObserver?.disconnect();
		if (dprChangeHandler) dprMediaQuery?.removeEventListener("change", dprChangeHandler);
		unsubscribe?.();
		cleanupTouch?.();
		clearTimeout(linkThrottle);
		clearTimeout(scrollGestureEndTimer);
		searchRefresh.cancel();
		linkController.dispose();
		resetFrameTiming(props.sessionId);
		rowMap.clear();
		gridRenderer?.invalidateCaches();
		releaseCache();
	});

	return (
		<div
			ref={containerRef!}
			data-terminal-container
			style={{
				position: "relative",
				width: "100%",
				height: "100%",
				overflow: "hidden",
			}}
			onDragOver={(e) => {
				if (e.dataTransfer?.types?.includes("application/x-tuic-path")) {
					e.preventDefault();
					e.dataTransfer.dropEffect = "copy";
				}
			}}
			onDrop={(e) => {
				const path = e.dataTransfer?.getData("application/x-tuic-path");
				if (!path) return;
				e.preventDefault();
				const quoted = `'${path.replaceAll("'", "'\\''")}' `;
				writePty(quoted);
				keyInputRef.focus({ preventScroll: true });
			}}
		>
			{/* Hidden input that receives all keyboard events including dead-key composition.
			    Canvas elements in WKWebView don't participate in the macOS text input system,
			    so dead keys (quotes, accents, etc.) are lost when listeners live on the canvas.
			    Using a real <input> fixes composition on macOS without affecting rendering. */}
			<input
				ref={keyInputRef!}
				type="text"
				aria-hidden="true"
				style={{
					position: "absolute",
					top: "0",
					left: "0",
					width: "1px",
					height: "1em",
					opacity: "0",
					border: "none",
					outline: "none",
					padding: "0",
					margin: "0",
					overflow: "hidden",
					"pointer-events": "none",
					"font-size": "1px",
					"z-index": "-1",
				}}
				tabIndex={-1}
				autocomplete="off"
				autocorrect="off"
				autocapitalize="off"
				spellcheck={false}
			/>
			{/* Keyboard-lift wrapper: slides the whole stage up on touch devices so the
			    cursor stays above the on-screen keyboard. Identity transform at rest;
			    clipped by containerRef's overflow:hidden. */}
			<div
				ref={kbLiftRef!}
				style={{
					position: "absolute",
					inset: "0",
					"will-change": "transform",
				}}
			>
				{/* Smooth-scroll stage: base + overlay translate together during a gesture.
				    At rest transform is identity → geometry/coordinates are unchanged. */}
				<div
					ref={stageRef!}
					style={{
						position: "absolute",
						top: "0",
						left: "0",
						"will-change": "transform",
					}}
				>
					{/* Overscan: the row above/below the viewport, revealed as the stage slides.
				    Sits behind the (opaque) base canvas; never hit-tested. */}
					<canvas
						ref={overscanCanvasRef!}
						style={{
							position: "absolute",
							left: "0",
							"pointer-events": "none",
						}}
					/>
					<canvas
						ref={canvasRef!}
						style={{
							position: "relative",
							display: "block",
							outline: "none",
							cursor: "text",
						}}
						tabIndex={0}
					/>
					{/* Below-text image layer (Kitty z<0, e.g. image.nvim's z=-1) — only
					    ever painted into once a session registers its first z<0
					    placement (switchToSplitCompositingIfNeeded); transparent/empty
					    otherwise, so it costs nothing when unused. */}
					<canvas
						ref={belowTextImageCanvasRef!}
						style={{
							position: "absolute",
							top: "0",
							left: "0",
							"pointer-events": "none",
						}}
					/>
					{/* Glyph-only layer, used ONLY in split-compositing mode (canvasRef
					    becomes background-only once split). Empty/unused in the default
					    fused mode. */}
					<canvas
						ref={glyphCanvasRef!}
						style={{
							position: "absolute",
							top: "0",
							left: "0",
							"pointer-events": "none",
						}}
					/>
					{/* Inline-image layer (color-tools plan, Phase 5): above glyphs/backgrounds,
					    below the cursor/selection overlay — an image occludes text but never the
					    cursor. See imageLayer.ts's doc comment for z-index scope. */}
					<canvas
						ref={imageCanvasRef!}
						style={{
							position: "absolute",
							top: "0",
							left: "0",
							"pointer-events": "none",
						}}
					/>
					{/* Overlay canvas: cursor, selection, search highlights — redrawn every frame without touching base canvas */}
					<canvas
						ref={overlayCanvasRef!}
						style={{
							position: "absolute",
							top: "0",
							left: "0",
							"pointer-events": "none",
						}}
					/>
					{/* Suggest/intent overlay — inside the stage so it scrolls with the content
				    (rebuilt from the row cache during a smooth-scroll gesture). */}
					<div
						ref={overlayRef!}
						style={{
							position: "absolute",
							top: "0",
							left: "0",
							right: "0",
							bottom: "0",
							"pointer-events": "none",
							"z-index": "10",
							overflow: "hidden",
						}}
					/>
				</div>
			</div>
			<Show when={answersView()}>
				{(view) => (
					<AnswersPanel
						view={view()}
						fontFamily={settingsStore.getFontFamily()}
						fontSize={terminalsStore.get(props.terminalId)?.fontSize ?? settingsStore.state.defaultFontSize}
					/>
				)}
			</Show>
			{/* Scrollbar */}
			<div
				ref={scrollbarRef!}
				data-testid="terminal-scrollbar"
				style={{
					position: "absolute",
					top: "0",
					right: "0",
					width: "14px",
					height: "100%",
					display: "none",
					"z-index": "20",
				}}
			>
				<div
					ref={scrollThumbRef!}
					data-testid="terminal-scrollbar-thumb"
					onMouseEnter={(e) => {
						// Darker, subtle hover like the old terminal scrollbar (#cccccc @0.3),
						// not the bright --fg-muted.
						e.currentTarget.style.background = "rgba(204, 204, 204, 0.3)";
					}}
					onMouseLeave={(e) => {
						e.currentTarget.style.background = "var(--bg-highlight)";
					}}
					style={{
						width: "10px",
						"margin-left": "2px",
						"border-radius": "5px",
						// Harmonized with the editor scrollbar: same --bg-highlight resting
						// color, --fg-muted on hover, and a hand pointer cursor.
						background: "var(--bg-highlight)",
						position: "absolute",
						top: "0",
						cursor: "pointer",
					}}
				/>
			</div>
			<ContextMenu
				items={[
					// A menu is a choice, not a gesture: list EVERY smart-selection
					// rule that matches the click (best first), each as its own
					// group — a header naming the rule, then its actions — with a
					// divider between groups. A detected link doesn't hide them (an
					// existing file path is both a link and a rule match); it gets
					// its own "Link" group below. Precision only ranks the groups.
					...visibleSmartMenuMatches().flatMap((match, index) => {
						const ruleName = match.rule.name.trim();
						return [
							...(index > 0 ? [{ label: "", separator: true, action: () => {} }] : []),
							// Non-actionable header naming which rule matched, so the
							// actions below aren't a mystery list. Skipped for a
							// user-added rule left with a blank (or whitespace-only) name.
							...(ruleName ? [{ label: ruleName, header: true, action: () => {} }] : []),
							...match.rule.actions.map((action) => ({
								label: action.title,
								action: () => runSmartAction(action, match),
							})),
						];
					}),
					...(linkMenuTarget() && visibleSmartMenuMatches().length > 0
						? [
								{ label: "", separator: true, action: () => {} },
								{ label: "Link", header: true, action: () => {} },
							]
						: []),
					...(linkMenuTarget()
						? [
								{
									label: "Open",
									action: () => {
										const t = linkMenuTarget();
										if (t) openLink(t);
									},
								},
								{
									label: "Copy link",
									action: () => {
										const t = linkMenuTarget();
										if (t) copyLink(t);
									},
								},
							]
						: []),
					...(/^https?:\/\//i.test(linkMenuTarget()?.path ?? "") && terminalsStore.get(props.terminalId)?.agentType
						? [
								{
									label: "Start in Design Mode",
									action: () => {},
									children: designModeBrowsers.map((browser) => ({
										label: browser.label,
										action: () => {
											const target = linkMenuTarget();
											if (!target || !invokeRef) return;
											void invokeRef("start_design_mode", {
												sessionId: props.sessionId,
												browser: browser.id,
												url: target.path,
											}).catch((error) => {
												appLogger.error("terminal", "Failed to start Design Mode", error);
												toastsStore.add(
													"Design Mode failed",
													error instanceof Error ? error.message : String(error),
													"error",
												);
											});
										},
									})),
								},
							]
						: []),
				]}
				x={linkMenu.position().x}
				y={linkMenu.position().y}
				visible={linkMenu.visible()}
				onClose={() => {
					linkMenu.close();
					setSmartMenuMatches([]);
					const m = metrics();
					if (currentFrame && m) repaintOverlay(currentFrame, m);
				}}
			/>
		</div>
	);
};

export default CanvasTerminal;
