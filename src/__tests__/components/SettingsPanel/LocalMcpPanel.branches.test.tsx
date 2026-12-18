import { cleanup, fireEvent, render } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { saveField, clipboard, logger } = vi.hoisted(() => ({
	saveField: vi.fn<(updater: (c: Record<string, unknown>) => void) => Promise<boolean>>(),
	clipboard: vi.fn<(text: string) => Promise<void>>(),
	logger: { warn: vi.fn(), error: vi.fn(), info: vi.fn(), debug: vi.fn() },
}));

vi.mock("../../../stores/ui", async () => {
	const { createStore } = await import("solid-js/store");
	const [state, setState] = createStore({ settingsExpertMode: true });
	return {
		uiStore: { state, setSettingsExpertMode: vi.fn((e: boolean) => setState("settingsExpertMode", e)) },
	};
});
vi.mock("../../../stores/appLogger", () => ({ appLogger: logger }));
vi.mock("../../../utils/clipboard", () => ({ writeClipboard: clipboard }));
vi.mock("../../../components/SettingsPanel/tabs/services/servicesShared", async (importOriginal) => ({
	...(await importOriginal<typeof import("../../../components/SettingsPanel/tabs/services/servicesShared")>()),
	saveConfigField: saveField,
}));
vi.mock("../../../components/SettingsPanel/tabs/services/McpAuditPanel", () => ({
	McpAuditPanel: () => <div data-testid="audit-panel" />,
}));
vi.mock("../../../components/SettingsPanel/tabs/services/McpUsagePanel", () => ({
	McpUsagePanel: () => <div data-testid="usage-panel" />,
}));
vi.mock("../../../components/SettingsPanel/tabs/services/UpstreamMcpPanel", () => ({
	UpstreamMcpPanel: () => <div />,
}));

import { copyMcpSnippet, LocalMcpPanel } from "../../../components/SettingsPanel/tabs/services/LocalMcpPanel";
// Backend replies go through the shared Tauri seam: in Tauri mode rpc() reaches mockInvoke.
import { mockInvoke as rpc } from "../../mocks/tauri";

const cap = (name: string, extra: Record<string, unknown> = {}) => ({
	name,
	title: name,
	description: `${name} help`,
	domain: name,
	parent: null,
	section: "always",
	...extra,
});

type Cfg = Record<string, unknown>;

function setup(opts: { status?: unknown; config?: Cfg | Error; bridge?: unknown | Error }) {
	vi.mocked(rpc).mockImplementation((command: string) => {
		if (command === "get_mcp_status")
			return Promise.resolve(
				"status" in opts ? opts.status : { running: true, native_capabilities: [cap("session"), cap("settings")] },
			);
		if (command === "load_config") {
			if (opts.config instanceof Error) return Promise.reject(opts.config);
			return Promise.resolve(opts.config ?? { mcp_capabilities: { denied: [], migration_unknown_tools: [] } });
		}
		if (command === "get_mcp_bridge_info") {
			return opts.bridge instanceof Error
				? Promise.reject(opts.bridge)
				: Promise.resolve(opts.bridge ?? { bridge_path: "/bin/tuic-bridge", config_snippet: "{snippet}" });
		}
		if (command === "get_relay_status") return Promise.resolve({ connected: false });
		return Promise.resolve(undefined);
	});
}

async function mount() {
	const view = render(() => <LocalMcpPanel />);
	await vi.advanceTimersByTimeAsync(0);
	return view;
}

describe("copyMcpSnippet", () => {
	beforeEach(() => vi.clearAllMocks());

	it("returns true when the clipboard write succeeds", async () => {
		clipboard.mockResolvedValueOnce();
		expect(await copyMcpSnippet("x")).toBe(true);
		expect(clipboard).toHaveBeenCalledWith("x");
	});

	it("returns false and logs when it fails", async () => {
		clipboard.mockRejectedValueOnce(new Error("denied"));
		expect(await copyMcpSnippet("x")).toBe(false);
		expect(logger.warn).toHaveBeenCalledWith("settings", "Clipboard write failed", { error: "Error: denied" });
	});
});

describe("LocalMcpPanel branches", () => {
	beforeEach(() => {
		vi.useFakeTimers();
		vi.clearAllMocks();
		saveField.mockResolvedValue(true);
		clipboard.mockResolvedValue();
	});
	afterEach(() => {
		cleanup();
		vi.clearAllTimers();
		vi.useRealTimers();
	});

	it("shows Starting... until the server reports running", async () => {
		setup({ status: { running: false, native_capabilities: [] } });
		const view = await mount();
		expect(view.getByText("Starting...")).toBeTruthy();
		view.unmount();
	});

	it("shows Running when the server is up", async () => {
		setup({});
		const view = await mount();
		expect(view.getByText("Running")).toBeTruthy();
		view.unmount();
	});

	it("a failing load_config is logged and the capability list stays hidden", async () => {
		setup({ config: new Error("nope") });
		const view = await mount();
		expect(logger.warn).toHaveBeenCalledWith(
			"config",
			expect.stringContaining("native tool config"),
			expect.any(Error),
		);
		expect(view.queryByText("Capabilities")).toBeNull();
		view.unmount();
	});

	it("a status poll with no native_capabilities renders no capability rows", async () => {
		setup({ status: { running: true } });
		const view = await mount();
		expect(view.getByText("Capabilities")).toBeTruthy();
		expect(view.queryByRole("checkbox", { name: "session" })).toBeNull();
		view.unmount();
	});

	it("config defaults: call audit off, usage rollup on", async () => {
		setup({});
		const view = await mount();
		expect(view.queryByTestId("audit-panel")).toBeNull();
		expect(view.getByTestId("usage-panel")).toBeTruthy();
		view.unmount();
	});

	it("config values opt into the audit panel and out of usage", async () => {
		setup({
			config: {
				mcp_capabilities: { denied: [], migration_unknown_tools: [] },
				mcp_call_audit_enabled: true,
				mcp_usage_rollup_enabled: false,
				collapse_tools: true,
				settings_mcp_enabled: true,
			},
		});
		const view = await mount();
		expect(view.getByTestId("audit-panel")).toBeTruthy();
		expect(view.queryByTestId("usage-panel")).toBeNull();
		expect((view.getByRole("checkbox", { name: /Collapse tools/ }) as HTMLInputElement).checked).toBe(true);
		expect((view.getByRole("checkbox", { name: "settings" }) as HTMLInputElement).checked).toBe(true);
		view.unmount();
	});

	it("the audit toggle shows the panel after a successful save and stores the flag", async () => {
		setup({});
		const view = await mount();
		fireEvent.click(view.container.querySelector("[data-setting-id='app.mcp_call_audit_enabled']") as HTMLInputElement);
		await vi.advanceTimersByTimeAsync(0);
		expect(view.getByTestId("audit-panel")).toBeTruthy();
		const cfg: Cfg = {};
		saveField.mock.calls[0][0](cfg);
		expect(cfg.mcp_call_audit_enabled).toBe(true);
		view.unmount();
	});

	it("a failed audit save leaves the panel hidden", async () => {
		setup({});
		saveField.mockResolvedValueOnce(false);
		const view = await mount();
		fireEvent.click(view.container.querySelector("[data-setting-id='app.mcp_call_audit_enabled']") as HTMLInputElement);
		await vi.advanceTimersByTimeAsync(0);
		expect(view.queryByTestId("audit-panel")).toBeNull();
		view.unmount();
	});

	it("turning usage counting off hides the panel after a successful save", async () => {
		setup({});
		const view = await mount();
		fireEvent.click(
			view.container.querySelector("[data-setting-id='app.mcp_usage_rollup_enabled']") as HTMLInputElement,
		);
		await vi.advanceTimersByTimeAsync(0);
		expect(view.queryByTestId("usage-panel")).toBeNull();
		const cfg: Cfg = {};
		saveField.mock.calls[0][0](cfg);
		expect(cfg.mcp_usage_rollup_enabled).toBe(false);
		view.unmount();
	});

	it("a failed usage save keeps the panel", async () => {
		setup({});
		saveField.mockResolvedValueOnce(false);
		const view = await mount();
		fireEvent.click(
			view.container.querySelector("[data-setting-id='app.mcp_usage_rollup_enabled']") as HTMLInputElement,
		);
		await vi.advanceTimersByTimeAsync(0);
		expect(view.getByTestId("usage-panel")).toBeTruthy();
		view.unmount();
	});

	it("the settings capability saves settings_mcp_enabled, not a denial", async () => {
		setup({});
		const view = await mount();
		fireEvent.click(view.getByRole("checkbox", { name: "settings" }));
		await vi.advanceTimersByTimeAsync(0);
		const cfg: Cfg = {};
		saveField.mock.calls[0][0](cfg);
		expect(cfg).toEqual({ settings_mcp_enabled: true });
		view.unmount();
	});

	it("a normal capability toggle saves the denied list", async () => {
		setup({});
		const view = await mount();
		fireEvent.click(view.getByRole("checkbox", { name: "session" }));
		await vi.advanceTimersByTimeAsync(0);
		const cfg = { mcp_capabilities: { denied: [] as string[] } };
		saveField.mock.calls[0][0](cfg as unknown as Cfg);
		expect(cfg.mcp_capabilities.denied).toEqual(["session"]);
		view.unmount();
	});

	it("the collapse-tools switch saves collapse_tools", async () => {
		setup({});
		const view = await mount();
		fireEvent.click(view.getByRole("checkbox", { name: /Collapse tools/ }));
		await vi.advanceTimersByTimeAsync(0);
		const cfg: Cfg = {};
		saveField.mock.calls[0][0](cfg);
		expect(cfg.collapse_tools).toBe(true);
		view.unmount();
	});

	it("a child capability whose parent name is unknown falls back to the parent name in its hint", async () => {
		setup({
			status: {
				running: true,
				native_capabilities: [
					cap("kid", { parent: "ghost-parent", domain: "x", section: "rare" }),
					cap("p", { domain: "x", section: "rare" }),
				],
			},
			config: { mcp_capabilities: { denied: ["ghost-parent"], migration_unknown_tools: [] } },
		});
		const view = await mount();
		// "kid" has a parent so it is rendered only as a child of a same-domain parent.
		expect(view.getByText(/Enable ghost-parent to change this capability/)).toBeTruthy();
		view.unmount();
	});

	describe("manual bridge configuration disclosure", () => {
		it("opens, fetches once, copies with a transient Copied label and closes", async () => {
			setup({});
			const view = await mount();
			fireEvent.click(view.getByText("Manual MCP configuration"));
			await vi.advanceTimersByTimeAsync(0);
			expect(view.getByText("/bin/tuic-bridge")).toBeTruthy();
			expect(view.getByText("{snippet}")).toBeTruthy();
			fireEvent.click(view.getByText("Copy"));
			await vi.advanceTimersByTimeAsync(0);
			expect(clipboard).toHaveBeenCalledWith("{snippet}");
			expect(view.getByText("Copied")).toBeTruthy();
			await vi.advanceTimersByTimeAsync(2000);
			expect(view.getByText("Copy")).toBeTruthy();

			fireEvent.click(view.getByText("Manual MCP configuration"));
			expect(view.queryByText("/bin/tuic-bridge")).toBeNull();
			fireEvent.click(view.getByText("Manual MCP configuration"));
			await vi.advanceTimersByTimeAsync(0);
			expect(vi.mocked(rpc).mock.calls.filter(([c]) => c === "get_mcp_bridge_info")).toHaveLength(1);
			expect(view.getByText("/bin/tuic-bridge")).toBeTruthy();
			view.unmount();
		});

		it("a clipboard failure does not show Copied", async () => {
			setup({});
			clipboard.mockRejectedValueOnce(new Error("denied"));
			const view = await mount();
			fireEvent.click(view.getByText("Manual MCP configuration"));
			await vi.advanceTimersByTimeAsync(0);
			fireEvent.click(view.getByText("Copy"));
			await vi.advanceTimersByTimeAsync(0);
			expect(view.queryByText("Copied")).toBeNull();
			view.unmount();
		});

		it("a failed bridge-info fetch is logged and nothing is shown", async () => {
			setup({ bridge: new Error("no bridge") });
			const view = await mount();
			fireEvent.click(view.getByText("Manual MCP configuration"));
			await vi.advanceTimersByTimeAsync(0);
			expect(logger.warn).toHaveBeenCalledWith("config", "Failed to fetch bridge info", expect.any(Error));
			expect(view.queryByText("Copy")).toBeNull();
			view.unmount();
		});
	});
});
