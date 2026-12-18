/**
 * Branch coverage for CanvasTerminal's transport event handlers (bell, cwd, osc133,
 * watcher-lines, image-*), focus/blur with focus reporting, IME composition and the
 * mobile-style `input` event fallback.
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
import { terminalsStore } from "../../stores/terminals";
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

const TERM_ID = "events-br-t1";
const SESSION_ID = "events-br-s1";

let restoreCanvasEnv: () => void;
const mounted: MountedCanvasTerminal[] = [];

beforeEach(() => {
	restoreCanvasEnv = stubCanvasEnvironment();
	fakeTransport.current = createFakeTransport();
	terminalsStore.register(TERM_ID, makeTerminal({ sessionId: SESSION_ID }));
});

afterEach(async () => {
	for (const m of mounted.splice(0)) await m.dispose();
	restoreCanvasEnv();
	terminalsStore.remove(TERM_ID);
});

async function mount(props: Record<string, unknown> = {}, frameFlags = 0, frameOverrides = {}) {
	const m = await mountCanvasTerminal({ sessionId: SESSION_ID, terminalId: TERM_ID, ...props });
	mounted.push(m);
	fakeTransport.current!.pushFrame(buildTextFrame(["abc", "def"], 80, { frameFlags, ...frameOverrides }));
	const input = m.container.querySelector("input") as HTMLInputElement;
	return { ...m, input };
}

const writes = () =>
	fakeTransport.current!.invokeCalls.filter((c) => c.cmd === "write_pty").map((c) => c.args.data as string);

describe("transport events", () => {
	it("bell calls onBell", async () => {
		const onBell = vi.fn();
		await mount({ onBell });
		fakeTransport.current!.emitEvent("bell", {});
		expect(onBell).toHaveBeenCalledOnce();
	});

	it("bell without a handler is harmless", async () => {
		await mount();
		expect(() => fakeTransport.current!.emitEvent("bell", {})).not.toThrow();
	});

	it("cwd updates the store and notifies the owner", async () => {
		const onCwdChange = vi.fn();
		await mount({ onCwdChange });
		fakeTransport.current!.emitEvent("cwd", { cwd: "/work/elsewhere" });
		expect(terminalsStore.get(TERM_ID)?.cwd).toBe("/work/elsewhere");
		expect(onCwdChange).toHaveBeenCalledWith(TERM_ID, "/work/elsewhere");
	});

	it("cwd works without an onCwdChange handler", async () => {
		await mount();
		fakeTransport.current!.emitEvent("cwd", { cwd: "/work/x" });
		expect(terminalsStore.get(TERM_ID)?.cwd).toBe("/work/x");
	});

	it("osc133 prompt-start, then end on the alt screen, records blocks", async () => {
		await mount();
		fakeTransport.current!.emitEvent("osc133", { marker: "A", line: 3, exit_code: null });
		fakeTransport.current!.emitEvent("osc133", { marker: "D", line: 6, exit_code: 2, on_alt_screen: true });
		await vi.waitFor(() => {
			const t = terminalsStore.get(TERM_ID);
			expect((t?.commandBlocks.length ?? 0) + (t?.activeBlock ? 1 : 0)).toBeGreaterThan(0);
		});
	});

	it("image events with no placements do not throw and repaint safely", async () => {
		await mount();
		const t = fakeTransport.current!;
		expect(() => {
			t.emitEvent("image-placement", { imageId: 1, row: 0, col: 0, z: 0 });
			t.emitEvent("image-placements-cleared", {});
			t.emitEvent("image-decoded", { imageId: 1 });
		}).not.toThrow();
	});
});

describe("focus reporting", () => {
	it("focus and blur send CSI I / CSI O when the app enabled focus reporting", async () => {
		const onFocus = vi.fn();
		const { input } = await mount({ onFocus }, 0x40);
		fireEvent.focus(input);
		fireEvent.blur(input);
		expect(onFocus).toHaveBeenCalledOnce();
		expect(writes()).toEqual(expect.arrayContaining(["\x1b[I", "\x1b[O"]));
	});

	it("focus and blur send nothing without focus reporting", async () => {
		const { input } = await mount();
		fireEvent.focus(input);
		fireEvent.blur(input);
		expect(writes()).toEqual([]);
	});
});

function composition(type: string, data: string): Event {
	const e = new Event(type, { bubbles: true });
	Object.defineProperty(e, "data", { value: data });
	return e;
}

describe("input event fallback and composition", () => {
	const inputEvent = (input: HTMLInputElement, inputType: string, data: string | null, isComposing = false) =>
		input.dispatchEvent(new InputEvent("input", { inputType, data, isComposing, bubbles: true }));

	it("maps deleteContentBackward/Forward and line breaks to control sequences", async () => {
		const { input } = await mount();
		inputEvent(input, "deleteContentBackward", null);
		inputEvent(input, "deleteContentForward", null);
		inputEvent(input, "insertLineBreak", null);
		inputEvent(input, "insertParagraph", null);
		expect(writes()).toEqual(["\x7f", "\x1b[3~", "\r", "\r"]);
	});

	it("forwards inserted text and ignores empty data", async () => {
		const { input } = await mount();
		inputEvent(input, "insertText", "hi");
		inputEvent(input, "insertFromDictation", null);
		expect(writes()).toEqual(["hi"]);
	});

	it("ignores input events during composition", async () => {
		const { input } = await mount();
		inputEvent(input, "insertCompositionText", "あ", true);
		expect(writes()).toEqual([]);
	});

	it("compositionstart syncs the IME position and compositionend writes the result", async () => {
		const { input } = await mount();
		input.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
		input.dispatchEvent(composition("compositionend", "é"));
		expect(writes()).toEqual(["é"]);
		// The duplicate base-letter keydown that follows the composition is swallowed.
		const dup = new KeyboardEvent("keydown", { key: "e", bubbles: true, cancelable: true });
		input.dispatchEvent(dup);
		expect(dup.defaultPrevented).toBe(true);
		expect(writes()).toEqual(["é"]);
	});

	it("compositionend with no data writes nothing", async () => {
		const { input } = await mount();
		input.dispatchEvent(composition("compositionend", ""));
		expect(writes()).toEqual([]);
	});
});

describe("paste event", () => {
	function pasteEvent(text: string | null) {
		const e = new Event("paste", { bubbles: true, cancelable: true });
		Object.defineProperty(e, "clipboardData", {
			value: { getData: () => text ?? "", items: [], files: [] },
		});
		return e;
	}

	it("plain text is written verbatim", async () => {
		const { input } = await mount();
		const e = pasteEvent("pasted text");
		input.dispatchEvent(e);
		expect(writes()).toEqual(["pasted text"]);
		expect(e.defaultPrevented).toBe(true);
	});

	it("bracketed-paste apps get the text wrapped", async () => {
		const { input } = await mount({}, 0x80);
		input.dispatchEvent(pasteEvent("x"));
		expect(writes()).toEqual(["\x1b[200~x\x1b[201~"]);
	});

	it("an empty paste forwards Ctrl+V so the agent reads the pasteboard", async () => {
		const { input } = await mount();
		input.dispatchEvent(pasteEvent(null));
		expect(writes()).toEqual(["\x16"]);
	});
});

describe("path drag and drop onto the terminal", () => {
	function dragEvent(type: string, data: Record<string, string>) {
		const e = new Event(type, { bubbles: true, cancelable: true });
		const dataTransfer = {
			types: Object.keys(data),
			getData: (k: string) => data[k] ?? "",
			dropEffect: "none",
		};
		Object.defineProperty(e, "dataTransfer", { value: dataTransfer });
		return { e, dataTransfer };
	}

	it("dragover of a TUIC path is accepted as a copy", async () => {
		const { container } = await mount();
		const target = container.querySelector("[data-terminal-container]") as HTMLElement;
		const { e, dataTransfer } = dragEvent("dragover", { "application/x-tuic-path": "/a" });
		target.dispatchEvent(e);
		expect(e.defaultPrevented).toBe(true);
		expect(dataTransfer.dropEffect).toBe("copy");
	});

	it("dragover of anything else is left alone", async () => {
		const { container } = await mount();
		const target = container.querySelector("[data-terminal-container]") as HTMLElement;
		const { e } = dragEvent("dragover", { "text/plain": "x" });
		target.dispatchEvent(e);
		expect(e.defaultPrevented).toBe(false);
	});

	it("drop types the shell-quoted path, escaping single quotes", async () => {
		const { container } = await mount();
		const target = container.querySelector("[data-terminal-container]") as HTMLElement;
		const { e } = dragEvent("drop", { "application/x-tuic-path": "/work/it's here" });
		target.dispatchEvent(e);
		expect(e.defaultPrevented).toBe(true);
		expect(writes()).toEqual(["'/work/it'\\''s here' "]);
	});

	it("drop without a TUIC path does nothing", async () => {
		const { container } = await mount();
		const target = container.querySelector("[data-terminal-container]") as HTMLElement;
		const { e } = dragEvent("drop", {});
		target.dispatchEvent(e);
		expect(e.defaultPrevented).toBe(false);
		expect(writes()).toEqual([]);
	});
});
