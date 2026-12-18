import { cleanup, fireEvent, render } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { recordedConfig } from "../../fixtures/recordedConfig";
import { registerTauriCommand } from "../../mocks/tauri";

const { mockWriteClipboard } = vi.hoisted(() => ({
	mockWriteClipboard: vi.fn().mockResolvedValue(undefined),
}));

vi.mock("../../../utils/clipboard", () => ({ writeClipboard: mockWriteClipboard }));

import { TerminalTab } from "../../../components/SettingsPanel/tabs/TerminalTab";
import { settingsStore } from "../../../stores/settings";

type IOCallback = (entries: { isIntersecting: boolean }[]) => void;

interface FakeCtx {
	font: string;
	fillStyle: string;
	fillRect: ReturnType<typeof vi.fn>;
	fillText: ReturnType<typeof vi.fn>;
	scale: ReturnType<typeof vi.fn>;
	beginPath: ReturnType<typeof vi.fn>;
	moveTo: ReturnType<typeof vi.fn>;
	lineTo: ReturnType<typeof vi.fn>;
	closePath: ReturnType<typeof vi.fn>;
	fill: ReturnType<typeof vi.fn>;
	measureText: ReturnType<typeof vi.fn>;
}

function makeCtx(metrics: Record<string, number | undefined>): FakeCtx {
	return {
		font: "",
		fillStyle: "",
		fillRect: vi.fn(),
		fillText: vi.fn(),
		scale: vi.fn(),
		beginPath: vi.fn(),
		moveTo: vi.fn(),
		lineTo: vi.fn(),
		closePath: vi.fn(),
		fill: vi.fn(),
		measureText: vi.fn(() => ({ width: 8, ...metrics })),
	};
}

let ioCallbacks: IOCallback[] = [];

async function flushMicrotasks() {
	await Promise.resolve();
	await Promise.resolve();
}

describe("TerminalTab preview canvas and misc branches", () => {
	let ctx: FakeCtx | null;
	let getContextSpy: ReturnType<typeof vi.spyOn>;

	beforeEach(async () => {
		vi.clearAllMocks();
		ioCallbacks = [];
		registerTauriCommand("load_config", () => recordedConfig({}));
		registerTauriCommand("clear_saved_scrollback", () => undefined);
		vi.stubGlobal(
			"IntersectionObserver",
			class {
				constructor(cb: IOCallback) {
					ioCallbacks.push(cb);
				}
				observe() {}
				disconnect() {}
			},
		);
		ctx = makeCtx({ fontBoundingBoxAscent: 10, fontBoundingBoxDescent: 4 });
		getContextSpy = vi
			.spyOn(HTMLCanvasElement.prototype, "getContext")
			.mockImplementation((() => ctx) as unknown as typeof HTMLCanvasElement.prototype.getContext);
		await settingsStore.hydrate();
	});

	afterEach(() => {
		cleanup();
		getContextSpy.mockRestore();
		vi.unstubAllGlobals();
		vi.useRealTimers();
	});

	it("paints the preview with powerline glyphs, a bold span and the configured block cursor", async () => {
		settingsStore.setCursorStyle("block");
		render(() => <TerminalTab />);
		await flushMicrotasks();
		expect(ctx?.scale).toHaveBeenCalled();
		expect(ctx?.fillText).toHaveBeenCalled();
		// Bold spans switch the font to weight 700.
		expect(ctx?.font).toBeTruthy();
	});

	it.each(["bar", "underline"] as const)("paints a %s cursor", async (style) => {
		settingsStore.setCursorStyle(style);
		render(() => <TerminalTab />);
		await flushMicrotasks();
		const rects = ctx?.fillRect.mock.calls ?? [];
		const last = rects.at(-1) as number[];
		if (style === "bar") expect(last[2]).toBe(2);
		else expect(last[3]).toBe(2);
	});

	it("falls back to actualBoundingBox metrics, then to size-derived ones", async () => {
		ctx = makeCtx({ actualBoundingBoxAscent: 9, actualBoundingBoxDescent: 3 });
		const first = render(() => <TerminalTab />);
		await flushMicrotasks();
		expect(ctx.fillText).toHaveBeenCalled();
		first.unmount();
		ctx = makeCtx({});
		render(() => <TerminalTab />);
		await flushMicrotasks();
		expect(ctx.fillText).toHaveBeenCalled();
	});

	it("does not throw when the canvas has no 2d context", async () => {
		ctx = null;
		const { container } = render(() => <TerminalTab />);
		await flushMicrotasks();
		expect(container.querySelector("canvas")).not.toBeNull();
	});

	it("repaints with a different theme and uses devicePixelRatio fallback of 1", async () => {
		vi.stubGlobal("devicePixelRatio", 0);
		render(() => <TerminalTab />);
		await flushMicrotasks();
		const calls = ctx?.scale.mock.calls.length ?? 0;
		expect(ctx?.scale).toHaveBeenCalledWith(1, 1);
		settingsStore.setTheme("nonexistent-theme-key");
		await flushMicrotasks();
		expect(ctx?.scale.mock.calls.length ?? 0).toBeGreaterThan(calls);
	});

	it("falls back to monospace when the configured font family is unknown", async () => {
		settingsStore.setFont("not-a-real-font" as never);
		render(() => <TerminalTab />);
		await flushMicrotasks();
		expect(ctx?.font).toMatch(/monospace$/);
		settingsStore.setFont("JetBrains Mono");
	});

	it("blinks the cursor while intersecting and stops when scrolled out of view", async () => {
		vi.useFakeTimers();
		render(() => <TerminalTab />);
		await flushMicrotasks();
		const cb = ioCallbacks[0];
		expect(cb).toBeDefined();
		const before = ctx?.scale.mock.calls.length ?? 0;
		cb([{ isIntersecting: true }]);
		// second start is a no-op (timer already running)
		cb([{ isIntersecting: true }]);
		vi.advanceTimersByTime(530);
		await flushMicrotasks();
		const afterBlink = ctx?.scale.mock.calls.length ?? 0;
		expect(afterBlink).toBeGreaterThan(before);
		cb([{ isIntersecting: false }]);
		// stopping twice is safe
		cb([{ isIntersecting: false }]);
		vi.advanceTimersByTime(2000);
		await flushMicrotasks();
		expect(ctx?.scale.mock.calls.length ?? 0).toBe(afterBlink);
	});

	it("shows 'Cleared' after clearing scrollback, then hides it again", async () => {
		vi.useFakeTimers();
		const { getByText, queryByText } = render(() => <TerminalTab />);
		fireEvent.click(getByText("Clear saved scrollback"));
		await flushMicrotasks();
		expect(queryByText("Cleared")).not.toBeNull();
		vi.advanceTimersByTime(3100);
		expect(queryByText("Cleared")).toBeNull();
	});

	it("swallows a failing clear_saved_scrollback", async () => {
		registerTauriCommand("clear_saved_scrollback", () => Promise.reject(new Error("nope")));
		const { getByText, queryByText } = render(() => <TerminalTab />);
		fireEvent.click(getByText("Clear saved scrollback"));
		await flushMicrotasks();
		expect(queryByText("Cleared")).toBeNull();
	});

	it("swallows a failing clipboard write for a snippet copy", async () => {
		mockWriteClipboard.mockRejectedValueOnce(new Error("denied"));
		const { getAllByText, queryByText } = render(() => <TerminalTab />);
		fireEvent.click(getAllByText("Copy")[0]);
		await flushMicrotasks();
		expect(queryByText("Copied!")).toBeNull();
	});

	it("resets the Copied! label after the timeout and re-copy restarts it", async () => {
		vi.useFakeTimers();
		const { getAllByText, queryByText } = render(() => <TerminalTab />);
		fireEvent.click(getAllByText("Copy")[0]);
		await flushMicrotasks();
		expect(queryByText("Copied!")).not.toBeNull();
		fireEvent.click(getAllByText("Copy")[0] ?? getAllByText("Copied!")[0]);
		await flushMicrotasks();
		vi.advanceTimersByTime(2100);
		expect(queryByText("Copied!")).toBeNull();
	});

	describe("custom env entry via keyboard", () => {
		let spy: ReturnType<typeof vi.spyOn>;
		beforeEach(() => {
			spy = vi.spyOn(settingsStore, "setCustomPtyEnv").mockImplementation(() => {});
		});
		afterEach(() => spy.mockRestore());

		it("Enter in either input adds the pair; other keys do not; typing clears an error", () => {
			const { container, getByText } = render(() => <TerminalTab />);
			const [keyInput, valInput] = Array.from(
				container.querySelectorAll<HTMLInputElement>('input[data-setting-id="app.custom_pty_env"]'),
			);
			// Blank key + Enter: silently ignored.
			fireEvent.keyDown(keyInput, { key: "Enter" });
			expect(spy).not.toHaveBeenCalled();
			// Invalid key surfaces an error, typing clears it.
			fireEvent.input(keyInput, { target: { value: "1BAD" } });
			fireEvent.keyDown(keyInput, { key: "Enter" });
			expect(container.textContent).toContain("Must start with a letter or underscore");
			fireEvent.input(keyInput, { target: { value: "GOOD_KEY" } });
			expect(container.textContent).not.toContain("Must start with a letter or underscore");
			fireEvent.keyDown(keyInput, { key: "a" });
			expect(spy).not.toHaveBeenCalled();
			fireEvent.input(valInput, { target: { value: "v" } });
			fireEvent.keyDown(valInput, { key: "x" });
			expect(spy).not.toHaveBeenCalled();
			fireEvent.keyDown(valInput, { key: "Enter" });
			expect(spy).toHaveBeenCalledWith([...settingsStore.state.customPtyEnv, { key: "GOOD_KEY", value: "v" }]);
			expect(keyInput.value).toBe("");
			expect(getByText("Add")).toBeTruthy();
		});
	});
});
