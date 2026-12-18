import { cleanup, fireEvent, render } from "@solidjs/testing-library";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../../stores/appLogger", () => ({
	appLogger: { debug: vi.fn(), error: vi.fn(), info: vi.fn(), warn: vi.fn() },
}));
vi.mock("../../../utils/updateAppConfig", () => ({ updateAppConfig: vi.fn() }));
vi.mock("../../../stores/terminals", () => ({
	terminalsStore: { state: { terminals: {} } },
}));

import { StreamDockTab } from "../../../components/SettingsPanel/tabs/StreamDockTab";
import { appLogger } from "../../../stores/appLogger";
import { terminalsStore } from "../../../stores/terminals";
import { rpc as transportRpc } from "../../../transport";
import { updateAppConfig } from "../../../utils/updateAppConfig";
// Backend replies go through the shared Tauri seam: in Tauri mode rpc() reaches mockInvoke.
import { registerTauriCommand, mockInvoke as rpc } from "../../mocks/tauri";

const CONFIG = {
	enabled: false,
	device_serial: null as string | null,
	screen_brightness: 70,
	led_brightness: 40,
	pinned_sessions: [] as string[],
};
const STATUS = {
	enabled: true,
	running: false,
	device: null as string | null,
	last_error: null as string | null,
	restarts: 0,
};

type Responses = { config?: unknown; status?: unknown; devices?: unknown };

function respond(r: Responses) {
	vi.mocked(rpc).mockImplementation((command: string) => {
		const pick = (v: unknown) => (v instanceof Error ? Promise.reject(v) : Promise.resolve(v));
		if (command === "load_config") return pick("config" in r ? r.config : { streamdock: CONFIG });
		if (command === "streamdock_status") return pick("status" in r ? r.status : STATUS);
		if (command === "streamdock_list_devices") return pick("devices" in r ? r.devices : []);
		return Promise.resolve(undefined);
	});
}

function mutating(base = CONFIG) {
	vi.mocked(updateAppConfig).mockImplementation(async (mutate: (c: { streamdock: typeof CONFIG }) => void) => {
		const next = { streamdock: structuredClone(base) };
		mutate(next);
		return next;
	});
}

async function mount() {
	const view = render(() => <StreamDockTab />);
	await vi.advanceTimersByTimeAsync(0);
	return view;
}

describe("StreamDockTab branches", () => {
	// transport caches @tauri-apps/api/core from a dynamic import on its first rpc(); resolve it once
	// under real timers so a fake-timer mount sees its replies on the first tick.
	beforeAll(async () => {
		registerTauriCommand("streamdock_warmup", () => undefined);
		await transportRpc("streamdock_warmup");
	});
	beforeEach(() => {
		vi.useFakeTimers();
		terminalsStore.state.terminals = {};
		respond({});
	});
	afterEach(() => {
		cleanup();
		vi.clearAllTimers();
		vi.useRealTimers();
		vi.clearAllMocks();
	});

	it("an enabled status with no device yet says it is waiting", async () => {
		const view = await mount();
		expect(view.getByText("Waiting for device…")).toBeTruthy();
		expect(view.queryByText(/Reconnected/)).toBeNull();
	});

	it("running with a device shows the running dot and reconnect count", async () => {
		respond({ status: { ...STATUS, running: true, device: "M18", restarts: 3 } });
		const view = await mount();
		expect(view.getByText("Connected — M18")).toBeTruthy();
		expect(view.getByText("Reconnected 3 time(s) since enabled.")).toBeTruthy();
		expect(view.container.querySelector(".mcpStatusDot")?.className).toMatch(/\brunning\b/);
	});

	it("running without a device and an error shows the error and the error dot", async () => {
		respond({ status: { ...STATUS, running: true, device: null, last_error: "usb gone" } });
		const view = await mount();
		expect(view.getByText("usb gone")).toBeTruthy();
		expect(view.container.querySelector(".mcpStatusDot")?.className).toMatch(/\berror\b/);
	});

	it("a running status with no device and no error falls back to waiting", async () => {
		respond({ status: { ...STATUS, running: true } });
		const view = await mount();
		expect(view.getByText("Waiting for device…")).toBeTruthy();
	});

	it("an unavailable status endpoint leaves the label Unknown", async () => {
		respond({ status: new Error("404") });
		const view = await mount();
		expect(view.getByText("Unknown")).toBeTruthy();
	});

	it("a config without a streamdock section keeps the defaults", async () => {
		respond({ config: {} });
		const view = await mount();
		expect(view.getByText("Enable StreamDock integration")).toBeTruthy();
		expect(appLogger.warn).not.toHaveBeenCalled();
	});

	it("a config load failure is logged and the defaults stay", async () => {
		respond({ config: new Error("bad") });
		await mount();
		expect(appLogger.warn).toHaveBeenCalledWith("config", expect.stringContaining("Failed to load"), expect.any(Error));
	});

	it("a device list failure is logged and the empty hint shows", async () => {
		respond({ devices: new Error("usb") });
		const view = await mount();
		expect(appLogger.warn).toHaveBeenCalledWith("streamdock", expect.stringContaining("list"), expect.any(Error));
		expect(view.getByText("No StreamDock device currently detected.")).toBeTruthy();
	});

	it("lists devices, falling back to vendor:product when the serial is empty, and hides the empty hint", async () => {
		respond({
			devices: [
				{ product_name: "M18", serial_number: "SN1", vendor_id: 1, product_id: 2 },
				{ product_name: "M18", serial_number: "", vendor_id: 5, product_id: 6 },
			],
		});
		const view = await mount();
		expect(view.getByText("M18 (SN1)")).toBeTruthy();
		expect(view.getByText("M18 (5:6)")).toBeTruthy();
		expect(view.queryByText("No StreamDock device currently detected.")).toBeNull();
	});

	it("choosing a device saves its serial, choosing the first-connected option saves null", async () => {
		respond({ devices: [{ product_name: "M18", serial_number: "SN1", vendor_id: 1, product_id: 2 }] });
		mutating();
		const view = await mount();
		const select = view.container.querySelector("select") as HTMLSelectElement;
		fireEvent.change(select, { target: { value: "SN1" } });
		await vi.advanceTimersByTimeAsync(0);
		const saved = vi.mocked(updateAppConfig).mock.results[0];
		expect((await saved.value).streamdock.device_serial).toBe("SN1");
		expect(select.value).toBe("SN1");
		fireEvent.change(select, { target: { value: "" } });
		await vi.advanceTimersByTimeAsync(0);
		expect((await vi.mocked(updateAppConfig).mock.results[1].value).streamdock.device_serial).toBeNull();
	});

	it("Rescan devices re-queries and shows Scanning… while loading", async () => {
		const view = await mount();
		vi.mocked(rpc).mockClear();
		let release: (v: unknown[]) => void = () => {};
		vi.mocked(rpc).mockImplementation(
			() =>
				new Promise((res) => {
					release = res as typeof release;
				}),
		);
		fireEvent.click(view.getByText("Rescan devices"));
		await vi.advanceTimersByTimeAsync(0);
		expect(rpc).toHaveBeenCalledWith("streamdock_list_devices");
		expect(view.getByText("Scanning…")).toBeTruthy();
		release([]);
		await vi.advanceTimersByTimeAsync(0);
		expect(view.getByText("Rescan devices")).toBeTruthy();
	});

	it("the enable toggle and both brightness sliders persist their values", async () => {
		mutating();
		const view = await mount();
		const toggle = view.container.querySelector("[data-setting-id='app.streamdock.enabled']") as HTMLInputElement;
		fireEvent.click(toggle);
		await vi.advanceTimersByTimeAsync(0);
		expect((await vi.mocked(updateAppConfig).mock.results[0].value).streamdock.enabled).toBe(true);

		const screen = view.container.querySelector(
			"input[data-setting-id='app.streamdock.screen_brightness']",
		) as HTMLInputElement;
		fireEvent.input(screen, { target: { value: "30" } });
		fireEvent.change(screen, { target: { value: "30" } });
		await vi.advanceTimersByTimeAsync(0);
		expect((await vi.mocked(updateAppConfig).mock.results[1].value).streamdock.screen_brightness).toBe(30);

		const led = view.container.querySelector(
			"input[data-setting-id='app.streamdock.led_brightness']",
		) as HTMLInputElement;
		fireEvent.change(led, { target: { value: "55" } });
		await vi.advanceTimersByTimeAsync(0);
		expect((await vi.mocked(updateAppConfig).mock.results[2].value).streamdock.led_brightness).toBe(55);
	});

	it("a failed save is logged", async () => {
		vi.mocked(updateAppConfig).mockRejectedValue(new Error("disk"));
		const view = await mount();
		const toggle = view.container.querySelector("[data-setting-id='app.streamdock.enabled']") as HTMLInputElement;
		fireEvent.click(toggle);
		await vi.advanceTimersByTimeAsync(0);
		expect(appLogger.error).toHaveBeenCalledWith("config", expect.stringContaining("save"), expect.any(Error));
	});

	it("pins and unpins sessions, labelling by alias, then name, then session id; skips sessions with no id", async () => {
		terminalsStore.state.terminals = {
			a: { sessionId: "s-a", alias: "alias-a", name: "name-a" },
			b: { sessionId: "s-b", alias: null, name: "name-b" },
			c: { sessionId: "s-c", alias: null, name: null },
			d: { sessionId: null, alias: "ghost", name: "ghost" },
		} as unknown as typeof terminalsStore.state.terminals;
		respond({ config: { streamdock: { ...CONFIG, pinned_sessions: ["s-a"] } } });
		mutating({ ...CONFIG, pinned_sessions: ["s-a"] });
		const view = await mount();
		expect(view.getByText("alias-a")).toBeTruthy();
		expect(view.getByText("name-b")).toBeTruthy();
		expect(view.getByText("s-c")).toBeTruthy();
		expect(view.queryByText("ghost")).toBeNull();

		const boxFor = (text: string) =>
			view.getByText(text).parentElement?.querySelector("input[type='checkbox']") as HTMLInputElement;
		expect(boxFor("alias-a").checked).toBe(true);
		fireEvent.click(boxFor("alias-a"));
		await vi.advanceTimersByTimeAsync(0);
		expect((await vi.mocked(updateAppConfig).mock.results[0].value).streamdock.pinned_sessions).toEqual([]);
		fireEvent.click(boxFor("name-b"));
		await vi.advanceTimersByTimeAsync(0);
		expect((await vi.mocked(updateAppConfig).mock.results[1].value).streamdock.pinned_sessions).toEqual(["s-a", "s-b"]);
	});
});
