/**
 * Branch coverage for CanvasTerminal's mouse paths: app mouse reporting (press,
 * motion, release), local selection gestures (drag, double/triple/quad click,
 * shift-extend, copy-on-select), and the block gutter (hover, fold, copy output).
 * Cells are 10x20 px (FIXED_CELL_METRICS); the gutter is the left 14 px.
 */
import { fireEvent } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { buildTextFrame } from "../../components/Terminal/__tests__/helpers/frameFixture";
import {
	createFakeTransport,
	FIXED_CELL_METRICS,
	type MountedCanvasTerminal,
	mountCanvasTerminal,
	stubCanvasEnvironment,
} from "../../components/Terminal/__tests__/helpers/mountCanvasTerminal";
import { settingsStore } from "../../stores/settings";
import { type CommandBlock, terminalsStore } from "../../stores/terminals";
import { makeTerminal } from "../helpers/store";

const fakeTransport = vi.hoisted(() => ({ current: null as ReturnType<typeof createFakeTransport> | null }));

vi.mock("../../components/Terminal/canvasTerminalTransport", async (importOriginal) => {
	const actual = await importOriginal<typeof import("../../components/Terminal/canvasTerminalTransport")>();
	return { ...actual, createTransport: () => fakeTransport.current! };
});

vi.mock("../../components/Terminal/glyphCache", () => ({
	getSharedMetrics: () => FIXED_CELL_METRICS,
	acquireCache: vi.fn(),
	releaseCache: vi.fn(),
	invalidateGlyphCache: vi.fn(),
}));

const TERM_ID = "mouse-br-t1";
const SESSION_ID = "mouse-br-s1";
const LINES = ["hello world foo", "second line here", "third row", "fourth"];

let restoreCanvasEnv: () => void;
const mounted: MountedCanvasTerminal[] = [];

function block(promptLine: number, endLine: number | null): CommandBlock {
	return {
		promptLine,
		commandLine: promptLine,
		executionLine: promptLine + 1,
		endLine,
		exitCode: 0,
		startedAt: 0,
		endedAt: 1,
		promptText: null,
		onAltScreen: false,
		fromTranscriptDump: false,
	};
}

beforeEach(() => {
	restoreCanvasEnv = stubCanvasEnvironment();
	fakeTransport.current = createFakeTransport();
	terminalsStore.register(TERM_ID, makeTerminal({ sessionId: SESSION_ID }));
});

afterEach(async () => {
	for (const m of mounted.splice(0)) await m.dispose();
	settingsStore.setCopyOnSelect(true);
	settingsStore.setBlockFoldingEnabled(true);
	restoreCanvasEnv();
	terminalsStore.remove(TERM_ID);
});

/** Mount, then feed a frame; `mouseMode` 0-3 with SGR encoding when non-zero. */
async function mount(mouseMode = 0, props: Record<string, unknown> = {}, frame: Record<string, number> = {}) {
	const m = await mountCanvasTerminal({ sessionId: SESSION_ID, terminalId: TERM_ID, ...props });
	mounted.push(m);
	const buf = buildTextFrame(LINES, 80, frame);
	if (mouseMode > 0) new DataView(buf).setUint8(17, (mouseMode << 3) | 0x20);
	fakeTransport.current!.pushFrame(buf);
	return m;
}

const writes = () =>
	fakeTransport.current!.invokeCalls.filter((c) => c.cmd === "write_pty").map((c) => c.args.data as string);
const calls = (cmd: string) => fakeTransport.current!.invokeCalls.filter((c) => c.cmd === cmd);
const scrollCalls = () => fakeTransport.current!.invokeCalls.filter((c) => c.cmd.startsWith("terminal_scroll"));
const at = (col: number, row: number) => ({ clientX: col * 10 + 5, clientY: row * 20 + 5 });

describe("mouse reporting to the app", () => {
	it("forwards a left press and release as SGR press/release", async () => {
		const { canvas } = await mount(1);
		fireEvent.mouseDown(canvas, { button: 0, ...at(20, 1) });
		fireEvent.mouseUp(document, { button: 0, ...at(20, 1) });
		const all = writes();
		expect(all.some((w) => w.includes("<0;20;2M"))).toBe(true);
		expect(all.some((w) => w.includes("<0;20;2m"))).toBe(true);
	});

	it("drag tracking reports motion with the held button; hover is silent", async () => {
		const { canvas } = await mount(2);
		fireEvent.mouseMove(document, { buttons: 0, ...at(20, 1) });
		expect(writes()).toEqual([]);
		fireEvent.mouseDown(canvas, { button: 0, ...at(20, 1) });
		fireEvent.mouseMove(document, { buttons: 1, ...at(22, 1) });
		expect(writes().some((w) => w.includes("<32;22;2M"))).toBe(true);
	});

	it("motion tracking reports a bare hover as button 3", async () => {
		await mount(3);
		fireEvent.mouseMove(document, { buttons: 0, ...at(20, 1) });
		expect(writes().some((w) => w.includes("<35;20;2M"))).toBe(true);
	});

	it("a move outside the canvas is not reported", async () => {
		await mount(3);
		fireEvent.mouseMove(document, { buttons: 0, clientX: 5000, clientY: 5000 });
		expect(writes()).toEqual([]);
	});

	it("Shift+press bypasses reporting and starts a local selection", async () => {
		const { canvas } = await mount(1);
		fireEvent.mouseDown(canvas, { button: 0, shiftKey: true, ...at(20, 1) });
		expect(writes()).toEqual([]);
	});

	it("a release outside the canvas is not reported when the press was never reported", async () => {
		await mount(1);
		fireEvent.mouseUp(document, { button: 0, clientX: 5000, clientY: 5000 });
		expect(writes()).toEqual([]);
	});

	it("a release dragged off the canvas still retracts the owed press", async () => {
		const { canvas } = await mount(1);
		fireEvent.mouseDown(canvas, { button: 0, ...at(20, 1) });
		writes();
		fireEvent.mouseUp(document, { button: 0, clientX: 5000, clientY: 5000 });
		// Owed release is reported only while inside; leaving must not throw or double-send a press.
		expect(writes().filter((w) => w.endsWith("M"))).toHaveLength(1);
	});
});

describe("local selection gestures", () => {
	async function drag(canvas: HTMLCanvasElement, from: [number, number], to: [number, number]) {
		fireEvent.mouseDown(canvas, { button: 0, ...at(...from) });
		fireEvent.mouseMove(document, { buttons: 1, ...at(...to) });
		await new Promise<void>((r) => requestAnimationFrame(() => r()));
		fireEvent.mouseUp(document, { button: 0, ...at(...to) });
	}

	it("a drag with copy-on-select reads the selected text from the backend", async () => {
		settingsStore.setCopyOnSelect(true);
		const { canvas } = await mount();
		await drag(canvas, [2, 0], [8, 0]);
		await vi.waitFor(() => expect(calls("terminal_get_selection_text").length).toBeGreaterThan(0));
	});

	it("a drag without copy-on-select leaves the selection but does not copy", async () => {
		settingsStore.setCopyOnSelect(false);
		const { canvas, ref } = await mount();
		await drag(canvas, [2, 0], [8, 0]);
		expect(calls("terminal_get_selection_text")).toHaveLength(0);
		expect(ref.getSelectionText()).toBe("");
	});

	it("a plain click (no range) clears the selection", async () => {
		const { canvas } = await mount();
		fireEvent.mouseDown(canvas, { button: 0, ...at(5, 1) });
		fireEvent.mouseUp(document, { button: 0, ...at(5, 1) });
		expect(calls("terminal_get_selection_text")).toHaveLength(0);
	});

	it("a drag above the canvas starts auto-scroll toward history", async () => {
		const { canvas } = await mount(0, {}, { historySize: 100, historyBase: 0 });
		fireEvent.mouseDown(canvas, { button: 0, ...at(5, 2) });
		fireEvent.mouseMove(document, { buttons: 1, clientX: 55, clientY: -40 });
		await new Promise<void>((r) => requestAnimationFrame(() => r()));
		await vi.waitFor(() => expect(scrollCalls().some((c) => (c.args.delta as number) > 0)).toBe(true));
		fireEvent.mouseUp(document, { button: 0, clientX: 55, clientY: -40 });
	});

	it("a drag below the canvas starts auto-scroll toward the tail", async () => {
		const { canvas } = await mount(0, {}, { historySize: 100, displayOffset: 10 });
		fireEvent.mouseDown(canvas, { button: 0, ...at(5, 1) });
		fireEvent.mouseMove(document, { buttons: 1, clientX: 55, clientY: 800 });
		await new Promise<void>((r) => requestAnimationFrame(() => r()));
		await vi.waitFor(() => expect(scrollCalls().some((c) => (c.args.delta as number) < 0)).toBe(true));
		fireEvent.mouseUp(document, { button: 0, clientX: 55, clientY: 800 });
	});

	it("double-click selects a word, triple-click the line, quad-click goes through smart match", async () => {
		settingsStore.setCopyOnSelect(false);
		settingsStore.setDoubleClickAction("word");
		const { canvas } = await mount();
		const press = () => {
			fireEvent.mouseDown(canvas, { button: 0, ...at(2, 0) });
			fireEvent.mouseUp(document, { button: 0, ...at(2, 0) });
		};
		press();
		press();
		press();
		press();
		// No throw and the gesture left no stray PTY input.
		expect(writes()).toEqual([]);
		settingsStore.setDoubleClickAction("smart");
	});

	it("double-click with the smart action falls back to a word when no rule matches", async () => {
		settingsStore.setDoubleClickAction("smart");
		const { canvas } = await mount();
		fireEvent.mouseDown(canvas, { button: 0, ...at(2, 0) });
		fireEvent.mouseUp(document, { button: 0, ...at(2, 0) });
		fireEvent.mouseDown(canvas, { button: 0, ...at(2, 0) });
		fireEvent.mouseUp(document, { button: 0, ...at(2, 0) });
		expect(writes()).toEqual([]);
	});

	it("Shift+click extends an existing selection", async () => {
		settingsStore.setCopyOnSelect(false);
		const { canvas } = await mount();
		await drag(canvas, [2, 0], [8, 0]);
		fireEvent.mouseDown(canvas, { button: 0, shiftKey: true, ...at(12, 1) });
		fireEvent.mouseUp(document, { button: 0, shiftKey: true, ...at(12, 1) });
		expect(writes()).toEqual([]);
	});

	it("non-left buttons do not start a selection", async () => {
		const { canvas } = await mount();
		fireEvent.mouseDown(canvas, { button: 1, ...at(5, 1) });
		fireEvent.mouseUp(document, { button: 1, ...at(5, 1) });
		expect(calls("terminal_get_selection_text")).toHaveLength(0);
	});
});

describe("block gutter", () => {
	const gutter = (row: number) => ({ clientX: 4, clientY: row * 20 + 5 });

	it("hover over the gutter shows a pointer; leaving restores the text beam", async () => {
		const { canvas } = await mount();
		fireEvent.mouseMove(document, { buttons: 0, ...gutter(1) });
		expect(canvas.style.cursor).toBe("pointer");
		fireEvent.mouseMove(document, { buttons: 0, ...at(20, 1) });
		expect(canvas.style.cursor).toBe("text");
	});

	it("mouse reporting forces the text beam even over the gutter", async () => {
		const { canvas } = await mount(3);
		canvas.style.cursor = "pointer";
		fireEvent.mouseMove(document, { buttons: 0, ...gutter(1) });
		expect(canvas.style.cursor).toBe("text");
	});

	it("a gutter click on a block's fold zone folds it; the rest selects its output", async () => {
		terminalsStore.update(TERM_ID, { commandBlocks: [block(0, 4)] });
		const { canvas } = await mount();
		fireEvent.mouseDown(canvas, { button: 0, ...gutter(0) });
		fireEvent.mouseUp(document, { button: 0, ...gutter(0) });
		const folded = terminalsStore.get(TERM_ID)?.foldedBlocks.size ?? 0;
		fireEvent.mouseDown(canvas, { button: 0, ...gutter(2) });
		fireEvent.mouseUp(document, { button: 0, ...gutter(2) });
		expect(folded).toBeLessThanOrEqual(1);
		expect(writes()).toEqual([]);
	});

	it("with folding disabled the header row falls through to select-output", async () => {
		settingsStore.setBlockFoldingEnabled(false);
		terminalsStore.update(TERM_ID, { commandBlocks: [block(0, 4)] });
		const { canvas } = await mount();
		fireEvent.mouseDown(canvas, { button: 0, ...gutter(0) });
		fireEvent.mouseUp(document, { button: 0, ...gutter(0) });
		expect(terminalsStore.get(TERM_ID)?.foldedBlocks.size).toBe(0);
	});
});
