import { describe, expect, it, vi } from "vitest";

const settings = vi.hoisted(() => ({ cursorStyle: "bar" as string }));
vi.mock("../../../stores/settings", () => ({
	settingsStore: {
		state: settings,
		getFontFamily: () => "monospace",
	},
}));

import { paintCursor, paintSearchHighlights, paintSelection, syncImePosition, thumbFor } from "../canvasTerminalPaint";
import type { CanvasSearchController, CanvasSelectionController } from "../canvasTerminalSelection";
import { type CellMetrics, type DecodedFrame, type DecodedRow, GUTTER_PX } from "../canvasTerminalUtils";
import type { GridRenderer } from "../gridRenderer";
import { ViewportProjection } from "../viewportProjection";

const m: CellMetrics = {
	cellWidth: 10,
	cellHeight: 20,
	baseline: 15,
	fontSize: 14,
	dpr: 1,
	scaledCellWidth: 10,
	scaledCellHeight: 20,
};

function ctx2d(measure = 10) {
	return {
		fillStyle: "",
		font: "",
		fillRect: vi.fn(),
		fillText: vi.fn(),
		measureText: vi.fn(() => ({ width: measure })),
	} as unknown as CanvasRenderingContext2D & {
		fillRect: ReturnType<typeof vi.fn>;
		fillText: ReturnType<typeof vi.fn>;
	};
}

function row(index: number, text: string): DecodedRow {
	const n = text.length;
	return {
		index,
		count: n,
		wrapped: false,
		codepoints: Uint32Array.from(text, (c) => c.codePointAt(0)!),
		fg: new Uint32Array(n),
		bg: new Uint32Array(n),
		attrs: new Uint8Array(n),
	};
}

describe("paintSearchHighlights", () => {
	const match = (r: number, a: number, b: number) => ({ row: r, col_start: a, col_end: b });

	it("does nothing without matches", () => {
		const c = ctx2d();
		paintSearchHighlights({ matches: [], activeIndex: 0 } as unknown as CanvasSearchController, (r) => r, c, m);
		expect(c.fillRect).not.toHaveBeenCalled();
	});

	it("skips matches scrolled out of the viewport and underlines only the active one", () => {
		const c = ctx2d();
		const search = {
			matches: [match(0, 1, 3), match(1, 0, 2), match(99, 0, 1)],
			activeIndex: 1,
		} as unknown as CanvasSearchController;
		paintSearchHighlights(search, (r) => (r === 99 ? null : r), c, m);
		// match 0: one fill; match 1: fill + underline; match 2: skipped
		expect(c.fillRect.mock.calls).toEqual([
			[10, 0, 20, 20],
			[0, 20, 20, 20],
			[0, 38, 20, 2],
		]);
	});

	it("maps rows and columns through a projection and skips hidden rows", () => {
		const c = ctx2d();
		const rows = new Map([[0, row(0, "abcd")]]);
		const proj = new ViewportProjection(rows, new Set([1]));
		const search = {
			matches: [match(1, 0, 1), match(2, 2, 4)],
			activeIndex: -1,
		} as unknown as CanvasSearchController;
		paintSearchHighlights(search, (r) => r, c, m, proj);
		// row 1 hidden; row 2 shifts up to display row 1
		expect(c.fillRect.mock.calls).toEqual([[20, 20, 20, 20]]);
	});
});

describe("paintSelection", () => {
	const sel = (sr: number, sc: number, er: number, ec: number) =>
		({ start: { row: sr, col: sc }, end: { row: er, col: ec } }) as unknown as CanvasSelectionController;
	const rowsOf = (...r: DecodedRow[]) => new Map(r.map((x) => [x.index, x]));

	it("returns early without a complete selection", () => {
		const c = ctx2d();
		paintSelection(
			{ start: null, end: null } as unknown as CanvasSelectionController,
			(r) => r,
			null,
			new Map(),
			new Map(),
			c,
			m,
		);
		paintSelection(
			{ start: { row: 0, col: 0 }, end: null } as unknown as CanvasSelectionController,
			(r) => r,
			null,
			new Map(),
			new Map(),
			c,
			m,
		);
		expect(c.fillRect).not.toHaveBeenCalled();
	});

	it("paints a single-row range with ordered columns even when dragged right-to-left", () => {
		const c = ctx2d();
		const rm = rowsOf(row(0, "abcdef"));
		paintSelection(sel(0, 4, 0, 1), (r) => r, null, new Map(), rm, c, m);
		expect(c.fillRect.mock.calls).toEqual([[10, 0, 40, 20]]);
	});

	it("paints first/middle/last rows of a forward multi-row selection", () => {
		const c = ctx2d();
		const rm = rowsOf(row(0, "abcdef"), row(1, "abcdef"), row(2, "abcdef"));
		paintSelection(sel(0, 2, 2, 3), (r) => r, null, new Map(), rm, c, m);
		expect(c.fillRect.mock.calls).toEqual([
			[20, 0, 40, 20], // start row: from col 2 to end
			[0, 20, 60, 20], // middle row: full width
			[0, 40, 40, 20], // end row: up to col 3 inclusive
		]);
	});

	it("handles a backwards multi-row selection (end above start)", () => {
		const c = ctx2d();
		const rm = rowsOf(row(0, "abcdef"), row(1, "abcdef"));
		paintSelection(sel(1, 4, 0, 1), (r) => r, null, new Map(), rm, c, m);
		expect(c.fillRect.mock.calls).toEqual([
			[10, 0, 50, 20], // top row starts at the "end" col (1)
			[0, 20, 50, 20], // bottom row ends at the "start" col (4) inclusive
		]);
	});

	it("skips rows outside the viewport or missing from the cache", () => {
		const c = ctx2d();
		const rm = rowsOf(row(0, "abc"));
		paintSelection(sel(0, 0, 2, 1), (r) => (r === 1 ? null : r), null, new Map(), rm, c, m);
		// row 1 -> null (skipped); row 2 has no cached row (skipped); row 0 painted as the start row
		expect(c.fillRect.mock.calls).toEqual([[0, 0, 30, 20]]);
	});

	it("reads rows from the all-time row cache while a gesture overlay offset is set", () => {
		const c = ctx2d();
		const cache = new Map([[500, row(500, "abcd")]]);
		paintSelection(sel(500, 0, 500, 1), () => 3, 7, cache, new Map(), c, m);
		expect(c.fillRect.mock.calls).toEqual([[0, 60, 20, 20]]);
	});

	it("drops rows a projection hides and remaps surviving rows and columns", () => {
		const c = ctx2d();
		const rm = rowsOf(row(0, "abcd"), row(1, "abcd"), row(2, "abcd"));
		const proj = new ViewportProjection(rm, new Set([1]));
		paintSelection(sel(0, 0, 2, 1), (r) => r, null, new Map(), rm, c, m, proj);
		expect(c.fillRect.mock.calls).toEqual([
			[0, 0, 40, 20],
			[0, 20, 20, 20], // row 2 displayed at slot 1
		]);
	});
});

describe("paintCursor", () => {
	function frame(over: Partial<DecodedFrame> = {}): DecodedFrame {
		return {
			cursorRow: 0,
			cursorCol: 1,
			cursorVisible: true,
			cursorShape: "default",
			cursorSteady: false,
			displayOffset: 0,
			...over,
		} as DecodedFrame;
	}
	const gr = { buildFontStyle: vi.fn(() => "14px monospace") } as unknown as GridRenderer;
	const input = () => document.createElement("input");

	function run(
		f: DecodedFrame,
		opts: {
			focused?: boolean;
			blink?: boolean;
			rows?: Map<number, DecodedRow>;
			c?: ReturnType<typeof ctx2d>;
			proj?: ViewportProjection;
		} = {},
	) {
		const c = opts.c ?? ctx2d();
		const el = input();
		paintCursor(
			() => opts.focused ?? true,
			opts.blink ?? true,
			c,
			"#fff",
			opts.rows ?? new Map([[0, row(0, "abc")]]),
			gr,
			"#000",
			el,
			f,
			m,
			opts.proj,
		);
		return { c, el };
	}

	it("paints nothing when scrolled back, hidden, unfocused or in the blink-off phase", () => {
		for (const [f, o] of [
			[frame({ displayOffset: 3 }), {}],
			[frame({ cursorVisible: false }), {}],
			[frame(), { focused: false }],
			[frame(), { blink: false }],
		] as const) {
			const { c } = run(f, o);
			expect(c.fillRect).not.toHaveBeenCalled();
		}
	});

	it("a steady cursor ignores the blink-off phase", () => {
		const { c } = run(frame({ cursorSteady: true }), { blink: false });
		expect(c.fillRect).toHaveBeenCalled();
	});

	it("follows the cursor-style setting when the app has not set a shape", () => {
		settings.cursorStyle = "block";
		let r = run(frame());
		expect(r.c.fillRect).toHaveBeenCalledWith(10, 0, 10, 20);
		expect(r.c.fillText).toHaveBeenCalledWith("b", 10, 15); // block redraws the glyph inverted

		settings.cursorStyle = "underline";
		r = run(frame());
		const [, , w, h] = r.c.fillRect.mock.calls[0];
		expect(w).toBe(10);
		expect(h).toBeLessThan(20);
		expect(r.c.fillText).not.toHaveBeenCalled();

		settings.cursorStyle = "bar";
		r = run(frame());
		expect(r.c.fillRect.mock.calls[0][2]).toBeLessThan(10);
	});

	it("an explicit frame shape wins over the setting", () => {
		settings.cursorStyle = "bar";
		const { c } = run(frame({ cursorShape: "block" }));
		expect(c.fillRect).toHaveBeenCalledWith(10, 0, 10, 20);
	});

	it("widens a block cursor over a wide glyph", () => {
		settings.cursorStyle = "block";
		const { c } = run(frame(), { c: ctx2d(20) });
		expect(c.fillRect).toHaveBeenCalledWith(10, 0, 20, 20);
	});

	it("does not draw a glyph for a blank cell or a cursor past the end of the row", () => {
		settings.cursorStyle = "block";
		let r = run(frame({ cursorCol: 1 }), { rows: new Map([[0, row(0, "a c")]]) });
		expect(r.c.fillText).not.toHaveBeenCalled();
		r = run(frame({ cursorCol: 9 }));
		expect(r.c.fillRect).toHaveBeenCalled();
		expect(r.c.fillText).not.toHaveBeenCalled();
		r = run(frame(), { rows: new Map() });
		expect(r.c.fillText).not.toHaveBeenCalled();
	});

	it("skips painting when a projection hides the cursor row, and remaps otherwise", () => {
		settings.cursorStyle = "block";
		const rows = new Map([[0, row(0, "abc")]]);
		const hidden = new ViewportProjection(rows, new Set([0]));
		expect(run(frame(), { proj: hidden }).c.fillRect).not.toHaveBeenCalled();

		const shifted = new ViewportProjection(rows, new Set([-1]));
		const { c } = run(frame(), { proj: shifted });
		expect(c.fillRect).toHaveBeenCalled();
	});

	it("moves the IME input to the cursor cell", () => {
		const { el } = run(frame({ cursorCol: 2 }));
		expect(el.style.left).toBe(`${GUTTER_PX + 20}px`);
		expect(el.style.height).toBe("20px");
	});
});

describe("syncImePosition / thumbFor", () => {
	it("positions the hidden input at the given cell", () => {
		const el = document.createElement("input");
		syncImePosition(el, 2, 3, m);
		expect(el.style.left).toBe(`${GUTTER_PX + 30}px`);
		expect(el.style.top).toBe("40px");
		expect(el.style.fontSize).toBe("14px");
	});

	it("falls back to 24 visible rows when no resize has been recorded", () => {
		const f = { historySize: 100, displayOffset: 0 } as DecodedFrame;
		expect(thumbFor(240, 0, f)).toEqual(thumbFor(240, 24, f));
	});
});
