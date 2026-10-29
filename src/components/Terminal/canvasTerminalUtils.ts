// --- Binary frame decoding and font measurement for CanvasTerminal ---

// Layout constants
// Widened from 6px (issue #2: the gutter click-to-copy/fold target was too
// narrow to hit reliably) — wide enough for a comfortable click target while
// staying a thin sliver next to the content; every consumer derives its
// layout from this one constant, so there's nothing else to touch.
export const GUTTER_PX = 14;
export const SCROLLBAR_PX = 14;

/**
 * Clamps an absolute-row range `[startRow, endRow)` to the rows currently in
 * the viewport (`[viewTop, viewBottom)`), returning viewport-relative
 * start/end (inclusive), or `null` if the range doesn't overlap the viewport
 * at all. A multi-row range needs this rather than mapping each edge to a
 * viewport row independently and defaulting a `null` result: when BOTH edges
 * have scrolled past the viewport (one above, one below — a fold or
 * search-scoped block taller than the screen), each edge individually maps
 * out of range, which is indistinguishable from "this range doesn't overlap
 * the viewport at all" unless the overlap is checked first. Two real bugs in
 * `CanvasTerminal.tsx` shipped from exactly that ambiguity: `paintFoldedBlocks`
 * skipped drawing its opaque hide-rect entirely whenever the fold's start row
 * scrolled off the top (even with part of the fold still visible below), and
 * `paintSearchScopeIndicator` fell back to the full viewport height once the
 * scoped block scrolled fully off-screen in either direction.
 */
export function clampRowRangeToViewport(
	startRow: number,
	endRow: number,
	viewTop: number,
	viewBottom: number,
): { startVp: number; endVp: number } | null {
	if (endRow <= viewTop || startRow >= viewBottom) return null;
	const clampedStart = Math.max(startRow, viewTop);
	const clampedEnd = Math.min(endRow, viewBottom) - 1;
	return { startVp: clampedStart - viewTop, endVp: clampedEnd - viewTop };
}

// Wire format constants (must match terminal_grid.rs)
const HEADER_SIZE = 26;
const CELL_SIZE = 11; // 4 (char u32) + 3 (fg) + 3 (bg) + 1 (attrs)
export const ATTR_BOLD = 0x01;
export const ATTR_ITALIC = 0x02;
export const ATTR_UNDERLINE = 0x04;
export const ATTR_STRIKEOUT = 0x08;
export const ATTR_DIM = 0x10;
export const ATTR_INVERSE = 0x20;
export const ATTR_DEFAULT_FG = 0x40;
export const ATTR_DEFAULT_BG = 0x80;

/** Bit 15 of the wire `col_count`: this row continues onto the next display row.
 *  Mirrors `ROW_WRAPPED_FLAG` in src-tauri/crates/tuic-terminal/src/terminal_grid.rs — the grid is the
 *  only place that knows a line wrapped, and the overlay needs it to mask a
 *  wrapped `suggest:` block (#8fc7). */
const ROW_WRAPPED_FLAG = 0x8000;

/** Bit 14 of the wire `col_count`: this row carries only its damaged columns.
 *  A `start_col: u16` follows the count and the payload is `count` cells from
 *  that column; `decodeBinaryFrame` merges them into the row already on screen.
 *  Mirrors `ROW_PARTIAL_FLAG` in src-tauri/crates/tuic-terminal/src/terminal_grid.rs, which documents
 *  why this is a flag and not a header version. A backend that predates it never
 *  sets the bit, so this decoder keeps taking the whole-row path unchanged. */
const ROW_PARTIAL_FLAG = 0x4000;
const CELL_EXTRAS_MAGIC = [0x54, 0x43, 0x58, 0x31] as const; // TCX1

interface WireDecodedRow {
	row: DecodedRow | null;
	startCol: number;
	wireCount: number;
	maxCols: number;
}

/** Decode the optional sparse cell-extension trailer shared by both row formats. */
function decodeCellExtrasTrailer(view: DataView, offset: number, wireRows: WireDecodedRow[]): boolean {
	if (offset === view.byteLength) return true;
	if (view.byteLength - offset < 8) return false;
	for (const byte of CELL_EXTRAS_MAGIC) {
		if (view.getUint8(offset++) !== byte) return false;
	}
	const entryCount = view.getUint32(offset, true);
	offset += 4;
	if (entryCount === 0) return false;
	// Every entry needs two u16 fields, a non-zero count, and at least one u32.
	if (entryCount > Math.floor((view.byteLength - offset) / 9)) return false;
	const seen = new Set<number>();

	for (let entry = 0; entry < entryCount; entry++) {
		if (offset + 5 > view.byteLength) return false;
		const ordinal = view.getUint16(offset, true);
		offset += 2;
		const col = view.getUint16(offset, true);
		offset += 2;
		const count = view.getUint8(offset++);
		const target = wireRows[ordinal];
		if (!target || count < 1 || count > 9 || col >= target.maxCols) return false;
		if (col < target.startCol || col >= target.startCol + target.wireCount) return false;
		if (offset + count * 4 > view.byteLength) return false;
		const key = ordinal * 0x1_0000 + col;
		if (seen.has(key)) return false;
		seen.add(key);

		let extras = "";
		for (let index = 0; index < count; index++) {
			const cp = view.getUint32(offset, true);
			offset += 4;
			if (cp > 0x10ffff || (cp >= 0xd800 && cp <= 0xdfff)) return false;
			extras += String.fromCodePoint(cp);
		}
		if (target.row) {
			let targetExtras = target.row.cellExtras as Map<number, string> | undefined;
			if (!targetExtras) {
				targetExtras = new Map();
				target.row.cellExtras = targetExtras;
			}
			targetExtras.set(col, extras);
		}
	}

	return offset === view.byteLength;
}

export interface DecodedRow {
	index: number;
	count: number;
	/** True when the line continues onto the next display row. */
	wrapped: boolean;
	/** Unicode codepoints; 0 = empty cell */
	codepoints: Uint32Array;
	/** Zero-width codepoints appended to a cell's primary codepoint. Sparse by column. */
	cellExtras?: ReadonlyMap<number, string>;
	/** Packed fg color: r<<16|g<<8|b (valid when ATTR_DEFAULT_FG not set) */
	fg: Uint32Array;
	/** Packed bg color: r<<16|g<<8|b (valid when ATTR_DEFAULT_BG not set) */
	bg: Uint32Array;
	/** Per-cell ATTR_* bitmask */
	attrs: Uint8Array;
}

/**
 * Text of a decoded row, built at most once per row object.
 *
 * A single frame asks the same row for its text several times over — the
 * dirty-row prefilter, the suggest-overlay scan, the file-link scan — and each
 * ask concatenated the whole row character by character. `decodeBinaryFrame`
 * allocates a fresh row (and fresh typed arrays) for every changed row and never
 * mutates one in place, so object identity is a sound cache key: the same object
 * always describes the same cells. A `WeakMap` means a row that scrolls out of
 * the frame takes its entry with it — no eviction policy to get wrong.
 */
interface RowTextLayout {
	text: string;
	/** UTF-16 offset at the start of each cell, plus the row-end sentinel. */
	utf16Starts: Uint32Array;
}

const rowTextCache = new WeakMap<DecodedRow, RowTextLayout>();

/** Complete contents of one terminal cell, excluding the display-only empty-cell space. */
export function cellText(row: DecodedRow, col: number): string {
	const cp = row.codepoints[col] ?? 0;
	const primary = cp === 0 ? "" : String.fromCodePoint(cp);
	return primary + (row.cellExtras?.get(col) ?? "");
}

/** Complete row text and the grid-cell to UTF-16 offset mapping used by string consumers. */
export function rowTextLayout(row: DecodedRow): RowTextLayout {
	const cached = rowTextCache.get(row);
	if (cached !== undefined) return cached;
	let text = "";
	const utf16Starts = new Uint32Array(row.count + 1);
	for (let ci = 0; ci < row.count; ci++) {
		utf16Starts[ci] = text.length;
		const contents = cellText(row, ci);
		text += contents === "" ? " " : contents;
	}
	utf16Starts[row.count] = text.length;
	const layout = { text, utf16Starts };
	rowTextCache.set(row, layout);
	return layout;
}

export function rowText(row: DecodedRow): string {
	return rowTextLayout(row).text;
}

/** Convert a JS UTF-16 string span into the terminal cells it intersects. */
export function utf16SpanToCellRange(row: DecodedRow, start: number, end: number): [number, number] {
	const starts = rowTextLayout(row).utf16Starts;
	const clampedStart = Math.max(0, Math.min(start, starts[row.count]));
	const clampedEnd = Math.max(clampedStart, Math.min(end, starts[row.count]));

	let colStart = 0;
	while (colStart < row.count && starts[colStart + 1] <= clampedStart) colStart++;
	let colEnd = colStart;
	while (colEnd < row.count && starts[colEnd] < clampedEnd) colEnd++;
	return [colStart, Math.max(colStart, colEnd)];
}

export interface TextCellSpan {
	row: number;
	colStart: number;
	colEnd: number;
}

interface AlignedCell {
	row: number;
	col: number;
	start: number;
	end: number;
}

/**
 * Align backend-extracted text to wire cells.
 *
 * Native PTY output stores default blanks as U+0020. In reachable frames a zero
 * core codepoint is therefore the legacy encoding of WIDE_CHAR_SPACER, which
 * backend text omits. Reconstruct once with those cells skipped and refuse the
 * mapping if it does not exactly match the authoritative, trailing-trimmed text.
 */
function alignCellsToText(rows: readonly { index: number; row: DecodedRow }[], text: string): AlignedCell[] | null {
	const aligned: AlignedCell[] = [];
	let reconstructed = "";
	for (const { index, row } of rows) {
		for (let col = 0; col < row.count; col++) {
			const start = reconstructed.length;
			if (row.codepoints[col] !== 0) reconstructed += cellText(row, col);
			aligned.push({ row: index, col, start, end: reconstructed.length });
		}
	}
	return reconstructed.trimEnd() === text ? aligned : null;
}

/** Convert an authoritative backend UTF-16 span to one or more grid-row spans. */
export function textSpanToCellRanges(
	rows: readonly { index: number; row: DecodedRow }[],
	text: string,
	start: number,
	end: number,
): TextCellSpan[] | null {
	const aligned = alignCellsToText(rows, text);
	if (!aligned) return null;
	const spans: TextCellSpan[] = [];
	for (const cell of aligned) {
		if (cell.end <= start || cell.start >= end || cell.start === cell.end) continue;
		const last = spans.at(-1)!;
		if (last && last.row === cell.row && last.colEnd === cell.col) last.colEnd++;
		else spans.push({ row: cell.row, colStart: cell.col, colEnd: cell.col + 1 });
	}
	return spans;
}

/** UTF-16 offset in authoritative backend text at the start of one grid cell. */
export function cellToTextOffset(
	rows: readonly { index: number; row: DecodedRow }[],
	text: string,
	row: number,
	col: number,
): number | null {
	const aligned = alignCellsToText(rows, text);
	if (!aligned) return null;
	const cell = aligned.find((candidate) => candidate.row === row && candidate.col === col);
	return cell?.start ?? null;
}

export interface DecodedFrame {
	cursorRow: number;
	cursorCol: number;
	cursorVisible: boolean;
	/** "default" means the app has not requested a shape via DECSCUSR — the
	 *  caller should fall back to the user's cursor-style setting. */
	cursorShape: "block" | "underline" | "beam" | "default";
	displayOffset: number;
	historySize: number;
	/** Lines evicted from the history top so far (monotonic within a resize era).
	 *  `historyBase + (historySize - displayOffset + screenRow)` is an
	 *  eviction-stable absolute row index — the key space for the scroll row cache. */
	historyBase: number;
	hasSelection: boolean;
	keyboardFlags: number;
	/** xterm modifyOtherKeys level set by `CSI > 4 ; Pv m` (0 = off). */
	modifyOtherKeys: 0 | 1 | 2;
	/** Application cursor keys (DECCKM, `CSI ? 1 h`): arrows, Home and End use SS3. */
	appCursorKeys: boolean;
	/** Alternate screen active. `historyBase` restarts from 0 on every alt
	 *  enter/exit, so the absolute-row cache MUST be dropped when this flips —
	 *  otherwise a primary-screen row can alias onto an alt row at the same key. */
	altScreen: boolean;
	/** The app requested a steady (non-blinking) cursor via DECSCUSR (an even
	 *  Ps, e.g. `\x1b[2 q`); cursor_flags bit2. False also covers "no DECSCUSR seen" — today's
	 *  default is to blink a focused cursor. */
	cursorSteady: boolean;
	bell: boolean;
	mouseMode: 0 | 1 | 2 | 3;
	sgrMouse: boolean;
	focusReporting: boolean;
	bracketedPaste: boolean;
	screenRows: number;
	screenCols: number;
	rows: DecodedRow[];
	/** At least one row was reconstructed from a partial-column wire record. */
	hasPartialRows?: boolean;
	/** A ROW_PARTIAL_FLAG row arrived with no row on screen to merge into, so its
	 *  untouched columns are unknown and it was dropped. The caller must pull a
	 *  full frame rather than paint a row with holes in it. */
	needsFullFrame: boolean;
}

/** Previous frame geometry/scroll state needed to decide what a new frame implies. */
export interface FrameGridPrev {
	lastScreenRows: number;
	lastScreenCols: number;
	lastDisplayOffset: number;
	lastHistorySize: number;
	lastHistoryBase: number;
	lastAltScreen: boolean;
	awaitingFullFrame: boolean;
}

/** What a newly-decoded frame means for the rowMap. */
export interface FrameGridDecision {
	geomChanged: boolean;
	scrollChanged: boolean;
	/** Primary/alternate grid swap: all absolute row state belongs to a new era. */
	screenChanged: boolean;
	/** The frame carries a full screen of rows → replace the rowMap wholesale. */
	fullReplace: boolean;
	/** Partial frame after the viewport origin changes; do not merge it into the old row map. */
	scrollWait: boolean;
	/** Keep the last coherent row map and frame until an authoritative replacement arrives. */
	holdPreviousFrame: boolean;
	/** Pull one replacement frame; false for later deltas while the request is outstanding. */
	requestFullFrame: boolean;
}

/**
 * Decide what a decoded frame implies for the rowMap (geom/scroll/full-replace/
 * scroll-wait). Pure, so onFrame's grid bookkeeping is unit-testable away from the
 * CanvasTerminal closure.
 *
 * `fallbackRows` is the screen-row count to assume when the frame omits its own
 * (frame.screenRows === 0): onFrame passes lastResizeRows. The backend always sets
 * frame.screenRows in practice, so the fallback only differs on degenerate frames.
 */
/**
 * Map a DOM `MouseEvent.buttons` bitmask to an SGR mouse-report button code
 * for a *motion* report (xterm `?1002h`/`?1003h`): 0=left, 1=middle, 2=right,
 * 3="no button" — the code reserved for a bare hover. An app tracking its own
 * click-drag from motion reports (e.g. Claude Code's own text selection)
 * needs the actually-held button here to tell a drag from a hover; reporting
 * 3 unconditionally makes every drag look like a hover with nothing pressed.
 */
export function sgrMotionButton(buttons: number): 0 | 1 | 2 | 3 {
	if (buttons & 1) return 0;
	if (buttons & 4) return 1;
	if (buttons & 2) return 2;
	return 3;
}

/**
 * Whether a mouse gesture belongs to the app's mouse-reporting protocol (forwarded over
 * the PTY) rather than TUICommander's own local selection. A gesture claimed as local at
 * mousedown (`selecting: true`) stays local for its whole lifetime — re-checking mouse
 * mode on every move/up event could otherwise silently re-forward mid-drag if the app
 * flips its reporting mode, or leave selection/autoscroll state dangling if a mouseup
 * got swallowed by that flip instead of running local teardown.
 */
export function shouldForwardMouseGesture(input: {
	selecting: boolean;
	mouseMode: number;
	shiftKey: boolean;
}): boolean {
	return !input.selecting && input.mouseMode > 0 && !input.shiftKey;
}

/**
 * SGR button code for a motion report, or `null` if this mode/button combination sends no
 * report at all. Motion tracking (mode 3, `?1003h`) reports every move, including bare
 * hover; drag-tracking (mode 2, `?1002h`) reports only while a button is held.
 */
export function motionReportButton(mouseMode: number, buttons: number): 0 | 1 | 2 | 3 | null {
	if (mouseMode >= 3 || (mouseMode >= 2 && buttons > 0)) return sgrMotionButton(buttons);
	return null;
}

/**
 * Last selectable column of a line at the given canvas width — shared by triple-click and
 * line-mode drag extension so both agree with `canvasToGrid`'s own `maxCol` (which
 * subtracts `GUTTER_PX`; a prior ad-hoc version computed this without it, so triple-click
 * and line-drag disagreed on where a line actually ended).
 */
export function lastGridCol(widthPx: number, cellWidthPx: number): number {
	return Math.max(0, Math.floor((widthPx - GUTTER_PX) / cellWidthPx) - 1);
}

export function decideFrameGrid(prev: FrameGridPrev, frame: DecodedFrame, fallbackRows: number): FrameGridDecision {
	const geomChanged = frame.screenRows !== prev.lastScreenRows || frame.screenCols !== prev.lastScreenCols;
	const previousViewportTop = prev.lastHistoryBase + prev.lastHistorySize - prev.lastDisplayOffset;
	const viewportTop = frame.historyBase + frame.historySize - frame.displayOffset;
	const scrollChanged = viewportTop !== previousViewportTop;
	const screenChanged = frame.altScreen !== prev.lastAltScreen;
	const screenRowCount = frame.screenRows || fallbackRows || 24;
	const fullReplace = frame.rows.length >= screenRowCount && frame.hasPartialRows !== true;
	const scrollWait = !fullReplace && (screenChanged || (scrollChanged && !geomChanged));
	const holdPreviousFrame =
		!fullReplace && (prev.awaitingFullFrame || scrollWait || geomChanged || frame.needsFullFrame);
	const requestFullFrame = holdPreviousFrame && !prev.awaitingFullFrame;
	return {
		geomChanged,
		scrollChanged,
		screenChanged,
		fullReplace,
		scrollWait,
		holdPreviousFrame,
		requestFullFrame,
	};
}

/** Install only a frame whose row coordinates are coherent with the accepted viewport. */
export function installFrameRows(
	rowMap: Map<number, DecodedRow>,
	frame: DecodedFrame,
	decision: FrameGridDecision,
): boolean {
	if (decision.holdPreviousFrame) return false;
	if (decision.fullReplace) rowMap.clear();
	for (const row of frame.rows) rowMap.set(row.index, row);
	return true;
}

/** Inputs to the reconcile-fire gate (see shouldFireReconcile). */
export interface ReconcileGate {
	alive: boolean;
	/** Off-screen (background tab): nothing it pulls back can be seen. */
	hidden: boolean;
	isScrolling: boolean;
	/** Smooth-scroll fractional position; null when at rest on a line. */
	scrollPosF: number | null;
	/** Backend display offset of the current frame (0 = following output, <0 = no frame). */
	displayOffset: number;
}

/**
 * Whether a debounced full-frame reconciliation should actually fire.
 *
 * Partial frames merge into the rowMap by index, so a grid content shift can
 * strand stale rows (duplicate/vanished blocks) on the canvas while the grid
 * itself stays correct. scheduleReconcile() requests a full frame to self-heal,
 * but ONLY when the terminal is at rest and following output (offset 0). Firing
 * mid-gesture or while scrolled back would fight the active render or yank the
 * view. Pure, so the gate is unit-testable away from the CanvasTerminal closure.
 *
 * `hidden` belongs here for cost, not correctness: a background tab is
 * `display:none` and never unmounted. Its retained viewport is not updated by
 * hidden frames, and each unnecessary reconcile forces
 * `grid_force_full_damage()` — the most expensive frame there is — to be built,
 * shipped, decoded and dropped, once a second, per hidden tab. The show path
 * requests a fresh full frame anyway, so nothing is lost by staying quiet.
 */
export function shouldFireReconcile(g: ReconcileGate): boolean {
	return g.alive && !g.hidden && !g.isScrolling && g.scrollPosF == null && g.displayOffset === 0;
}

/** Leading-edge throttle (see createLeadingThrottle). */
export interface LeadingThrottle {
	/** Something happened: run now, or once the current window closes. */
	trigger(): void;
	/** Drop a pending run (unmount, or the work stopped being wanted). */
	cancel(): void;
}

/**
 * Run `work` on the first trigger, then at most once per `intervalMs`.
 *
 * The search refresh used a trailing debounce, which reset its timer on every
 * frame. A redrawing TUI emits frames far faster than the window, so the timer
 * never expired and the search did not refresh at all while the screen was busy
 * — precisely when its matches are going stale. Leading-edge inverts that: the
 * first frame refreshes immediately, and a continuous stream still refreshes at
 * a bounded rate instead of never.
 *
 * A trailing run fires only if something was triggered inside the window, so an
 * idle terminal schedules nothing.
 */
export function createLeadingThrottle(work: () => void, intervalMs: number): LeadingThrottle {
	let timer: ReturnType<typeof setTimeout> | null = null;
	let pending = false;

	const closeWindow = () => {
		timer = null;
		if (!pending) return;
		pending = false;
		openWindow();
		work();
	};
	const openWindow = () => {
		timer = setTimeout(closeWindow, intervalMs);
	};

	return {
		trigger() {
			if (timer != null) {
				pending = true;
				return;
			}
			openWindow();
			work();
		},
		cancel() {
			if (timer != null) clearTimeout(timer);
			timer = null;
			pending = false;
		},
	};
}

/**
 * Interval for the hidden terminal's trailing ack.
 *
 * This is a `setTimeout` on the WebView main thread — the most contended thread
 * in the app — racing a deadline the backend measures on its own clock, so the
 * gap between the two IS the drift budget. At 400 ms the budget was 100 ms and
 * lost routinely: a busy window logged `grid frame gate stuck` every few seconds
 * with `elapsed_ms` of 506-508, i.e. a timer that fired ~110 ms late. The ack was
 * on its way; only the margin was wrong.
 *
 * 200 ms leaves 300 ms of drift. The cost is one extra frame per second for a
 * hidden tab that is actively producing output, which is the cheaper half of the
 * trade: past 300 ms of main-thread block the frontend really is stuck, and the
 * warning should fire.
 */
export const HIDDEN_ACK_INTERVAL_MS = 200;

/** Trailing ack scheduler for a hidden terminal (see createHiddenAckThrottle). */
export interface HiddenAckThrottle {
	/** A frame arrived while hidden: arm the trailing ack if it is not already armed. */
	schedule(): void;
	/** Drop a pending ack (unmount, resubscribe, or the terminal became visible). */
	cancel(): void;
}

/**
 * Acknowledge frames received while hidden — late, and at most once per interval.
 *
 * Desktop visibility admission suppresses hidden grid delivery. This scheduler
 * handles frames already queued before hide, and browser grid streams whose
 * delivery is independent of desktop visibility. Bells use session events.
 * Acknowledging queued frames on a trailing timer avoids reopening the gate
 * at full rate while visibility admission is still in flight.
 *
 * Call with {@link HIDDEN_ACK_INTERVAL_MS}, which carries the margin this needs.
 */
export function createHiddenAckThrottle(ack: () => void, intervalMs: number): HiddenAckThrottle {
	let timer: ReturnType<typeof setTimeout> | null = null;
	return {
		schedule() {
			if (timer != null) return;
			timer = setTimeout(() => {
				timer = null;
				ack();
			}, intervalMs);
		},
		cancel() {
			if (timer == null) return;
			clearTimeout(timer);
			timer = null;
		},
	};
}

/**
 * How long a visible terminal waits for ANY frame after asking for one before it
 * decides its grid channel is dead.
 *
 * Must clear the backend's own recovery from a merely slow frontend: a closed
 * gate is abandoned after {@link BACKEND_FRAME_ABANDON_MS}, and three such
 * abandons in a row pause the ticker for 1 s (`STUCK_PAUSE_MS`). 2 s sits above
 * both, so a busy-but-healthy WebView is not resubscribed; a false positive is
 * harmless anyway (resubscribing is idempotent and installs a fresh gate).
 */
export const FRAME_STARVATION_MS = 2000;

/** Resubscribes tried before giving up and leaving the error in the log. */
export const FRAME_STARVATION_MAX_ATTEMPTS = 3;

/** Frame-starvation watchdog (see createFrameStarvationWatchdog). */
export interface FrameStarvationWatchdog {
	/** A visible terminal just asked for a frame: start waiting, unless already waiting. */
	arm(): void;
	/** Stop waiting (hidden, unmount) and forget the attempt count. */
	cancel(): void;
}

/**
 * Notice a grid channel that has silently died, and rebuild it.
 *
 * Found 2026-10-06: a tab showed only its cursor and gutter bars, forever. Rust
 * still held a grid `Channel` whose JS callback no longer existed in the webview
 * (Tauri logged `Couldn't find callback id N` every ~540 ms), so every frame —
 * including the one `terminal_request_frame` produces on show — was sent into the
 * void, and the component, alive and measuring, never learned. Nothing on the
 * Rust side can detect it: `Channel::send` does not fail when the callback is
 * gone. Only the receiver can see that frames stopped, so it has to ask.
 *
 * `arm()` is called when a VISIBLE terminal requests a frame. If the receipt
 * counter has not moved when the timeout fires, `onStarved` resubscribes (which
 * also re-requests a frame). The counter is re-read after `onStarved` runs,
 * because resubscribing resets it to zero. Retries are bounded: a terminal that
 * is still starved after `maxAttempts` gets `onGiveUp` once and no more timers,
 * rather than a resubscribe loop at timer rate.
 *
 * Do not arm for a hidden terminal — it acks late on purpose and a background
 * tab legitimately receives nothing for long stretches.
 */
export function createFrameStarvationWatchdog(opts: {
	/** Total frames received on the current subscription. */
	getReceived: () => number;
	/** Rebuild the subscription. May return a promise; failures are the callee's to report. */
	onStarved: () => void | Promise<void>;
	/** Retries exhausted. */
	onGiveUp: () => void;
	timeoutMs?: number;
	maxAttempts?: number;
}): FrameStarvationWatchdog {
	const timeoutMs = opts.timeoutMs ?? FRAME_STARVATION_MS;
	const maxAttempts = opts.maxAttempts ?? FRAME_STARVATION_MAX_ATTEMPTS;
	let timer: ReturnType<typeof setTimeout> | null = null;
	let attempts = 0;

	function wait() {
		const baseline = opts.getReceived();
		timer = setTimeout(() => {
			timer = null;
			if (opts.getReceived() > baseline) {
				attempts = 0;
				return;
			}
			if (attempts >= maxAttempts) {
				opts.onGiveUp();
				return;
			}
			attempts++;
			Promise.resolve(opts.onStarved()).catch(() => {});
			// onStarved resets the counter synchronously, so the new baseline is the
			// post-reset value; reading it before the call would compare against a
			// number the fresh subscription can never reach.
			wait();
		}, timeoutMs);
	}

	return {
		arm() {
			if (timer != null) return;
			wait();
		},
		cancel() {
			if (timer != null) clearTimeout(timer);
			timer = null;
			attempts = 0;
		},
	};
}

/**
 * Terminal grid dimensions for a pixel box — THE single source of truth shared
 * by CanvasTerminal's remeasure and Terminal's reconnect path. The width loses
 * the left gutter and the scrollbar strip before dividing into columns.
 *
 * Keeping both callers on this one formula matters: when the reconnect resize
 * (Terminal.tsx initSession) computed columns from the RAW width, it disagreed
 * with CanvasTerminal by ~2 cols, so every tab re-entry fired TWO SIGWINCHes
 * with different widths — and each one makes Ink (Claude Code) clear+reprint
 * its full frame, duplicating blocks into scrollback (mdkb
 * `ink-banner-dup-raw-ring-2026-07-06`). Identical dims instead hit the
 * backend's resize no-op guard: zero spurious SIGWINCH.
 */
export function gridDimsForBox(
	widthPx: number,
	heightPx: number,
	cellWidth: number,
	cellHeight: number,
): { rows: number; cols: number } {
	return {
		cols: Math.floor((widthPx - GUTTER_PX - SCROLLBAR_PX) / cellWidth),
		rows: Math.floor(heightPx / cellHeight),
	};
}

/**
 * Several viewers share one PTY and the last resize wins, so a viewer that
 * lost keeps drawing its own box while the child sees the winner's size
 * (story 2131-aa75). The viewer the user is using takes the size back: on focus
 * or input it asks again, but only when the backend frame shows a size other
 * than its own, and only once per foreign size so typing in a loser does not
 * send one request per keystroke before the new frame arrives.
 *
 * `askedFor` is the foreign size already answered ("" when none); the caller
 * stores the returned value.
 */
export function decideSizeReclaim(
	frame: { screenRows: number; screenCols: number },
	mine: { rows: number; cols: number },
	askedFor: string,
): { send: boolean; askedFor: string } {
	if (!frame.screenRows || !frame.screenCols || !mine.rows || !mine.cols) return { send: false, askedFor };
	if (frame.screenRows === mine.rows && frame.screenCols === mine.cols) return { send: false, askedFor: "" };
	const foreign = `${frame.screenRows}x${frame.screenCols}`;
	return { send: foreign !== askedFor, askedFor: foreign };
}

/** Trailing-debounce window for the full-frame reconcile self-heal. */
export const RECONCILE_DEBOUNCE_MS = 250;
/** Hard cap on how long a reschedule burst can defer the reconcile. */
export const RECONCILE_MAX_WAIT_MS = 1_000;

/**
 * Delay for the (re)scheduled reconcile timer: a plain trailing debounce
 * (RECONCILE_DEBOUNCE_MS) capped so the timer fires no later than
 * `burstStartedAt + RECONCILE_MAX_WAIT_MS`.
 *
 * Without the cap, sustained partial-frame output (an active agent repainting
 * every 16-33ms for minutes) resets the debounce on every frame and the
 * self-heal never fires — stale rows stranded on the canvas persist for the
 * whole burst (mdkb `ink-banner-dup-raw-ring-2026-07-06`). With the cap, the
 * heal runs at most ~1/s under continuous output and keeps the cheap trailing
 * behavior for short bursts. Pure, unit-tested.
 */
export function reconcileDelay(now: number, burstStartedAt: number): number {
	const deadline = burstStartedAt + RECONCILE_MAX_WAIT_MS;
	return Math.max(0, Math.min(RECONCILE_DEBOUNCE_MS, deadline - now));
}

export interface CellMetrics {
	cellWidth: number;
	cellHeight: number;
	baseline: number;
	fontSize: number;
	dpr: number;
	scaledCellWidth: number;
	scaledCellHeight: number;
}

/**
 * Decode a binary grid frame from the Rust backend into structured data.
 *
 * `base` is the rows currently on screen, keyed by row index. It is only read for
 * ROW_PARTIAL_FLAG rows, which carry just their damaged columns and need the rest
 * of the line from somewhere. Every row this returns is full width, so callers
 * downstream never learn that partial rows exist.
 *
 * Rows are rebuilt, never mutated: `rowTextCache` keys off row identity, and the
 * row it is merging from may still be referenced by the scroll cache.
 */
export function decodeBinaryFrame(buffer: ArrayBuffer, base?: ReadonlyMap<number, DecodedRow>): DecodedFrame | null {
	if (buffer.byteLength < HEADER_SIZE) return null;

	const view = new DataView(buffer);
	let offset = 0;

	const numRows = view.getUint16(offset, true);
	offset += 2;
	const cursorRow = view.getUint16(offset, true);
	offset += 2;
	const cursorCol = view.getUint16(offset, true);
	offset += 2;
	// cursor byte: bit0 = visible, bit1 = application cursor keys (DECCKM),
	// bit2 = steady (non-blinking) cursor requested via DECSCUSR.
	const cursorFlags = view.getUint8(offset);
	const cursorVisible = (cursorFlags & 0x01) !== 0;
	const appCursorKeys = (cursorFlags & 0x02) !== 0;
	const cursorSteady = (cursorFlags & 0x04) !== 0;
	offset += 1;
	const displayOffset = view.getUint32(offset, true);
	offset += 4;
	const historySize = view.getUint32(offset, true);
	offset += 4;
	const hasSelection = view.getUint8(offset) !== 0;
	offset += 1;
	const rawKeyboardFlags = view.getUint8(offset);
	offset += 1;
	const frameFlags = view.getUint8(offset);
	offset += 1;
	const screenRows = view.getUint16(offset, true);
	offset += 2;
	const screenCols = view.getUint16(offset, true);
	offset += 2;
	const historyBase = view.getUint32(offset, true);
	offset += 4;
	// bit 5 of keyboard_flags rides along as alt-screen state, not a keyboard
	// flag — it lands here because frame_flags is full (see serialize_dirty_rows).
	const altScreen = (rawKeyboardFlags & 0x20) !== 0;
	const keyboardFlags = rawKeyboardFlags & 0x1f;
	// bits6-7: xterm modifyOtherKeys level; 3 is never sent, read it as 2.
	const modifyOtherKeys = Math.min((rawKeyboardFlags >> 6) & 0x03, 2) as 0 | 1 | 2;
	const bell = (frameFlags & 0x01) !== 0;
	const cursorShapeRaw = (frameFlags >> 1) & 0x03;
	const cursorShape: "block" | "underline" | "beam" | "default" =
		cursorShapeRaw === 3 ? "default" : cursorShapeRaw === 2 ? "beam" : cursorShapeRaw === 1 ? "underline" : "block";
	const mouseMode = ((frameFlags >> 3) & 0x03) as 0 | 1 | 2 | 3;
	const sgrMouse = (frameFlags & 0x20) !== 0;
	const focusReporting = (frameFlags & 0x40) !== 0;
	const bracketedPaste = (frameFlags & 0x80) !== 0;

	// DEFERRED (2026-08-20) — F29, pooling these four typed arrays across frames.
	// It cannot be done as the audit describes: rows outlive the frame. They are
	// retained by the scroll `rowCache` (bounded at ROW_CACHE_MAX) and used as
	// `rowTextCache` WeakMap keys, so a reused buffer would alias a cached row onto
	// a later frame's cells. The paint half of F29 is already done — gridRenderer
	// batches font/fillStyle changes and caches every colour and font string — and
	// its glyph-run batching was deliberately rejected there, because `cellWidth`
	// is rounded and batched `fillText` runs accumulate sub-pixel cursor drift.
	const rows: DecodedRow[] = [];
	const wireRows: WireDecodedRow[] = [];
	let needsFullFrame = false;
	let hasPartialRows = false;
	let recordsValid = true;
	for (let r = 0; r < numRows; r++) {
		if (offset + 4 > buffer.byteLength) {
			recordsValid = false;
			break;
		}
		const rowIndex = view.getUint16(offset, true);
		offset += 2;
		const rawColCount = view.getUint16(offset, true);
		offset += 2;
		const wrapped = (rawColCount & ROW_WRAPPED_FLAG) !== 0;
		const partial = (rawColCount & ROW_PARTIAL_FLAG) !== 0;
		if (partial) hasPartialRows = true;
		const colCount = rawColCount & ~(ROW_WRAPPED_FLAG | ROW_PARTIAL_FLAG);
		let startCol = 0;
		if (partial) {
			if (offset + 2 > buffer.byteLength) {
				recordsValid = false;
				break;
			}
			startCol = view.getUint16(offset, true);
			offset += 2;
		}

		// A partial row describes an edit to the line already on screen. Without
		// that line the untouched columns are unknown, so drop the row and let the
		// caller pull a full frame — painting a half-known row would leave holes
		// that nothing repairs until the next reconcile.
		const previous = partial ? base?.get(rowIndex) : undefined;
		if (partial && !previous) {
			needsFullFrame = true;
			if (offset + colCount * CELL_SIZE > buffer.byteLength) {
				recordsValid = false;
				break;
			}
			offset += colCount * CELL_SIZE;
			wireRows.push({ row: null, startCol, wireCount: colCount, maxCols: screenCols });
			continue;
		}

		const width = previous ? previous.count : colCount;
		const codepoints = previous ? new Uint32Array(previous.codepoints) : new Uint32Array(colCount);
		const fg = previous ? new Uint32Array(previous.fg) : new Uint32Array(colCount);
		const bg = previous ? new Uint32Array(previous.bg) : new Uint32Array(colCount);
		const attrs = previous ? new Uint8Array(previous.attrs) : new Uint8Array(colCount);
		const cellExtras = previous?.cellExtras ? new Map(previous.cellExtras) : undefined;
		if (cellExtras) {
			for (let c = startCol; c < Math.min(width, startCol + colCount); c++) cellExtras.delete(c);
		}

		for (let i = 0; i < colCount; i++) {
			if (offset + CELL_SIZE > buffer.byteLength) {
				recordsValid = false;
				break;
			}
			const c = startCol + i;
			const cp = view.getUint32(offset, true);
			offset += 4;
			const fgR = view.getUint8(offset++);
			const fgG = view.getUint8(offset++);
			const fgB = view.getUint8(offset++);
			const bgR = view.getUint8(offset++);
			const bgG = view.getUint8(offset++);
			const bgB = view.getUint8(offset++);
			const a = view.getUint8(offset++);
			// A resize can land a span past the row we are merging into. The next
			// frame is full (geometry change forces full damage), so skipping is
			// enough — but writing past the end would silently drop the cell.
			if (c >= width) continue;
			codepoints[c] = cp;
			attrs[c] = a;
			fg[c] = (fgR << 16) | (fgG << 8) | fgB;
			bg[c] = (bgR << 16) | (bgG << 8) | bgB;
		}
		if (!recordsValid) break;

		const row: DecodedRow = {
			index: rowIndex,
			count: width,
			wrapped,
			codepoints,
			cellExtras: cellExtras?.size ? cellExtras : undefined,
			fg,
			bg,
			attrs,
		};
		rows.push(row);
		wireRows.push({ row, startCol, wireCount: colCount, maxCols: screenCols });
	}

	if (!recordsValid || wireRows.length !== numRows || !decodeCellExtrasTrailer(view, offset, wireRows)) {
		// The fixed records may still be readable, but applying them without their
		// promised cell extensions would briefly display incomplete text. Keep the
		// current row map intact and use the existing full-frame repair path.
		rows.length = 0;
		needsFullFrame = true;
	}

	return {
		cursorRow,
		cursorCol,
		cursorVisible,
		cursorShape,
		displayOffset,
		historySize,
		historyBase,
		hasSelection,
		keyboardFlags,
		modifyOtherKeys,
		appCursorKeys,
		altScreen,
		cursorSteady,
		bell,
		mouseMode,
		sgrMouse,
		focusReporting,
		bracketedPaste,
		screenRows,
		screenCols,
		rows,
		hasPartialRows,
		needsFullFrame,
	};
}

/** A styled row tagged with its absolute index (0 = oldest scrollback line). */
export interface StyledRangeRow {
	abs: number;
	row: DecodedRow;
}

/** A decoded range of styled rows, feeding the client-side scroll row cache. */
export interface StyledRange {
	startAbs: number;
	historySize: number;
	cols: number;
	rows: StyledRangeRow[];
}

/**
 * Decode the styled-row-range payload from `terminal_styled_rows`.
 * Layout mirrors the Rust `serialize_styled_range`: start_abs u32,
 * history_size u32, cols u16, row_count u16, then per row abs u32 + colCount u16
 * + cells (colCount × CELL_SIZE).
 */
export function decodeStyledRange(buffer: ArrayBuffer): StyledRange | null {
	if (buffer.byteLength < 12) return null;
	const view = new DataView(buffer);
	let offset = 0;
	const startAbs = view.getUint32(offset, true);
	offset += 4;
	const historySize = view.getUint32(offset, true);
	offset += 4;
	const cols = view.getUint16(offset, true);
	offset += 2;
	const rowCount = view.getUint16(offset, true);
	offset += 2;

	const rows: StyledRangeRow[] = [];
	const wireRows: WireDecodedRow[] = [];
	let recordsValid = true;
	for (let r = 0; r < rowCount; r++) {
		if (offset + 6 > buffer.byteLength) {
			recordsValid = false;
			break;
		}
		const abs = view.getUint32(offset, true);
		offset += 4;
		const rawColCount = view.getUint16(offset, true);
		offset += 2;
		const wrapped = (rawColCount & ROW_WRAPPED_FLAG) !== 0;
		// Scrollback rows are always whole (see `serialize_styled_range`), but the
		// count field is shared with the dirty-row format, so mask both flags —
		// masking one and not the other is how a flag becomes a width of 16384.
		const colCount = rawColCount & ~(ROW_WRAPPED_FLAG | ROW_PARTIAL_FLAG);
		const codepoints = new Uint32Array(colCount);
		const fg = new Uint32Array(colCount);
		const bg = new Uint32Array(colCount);
		const attrs = new Uint8Array(colCount);
		for (let c = 0; c < colCount; c++) {
			if (offset + CELL_SIZE > buffer.byteLength) {
				recordsValid = false;
				break;
			}
			codepoints[c] = view.getUint32(offset, true);
			offset += 4;
			const fgR = view.getUint8(offset++);
			const fgG = view.getUint8(offset++);
			const fgB = view.getUint8(offset++);
			const bgR = view.getUint8(offset++);
			const bgG = view.getUint8(offset++);
			const bgB = view.getUint8(offset++);
			attrs[c] = view.getUint8(offset++);
			fg[c] = (fgR << 16) | (fgG << 8) | fgB;
			bg[c] = (bgR << 16) | (bgG << 8) | bgB;
		}
		if (!recordsValid) break;
		const row = {
			index: 0,
			count: colCount,
			wrapped,
			codepoints,
			fg,
			bg,
			attrs,
		};
		rows.push({ abs, row });
		wireRows.push({ row, startCol: 0, wireCount: colCount, maxCols: cols });
	}
	if (!recordsValid || wireRows.length !== rowCount || !decodeCellExtrasTrailer(view, offset, wireRows)) return null;
	return { startAbs, historySize, cols, rows };
}

/** Snap lineHeight to integer device pixels to prevent sub-pixel seams between rows. */
export function snapLineHeight(fontSize: number, target: number = 1.2): number {
	const dpr = window.devicePixelRatio || 1;
	const rawDevicePx = fontSize * target * dpr;
	const lo = Math.floor(rawDevicePx);
	const hi = Math.ceil(rawDevicePx);
	const best = Math.abs(rawDevicePx - lo) <= Math.abs(rawDevicePx - hi) ? lo : hi;
	const snapped = best / (fontSize * dpr);
	return Math.max(1.0, Math.min(snapped, 1.5));
}

export type CursorShape = "block" | "beam" | "underline";

/**
 * Resolve the shape to paint from the frame's DECSCUSR state and the user's
 * cursor-style setting. An app-requested shape (including an explicit "block")
 * always wins — matching iTerm2/Alacritty/kitty/WezTerm — and is what makes a
 * vi normal-mode block cursor visible. "default" means the app never sent
 * DECSCUSR, so the user's setting applies.
 */
export function resolveCursorShape(frameShape: DecodedFrame["cursorShape"], settingShape: CursorShape): CursorShape {
	return frameShape === "default" ? settingShape : frameShape;
}

/**
 * Whether the cursor should be painted on this tick, given the blink phase
 * and whether the app requested a steady (non-blinking) cursor via DECSCUSR.
 * A steady request always paints — it opts out of the blink cycle entirely,
 * rather than just starting from a different phase.
 */
export function shouldPaintCursor(cursorBlinkOn: boolean, cursorSteady: boolean): boolean {
	return cursorSteady || cursorBlinkOn;
}

export interface CursorRect {
	x: number;
	y: number;
	w: number;
	h: number;
}

/**
 * Compute the pixel rectangle for a cursor at the given grid position.
 *
 * `spanCols` widens a block/underline cursor to cover a wide glyph (CJK,
 * emoji, …) that bleeds into the next cell — the wire protocol carries no
 * "is this cell wide" flag (the spacer cell it occupies is indistinguishable
 * from a genuinely empty cell), so the caller determines width by measuring
 * the actual glyph (see `isWideCursorGlyph`) rather than from frame data. A
 * beam cursor stays a fixed-width insertion marker regardless, matching how
 * other terminals render it.
 */
export function computeCursorRect(
	shape: CursorShape,
	row: number,
	col: number,
	m: CellMetrics,
	spanCols: 1 | 2 = 1,
): CursorRect {
	const x = col * m.cellWidth;
	const y = row * m.cellHeight;
	switch (shape) {
		case "block":
			return { x, y, w: m.cellWidth * spanCols, h: m.cellHeight };
		case "beam":
			return { x, y, w: 2, h: m.cellHeight };
		case "underline":
			return { x, y: y + m.cellHeight - 2, w: m.cellWidth * spanCols, h: 2 };
	}
}

/**
 * Whether a glyph measured at `measuredWidthPx` occupies two grid columns
 * rather than one, given the terminal's cell width. Driven by an actual
 * canvas `measureText` result (not a Unicode East-Asian-Width table) because
 * that is what the renderer already does to lay the glyph out — it stays
 * correct for exactly the same set of characters the renderer treats as wide,
 * with no separate width table to keep in sync.
 */
export function isWideCursorGlyph(measuredWidthPx: number, cellWidth: number): boolean {
	return measuredWidthPx > cellWidth * 1.5;
}

/**
 * Measure a monospace font and return cell metrics for grid layout.
 * Matches xterm.js WebGL renderer dimension calculation exactly:
 *   device.char.height = ceil(charHeight * dpr)
 *   device.cell.height = floor(device.char.height * lineHeight)
 *   charTop = round((cellHeight_device - charHeight_device) / 2)
 */
export function measureFont(
	ctx: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D,
	fontSize: number,
	fontFamily: string,
	dpr: number = 1,
	lineHeight: number = 1.2,
	fontWeight: number = 400,
	charHeightOverride?: number,
): CellMetrics {
	ctx.font = `${fontWeight} ${fontSize}px ${fontFamily}`;
	const m = ctx.measureText("W");
	const cellWidth = Math.round(m.width);

	const ascent = m.fontBoundingBoxAscent ?? m.actualBoundingBoxAscent;
	const descent = m.fontBoundingBoxDescent ?? m.actualBoundingBoxDescent;
	const charHeightCSS = charHeightOverride ?? ascent + descent;

	// xterm.js WebGL formula: compute in device pixels, then convert back
	const charHeightDevice = Math.ceil(charHeightCSS * dpr);
	const cellHeightDevice = Math.floor(charHeightDevice * lineHeight);
	const charTopDevice = lineHeight === 1 ? 0 : Math.round((cellHeightDevice - charHeightDevice) / 2);

	const cellHeight = cellHeightDevice / dpr;
	const baseline = Math.ceil(ascent) + charTopDevice / dpr;

	return {
		cellWidth,
		cellHeight,
		baseline: Math.max(baseline, 0),
		fontSize,
		dpr,
		scaledCellWidth: cellWidth * dpr,
		scaledCellHeight: cellHeightDevice,
	};
}
