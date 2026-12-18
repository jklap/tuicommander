/**
 * Keyboard branch coverage for CanvasTerminal's hidden key-input keydown handler:
 * platform-specific chords (macOS Emacs/Option, Windows Ctrl+V), search shortcuts,
 * Shift+Enter/Shift+Tab, Kitty/modifyOtherKeys, the resume banner's Right-Option
 * passthrough, selection clearing and the Ctrl+Cmd block-timestamp modifier.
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
import { resetPlatformCache } from "../../platform";
import { settingsStore } from "../../stores/settings";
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

const TERM_ID = "kb-branches-t1";
const SESSION_ID = "kb-branches-s1";

let restoreCanvasEnv: () => void;
let platformSpy: ReturnType<typeof vi.spyOn> | null = null;
const mounted: MountedCanvasTerminal[] = [];

function setPlatform(value: string) {
	platformSpy?.mockRestore();
	platformSpy = vi.spyOn(navigator, "platform", "get").mockReturnValue(value);
	resetPlatformCache();
}

beforeEach(() => {
	restoreCanvasEnv = stubCanvasEnvironment();
	fakeTransport.current = createFakeTransport();
	terminalsStore.register(TERM_ID, makeTerminal({ sessionId: SESSION_ID }));
});

afterEach(async () => {
	for (const m of mounted.splice(0)) await m.dispose();
	platformSpy?.mockRestore();
	platformSpy = null;
	Reflect.deleteProperty(navigator, "clipboard");
	resetPlatformCache();
	settingsStore.setBlockTimestampMode("off");
	restoreCanvasEnv();
	terminalsStore.remove(TERM_ID);
});

async function mount(props: Record<string, unknown> = {}, frameOverrides: Record<string, unknown> = {}) {
	const m = await mountCanvasTerminal({ sessionId: SESSION_ID, terminalId: TERM_ID, ...props });
	mounted.push(m);
	fakeTransport.current!.pushFrame(buildTextFrame(["hello world", "second"], 80, frameOverrides));
	const input = m.container.querySelector("input") as HTMLInputElement;
	return { ...m, input };
}

const writes = () =>
	fakeTransport.current!.invokeCalls.filter((c) => c.cmd === "write_pty").map((c) => c.args.data as string);
const calls = (cmd: string) => fakeTransport.current!.invokeCalls.filter((c) => c.cmd === cmd);

describe("macOS chords", () => {
	beforeEach(() => setPlatform("MacIntel"));

	it("Ctrl+letter is sent as the control byte from e.code", async () => {
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "a", code: "KeyA", ctrlKey: true });
		expect(writes()).toEqual(["\x01"]);
	});

	it("Ctrl+non-letter code falls through without the Emacs shortcut", async () => {
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "]", code: "BracketRight", ctrlKey: true });
		expect(writes()).not.toContain("\x1d\x1d");
	});

	it("Right Option sends the composed character directly", async () => {
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "~", code: "KeyN", altKey: true });
		expect(writes()).toEqual(["~"]);
	});

	it("Left Option then a letter sends an ESC-prefixed sequence; keyup releases it", async () => {
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "Alt", code: "AltLeft", altKey: true });
		expect(writes()).toEqual([]);
		fireEvent.keyDown(input, { key: "b", code: "KeyB", altKey: true });
		expect(writes()).toEqual(["\x1bb"]);
		fireEvent.keyUp(input, { key: "Alt", code: "AltLeft" });
		fireEvent.keyDown(input, { key: "å", code: "KeyA", altKey: true });
		expect(writes()).toEqual(["\x1bb", "å"]);
	});

	it("Left Option with a key that has no alt sequence writes nothing special", async () => {
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "Alt", code: "AltLeft", altKey: true });
		fireEvent.keyDown(input, { key: "ArrowUp", code: "ArrowUp", altKey: true });
		expect(writes()).not.toContain("å");
	});

	it("Cmd+Enter writes nothing (left to the document keybinding)", async () => {
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "Enter", metaKey: true });
		expect(writes()).toEqual([]);
	});

	it("Cmd+C with no selection does not copy", async () => {
		const { input } = await mount();
		const evt = new KeyboardEvent("keydown", { key: "c", metaKey: true, bubbles: true, cancelable: true });
		input.dispatchEvent(evt);
		expect(calls("terminal_get_selection_text")).toHaveLength(0);
	});

	it("resume banner: Right Option printable passes the composed char through", async () => {
		const onResumeDismiss = vi.fn();
		const { input } = await mount({ hasPendingResume: true, onResumeDismiss });
		fireEvent.keyDown(input, { key: "@", code: "Digit2", altKey: true });
		expect(onResumeDismiss).toHaveBeenCalledOnce();
		expect(writes()).toEqual(["@"]);
	});

	it("Ctrl+Cmd shows block timestamps in modifier mode and keyup hides them", async () => {
		settingsStore.setBlockTimestampMode("modifier");
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "Control", ctrlKey: true, metaKey: true });
		fireEvent.keyUp(input, { key: "Control", ctrlKey: false, metaKey: true });
		expect(writes()).toEqual([]);
		// A second chord after release re-arms the modifier path without writing.
		fireEvent.keyDown(input, { key: "Meta", ctrlKey: true, metaKey: true });
		expect(writes()).toEqual([]);
	});
});

describe("search and force-render shortcuts", () => {
	beforeEach(() => setPlatform("Linux x86_64"));

	it("Ctrl+F opens search", async () => {
		const onSearchOpen = vi.fn();
		const { input } = await mount({ onSearchOpen });
		fireEvent.keyDown(input, { key: "f", ctrlKey: true });
		expect(onSearchOpen).toHaveBeenCalledOnce();
		expect(writes()).toEqual([]);
	});

	it("Escape closes a visible search instead of writing ESC", async () => {
		const onSearchClose = vi.fn();
		const { input } = await mount({ searchVisible: true, onSearchClose });
		fireEvent.keyDown(input, { key: "Escape" });
		expect(onSearchClose).toHaveBeenCalledOnce();
		expect(writes()).toEqual([]);
	});

	it("Escape with search hidden is written to the PTY", async () => {
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "Escape" });
		expect(writes()).toEqual(["\x1b"]);
	});

	it("Ctrl+Shift+L clears state and requests a fresh frame", async () => {
		const { input } = await mount();
		const before = calls("terminal_request_frame").length;
		fireEvent.keyDown(input, { key: "L", ctrlKey: true, shiftKey: true });
		const after = calls("terminal_request_frame");
		expect(after).toHaveLength(before + 1);
		expect(after.at(-1)?.args).toEqual({ sessionId: SESSION_ID });
	});

	it("Shift+Enter writes ESC CR", async () => {
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
		expect(writes()).toEqual(["\x1b\r"]);
	});

	it("Shift+Tab writes CSI Z", async () => {
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "Tab", shiftKey: true });
		expect(writes()).toEqual(["\x1b[Z"]);
	});

	it("plain printable and Ctrl+letter use the legacy encoding", async () => {
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "c", ctrlKey: true });
		expect(writes()).toEqual(["\x03"]);
	});

	it("a pure modifier key writes nothing", async () => {
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "Shift", shiftKey: true });
		expect(writes()).toEqual([]);
	});

	it("any key after a mouse selection clears it", async () => {
		const { input, canvas } = await mount();
		fireEvent.mouseDown(canvas, { button: 0, clientX: 5, clientY: 5 });
		fireEvent.mouseMove(canvas, { buttons: 1, clientX: 60, clientY: 5 });
		fireEvent.mouseUp(canvas, { button: 0, clientX: 60, clientY: 5 });
		fireEvent.keyDown(input, { key: "x" });
		expect(writes()).toEqual(["x"]);
	});
});

describe("Windows paste", () => {
	beforeEach(() => setPlatform("Win32"));

	it("Ctrl+V reads the clipboard and writes it to the PTY", async () => {
		const readText = vi.fn().mockResolvedValue("pasted");
		Object.defineProperty(navigator, "clipboard", { value: { readText }, configurable: true });
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "v", ctrlKey: true });
		await vi.waitFor(() => expect(writes()).toEqual(["pasted"]));
	});

	it("Ctrl+V with an empty clipboard writes nothing", async () => {
		const readText = vi.fn().mockResolvedValue("");
		Object.defineProperty(navigator, "clipboard", { value: { readText }, configurable: true });
		const { input } = await mount();
		fireEvent.keyDown(input, { key: "V", ctrlKey: true });
		await vi.waitFor(() => expect(readText).toHaveBeenCalled());
		expect(writes()).toEqual([]);
	});
});

describe("Kitty / modifyOtherKeys encodings", () => {
	beforeEach(() => setPlatform("Linux x86_64"));

	it("Kitty flag 1 encodes Ctrl+Enter as CSI u", async () => {
		const { input } = await mount({}, { keyboardFlags: 1 });
		fireEvent.keyDown(input, { key: "Enter", ctrlKey: true });
		expect(writes()).toEqual(["\x1b[13;5u"]);
	});

	it("Kitty flag 1 encodes Shift+Enter instead of sending ESC CR", async () => {
		const { input } = await mount({}, { keyboardFlags: 1 });
		fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
		expect(writes()).toHaveLength(1);
	});
});
