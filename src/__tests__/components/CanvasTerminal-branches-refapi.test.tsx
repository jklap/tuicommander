/**
 * Branch coverage for CanvasTerminal's imperative ref API (scrollToBlock,
 * toggleBlockFoldAtViewport, search*, refresh, paste, lostGrid, getSelectionText)
 * driven through a real mount with a fake transport.
 */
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

const TERM_ID = "refapi-t1";
const SESSION_ID = "refapi-s1";
const HISTORY_BASE = 5;

let restoreCanvasEnv: () => void;
const mounted: MountedCanvasTerminal[] = [];

function block(promptLine: number, endLine: number | null, extra: Partial<CommandBlock> = {}): CommandBlock {
	return {
		promptLine,
		commandLine: promptLine,
		executionLine: promptLine + 1,
		endLine,
		exitCode: 0,
		startedAt: 0,
		endedAt: endLine === null ? null : 1,
		promptText: null,
		onAltScreen: false,
		fromTranscriptDump: false,
		...extra,
	};
}

beforeEach(() => {
	restoreCanvasEnv = stubCanvasEnvironment();
	fakeTransport.current = createFakeTransport();
	terminalsStore.register(TERM_ID, makeTerminal({ sessionId: SESSION_ID }));
});

afterEach(async () => {
	for (const m of mounted.splice(0)) await m.dispose();
	settingsStore.setBlockFoldingEnabled(true);
	restoreCanvasEnv();
	terminalsStore.remove(TERM_ID);
});

async function mount(displayOffset = 10, withFrame = true) {
	const m = await mountCanvasTerminal({ sessionId: SESSION_ID, terminalId: TERM_ID });
	mounted.push(m);
	if (withFrame) {
		fakeTransport.current!.pushFrame(
			buildTextFrame(["hello world", "second", "hello again"], 80, {
				historySize: 100,
				historyBase: HISTORY_BASE,
				displayOffset,
			}),
		);
	}
	return m;
}

const calls = (cmd: string) => fakeTransport.current!.invokeCalls.filter((c) => c.cmd === cmd);

describe("scrollToBlock", () => {
	it("does nothing before any frame has arrived", async () => {
		terminalsStore.update(TERM_ID, { commandBlocks: [block(20, 30)] });
		const { ref } = await mount(10, false);
		ref.scrollToBlock("previous");
		expect(calls("terminal_scroll_to")).toHaveLength(0);
	});

	it("does nothing when no block is row-anchored at or after the history base", async () => {
		terminalsStore.update(TERM_ID, { commandBlocks: [block(2, 3), block(50, 60, { onAltScreen: true })] });
		const { ref } = await mount();
		ref.scrollToBlock("previous");
		ref.scrollToBlock("next");
		expect(calls("terminal_scroll_to")).toHaveLength(0);
		expect(calls("terminal_scroll")).toHaveLength(0);
	});

	it("jumps to the previous block relative to the history base", async () => {
		terminalsStore.update(TERM_ID, { commandBlocks: [block(20, 30), block(80, 90)] });
		const { ref } = await mount();
		ref.scrollToBlock("previous");
		expect(calls("terminal_scroll_to").map((c) => c.args)).toEqual([
			{ sessionId: SESSION_ID, line: 80 - HISTORY_BASE },
		]);
	});

	it("includes the still-running active block as a target", async () => {
		terminalsStore.update(TERM_ID, { commandBlocks: [block(20, 30)], activeBlock: block(60, null) });
		const { ref } = await mount();
		ref.scrollToBlock("previous");
		expect(calls("terminal_scroll_to").map((c) => c.args)).toEqual([
			{ sessionId: SESSION_ID, line: 60 - HISTORY_BASE },
		]);
	});

	it("next with no block ahead returns to the live tail when scrolled back", async () => {
		terminalsStore.update(TERM_ID, { commandBlocks: [block(20, 30)] });
		const { ref } = await mount(10);
		ref.scrollToBlock("next");
		expect(calls("terminal_scroll").map((c) => c.args)).toEqual([{ sessionId: SESSION_ID, delta: -10 }]);
	});

	it("next with no block ahead at the live tail does nothing", async () => {
		terminalsStore.update(TERM_ID, { commandBlocks: [block(20, 30)] });
		const { ref } = await mount(0);
		ref.scrollToBlock("next");
		expect(calls("terminal_scroll")).toHaveLength(0);
		expect(calls("terminal_scroll_to")).toHaveLength(0);
	});

	it("next jumps to a block below the current view line", async () => {
		terminalsStore.update(TERM_ID, { commandBlocks: [block(20, 30), block(103, 104)] });
		const { ref } = await mount(10);
		ref.scrollToBlock("next");
		expect(calls("terminal_scroll_to").map((c) => c.args)).toEqual([
			{ sessionId: SESSION_ID, line: 103 - HISTORY_BASE },
		]);
	});
});

describe("toggleBlockFoldAtViewport", () => {
	it("is a no-op when folding is disabled", async () => {
		settingsStore.setBlockFoldingEnabled(false);
		terminalsStore.update(TERM_ID, { commandBlocks: [block(95, 105)] });
		const { ref } = await mount(0);
		ref.toggleBlockFoldAtViewport();
		expect(terminalsStore.get(TERM_ID)?.foldedBlocks.size).toBe(0);
	});

	it("is a no-op before the first frame", async () => {
		terminalsStore.update(TERM_ID, { commandBlocks: [block(95, 105)] });
		const { ref } = await mount(0, false);
		ref.toggleBlockFoldAtViewport();
		expect(terminalsStore.get(TERM_ID)?.foldedBlocks.size).toBe(0);
	});

	it("is a no-op when no block sits at the viewport", async () => {
		terminalsStore.update(TERM_ID, { commandBlocks: [block(10, 20)] });
		const { ref } = await mount(0);
		ref.toggleBlockFoldAtViewport();
		expect(terminalsStore.get(TERM_ID)?.foldedBlocks.size).toBe(0);
	});

	it("folds the block at the viewport and a second call unfolds it", async () => {
		terminalsStore.update(TERM_ID, { commandBlocks: [block(100, 120)] });
		const { ref } = await mount(0);
		ref.toggleBlockFoldAtViewport();
		expect(terminalsStore.get(TERM_ID)?.foldedBlocks.has(100)).toBe(true);
		ref.toggleBlockFoldAtViewport();
		expect(terminalsStore.get(TERM_ID)?.foldedBlocks.has(100)).toBe(false);
	});

	it("never folds a block that has no end yet", async () => {
		terminalsStore.update(TERM_ID, { activeBlock: block(100, null, { executionLine: null }) });
		const { ref } = await mount(0);
		ref.toggleBlockFoldAtViewport();
		expect(terminalsStore.get(TERM_ID)?.foldedBlocks.size).toBe(0);
	});
});

describe("search ref methods", () => {
	it("searchFind with an empty query clears and reports no matches", async () => {
		const { ref } = await mount();
		expect(await ref.searchFind("")).toEqual({ index: -1, count: 0 });
		expect(calls("terminal_search")).toHaveLength(0);
	});

	it("searchNext/searchPrev report no matches before any find", async () => {
		const { ref } = await mount();
		expect(ref.searchNext()).toEqual({ index: -1, count: 0 });
		expect(ref.searchPrev()).toEqual({ index: -1, count: 0 });
	});

	it("searchFind adopts backend matches; next/prev cycle and clear resets", async () => {
		fakeTransport.current!.setInvokeHandler("terminal_search", () => ({
			matches: [
				{ row: 101, col_start: 0, col_end: 5 },
				{ row: 102, col_start: 0, col_end: 5 },
			],
			truncated: true,
		}));
		const { ref } = await mount(0);
		const found = await ref.searchFind("hello");
		expect(found.count).toBe(2);
		expect(found.truncated).toBe(true);
		const first = ref.searchNext();
		expect(first.count).toBe(2);
		const second = ref.searchPrev();
		expect(second.index).not.toBe(first.index);
		ref.searchClear();
		expect(ref.searchNext()).toEqual({ index: -1, count: 0 });
	});

	it("block-scoped search keeps only matches inside the block at the view centre", async () => {
		terminalsStore.update(TERM_ID, { commandBlocks: [block(105, 107)] });
		fakeTransport.current!.setInvokeHandler("terminal_search", () => ({
			matches: [
				{ row: 101, col_start: 0, col_end: 5 },
				{ row: 10, col_start: 0, col_end: 5 },
			],
			truncated: false,
		}));
		const { ref } = await mount(0);
		const scoped = await ref.searchFind("hello", true);
		expect(scoped.count).toBeLessThan(2);
		const unscoped = await ref.searchFind("hello", false);
		expect(unscoped.count).toBe(2);
	});
});

describe("misc ref methods", () => {
	it("paste writes the text to the PTY, bracketed when the app asked for it", async () => {
		const { ref } = await mount();
		ref.paste("abc");
		const writes = calls("write_pty").map((c) => c.args.data);
		expect(writes).toEqual(["abc"]);
	});

	it("refresh requests a fresh frame", async () => {
		const { ref } = await mount();
		const before = calls("terminal_request_frame").length;
		ref.refresh();
		expect(calls("terminal_request_frame")).toHaveLength(before + 1);
	});

	it("lostGrid is false for a transport that does not report it", async () => {
		const { ref } = await mount();
		expect(ref.lostGrid()).toBe(false);
	});

	it("getSelectionText is empty without a selection", async () => {
		const { ref } = await mount();
		expect(ref.getSelectionText()).toBe("");
	});

	it("focus focuses the hidden keyboard input", async () => {
		const { ref, container } = await mount();
		ref.focus();
		expect(document.activeElement).toBe(container.querySelector("input"));
	});
});
