import { describe, expect, it, vi } from "vitest";
import {
	ATTR_DEFAULT_BG,
	ATTR_DEFAULT_FG,
	ATTR_DIM,
	ATTR_INVERSE,
	ATTR_STRIKEOUT,
	ATTR_UNDERLINE,
	type CellMetrics,
	type DecodedRow,
} from "../canvasTerminalUtils";
import { createGridRenderer } from "../gridRenderer";

const metrics: CellMetrics = {
	cellWidth: 8,
	cellHeight: 16,
	baseline: 12,
	fontSize: 14,
	dpr: 1,
	scaledCellWidth: 8,
	scaledCellHeight: 16,
};
const DEFAULTS = ATTR_DEFAULT_BG | ATTR_DEFAULT_FG;

/** Recording fake 2D context: every method is a spy, every property is assignable. */
function fakeCtx() {
	const calls: Record<string, number> = {};
	const target: Record<string, unknown> = { canvas: { width: 200, height: 200 }, globalAlpha: 1 };
	const proxy = new Proxy(target, {
		get(t, prop: string) {
			if (prop in t) return t[prop];
			const fn = vi.fn(() => {
				calls[prop] = (calls[prop] ?? 0) + 1;
			});
			t[prop] = fn;
			return fn;
		},
	});
	return { ctx: proxy as unknown as CanvasRenderingContext2D, calls, target };
}

function rowOf(cps: number[], attrs = DEFAULTS, extra: Partial<DecodedRow> = {}): DecodedRow {
	return {
		index: 0,
		count: cps.length,
		wrapped: false,
		codepoints: Uint32Array.from(cps),
		fg: new Uint32Array(cps.length),
		bg: new Uint32Array(cps.length),
		attrs: new Uint8Array(cps.length).fill(attrs),
		...extra,
	};
}

function paintOne(cp: number, bg = "#101010", fg = "#eeeeee") {
	const { ctx, calls } = fakeCtx();
	const r = createGridRenderer(ctx, { fontWeight: () => 400, getFontFamily: () => "monospace" });
	r.setTheme(bg, fg);
	r.paintRow(rowOf([cp]), 0, metrics);
	return calls;
}

const drew = (c: Record<string, number>) =>
	(c.stroke ?? 0) + (c.fill ?? 0) + (c.fillRect ?? 0) + (c.fillText ?? 0) + (c.arc ?? 0);

describe("gridRenderer synthesized glyph ranges", () => {
	it("draws every box-drawing codepoint without throwing, via lines or a font fallback", () => {
		for (let cp = 0x2500; cp <= 0x257f; cp++) {
			expect(drew(paintOne(cp)), `U+${cp.toString(16)}`).toBeGreaterThan(0);
		}
	});

	it("uses vector strokes (not fillText) for plain, rounded, and heavy lines", () => {
		for (const cp of [0x2500, 0x2501, 0x2502, 0x2503, 0x250c, 0x2510, 0x2518, 0x253c, 0x256d, 0x256f, 0x257e, 0x257f]) {
			const c = paintOne(cp);
			expect(c.stroke, `U+${cp.toString(16)}`).toBeGreaterThan(0);
			expect(c.fillText ?? 0).toBe(0);
		}
	});

	it("draws dashed lines as filled rects", () => {
		for (const cp of [0x2504, 0x2506, 0x2508, 0x250a, 0x254c, 0x254e]) {
			expect(paintOne(cp).fillRect, `U+${cp.toString(16)}`).toBeGreaterThanOrEqual(2);
		}
	});

	it("draws double lines as two strokes per arm", () => {
		expect(paintOne(0x2550).stroke).toBe(4);
		expect(paintOne(0x2551).stroke).toBe(4);
	});

	it("draws every handled block element with filled rects, shades included", () => {
		const handled = [0x2580, 0x2584, 0x2588, 0x258c, 0x2590, 0x2591, 0x2592, 0x2593];
		for (let cp = 0x2596; cp <= 0x259f; cp++) handled.push(cp);
		for (const cp of handled) {
			expect(paintOne(cp).fillRect, `U+${cp.toString(16)}`).toBeGreaterThan(0);
		}
	});

	it("paints nothing for block codepoints it has no synthesized shape for", () => {
		for (const cp of [0x2581, 0x2585, 0x258d, 0x258f]) {
			expect(drew(paintOne(cp)), `U+${cp.toString(16)}`).toBe(0);
		}
	});

	it("draws every powerline glyph (U+E0B0..E0BF)", () => {
		for (let cp = 0xe0b0; cp <= 0xe0bf; cp++) {
			expect(drew(paintOne(cp)), `U+${cp.toString(16)}`).toBeGreaterThan(0);
		}
	});

	it("paints one dot per set braille bit and nothing for the blank pattern", () => {
		expect(paintOne(0x2800).arc ?? 0).toBe(0);
		expect(paintOne(0x28ff).arc).toBe(8);
		expect(paintOne(0x2805).arc).toBe(2);
	});

	it("draws every legacy-computing glyph (sextants, wedges, strips, fractions)", () => {
		for (let cp = 0x1fb00; cp <= 0x1fb8b; cp++) {
			expect(drew(paintOne(cp)), `U+${cp.toString(16)}`).toBeGreaterThan(0);
		}
	});

	it("falls back to fillText for box-drawing cells carrying combining extras", () => {
		const { ctx, calls } = fakeCtx();
		const r = createGridRenderer(ctx, { fontWeight: () => 400, getFontFamily: () => "monospace" });
		r.setTheme("#101010", "#eeeeee");
		r.paintRow(rowOf([0x2588], DEFAULTS, { cellExtras: new Map([[0, "́"]]) }), 0, metrics);
		expect(calls.fillText).toBe(1);
	});
});

describe("gridRenderer decorations, dim and background paint", () => {
	it("draws underline and strikeout rects and restores alpha after dim text", () => {
		const { ctx, calls, target } = fakeCtx();
		const r = createGridRenderer(ctx, { fontWeight: () => 400, getFontFamily: () => "monospace" });
		r.setTheme("#101010", "#eeeeee");
		r.paintRow(rowOf([0x41, 0x42], DEFAULTS | ATTR_UNDERLINE | ATTR_STRIKEOUT | ATTR_DIM), 0, metrics);
		expect(calls.fillText).toBe(2);
		// 2 cells x (underline + strikeout), plus any background fills
		expect(calls.fillRect).toBeGreaterThanOrEqual(4);
		expect(target.globalAlpha).toBe(1);
	});

	it("paints explicit-color inverse cells with their resolved backgrounds", () => {
		const { ctx, target } = fakeCtx();
		const fills: string[] = [];
		Object.defineProperty(target, "fillStyle", {
			set: (v: string) => fills.push(v),
			get: () => "",
			configurable: true,
		});
		const r = createGridRenderer(ctx, { fontWeight: () => 400, getFontFamily: () => "monospace" });
		r.setTheme("#101010", "#eeeeee");
		const row = rowOf([0x41], ATTR_INVERSE, { fg: Uint32Array.of(0xff0000), bg: Uint32Array.of(0x0000ff) });
		r.paintRow(row, 0, metrics);
		expect(fills).toContain("rgb(255,0,0)");
	});
});

describe("gridRenderer neutral surfaces on a light theme", () => {
	const LIGHT_BG = "#ffffff";
	const LIGHT_FG = "#222222";

	it("remaps a grey surface that collides with the default text colour", () => {
		const { ctx } = fakeCtx();
		const r = createGridRenderer(ctx, { fontWeight: () => 400, getFontFamily: () => "monospace" });
		r.setTheme(LIGHT_BG, LIGHT_FG, "#f0f0f0");
		// default fg + dark neutral grey bg: low contrast vs fg -> mapped to the neutral surface
		expect(r.resolveBg(0, 0x202020, ATTR_DEFAULT_FG)).toBe("#f0f0f0");
		// cached second hit
		expect(r.resolveBg(0, 0x202020, ATTR_DEFAULT_FG)).toBe("#f0f0f0");
	});

	it("keeps a grey surface that contrasts with the default text colour", () => {
		const { ctx } = fakeCtx();
		const r = createGridRenderer(ctx, { fontWeight: () => 400, getFontFamily: () => "monospace" });
		r.setTheme(LIGHT_BG, LIGHT_FG, "#f0f0f0");
		expect(r.resolveBg(0, 0xe0e0e0, ATTR_DEFAULT_FG)).toBe("rgb(224,224,224)");
	});

	it("leaves coloured (non-neutral) and explicit-fg backgrounds untouched", () => {
		const { ctx } = fakeCtx();
		const r = createGridRenderer(ctx, { fontWeight: () => 400, getFontFamily: () => "monospace" });
		r.setTheme(LIGHT_BG, LIGHT_FG, "#f0f0f0");
		expect(r.resolveBg(0, 0x203040, ATTR_DEFAULT_FG)).toBe("rgb(32,48,64)");
		expect(r.resolveBg(0, 0x202020, 0)).toBe("rgb(32,32,32)");
	});
});

describe("gridRenderer split compositing paint", () => {
	function splitSetup() {
		const { ctx, calls } = fakeCtx();
		const r = createGridRenderer(ctx, { fontWeight: () => 400, getFontFamily: () => "monospace" });
		r.setTheme("#101010", "#eeeeee");
		const rows = new Map<number, DecodedRow>([
			[0, rowOf([0x41])],
			[1, rowOf([0x42])],
		]);
		return { r, calls, rows, ctx };
	}

	it("repaints everything on the first pass, then only dirty rows on the next", () => {
		const { r, calls, rows } = splitSetup();
		r.paintGridGlyphs(rows, metrics, { fullRepaint: false, dirtyIndices: new Set([0]) });
		expect(calls.clearRect).toBe(1);
		expect(calls.fillText).toBe(2);

		r.paintGridGlyphs(rows, metrics, { fullRepaint: false, dirtyIndices: new Set([1]) });
		expect(calls.clearRect).toBe(2);
		expect(calls.fillText).toBe(3);
	});

	it("skips dirty indices that are hidden from the layout", () => {
		const { r, calls, rows } = splitSetup();
		const hidden = { fullRepaint: false, dirtyIndices: new Set([1]), hiddenRows: new Set([1]) };
		r.paintGridGlyphs(rows, metrics, hidden);
		const before = calls.clearRect;
		r.paintGridGlyphs(rows, metrics, hidden);
		// projection key != ";" forces a full repaint each time, one clear per pass
		expect(calls.clearRect).toBe((before ?? 0) + 1);
	});

	it("fills the opaque background canvas with the theme default and honours fullRepaint", () => {
		const { r, calls, rows } = splitSetup();
		r.paintGridBackground(rows, metrics, { fullRepaint: true });
		expect(calls.fillRect).toBeGreaterThanOrEqual(1);
		const afterFull = calls.fillRect;
		r.paintGridBackground(rows, metrics, { fullRepaint: false, dirtyIndices: new Set<number>() });
		expect(calls.fillRect).toBe(afterFull);
	});
});
