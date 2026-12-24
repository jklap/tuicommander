import { describe, expect, it, vi } from "vitest";
import { DEFAULT_WORD_SEPARATORS } from "../../../stores/settings";
import {
	buildSmartSelectionWindow,
	commitSelectionCopy,
	createCanvasSearchController,
	createCanvasSelectionController,
	createWordBoundaryResolver,
	extendSelectionDrag,
	isSelectionRowsExpiredError,
	selectionRowToGridRow,
	selectionRowToViewport,
	shouldValidateSelectionSnapshot,
	viewportRowToSelectionRow,
	wordBoundsAt,
} from "../canvasTerminalSelection";
import { readProjectedSelectionText } from "../canvasTerminalText";
import type { DecodedRow } from "../canvasTerminalUtils";

function row(text: string): DecodedRow {
	const codepoints = new Uint32Array([...text].map((character) => character.codePointAt(0) ?? 0));
	return {
		index: 0,
		count: codepoints.length,
		wrapped: false,
		codepoints,
		fg: new Uint32Array(codepoints.length),
		bg: new Uint32Array(codepoints.length),
		attrs: new Uint8Array(codepoints.length),
	};
}

describe("canvas terminal selection controller", () => {
	// catches: backend reads trim trailing newlines per retained run, deleting the
	// one visible separator before a removed suggestion paragraph when runs join.
	it("preserves the visible paragraph separator when backend retained reads trim trailing newlines", async () => {
		const texts = ["answer", "", "suggest: [ A | B | C ]", "", "footer"];
		const rows = new Map(texts.map((text, index) => [index, row(text.padEnd(24, " "))]));
		const text = await readProjectedSelectionText({ row: 0, col: 0 }, { row: 4, col: 5 }, rows, async (start, end) =>
			texts
				.slice(start.row, end.row + 1)
				.join("\n")
				.replace(/\n+$/, ""),
		);
		expect(text).toBe("answer\n\nfooter");
	});

	it("keeps a selected row stable while parked history grows", () => {
		const before = { historyBase: 40, historySize: 100, displayOffset: 50, screenRows: 24 };
		const selectedRow = viewportRowToSelectionRow(before, 7);
		expect(selectedRow).toBe(97);

		const afterOutput = { historyBase: 40, historySize: 101, displayOffset: 51, screenRows: 24 };
		expect(selectionRowToViewport(afterOutput, selectedRow)).toBe(7);
	});

	it("does not alias an evicted selection onto the replacement grid row", () => {
		const selectedRow = viewportRowToSelectionRow(
			{ historyBase: 40, historySize: 100, displayOffset: 100, screenRows: 24 },
			0,
		);
		expect(selectedRow).toBe(40);

		const afterEviction = { historyBase: 41, historySize: 100, displayOffset: 100, screenRows: 24 };
		expect(selectionRowToViewport(afterEviction, selectedRow)).toBeNull();
		expect(selectionRowToGridRow(afterEviction, selectedRow)).toBeNull();
	});

	it("keeps a retained selected row fixed when eviction and parked offset advance together", () => {
		const before = { historyBase: 40, historySize: 100, displayOffset: 50, screenRows: 24 };
		const selectedRow = viewportRowToSelectionRow(before, 7);
		const afterEviction = { historyBase: 41, historySize: 100, displayOffset: 51, screenRows: 24 };

		expect(selectionRowToViewport(afterEviction, selectedRow)).toBe(7);
		expect(selectionRowToGridRow(afterEviction, selectedRow)).toBe(56);
	});

	it("converts a retained stable selection row back to the backend grid coordinate", () => {
		const viewport = { historyBase: 40, historySize: 100, displayOffset: 50, screenRows: 24 };
		expect(selectionRowToGridRow(viewport, 97)).toBe(57);
	});

	it("recognizes the backend rejection for selection rows evicted before the read lock", () => {
		expect(isSelectionRowsExpiredError(new Error("selection rows are no longer retained"))).toBe(true);
		expect(isSelectionRowsExpiredError(new Error("clipboard unavailable"))).toBe(false);
	});

	it("does not write the clipboard when eviction wins the backend selection-read race", async () => {
		const write = vi.fn(async () => {});
		await expect(
			commitSelectionCopy(async () => {
				throw new Error("selection rows are no longer retained");
			}, write),
		).resolves.toEqual({ kind: "expired" });
		expect(write).not.toHaveBeenCalled();
	});

	it("invalidates copied text when a new selection gesture starts", () => {
		const selection = createCanvasSelectionController();
		selection.start = { row: 7, col: 1 };
		selection.end = { row: 7, col: 4 };
		selection.cachedText = "previous range";

		selection.invalidateSnapshot();

		expect(selection.cachedText).toBe("");
		expect(selection.start).toEqual({ row: 7, col: 1 });
		expect(selection.end).toEqual({ row: 7, col: 4 });
	});

	it("validates replacement text only after the selection gesture is complete", () => {
		const selection = createCanvasSelectionController();
		selection.start = { row: 7, col: 1 };
		selection.end = { row: 7, col: 4 };
		selection.localSnapshot = "selected";
		selection.selecting = true;

		expect(shouldValidateSelectionSnapshot(selection, true, () => 0)).toBe(false);
		selection.selecting = false;
		expect(shouldValidateSelectionSnapshot(selection, true, () => 0)).toBe(true);
		expect(shouldValidateSelectionSnapshot(selection, false, () => 0)).toBe(false);
	});

	// Bug: the copy stored the Rust text (soft wraps unwrapped, so it differs from the
	// row-joined local text) and the next full-replace frame compared against it, clearing
	// the highlight right after copy-on-select.
	it("keeps the highlight when the clipboard text differs from the local row text", () => {
		const selection = createCanvasSelectionController();
		selection.start = { row: 7, col: 0 };
		selection.end = { row: 8, col: 3 };
		selection.localSnapshot = "line one\nwrap";
		selection.cachedText = "line onewrap";

		expect(shouldValidateSelectionSnapshot(selection, true, () => 0)).toBe(true);
		expect(selection.cachedText).not.toBe(selection.localSnapshot);
		selection.invalidateSnapshot();
		expect(selection.localSnapshot).toBe("");
	});

	it("extracts forward and reverse multi-row selections and trims trailing space", () => {
		const rows = new Map([
			[3, row("alpha  ")],
			[4, row("bravo  ")],
			[5, row("charlie")],
		]);
		const selection = createCanvasSelectionController();
		selection.start = { row: 3, col: 2 };
		selection.end = { row: 5, col: 3 };
		expect(selection.getLocalText((index) => rows.get(index) ?? null)).toBe("pha\nbravo\nchar");

		selection.start = { row: 5, col: 3 };
		selection.end = { row: 3, col: 2 };
		expect(selection.getLocalText((index) => rows.get(index) ?? null)).toBe("pha\nbravo\nchar");
	});

	it("copies every codepoint attached to a selected cell", () => {
		const selected = row("cafe");
		selected.cellExtras = new Map([[3, "\u0301\uFE0F"]]);
		const selection = createCanvasSelectionController();
		selection.start = { row: 0, col: 0 };
		selection.end = { row: 0, col: 3 };
		expect(selection.getLocalText(() => selected)).toBe("cafe\u0301\uFE0F");
	});

	it("tracks ranges, offscreen rows, cached text, and complete reset", () => {
		const selection = createCanvasSelectionController();
		selection.selecting = true;
		selection.start = { row: 7, col: 1 };
		selection.end = { row: 8, col: 1 };
		selection.cachedText = "selected";
		expect(selection.hasRange()).toBe(true);
		expect(selection.spansOffscreen((absoluteRow) => (absoluteRow === 7 ? 0 : null))).toBe(true);

		selection.clear();
		expect(selection.selecting).toBe(false);
		expect(selection.start).toBeNull();
		expect(selection.end).toBeNull();
		expect(selection.cachedText).toBe("");
	});

	it("hasRange is false with no selection and false for a zero-width caret (same row and column)", () => {
		const selection = createCanvasSelectionController();
		expect(selection.hasRange()).toBe(false);

		selection.start = { row: 2, col: 5 };
		selection.end = { row: 2, col: 5 };
		expect(selection.hasRange()).toBe(false);
	});

	it("spansOffscreen is false with no selection and false when every row in range is visible", () => {
		const selection = createCanvasSelectionController();
		expect(selection.spansOffscreen(() => 0)).toBe(false);

		selection.start = { row: 3, col: 0 };
		selection.end = { row: 4, col: 0 };
		expect(selection.spansOffscreen((absoluteRow) => absoluteRow)).toBe(false);
	});

	it("getLocalText returns an empty string with no selection", () => {
		const selection = createCanvasSelectionController();
		expect(selection.getLocalText(() => null)).toBe("");
	});

	it("getLocalText on a single row slices between the two columns regardless of drag direction", () => {
		const rows = new Map([[9, row("hello world")]]);
		const selection = createCanvasSelectionController();
		selection.start = { row: 9, col: 6 };
		selection.end = { row: 9, col: 10 };
		expect(selection.getLocalText((index) => rows.get(index) ?? null)).toBe("world");

		selection.start = { row: 9, col: 10 };
		selection.end = { row: 9, col: 6 };
		expect(selection.getLocalText((index) => rows.get(index) ?? null)).toBe("world");
	});

	it("getLocalText renders a NUL cell as a space, same convention as buildSmartSelectionWindow", () => {
		const rows = new Map([[0, row("ab\0cd")]]);
		const selection = createCanvasSelectionController();
		selection.start = { row: 0, col: 0 };
		selection.end = { row: 0, col: 4 };
		expect(selection.getLocalText((index) => rows.get(index) ?? null)).toBe("ab cd");
	});

	it("getLocalText inserts a blank line for a row missing mid-range (e.g. scrolled out of the retained buffer)", () => {
		const rows = new Map([
			[0, row("first")],
			[2, row("third")],
		]);
		const selection = createCanvasSelectionController();
		selection.start = { row: 0, col: 0 };
		selection.end = { row: 2, col: 4 };
		expect(selection.getLocalText((index) => rows.get(index) ?? null)).toBe("first\n\nthird");
	});

	it("getLocalText collapses to an empty string when the whole range is blank/whitespace", () => {
		const rows = new Map([
			[0, row("      ")],
			[1, row("      ")],
		]);
		const selection = createCanvasSelectionController();
		selection.start = { row: 0, col: 0 };
		selection.end = { row: 1, col: 5 };
		expect(selection.getLocalText((index) => rows.get(index) ?? null)).toBe("");
	});

	it("defaults mode to char and resets it on clear", () => {
		const selection = createCanvasSelectionController();
		expect(selection.mode).toBe("char");
		selection.mode = "word";
		expect(selection.mode).toBe("word");
		selection.clear();
		expect(selection.mode).toBe("char");
	});
});

describe("wordBoundsAt", () => {
	it("finds the word span around a column landing inside a word", () => {
		expect(wordBoundsAt(row("foo bar baz"), 5)).toEqual({ left: 4, right: 6 });
		expect(wordBoundsAt(row("foo bar baz"), 0)).toEqual({ left: 0, right: 2 });
		expect(wordBoundsAt(row("foo bar baz"), 10)).toEqual({ left: 8, right: 10 });
	});

	it("returns null when the column is whitespace or a separator", () => {
		expect(wordBoundsAt(row("foo bar"), 3)).toBeNull();
		expect(wordBoundsAt(row("a.b.c"), 1)).toBeNull();
	});

	it("returns null out of range and treats NUL cells as non-word", () => {
		expect(wordBoundsAt(row("abc"), -1)).toBeNull();
		expect(wordBoundsAt(row("abc"), 3)).toBeNull();
		const withGap = row("ab\0cd");
		expect(wordBoundsAt(withGap, 2)).toBeNull();
		expect(wordBoundsAt(withGap, 0)).toEqual({ left: 0, right: 1 });
	});

	it("stops at punctuation/quote separators on both sides", () => {
		expect(wordBoundsAt(row(`say "hello" now`), 5)).toEqual({ left: 5, right: 9 });
	});
});

describe("canvas terminal search controller", () => {
	const matches = [
		{ row: 2, col_start: 0, col_end: 2 },
		{ row: 12, col_start: 1, col_end: 3 },
		{ row: 15, col_start: 2, col_end: 4 },
	];

	it("starts at the last visible match and wraps navigation", () => {
		const search = createCanvasSearchController();
		expect(search.replace(matches, { historySize: 20, displayOffset: 10, screenRows: 8 })).toEqual(matches[2]);
		expect(search.activeIndex).toBe(2);
		expect(search.next()).toEqual(matches[0]);
		expect(search.previous()).toEqual(matches[2]);
	});

	it("uses the first match when none is visible and clears atomically", () => {
		const search = createCanvasSearchController();
		expect(search.replace(matches, { historySize: 100, displayOffset: 0, screenRows: 10 })).toEqual(matches[0]);
		search.clear();
		expect(search.matches).toEqual([]);
		expect(search.activeIndex).toBe(-1);
		expect(search.next()).toBeNull();
	});

	// A TUI (ink agents, vim) rewrites its live rows in place. Matches anchored to
	// those absolute rows describe text that no longer exists, and painting them
	// puts a highlight over cells that never matched the query.
	describe("dropRows", () => {
		it("drops matches on rewritten rows and keeps the rest", () => {
			const search = createCanvasSearchController();
			search.replace(matches, { historySize: 20, displayOffset: 10, screenRows: 8 });
			expect(search.dropRows(new Set([12]))).toBe(true);
			expect(search.matches).toEqual([matches[0], matches[2]]);
		});

		it("keeps the cursor on the active match when it survives", () => {
			const search = createCanvasSearchController();
			search.replace(matches, { historySize: 20, displayOffset: 10, screenRows: 8 });
			expect(search.activeIndex).toBe(2); // matches[2]
			search.dropRows(new Set([2]));
			expect(search.activeIndex).toBe(1);
			expect(search.matches[search.activeIndex]).toEqual(matches[2]);
		});

		it("falls back to the first match when the active one is rewritten", () => {
			const search = createCanvasSearchController();
			search.replace(matches, { historySize: 20, displayOffset: 10, screenRows: 8 });
			search.dropRows(new Set([15]));
			expect(search.activeIndex).toBe(0);
			expect(search.matches).toEqual([matches[0], matches[1]]);
		});

		// Catches: a redraw of the row the user navigated to leaves the stand-in match
		// active, and the re-search then preserves that instead of the user's choice.
		it("returns to the user's match when the re-search finds it again", () => {
			const search = createCanvasSearchController();
			search.replace(matches, { historySize: 20, displayOffset: 10, screenRows: 8 });
			search.dropRows(new Set([15]));
			search.dropRows(new Set([2])); // the stand-in is redrawn too
			search.replace([...matches], { historySize: 20, displayOffset: 20, screenRows: 8 });
			expect(search.activeIndex).toBe(2);
		});

		it("keeps an explicit move made while the redrawn match was missing", () => {
			const search = createCanvasSearchController();
			search.replace(matches, { historySize: 20, displayOffset: 10, screenRows: 8 });
			search.dropRows(new Set([15]));
			expect(search.next()).toEqual(matches[1]);
			search.replace([...matches], { historySize: 20, displayOffset: 10, screenRows: 8 });
			expect(search.activeIndex).toBe(1);
		});

		it("resets to no active match when every match is rewritten", () => {
			const search = createCanvasSearchController();
			search.replace(matches, { historySize: 20, displayOffset: 10, screenRows: 8 });
			expect(search.dropRows(new Set([2, 12, 15]))).toBe(true);
			expect(search.matches).toEqual([]);
			expect(search.activeIndex).toBe(-1);
			expect(search.next()).toBeNull();
		});

		it("reports no change when the rewritten rows carry no match", () => {
			const search = createCanvasSearchController();
			search.replace(matches, { historySize: 20, displayOffset: 10, screenRows: 8 });
			expect(search.dropRows(new Set([3, 4, 99]))).toBe(false);
			expect(search.matches).toEqual(matches);
			expect(search.activeIndex).toBe(2);
		});

		it("is a no-op with no matches or no rewritten rows", () => {
			const search = createCanvasSearchController();
			expect(search.dropRows(new Set([1]))).toBe(false);
			search.replace(matches, { historySize: 20, displayOffset: 10, screenRows: 8 });
			expect(search.dropRows(new Set())).toBe(false);
			expect(search.matches).toEqual(matches);
		});
	});
});

// Regression coverage for 26a3d449: double/triple-click-drag used to degrade to plain
// character selection instead of extending by word/line.
describe("extendSelectionDrag", () => {
	const currentStart = { row: 0, col: 0 };

	it("word mode, dragging forward: anchor's left stays the start, drag word's right is the end", () => {
		const result = extendSelectionDrag(
			"word",
			{ wordAnchor: { row: 5, left: 2, right: 6 }, lineAnchorRow: null, smartAnchor: null },
			{ row: 7, col: 10, bounds: { left: 8, right: 12 }, maxCol: 79 },
			currentStart,
		);
		expect(result).toEqual({ start: { row: 5, col: 2 }, end: { row: 7, col: 12 } });
	});

	it("word mode, dragging backward: drag word's left is the start, anchor's right is the end", () => {
		const result = extendSelectionDrag(
			"word",
			{ wordAnchor: { row: 5, left: 2, right: 6 }, lineAnchorRow: null, smartAnchor: null },
			{ row: 3, col: 1, bounds: { left: 0, right: 1 }, maxCol: 79 },
			currentStart,
		);
		expect(result).toEqual({ start: { row: 3, col: 0 }, end: { row: 5, col: 6 } });
	});

	it("word mode, same row with dragLeft === anchor.left, is treated as forward", () => {
		const result = extendSelectionDrag(
			"word",
			{ wordAnchor: { row: 5, left: 2, right: 6 }, lineAnchorRow: null, smartAnchor: null },
			{ row: 5, col: 2, bounds: { left: 2, right: 6 }, maxCol: 79 },
			currentStart,
		);
		expect(result).toEqual({ start: { row: 5, col: 2 }, end: { row: 5, col: 6 } });
	});

	it("word mode over whitespace mid-drag falls back to the raw column without losing the anchor", () => {
		const result = extendSelectionDrag(
			"word",
			{ wordAnchor: { row: 5, left: 2, right: 6 }, lineAnchorRow: null, smartAnchor: null },
			{ row: 7, col: 20, bounds: null, maxCol: 79 },
			currentStart,
		);
		expect(result).toEqual({ start: { row: 5, col: 2 }, end: { row: 7, col: 20 } });
	});

	it("line mode dragging forward selects full rows from the anchor through the drag row", () => {
		const result = extendSelectionDrag(
			"line",
			{ wordAnchor: null, lineAnchorRow: 4, smartAnchor: null },
			{ row: 8, col: 30, bounds: null, maxCol: 79 },
			currentStart,
		);
		expect(result).toEqual({ start: { row: 4, col: 0 }, end: { row: 8, col: 79 } });
	});

	it("line mode dragging backward selects full rows from the drag row through the anchor", () => {
		const result = extendSelectionDrag(
			"line",
			{ wordAnchor: null, lineAnchorRow: 8, smartAnchor: null },
			{ row: 4, col: 30, bounds: null, maxCol: 79 },
			currentStart,
		);
		expect(result).toEqual({ start: { row: 4, col: 0 }, end: { row: 8, col: 79 } });
	});

	it("char mode extends by plain cell, leaving start untouched", () => {
		const result = extendSelectionDrag(
			"char",
			{ wordAnchor: null, lineAnchorRow: null, smartAnchor: null },
			{ row: 2, col: 9, bounds: null, maxCol: 79 },
			{ row: 1, col: 3 },
		);
		expect(result).toEqual({ start: { row: 1, col: 3 }, end: { row: 2, col: 9 } });
	});

	it("word mode with a null wordAnchor (double-click landed on punctuation) falls back to plain cell-wise extension", () => {
		const result = extendSelectionDrag(
			"word",
			{ wordAnchor: null, lineAnchorRow: null, smartAnchor: null },
			{ row: 2, col: 9, bounds: null, maxCol: 79 },
			{ row: 1, col: 3 },
		);
		expect(result).toEqual({ start: { row: 1, col: 3 }, end: { row: 2, col: 9 } });
	});

	it("line mode with a null lineAnchorRow falls back to plain cell-wise extension", () => {
		const result = extendSelectionDrag(
			"line",
			{ wordAnchor: null, lineAnchorRow: null, smartAnchor: null },
			{ row: 2, col: 9, bounds: null, maxCol: 79 },
			{ row: 1, col: 3 },
		);
		expect(result).toEqual({ start: { row: 1, col: 3 }, end: { row: 2, col: 9 } });
	});

	// Regression coverage for the double-click-jitter bug: a multi-row smart match (a
	// long path/URL wrapped across rows) used to collapse back to a single word the
	// instant any mousemove fired before mouseup, because "char" mode carried no anchor.
	it("smart mode, drag position still inside the matched span, keeps the full match intact", () => {
		const result = extendSelectionDrag(
			"smart",
			{ wordAnchor: null, lineAnchorRow: null, smartAnchor: { start: { row: 5, col: 2 }, end: { row: 6, col: 10 } } },
			{ row: 5, col: 4, bounds: null, maxCol: 79 },
			currentStart,
		);
		expect(result).toEqual({ start: { row: 5, col: 2 }, end: { row: 6, col: 10 } });
	});

	it("smart mode, drag position exactly on the match's start (inclusive boundary), keeps the full match intact", () => {
		const result = extendSelectionDrag(
			"smart",
			{ wordAnchor: null, lineAnchorRow: null, smartAnchor: { start: { row: 5, col: 2 }, end: { row: 6, col: 10 } } },
			{ row: 5, col: 2, bounds: null, maxCol: 79 },
			currentStart,
		);
		expect(result).toEqual({ start: { row: 5, col: 2 }, end: { row: 6, col: 10 } });
	});

	it("smart mode, drag position exactly on the match's end (inclusive boundary), keeps the full match intact", () => {
		const result = extendSelectionDrag(
			"smart",
			{ wordAnchor: null, lineAnchorRow: null, smartAnchor: { start: { row: 5, col: 2 }, end: { row: 6, col: 10 } } },
			{ row: 6, col: 10, bounds: null, maxCol: 79 },
			currentStart,
		);
		expect(result).toEqual({ start: { row: 5, col: 2 }, end: { row: 6, col: 10 } });
	});

	it("smart mode, dragging one column past the match's end (first cell outside the boundary), extends outward", () => {
		const result = extendSelectionDrag(
			"smart",
			{ wordAnchor: null, lineAnchorRow: null, smartAnchor: { start: { row: 5, col: 2 }, end: { row: 6, col: 10 } } },
			{ row: 6, col: 11, bounds: null, maxCol: 79 },
			currentStart,
		);
		expect(result).toEqual({ start: { row: 5, col: 2 }, end: { row: 6, col: 11 } });
	});

	it("smart mode, dragging past the match's end, extends end to the drag position", () => {
		const result = extendSelectionDrag(
			"smart",
			{ wordAnchor: null, lineAnchorRow: null, smartAnchor: { start: { row: 5, col: 2 }, end: { row: 6, col: 10 } } },
			{ row: 7, col: 3, bounds: null, maxCol: 79 },
			currentStart,
		);
		expect(result).toEqual({ start: { row: 5, col: 2 }, end: { row: 7, col: 3 } });
	});

	it("smart mode, dragging before the match's start, extends start to the drag position", () => {
		const result = extendSelectionDrag(
			"smart",
			{ wordAnchor: null, lineAnchorRow: null, smartAnchor: { start: { row: 5, col: 2 }, end: { row: 6, col: 10 } } },
			{ row: 4, col: 8, bounds: null, maxCol: 79 },
			currentStart,
		);
		expect(result).toEqual({ start: { row: 4, col: 8 }, end: { row: 6, col: 10 } });
	});

	it("smart mode, dragging past the match's end onto a later word, extends by that whole word (not just to the raw drag point)", () => {
		// Matches "word"-mode's drag UX: a plain double-clicked word's smart match
		// (the default catch-all `\S+` rule) dragged forward onto a later word
		// must still pull in that whole word, not stop mid-word at the cursor.
		const result = extendSelectionDrag(
			"smart",
			{ wordAnchor: null, lineAnchorRow: null, smartAnchor: { start: { row: 0, col: 4 }, end: { row: 0, col: 6 } } },
			{ row: 0, col: 13, bounds: { left: 12, right: 14 }, maxCol: 79 },
			currentStart,
		);
		expect(result).toEqual({ start: { row: 0, col: 4 }, end: { row: 0, col: 14 } });
	});

	it("smart mode with a null smartAnchor falls back to plain cell-wise extension", () => {
		const result = extendSelectionDrag(
			"smart",
			{ wordAnchor: null, lineAnchorRow: null, smartAnchor: null },
			{ row: 2, col: 9, bounds: null, maxCol: 79 },
			{ row: 1, col: 3 },
		);
		expect(result).toEqual({ start: { row: 1, col: 3 }, end: { row: 2, col: 9 } });
	});
});

describe("buildSmartSelectionWindow", () => {
	function rowsMap(rows: Record<number, DecodedRow>): (absRow: number) => DecodedRow | null {
		return (absRow) => rows[absRow] ?? null;
	}

	it("joins rows with a newline and maps each character back to its grid coordinate", () => {
		const rows = { 9: row("foo"), 10: row("bar"), 11: row("baz") };
		const win = buildSmartSelectionWindow(10, 1, 2, rowsMap(rows));
		expect(win.text).toBe("foo\nbar\nbaz");
		expect(win.coords[0]).toEqual({ row: 9, col: 0 });
		// The middle row's "b" (index 4 in "foo\nbar\nbaz") maps back to row 10, col 0.
		expect(win.coords[win.text.indexOf("bar")]).toEqual({ row: 10, col: 0 });
	});

	it("computes targetOffset at the click's position within the joined text", () => {
		const rows = { 9: row("foo"), 10: row("bar"), 11: row("baz") };
		const win = buildSmartSelectionWindow(10, 1, 2, rowsMap(rows));
		// offset of "bar"'s col 1 ('a') within "foo\nbar\nbaz"
		expect(win.targetOffset).toBe("foo\n".length + 1);
		expect(win.text[win.targetOffset]).toBe("a");
	});

	it("skips missing rows near the edge of scrollback without inserting a blank line", () => {
		const rows = { 0: row("first"), 1: row("second") };
		const win = buildSmartSelectionWindow(0, 0, 2, rowsMap(rows));
		expect(win.text).toBe("first\nsecond");
	});

	it("joins a wrapped row's continuation with no separator", () => {
		const wrappedRow = row("abc");
		wrappedRow.wrapped = true;
		const rows = { 5: wrappedRow, 6: row("def") };
		const win = buildSmartSelectionWindow(5, 1, 1, rowsMap(rows));
		expect(win.text).toBe("abcdef");
		// "def"'s 'd' maps to row 6 col 0, not shifted by a phantom newline.
		expect(win.coords[3]).toEqual({ row: 6, col: 0 });
	});

	it("returns targetOffset -1 when the clicked row itself is missing (defensive; shouldn't happen in practice)", () => {
		const rows = { 10: row("bar") };
		const win = buildSmartSelectionWindow(99, 0, 2, rowsMap(rows));
		expect(win.targetOffset).toBe(-1);
	});

	it("renders NUL cells as spaces, matching getLocalText's convention", () => {
		const withGap = row("ab\0cd");
		const rows = { 0: withGap };
		const win = buildSmartSelectionWindow(0, 0, 0, rowsMap(rows));
		expect(win.text).toBe("ab cd");
	});

	it("keeps coords aligned with text when an astral codepoint (e.g. a Nerd Font icon) precedes the click, one grid cell per codepoint", () => {
		// A single astral codepoint (U+1F4C1 FOLDER) occupies exactly one grid
		// column but encodes as a UTF-16 surrogate pair (2 code units) once
		// rendered to text — regression test for the coords/text desync this caused.
		const iconLine = row("\u{1F4C1} file.md");
		expect(iconLine.count).toBe(9); // one cell for the icon + " file.md" (8 chars)
		const rows = { 0: iconLine };
		// Click lands on the 'f' of "file.md", at column 2.
		const win = buildSmartSelectionWindow(0, 2, 0, rowsMap(rows));
		expect(win.text).toBe("\u{1F4C1} file.md");
		expect(win.coords).toHaveLength(win.text.length);
		expect(win.coords[win.targetOffset]).toEqual({ row: 0, col: 2 });
		expect(win.text[win.targetOffset]).toBe("f");
	});
});

describe("createWordBoundaryResolver", () => {
	describe("characters mode", () => {
		it("with the default separator string, matches wordBoundsAt exactly across the shared test table", () => {
			const resolver = createWordBoundaryResolver({
				mode: "characters",
				separators: DEFAULT_WORD_SEPARATORS,
				regexAlternates: "",
			});
			const cases: [DecodedRow, number][] = [
				[row("foo bar baz"), 5],
				[row("foo bar baz"), 0],
				[row("foo bar baz"), 10],
				[row("foo bar"), 3],
				[row("a.b.c"), 1],
				[row("abc"), -1],
				[row("abc"), 3],
				[row(`say "hello" now`), 5],
			];
			for (const [r, col] of cases) {
				expect(resolver(r, col)).toEqual(wordBoundsAt(r, col));
			}
		});

		it("with an empty separator string, falls back to wordBoundsAt's identity (not just equivalent behavior)", () => {
			const resolver = createWordBoundaryResolver({ mode: "characters", separators: "", regexAlternates: "" });
			expect(resolver).toBe(wordBoundsAt);
		});

		it("a custom separator string changes what breaks a word — e.g. treating '-' as a separator", () => {
			const resolver = createWordBoundaryResolver({
				mode: "characters",
				separators: `${DEFAULT_WORD_SEPARATORS}-`,
				regexAlternates: "",
			});
			expect(resolver(row("foo-bar"), 1)).toEqual({ left: 0, right: 2 });
		});

		it("a custom separator string can also REMOVE a default separator — e.g. letting '.' join a word", () => {
			const resolver = createWordBoundaryResolver({
				mode: "characters",
				separators: DEFAULT_WORD_SEPARATORS.replace(".", ""),
				regexAlternates: "",
			});
			expect(resolver(row("app.config.ts"), 1)).toEqual({ left: 0, right: 12 });
		});

		it("still treats whitespace and control characters as separators regardless of the custom string", () => {
			const resolver = createWordBoundaryResolver({ mode: "characters", separators: "", regexAlternates: "" });
			expect(resolver(row("foo bar"), 3)).toBeNull();
		});
	});

	describe("regex mode", () => {
		it("the motivating case: adding 'https://' as an alternate makes a double-click on the host include the scheme", () => {
			// Word-boundary regex mode does fine per-character joining (like
			// iTerm2's own "-|+|_|~" defaults) — extending a click's run onto an
			// adjacent literal match. Selecting an entire URL regardless of the
			// "."/"/" separators inside it is the smart-selection RULE engine's
			// job (see smartSelection.test.ts's identically-named case, which
			// uses a full `https://[^\s]+` pattern as a RULE, not a word alternate).
			const text = "cloning https://github now";
			const clickCol = text.indexOf("github") + 2;

			const withoutAlternate = createWordBoundaryResolver({ mode: "regex", separators: "", regexAlternates: "" });
			expect(withoutAlternate(row(text), clickCol)).toEqual({
				left: text.indexOf("github"),
				right: text.indexOf("github") + "github".length - 1,
			});

			const withAlternate = createWordBoundaryResolver({
				mode: "regex",
				separators: "",
				regexAlternates: "https://",
			});
			expect(withAlternate(row(text), clickCol)).toEqual({
				left: text.indexOf("https://"),
				right: text.indexOf("github") + "github".length - 1,
			});
		});

		it("with no alternates configured, falls back to a plain alnum/underscore word class", () => {
			const resolver = createWordBoundaryResolver({ mode: "regex", separators: "", regexAlternates: "" });
			expect(resolver(row("foo.bar_baz"), 1)).toEqual({ left: 0, right: 2 });
			expect(resolver(row("foo.bar_baz"), 5)).toEqual({ left: 4, right: 10 });
		});

		it("returns null when the click lands on a character outside any word/atom class", () => {
			const resolver = createWordBoundaryResolver({ mode: "regex", separators: "", regexAlternates: "" });
			expect(resolver(row("foo.bar"), 3)).toBeNull();
		});

		it("skips an invalid alternate instead of throwing", () => {
			const resolver = createWordBoundaryResolver({
				mode: "regex",
				separators: "",
				regexAlternates: "(unterminated|foo",
			});
			expect(() => resolver(row("foobar"), 0)).not.toThrow();
			expect(resolver(row("foobar"), 0)).toEqual({ left: 0, right: 5 });
		});

		it("multiple alternates all contribute to the word class", () => {
			const resolver = createWordBoundaryResolver({
				mode: "regex",
				separators: "",
				regexAlternates: "https://|-",
			});
			const text = "https://my-site.example.com";
			// Click inside "my" — the "https://" alternate joins the scheme onto
			// the host, and the "-" alternate joins "my" through to "site"; the
			// run still stops at "." (not covered by any alternate or the base
			// alnum/underscore word class).
			expect(resolver(row(text), text.indexOf("my") + 1)).toEqual({
				left: 0,
				right: text.indexOf(".") - 1,
			});
		});

		it("treats a NUL cell as not-word, matching the NUL-as-space convention used elsewhere", () => {
			const resolver = createWordBoundaryResolver({ mode: "regex", separators: "", regexAlternates: "" });
			expect(resolver(row("ab\0cd"), 2)).toBeNull();
		});

		// Regression coverage for the astral-codepoint/UTF-16-surrogate-pair bug fixed
		// alongside the double-click desync in `buildSmartSelectionWindow`: an alternate
		// match is anchored via `regex.lastIndex` set to a column-to-text-OFFSET (not the
		// column itself), and a naive implementation that reused the column index as the
		// text index would silently desync — and therefore stop matching alternates
		// correctly — as soon as any earlier cell in the row was an astral codepoint (an
		// emoji, or many Nerd Font icons used by icon-enabled `ls`/prompts), since
		// `String.fromCodePoint` emits a 2-unit UTF-16 surrogate pair for those but the
		// grid still counts them as one column.
		it("keeps the column-to-text-offset mapping correct when an astral codepoint (e.g. an emoji) precedes the match", () => {
			const resolver = createWordBoundaryResolver({ mode: "regex", separators: "", regexAlternates: "https://" });
			const text = "\u{1F4C1} https://example";
			const cells = Array.from(text); // one entry per grid cell, same indexing as `row()`
			const httpsCol = cells.indexOf("h");
			const clickCol = httpsCol + "https://".length + 2; // inside "example"
			expect(resolver(row(text), clickCol)).toEqual({ left: httpsCol, right: cells.length - 1 });
		});

		it("marks columns through the end of the row when a match runs off the end of the text, with an astral codepoint earlier in the row", () => {
			const resolver = createWordBoundaryResolver({ mode: "regex", separators: "", regexAlternates: "https://" });
			const text = "\u{1F4C1}https://";
			const cells = Array.from(text);
			const httpsCol = cells.indexOf("h");
			expect(resolver(row(text), httpsCol)).toEqual({ left: httpsCol, right: cells.length - 1 });
		});

		it("renders a NUL cell as a space when building the row's plain-text view for alternates, same convention as elsewhere — and it correctly breaks an otherwise-contiguous run", () => {
			const resolver = createWordBoundaryResolver({ mode: "regex", separators: "", regexAlternates: "https://" });
			const text = "https://a\0b";
			// The scheme (via the alternate) joins onto the base-word-class "a", but
			// the NUL cell right after it is not-word and must stop the run there —
			// the trailing "b" is a separate, disjoint word.
			expect(resolver(row(text), 0)).toEqual({ left: 0, right: text.indexOf("a") });
			expect(resolver(row(text), text.indexOf("b"))).toEqual({
				left: text.indexOf("b"),
				right: text.indexOf("b"),
			});
		});
	});
});
