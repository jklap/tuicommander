import { cellText, type DecodedRow } from "./canvasTerminalUtils";

export interface SelectionPoint {
	col: number;
	row: number;
}

export interface SelectionViewport {
	historyBase: number;
	historySize: number;
	displayOffset: number;
	screenRows: number;
}

/** Eviction-stable row id for a cell in the current viewport. */
export function viewportRowToSelectionRow(viewport: SelectionViewport, viewportRow: number): number {
	return viewport.historyBase + viewport.historySize - viewport.displayOffset + viewportRow;
}

/** Current viewport row for an eviction-stable selection row, or null when off-screen. */
export function selectionRowToViewport(viewport: SelectionViewport, selectionRow: number): number | null {
	const viewportTop = viewport.historyBase + viewport.historySize - viewport.displayOffset;
	const viewportRow = selectionRow - viewportTop;
	return viewportRow >= 0 && viewportRow < viewport.screenRows ? viewportRow : null;
}

/** Backend grid-relative row for a retained selection row. */
export function selectionRowToGridRow(viewport: SelectionViewport, selectionRow: number): number | null {
	const gridRow = selectionRow - viewport.historyBase;
	const retainedRows = viewport.historySize + viewport.screenRows;
	return gridRow >= 0 && gridRow < retainedRows ? gridRow : null;
}

export function isSelectionRowsExpiredError(error: unknown): boolean {
	return String(error).includes("selection rows are no longer retained");
}

export async function commitSelectionCopy(
	readText: () => Promise<string>,
	writeText: (text: string) => Promise<void>,
): Promise<{ kind: "copied"; text: string } | { kind: "empty" } | { kind: "expired" }> {
	let text: string;
	try {
		text = await readText();
	} catch (error) {
		if (isSelectionRowsExpiredError(error)) return { kind: "expired" };
		throw error;
	}
	if (!text) return { kind: "empty" };
	await writeText(text);
	return { kind: "copied", text };
}

/** What a drag extends by: plain cells, whole words (started by a double-click),
 *  whole lines (started by a triple-click), or a smart match (a double/quad-click
 *  path/URL match, single- or multi-row — see `smartAnchor` on `DragAnchor`). */
export type SelectionMode = "char" | "word" | "line" | "smart";

/** Separator characters for word-boundary scans — mirrors the double-click word
 *  predicate that has always lived inline in CanvasTerminal's mousedown handler;
 *  pulled out here so word-mode drag extension can reuse the identical rule. */
const WORD_SEPARATOR_RE = /[\s\t\x00-\x1f\x7f "'`(){}[\]<>|;:,.!?@#$%^&*~=+/\\]/;

function isWordCell(row: DecodedRow, col: number): boolean {
	if (col < 0 || col >= row.count) return false;
	const ch = cellText(row, col);
	if (ch === "" || /^\s+$/.test(ch)) return false;
	return !WORD_SEPARATOR_RE.test(ch);
}

/**
 * Word boundaries at `col` on `row`, or null when `col` isn't on a word
 * character (matches a click landing on whitespace/punctuation: falls back to
 * a bare caret rather than a bogus zero-width "word").
 */
export function wordBoundsAt(row: DecodedRow, col: number): { left: number; right: number } | null {
	if (col < 0 || col >= row.count) return null;
	if (!isWordCell(row, col)) return null;
	let left = col;
	let right = col;
	while (left > 0 && isWordCell(row, left - 1)) left--;
	while (right < row.count - 1 && isWordCell(row, right + 1)) right++;
	return { left, right };
}

export type WordBoundaryFn = (row: DecodedRow, col: number) => { left: number; right: number } | null;

export interface WordBoundaryConfig {
	mode: "characters" | "regex";
	/** "characters" mode: literal separator characters. Empty string falls
	 *  back to `WORD_SEPARATOR_RE` (today's default) so the zero-configuration
	 *  case is byte-identical to `wordBoundsAt`. */
	separators: string;
	/** "regex" mode: `|`-joined alternates. Ignored in "characters" mode. */
	regexAlternates: string;
}

function isWhitespaceOrControl(cp: number): boolean {
	return cp === 0 || cp === 32 || cp <= 0x1f || cp === 0x7f;
}

/** Builds an `isWordCodepoint`-equivalent predicate from a user-supplied
 *  separator string. Whitespace/control characters are always separators
 *  regardless of the string — only additional punctuation is configurable,
 *  same as today's hardcoded set. */
function createCharacterModeTest(separators: string): (cp: number) => boolean {
	const separatorCodepoints = new Set<number>();
	for (const ch of separators) {
		const cp = ch.codePointAt(0);
		if (cp !== undefined) separatorCodepoints.add(cp);
	}
	return (cp: number) => !isWhitespaceOrControl(cp) && !separatorCodepoints.has(cp);
}

/** Base "always a word character" definition for regex mode — deliberately
 *  NOT configurable via the "characters" mode separator string; regex mode's
 *  customization surface is the alternates list, not this baseline. */
function isBaseWordChar(cp: number): boolean {
	if (cp === 0) return false;
	return /[A-Za-z0-9_]/.test(String.fromCodePoint(cp));
}

/**
 * Renders a row to plain text alongside two index maps between grid columns
 * and `text` offsets. Needed because `String.fromCodePoint` emits a UTF-16
 * surrogate pair (2 code units) for any astral codepoint (emoji, many Nerd
 * Font icons) — without these maps, code that assumes "1 column = 1 text
 * index" silently desyncs for every column after the first astral character
 * in the row.
 */
function rowToPlainText(row: DecodedRow): { text: string; colToOffset: number[]; offsetToCol: number[] } {
	let text = "";
	const colToOffset: number[] = new Array(row.count);
	const offsetToCol: number[] = [];
	for (let i = 0; i < row.count; i++) {
		colToOffset[i] = text.length;
		const cp = row.codepoints[i];
		const ch = cp === 0 ? " " : String.fromCodePoint(cp);
		for (let u = 0; u < ch.length; u++) offsetToCol.push(i);
		text += ch;
	}
	return { text, colToOffset, offsetToCol };
}

/** Parse a `|`-joined alternates string into compiled sticky (`y`) regexes,
 *  one per alternate — sticky so each can be tested for an anchored match at
 *  a specific text offset (mirrors iTerm2's `RegexAtomIterator.findLongestRegexMatch`,
 *  which finds the longest alternate anchored at each position). An invalid
 *  alternate is dropped rather than throwing, same policy as `smartSelection.ts`'s
 *  `compileRules`. */
function compileWordRegexAlternates(regexAlternates: string): RegExp[] {
	const compiled: RegExp[] = [];
	for (const pattern of regexAlternates.split("|")) {
		const trimmed = pattern.trim();
		if (!trimmed) continue;
		try {
			compiled.push(new RegExp(trimmed, "y"));
		} catch {
			// Invalid alternate — skip it, don't break the others.
		}
	}
	return compiled;
}

/**
 * Per-column word-class array for regex mode: a column is word-class if it's
 * a base word character (alnum/underscore) OR it falls inside ANY compiled
 * alternate's match anchored somewhere at-or-before it. Marking is done as a
 * simple per-column OR rather than building non-overlapping atoms (unlike
 * iTerm2's full atom model) — sufficient for "expand from a click point",
 * which is the only thing word-boundary resolution is used for here.
 */
function computeRegexWordClass(row: DecodedRow, alternates: RegExp[]): boolean[] {
	const wordClass: boolean[] = new Array(row.count);
	for (let i = 0; i < row.count; i++) wordClass[i] = isBaseWordChar(row.codepoints[i]);
	if (alternates.length === 0) return wordClass;
	const { text, colToOffset, offsetToCol } = rowToPlainText(row);
	for (const regex of alternates) {
		for (let i = 0; i < row.count; i++) {
			regex.lastIndex = colToOffset[i];
			const match = regex.exec(text);
			if (match && match[0].length > 0) {
				const endOffset = colToOffset[i] + match[0].length;
				const end = endOffset >= offsetToCol.length ? row.count : offsetToCol[endOffset];
				for (let k = i; k < end; k++) wordClass[k] = true;
			}
		}
	}
	return wordClass;
}

function boundsFromWordClass(wordClass: boolean[], col: number): { left: number; right: number } | null {
	if (col < 0 || col >= wordClass.length || !wordClass[col]) return null;
	let left = col;
	let right = col;
	while (left > 0 && wordClass[left - 1]) left--;
	while (right < wordClass.length - 1 && wordClass[right + 1]) right++;
	return { left, right };
}

/**
 * Build a `wordBoundsAt`-shaped resolver from user configuration. In
 * "characters" mode with the default separator string this is behaviorally
 * identical to `wordBoundsAt` (see `canvasTerminalSelection.test.ts`); a
 * custom separator string changes only the punctuation class. In "regex"
 * mode, adding an alternate like `https://` lets a double-click landing
 * anywhere inside that literal span join it onto the adjacent word run —
 * e.g. expanding `https://github.com/foo` out of a click on `github`.
 */
export function createWordBoundaryResolver(config: WordBoundaryConfig): WordBoundaryFn {
	if (config.mode === "characters") {
		if (!config.separators) return wordBoundsAt;
		const isWord = createCharacterModeTest(config.separators);
		return (row, col) => {
			if (col < 0 || col >= row.count) return null;
			if (!isWord(row.codepoints[col])) return null;
			let left = col;
			let right = col;
			while (left > 0 && isWord(row.codepoints[left - 1])) left--;
			while (right < row.count - 1 && isWord(row.codepoints[right + 1])) right++;
			return { left, right };
		};
	}

	const alternates = compileWordRegexAlternates(config.regexAlternates);
	return (row, col) => boundsFromWordClass(computeRegexWordClass(row, alternates), col);
}

export interface SmartSelectionWindow {
	/** Joined text of every scanned row, wrapped rows joined with no
	 *  separator so a logical line reads correctly. */
	text: string;
	/** `coords[i]` is the absolute grid position `text[i]` came from —
	 *  lets a match's `startOffset`/`endOffset` map back to grid coordinates. */
	coords: SelectionPoint[];
	/** Index into `text`/`coords` for the click position, or -1 if the
	 *  click's own row wasn't found (shouldn't happen — the caller always
	 *  has the clicked row, since the click landed on it). */
	targetOffset: number;
}

/**
 * Build the text window smart-selection matching runs against: the clicked
 * row plus `radius` rows above and below (iTerm2's default `smartSelectionRadius`
 * is 2 — see `SMART_SELECTION_RADIUS` in `smartSelection.ts`), joined into one
 * string with a parallel per-character coordinate map. Missing rows (e.g. near
 * the top of scrollback) are simply skipped — the window is best-effort context,
 * not a guaranteed-contiguous block.
 *
 * Rows are joined with `"\n"` UNLESS the previous row's `wrapped` flag says
 * this row is a soft-wrap continuation of it, in which case they're joined
 * directly — so a regex rule can match across a wrapped long URL/path without
 * a spurious newline splitting it.
 *
 * Purely a function of `getRow` (an absolute-row accessor) — no DOM, no
 * canvas, no Tauri — so it's testable without mounting `CanvasTerminal`.
 */
export function buildSmartSelectionWindow(
	clickRow: number,
	clickCol: number,
	radius: number,
	getRow: (absRow: number) => DecodedRow | null,
): SmartSelectionWindow {
	let text = "";
	const coords: SelectionPoint[] = [];
	let targetOffset = -1;

	for (let r = clickRow - radius; r <= clickRow + radius; r++) {
		const row = getRow(r);
		if (!row) continue;
		const isContinuation = getRow(r - 1)?.wrapped === true;
		if (text.length > 0 && !isContinuation) {
			text += "\n";
			coords.push({ row: r, col: 0 });
		}
		for (let c = 0; c < row.count; c++) {
			if (r === clickRow && c === clickCol) targetOffset = text.length;
			const cp = row.codepoints[c];
			const ch = cp === 0 ? " " : String.fromCodePoint(cp);
			text += ch;
			// `ch` is 2 UTF-16 units for an astral codepoint (emoji, many Nerd
			// Font icons) — push one coords entry per unit so `coords[i]` stays
			// aligned with `text[i]` for every offset a match can land on.
			for (let u = 0; u < ch.length; u++) coords.push({ row: r, col: c });
		}
	}

	return { text, coords, targetOffset };
}

/** Anchor captured at mousedown for a word/line/smart-mode drag — the span of the
 *  original double/triple/quad-click that must stay included no matter which way
 *  the drag goes. */
export interface DragAnchor {
	wordAnchor: { row: number; left: number; right: number } | null;
	lineAnchorRow: number | null;
	/** Full range of a smart match (a path/URL, single- or multi-row) — "word"
	 *  mode's anchor union re-derives its live edge from the *plain* word
	 *  resolver, which is narrower than a smart match at every point except its
	 *  exact extent (punctuation like "/" splits it), so reusing "word" mode for
	 *  a smart match would collapse it down to the sub-word under the cursor on
	 *  the very first mousemove. "smart" mode gets its own row+col anchor instead. */
	smartAnchor: { start: SelectionPoint; end: SelectionPoint } | null;
}

/** Live drag position, re-derived each frame by the caller (grid position, the word
 *  bounds under it if any, and the last selectable column for line mode). */
export interface DragPosition {
	row: number;
	col: number;
	bounds: { left: number; right: number } | null;
	maxCol: number;
}

/** Row-major point comparison: negative if `a` sits before `b`, positive if after, 0 if equal. */
function comparePoints(a: SelectionPoint, b: SelectionPoint): number {
	return a.row !== b.row ? a.row - b.row : a.col - b.col;
}

/**
 * Re-derives the selection start/end for a drag frame, given the mode set at mousedown
 * and its anchor. Word/line/smart mode union the live drag position with whichever edge
 * of the anchor sits away from the drag direction, so the original double/triple/quad-
 * clicked word/line/smart-match stays fully included regardless of drag direction —
 * matching double-click-drag / triple-click-drag in every mainstream terminal, and
 * critically, staying included even when the "drag" is really just mouse jitter during
 * the double-click itself — a smart-selected path/URL (e.g. "/usr/local/bin/foo") used to
 * collapse back to just the sub-word under the cursor (e.g. "local") the instant any
 * mousemove fired before mouseup, because it reused "word" mode's anchor union, which
 * re-derives its live edge from the *plain* word resolver — narrower than the match at
 * every point except its exact extent, since punctuation like "/" splits it. Falls back
 * to plain cell-wise extension for "char" mode, or when the relevant anchor is missing
 * (e.g. a double-click that landed on whitespace/punctuation never sets `wordAnchor`) —
 * in which case `start` is left as whatever was set at mousedown and only `end` moves,
 * exactly like a plain drag.
 */
export function extendSelectionDrag(
	mode: SelectionMode,
	anchor: DragAnchor,
	drag: DragPosition,
	currentStart: SelectionPoint,
): { start: SelectionPoint; end: SelectionPoint } {
	const { row: absRow, col } = drag;
	// Shared by "word" and "smart" mode: the live drag position's word boundary,
	// falling back to the raw column when the drag landed on whitespace/punctuation.
	const dragLeft = drag.bounds?.left ?? col;
	const dragRight = drag.bounds?.right ?? col;
	if (mode === "word" && anchor.wordAnchor) {
		const { wordAnchor } = anchor;
		const draggingForward = absRow > wordAnchor.row || (absRow === wordAnchor.row && dragLeft >= wordAnchor.left);
		if (draggingForward) {
			return { start: { row: wordAnchor.row, col: wordAnchor.left }, end: { row: absRow, col: dragRight } };
		}
		return { start: { row: absRow, col: dragLeft }, end: { row: wordAnchor.row, col: wordAnchor.right } };
	}
	if (mode === "line" && anchor.lineAnchorRow !== null) {
		const lineAnchorRow = anchor.lineAnchorRow;
		if (absRow >= lineAnchorRow) {
			return { start: { row: lineAnchorRow, col: 0 }, end: { row: absRow, col: drag.maxCol } };
		}
		return { start: { row: absRow, col: 0 }, end: { row: lineAnchorRow, col: drag.maxCol } };
	}
	if (mode === "smart" && anchor.smartAnchor) {
		const { start: anchorStart, end: anchorEnd } = anchor.smartAnchor;
		const dragPoint: SelectionPoint = { row: absRow, col };
		// Drag position still inside the matched span (includes jitter with zero
		// real displacement): keep the full match, don't re-derive anything from
		// `drag.bounds` — this is the fix for the collapse-to-sub-word bug.
		if (comparePoints(dragPoint, anchorStart) >= 0 && comparePoints(dragPoint, anchorEnd) <= 0) {
			return { start: anchorStart, end: anchorEnd };
		}
		// Genuinely dragging past an edge: extend by whole word at the drag
		// position, same as "word" mode, so a plain word's default catch-all
		// smart match (see smartSelectionDefaults.ts's low-precision `\S+` rule)
		// keeps behaving like an ordinary double-click-drag.
		if (comparePoints(dragPoint, anchorStart) < 0) {
			return { start: { row: absRow, col: dragLeft }, end: anchorEnd };
		}
		return { start: anchorStart, end: { row: absRow, col: dragRight } };
	}
	return { start: currentStart, end: { row: absRow, col } };
}

export interface SearchMatch {
	row: number;
	col_start: number;
	col_end: number;
}

export interface SearchViewport {
	historySize: number;
	displayOffset: number;
	screenRows: number;
}

export interface CanvasSelectionController {
	selecting: boolean;
	start: SelectionPoint | null;
	end: SelectionPoint | null;
	cachedText: string;
	/** Viewport-local text at copy time; the clipboard text differs (soft wraps are unwrapped), so only this one is comparable with later local reads. */
	localSnapshot: string;
	invalidateSnapshot: () => void;
	/** Granularity a drag extends by. Set at mousedown (char/word/line for a
	 *  single/double/triple click); consulted only by the drag-extend path. */
	mode: SelectionMode;
	clear: () => void;
	hasRange: () => boolean;
	spansOffscreen: (toViewportRow: (absoluteRow: number) => number | null) => boolean;
	getLocalText: (
		getRow: (absoluteRow: number) => DecodedRow | null,
		isHidden?: (absoluteRow: number) => boolean,
	) => string;
}

export interface CanvasSearchController {
	readonly matches: SearchMatch[];
	readonly activeIndex: number;
	/** `preserveActiveByValue` (default `true`) controls whether a previously-active match
	 *  surviving in `matches` (by row/col_start/col_end) keeps the cursor, instead of always
	 *  recomputing from viewport proximity. Callers must pass `false` for a genuinely NEW
	 *  query — otherwise a coincidental value match between an old and new, unrelated search
	 *  can inherit "active" purely by chance (issue #9 follow-up). `true` is for the same
	 *  logical search re-run for a different reason: a block-scope toggle or a content-driven
	 *  refresh, where staying on the same hit is the whole point (issue #8). */
	replace: (matches: SearchMatch[], viewport?: SearchViewport, preserveActiveByValue?: boolean) => SearchMatch | null;
	clear: () => void;
	dropRows: (rows: Set<number>) => boolean;
	next: () => SearchMatch | null;
	previous: () => SearchMatch | null;
}

/** Completed selections may be checked against replacement content; live drags may not. */
export function shouldValidateSelectionSnapshot(
	selection: CanvasSelectionController,
	fullReplace: boolean,
	toViewportRow: (absoluteRow: number) => number | null,
): boolean {
	return Boolean(
		selection.start &&
			selection.localSnapshot &&
			!selection.selecting &&
			fullReplace &&
			!selection.spansOffscreen(toViewportRow),
	);
}

export function createCanvasSelectionController(): CanvasSelectionController {
	let selecting = false;
	let start: SelectionPoint | null = null;
	let end: SelectionPoint | null = null;
	let cachedText = "";
	let localSnapshot = "";
	let mode: SelectionMode = "char";

	return {
		get selecting() {
			return selecting;
		},
		set selecting(value) {
			selecting = value;
		},
		get start() {
			return start;
		},
		set start(value) {
			start = value;
		},
		get end() {
			return end;
		},
		set end(value) {
			end = value;
		},
		get cachedText() {
			return cachedText;
		},
		set cachedText(value) {
			cachedText = value;
		},
		get localSnapshot() {
			return localSnapshot;
		},
		set localSnapshot(value) {
			localSnapshot = value;
		},
		invalidateSnapshot() {
			cachedText = "";
			localSnapshot = "";
		},
		get mode() {
			return mode;
		},
		set mode(value) {
			mode = value;
		},
		clear() {
			selecting = false;
			start = null;
			end = null;
			cachedText = "";
			localSnapshot = "";
			mode = "char";
		},
		hasRange() {
			return Boolean(start && end && (start.row !== end.row || start.col !== end.col));
		},
		spansOffscreen(toViewportRow) {
			if (!start || !end) return false;
			const firstRow = Math.min(start.row, end.row);
			const lastRow = Math.max(start.row, end.row);
			for (let row = firstRow; row <= lastRow; row++) {
				if (toViewportRow(row) === null) return true;
			}
			return false;
		},
		getLocalText(getRow, isHidden) {
			if (!start || !end) return "";
			const firstRow = Math.min(start.row, end.row);
			const lastRow = Math.max(start.row, end.row);
			const forward = start.row <= end.row;
			const lines: string[] = [];

			for (let rowIndex = firstRow; rowIndex <= lastRow; rowIndex++) {
				if (isHidden?.(rowIndex)) continue;
				const row = getRow(rowIndex);
				if (!row) {
					lines.push("");
					continue;
				}

				let startCol = 0;
				let endCol = row.count - 1;
				if (firstRow === lastRow) {
					startCol = Math.min(start.col, end.col);
					endCol = Math.max(start.col, end.col);
				} else if (rowIndex === firstRow) {
					startCol = forward ? start.col : end.col;
				} else if (rowIndex === lastRow) {
					endCol = forward ? end.col : start.col;
				}

				let text = "";
				for (let col = startCol; col <= endCol; col++) {
					text += cellText(row, col) || " ";
				}
				lines.push(text.replace(/\s+$/, ""));
			}

			while (lines.length > 0 && lines.at(-1)! === "") lines.pop();
			return lines.join("\n");
		},
	};
}

export function createCanvasSearchController(): CanvasSearchController {
	let matches: SearchMatch[] = [];
	let activeIndex = -1;
	// The user's match when a redraw of its row dropped it: until the re-search lands,
	// `activeIndex` is only a stand-in and must not be what `replace` preserves.
	let droppedActive: SearchMatch | null = null;

	const active = () => (activeIndex >= 0 ? (matches[activeIndex] ?? null) : null);

	return {
		get matches() {
			return matches;
		},
		get activeIndex() {
			return activeIndex;
		},
		replace(nextMatches, viewport, preserveActiveByValue = true) {
			// Preserve the active match ACROSS a re-search (e.g. toggling "Search in
			// Block") when it's still present in the new list, so unchecking a search
			// scope doesn't silently jump the user's selection to a different hit.
			// Unlike `dropRows` below, `nextMatches` is a brand-new array from a fresh
			// `terminal_search` IPC round-trip — never the same array filtered in
			// place — so identity can't be used; match by value instead. Gated by
			// `preserveActiveByValue` so a genuinely new/different query doesn't
			// coincidentally inherit "active" from an unrelated old match that
			// happens to land at the same row/col.
			const previouslyActive = droppedActive ?? active();
			droppedActive = null;
			matches = nextMatches;
			const survivingIndex =
				preserveActiveByValue && previouslyActive
					? matches.findIndex(
							(m) =>
								m.row === previouslyActive.row &&
								m.col_start === previouslyActive.col_start &&
								m.col_end === previouslyActive.col_end,
						)
					: -1;
			activeIndex =
				survivingIndex >= 0 ? survivingIndex : matches.length > 0 ? nearestVisibleMatch(matches, viewport) : -1;
			return active();
		},
		clear() {
			matches = [];
			activeIndex = -1;
			droppedActive = null;
		},
		dropRows(rows) {
			if (matches.length === 0 || rows.size === 0) return false;
			const previouslyActive = active();
			const kept = matches.filter((match) => !rows.has(match.row));
			if (kept.length === matches.length) return false;
			matches = kept;
			// Keep the cursor on the same match when it survived, so a re-render
			// mid-search doesn't teleport the user to a different hit.
			const survivingIndex = previouslyActive ? kept.indexOf(previouslyActive) : -1;
			if (survivingIndex < 0) droppedActive ??= previouslyActive;
			activeIndex = survivingIndex >= 0 ? survivingIndex : kept.length > 0 ? 0 : -1;
			return true;
		},
		next() {
			if (matches.length === 0) return null;
			droppedActive = null;
			activeIndex = (activeIndex + 1) % matches.length;
			return active();
		},
		previous() {
			if (matches.length === 0) return null;
			droppedActive = null;
			activeIndex = (activeIndex - 1 + matches.length) % matches.length;
			return active();
		},
	};
}

function nearestVisibleMatch(matches: SearchMatch[], viewport?: SearchViewport): number {
	if (!viewport) return 0;
	const viewportTop = viewport.historySize - viewport.displayOffset;
	const viewportBottom = viewportTop + viewport.screenRows;
	for (let index = matches.length - 1; index >= 0; index--) {
		const row = matches[index].row;
		if (row >= viewportTop && row < viewportBottom) return index;
	}
	return 0;
}
