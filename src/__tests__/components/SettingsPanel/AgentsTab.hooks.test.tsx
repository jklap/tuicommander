import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mockInvoke } from "../../mocks/tauri";

const h = vi.hoisted(() => ({
	settings: {
		state: { suggestFollowups: false, intentTabTitle: true, progressTracking: true } as Record<string, unknown>,
		enabled: true,
		toggleAgent: vi.fn(),
	},
	editorAdd: vi.fn(),
	toastAdd: vi.fn(),
}));

vi.mock("../../../stores/settings", () => ({
	settingsStore: {
		get state() {
			return h.settings.state;
		},
		isAgentEnabled: () => h.settings.enabled,
		toggleAgent: h.settings.toggleAgent,
	},
}));
vi.mock("../../../stores/repositories", () => ({
	repositoriesStore: { state: { activeRepoPath: "/repo" } },
}));
vi.mock("../../../stores/editorTabs", () => ({ editorTabsStore: { add: h.editorAdd } }));
vi.mock("../../../stores/toasts", async (original) => {
	const actual = await original<typeof import("../../../stores/toasts")>();
	return { ...actual, toastsStore: { ...actual.toastsStore, add: h.toastAdd } };
});

import type { AgentType } from "../../../agents";
import { AgentRow } from "../../../components/SettingsPanel/tabs/AgentsTab";
import { AgentConfigProvider } from "../../../components/SettingsPanel/tabs/agentConfigContext";
import { createAgentConfigsStore } from "../../../stores/agentConfigs";

type Cfg = { name: string; command: string; args: string[]; env: Record<string, string>; is_default: boolean };

function mockBackend(
	opts: { mcp?: Record<string, unknown> | null; hook?: string; denied?: string[]; fail?: string[] } = {},
) {
	mockInvoke.mockReset().mockImplementation(async (cmd: string) => {
		if (opts.fail?.includes(cmd)) throw new Error(`${cmd} failed`);
		if (cmd === "get_agent_mcp_status")
			return opts.mcp === undefined
				? { supported: true, installed: true, config_path: "/c", shared_settings_file: false }
				: opts.mcp;
		if (cmd === "get_agent_hook_state") return opts.hook ?? "notInstalled";
		if (cmd === "load_config") return { mcp_capabilities: { denied: opts.denied ?? [] } };
		if (cmd === "get_agent_config_path") return "/home/x/.claude.json";
		return undefined;
	});
}

async function mount(agentType: AgentType = "claude", configs: Cfg[] = [], detection?: Record<string, unknown>) {
	const save = vi.fn().mockResolvedValue(undefined);
	const store = createAgentConfigsStore({
		load: vi.fn().mockResolvedValue({ agents: { [agentType]: { run_configs: structuredClone(configs) } } }),
		save,
	});
	await store.hydrate();
	const onExpand = vi.fn();
	const view = render(() => (
		<AgentConfigProvider value={store}>
			<AgentRow
				agentType={agentType}
				onExpand={onExpand}
				detection={(detection as never) ?? { type: agentType, available: true, path: "/bin/x", version: "9.9.9" }}
			/>
		</AgentConfigProvider>
	));
	return { ...view, store, save, onExpand };
}

async function expand(view: Awaited<ReturnType<typeof mount>>) {
	fireEvent.click(view.getAllByRole("button")[0]);
	await waitFor(() => expect(view.getByText("Run Configurations")).toBeTruthy());
}

describe("AgentRow hooks branches", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		h.settings.enabled = true;
		mockBackend();
	});
	afterEach(() => cleanup());

	describe("hooks (codex)", () => {
		it("renders hook state badges and toggles global hook installation", async () => {
			for (const [state, label] of [
				["installed", "Hooks installed"],
				["outdated", "Hooks: re-enable"],
				["reviewRequired", "Hooks: review in /hooks"],
			] as const) {
				cleanup();
				mockBackend({ hook: state });
				const v = await mount("codex", []);
				await expand(v);
				await waitFor(() => expect(v.getByText(label)).toBeTruthy());
			}
			cleanup();
			mockBackend({ hook: "notInstalled" });
			const v = await mount("codex", []);
			await expand(v);
			await waitFor(() => expect(v.getByText("Install hooks globally")).toBeTruthy());
			fireEvent.click(v.getByText("Install hooks globally"));
			await waitFor(() =>
				expect(mockInvoke).toHaveBeenCalledWith("set_agent_hook_instrumentation", {
					agentType: "codex",
					enabled: true,
				}),
			);
			await waitFor(() => expect(v.store.getHookInstrumentation("codex")).toBe(true));
		});

		it("toasts when the hook toggle or native status toggle fails", async () => {
			mockBackend({
				hook: "notInstalled",
				fail: ["set_agent_hook_instrumentation", "set_agent_native_status_signals"],
			});
			const v = await mount("codex", []);
			await expand(v);
			await waitFor(() => expect(v.getByText("Install hooks globally")).toBeTruthy());
			fireEvent.click(v.getByText("Install hooks globally"));
			await waitFor(() =>
				expect(h.toastAdd).toHaveBeenCalledWith("Hook setting failed", expect.any(String), "error", true),
			);
			const native = v
				.getByText("Native status signals")
				.closest("div")
				?.parentElement?.querySelector('[role="switch"]') as HTMLElement | null;
			if (native) {
				fireEvent.click(native);
				await waitFor(() =>
					expect(h.toastAdd).toHaveBeenCalledWith("Status signal setting failed", expect.any(String), "error", true),
				);
			}
		});
	});
});
