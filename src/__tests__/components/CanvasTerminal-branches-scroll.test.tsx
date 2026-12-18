/**
 * Branch coverage for CanvasTerminal's wheel scrolling (boundary guards, scrollback
 * vs. forwarded mouse reporting) and scrollbar thumb/track gestures.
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

const TERM_ID = "scroll-br-t1";
const SESSION_ID = "scroll-br-s1";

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

async function mount(frame: Record<string, number> = {}, mouseMode = 0) {
	const m = await mountCanvasTerminal({ sessionId: SESSION_ID, terminalId: TERM_ID });
	mounted.push(m);
	const buf = buildTextFrame(["one", "two", "three"], 80, frame);
	if (mouseMode > 0) new DataView(buf).setUint8(17, (mouseMode << 3) | 0x20);
	fakeTransport.current!.pushFrame(buf);
	const thumb = m.container.querySelector<HTMLElement>("div[style*='border-radius']");
	const track = thumb?.parentElement;
	if (!thumb || !track) throw new Error("scrollbar not mounted");
	return { ...m, thumb, track };
}

const scrolls = () => fakeTransport.current!.invokeCalls.filter((c) => c.cmd.startsWith("terminal_scroll"));
const wheel = (el: Element, init: WheelEventInit) => {
	const e = new WheelEvent("wheel", { bubbles: true, cancelable: true, clientX: 20, clientY: 20, ...init });
	el.dispatchEvent(e);
	return e;
};

describe("wheel scrollback", () => {
	it("prevents default and swallows a downward wheel at the live bottom", async () => {
		const { canvas } = await mount({ historySize: 100 });
		const e = wheel(canvas, { deltaY: 40 });
		expect(e.defaultPrevented).toBe(true);
		expect(scrolls()).toHaveLength(0);
	});

	it("swallows an upward wheel when already at the very top of history", async () => {
		const { canvas } = await mount({ historySize: 100, displayOffset: 100 });
		wheel(canvas, { deltaY: -40 });
		expect(scrolls()).toHaveLength(0);
	});

	it("scrolls the backend when wheeling up from the bottom with history", async () => {
		const { canvas } = await mount({ historySize: 100 });
		wheel(canvas, { deltaY: -60 });
		await vi.waitFor(() => expect(scrolls().length).toBeGreaterThan(0));
	});

	it("wheeling over the scrollbar track scrolls too", async () => {
		const { track } = await mount({ historySize: 100, displayOffset: 20 });
		wheel(track, { deltaY: 60 });
		await vi.waitFor(() => expect(scrolls().length).toBeGreaterThan(0));
	});

	it("Shift+wheel under mouse reporting scrolls TUIC's own history instead of the app", async () => {
		const { canvas } = await mount({ historySize: 100 }, 2);
		const e = new WheelEvent("wheel", { bubbles: true, cancelable: true, clientX: 20, clientY: 20, deltaY: -60 });
		Object.defineProperty(e, "shiftKey", { value: true });
		canvas.dispatchEvent(e);
		await vi.waitFor(() => expect(scrolls().length).toBeGreaterThan(0));
		expect(fakeTransport.current!.invokeCalls.some((c) => c.cmd === "write_pty")).toBe(false);
	});

	it("the ref's wheel handler behaves like a wheel on the canvas", async () => {
		const { ref } = await mount({ historySize: 100 });
		const e = new WheelEvent("wheel", { cancelable: true, deltaY: -60 });
		ref.wheel(e);
		expect(e.defaultPrevented).toBe(true);
		await vi.waitFor(() => expect(scrolls().length).toBeGreaterThan(0));
	});
});

describe("scrollbar track and thumb", () => {
	it("a track click with no history does nothing", async () => {
		const { track } = await mount({ historySize: 0 });
		fireEvent.mouseDown(track, { button: 0, clientY: 30 });
		expect(scrolls()).toHaveLength(0);
	});

	it("a thumb press followed by a drag scrolls, and wheel is ignored while dragging", async () => {
		const { thumb, canvas } = await mount({ historySize: 100, displayOffset: 50 });
		fireEvent.mouseDown(thumb, { button: 0, clientY: 100 });
		const e = wheel(canvas, { deltaY: -60 });
		expect(e.defaultPrevented).toBe(true);
		expect(scrolls()).toHaveLength(0);
		fireEvent.mouseMove(document, { clientY: 140 });
		fireEvent.mouseUp(document, { button: 0, clientY: 140 });
		await vi.waitFor(() => expect(scrolls().length).toBeGreaterThan(0));
	});

	it("a drag move without a prior thumb press is ignored", async () => {
		await mount({ historySize: 100, displayOffset: 50 });
		fireEvent.mouseMove(document, { clientY: 140 });
		expect(scrolls()).toHaveLength(0);
	});
});
