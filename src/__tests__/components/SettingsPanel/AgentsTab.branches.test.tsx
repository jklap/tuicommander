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

type Cfg = {
	name: string;
	command: string;
	args: string[];
	env: Record<string, string>;
	is_default: boolean;
	model?: string;
	when_to_use?: string;
};

const CFGS: Cfg[] = [
	{
		name: "alpha",
		command: "claude",
		args: ["--dangerously-bypass-approvals-and-sandbox"],
		env: { A: "1" },
		is_default: true,
		model: "opus",
		when_to_use: "always",
	},
	{
		name: "beta",
		command: "claude",
		args: ["--x", "--", "--dangerously-bypass-approvals-and-sandbox"],
		env: {},
		is_default: false,
	},
];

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

async function mount(agentType: AgentType = "claude", configs: Cfg[] = CFGS, detection?: Record<string, unknown>) {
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

describe("AgentRow branches", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		h.settings.enabled = true;
		h.settings.state = { suggestFollowups: false, intentTabTitle: true, progressTracking: true };
		mockBackend();
	});
	afterEach(() => cleanup());

	it("shows Disabled for an enabled-less agent, Not found when undetected, and omits version", async () => {
		h.settings.enabled = false;
		const a = await mount("claude");
		expect(a.getByText("Disabled")).toBeTruthy();
		cleanup();
		const b = await mount("claude", [], { type: "claude", available: false });
		expect(b.getByText("Not found")).toBeTruthy();
		expect(b.queryByText("9.9.9")).toBeNull();
		cleanup();
		h.settings.enabled = true;
		const c = await mount("claude");
		expect(c.getByText("Available")).toBeTruthy();
		expect(c.getByText("9.9.9")).toBeTruthy();
	});

	it("expanding calls onExpand and collapsing again hides the body", async () => {
		const v = await mount();
		await expand(v);
		expect(v.onExpand).toHaveBeenCalledWith("claude");
		fireEvent.click(v.getAllByRole("button")[0]);
		expect(v.queryByText("Run Configurations")).toBeNull();
	});

	it("renders run config rows with bypass badge only when the flag precedes `--`, env badge and default badge", async () => {
		const v = await mount();
		await expand(v);
		expect(v.getAllByLabelText("Approvals and sandbox bypassed")).toHaveLength(1);
		expect(v.getByText("1 env")).toBeTruthy();
		expect(v.getByText("Default")).toBeTruthy();
		// Only the non-default config offers "Set Default".
		expect(v.getAllByText("Set Default")).toHaveLength(1);
	});

	it("shows the empty-state hint when there are no run configs", async () => {
		const v = await mount("claude", []);
		await expand(v);
		expect(v.getByText(/No custom run configurations/)).toBeTruthy();
	});

	it("Set Default moves the default flag", async () => {
		const v = await mount();
		await expand(v);
		fireEvent.click(v.getByText("Set Default"));
		await waitFor(() => expect(v.store.getRunConfigs("claude")[1].is_default).toBe(true));
	});

	it("edit config: prefilled, duplicate name blocks save, empty name blocks save, Enter saves, Cancel closes", async () => {
		const v = await mount();
		await expand(v);
		fireEvent.click(v.getAllByTitle("More actions")[0]);
		fireEvent.click(v.getByText("Edit"));
		const name = v.getByLabelText("Configuration name") as HTMLInputElement;
		expect(name.value).toBe("alpha");
		expect((v.getByLabelText("Model") as HTMLInputElement).value).toBe("opus");

		// Duplicate of the other row: error + Save disabled; Enter does nothing.
		fireEvent.input(name, { target: { value: "BETA" } });
		expect(v.getByText(/already exists/)).toBeTruthy();
		expect((v.getByText("Save") as HTMLButtonElement).disabled).toBe(true);
		fireEvent.keyDown(name, { key: "Enter" });
		expect(v.store.getRunConfigs("claude")[0].name).toBe("alpha");

		// Empty name.
		fireEvent.input(name, { target: { value: "  " } });
		expect((v.getByText("Save") as HTMLButtonElement).disabled).toBe(true);
		fireEvent.keyDown(name, { key: "Enter" });
		expect(v.store.getRunConfigs("claude")[0].name).toBe("alpha");

		// Escape closes.
		fireEvent.keyDown(name, { key: "Escape" });
		expect(v.queryByLabelText("Configuration name")).toBeNull();

		// Re-open, clear optional fields, change command to blank (keeps old), save via Enter.
		fireEvent.click(v.getAllByTitle("More actions")[0]);
		fireEvent.click(v.getByText("Edit"));
		fireEvent.input(v.getByLabelText("Configuration name"), { target: { value: "alpha2" } });
		fireEvent.input(v.getByLabelText("Command (binary)"), { target: { value: " " } });
		fireEvent.input(v.getByLabelText("Model"), { target: { value: "" } });
		fireEvent.input(v.getByLabelText("Raw arguments (advanced)"), { target: { value: "--foo bar" } });
		fireEvent.keyDown(v.getByLabelText("Raw arguments (advanced)"), { key: "Enter" });
		await waitFor(() => expect(v.store.getRunConfigs("claude")[0].name).toBe("alpha2"));
		const saved = v.store.getRunConfigs("claude")[0];
		expect(saved.command).toBe("claude");
		expect(saved.args).toEqual(["--foo", "bar"]);
		expect(saved.model).toBeUndefined();
	});

	it("edit config: Cancel button and Escape in args field close the editor", async () => {
		const v = await mount();
		await expand(v);
		fireEvent.click(v.getAllByTitle("More actions")[0]);
		fireEvent.click(v.getByText("Edit"));
		fireEvent.keyDown(v.getByLabelText("Raw arguments (advanced)"), { key: "Escape" });
		expect(v.queryByLabelText("Configuration name")).toBeNull();
		fireEvent.click(v.getAllByTitle("More actions")[0]);
		fireEvent.click(v.getByText("Edit"));
		fireEvent.click(v.getByText("Cancel"));
		expect(v.queryByLabelText("Configuration name")).toBeNull();
	});

	it("delete removes the config and the menu closes on outside mousedown", async () => {
		const v = await mount();
		await expand(v);
		fireEvent.click(v.getAllByTitle("More actions")[0]);
		expect(v.getByText("Delete")).toBeTruthy();
		fireEvent.mouseDown(document.body);
		expect(v.queryByText("Delete")).toBeNull();
		fireEvent.click(v.getAllByTitle("More actions")[1]);
		fireEvent.click(v.getByText("Delete"));
		await waitFor(() => expect(v.store.getRunConfigs("claude")).toHaveLength(1));
	});

	it("env editor: add/update/remove rows, duplicate keys block save, valid save persists", async () => {
		const v = await mount();
		await expand(v);
		fireEvent.click(v.getAllByTitle("Edit environment variables")[0]);
		expect((v.getAllByLabelText("KEY")[0] as HTMLInputElement).value).toBe("A");
		fireEvent.click(v.getByText("+ Add"));
		const keys = () => v.getAllByLabelText("KEY") as HTMLInputElement[];
		fireEvent.input(keys()[1], { target: { value: "A" } });
		expect(v.getByText(/Duplicate env keys: A/)).toBeTruthy();
		expect((v.getByText("Save") as HTMLButtonElement).disabled).toBe(true);
		fireEvent.input(keys()[1], { target: { value: "B" } });
		fireEvent.input(v.getAllByLabelText("value")[1], { target: { value: "2" } });
		expect(v.queryByText(/Duplicate env keys/)).toBeNull();
		fireEvent.click(v.getByText("Save"));
		await waitFor(() => expect(v.store.getRunConfigs("claude")[0].env).toEqual({ A: "1", B: "2" }));

		fireEvent.click(v.getAllByTitle("Edit environment variables")[0]);
		fireEvent.click(v.getAllByTitle("Remove")[0]);
		fireEvent.click(v.getByText("Cancel"));
		expect(v.queryByLabelText("KEY")).toBeNull();
	});

	describe("add configuration form", () => {
		async function open() {
			const v = await mount();
			await expand(v);
			fireEvent.click(v.getByText("Add Configuration..."));
			return v;
		}

		it("blocks duplicate names (any agent, case-insensitive), empty names and duplicate env keys", async () => {
			const v = await open();
			const name = v.getByLabelText("Configuration name") as HTMLInputElement;
			const save = () => v.getByText("Save") as HTMLButtonElement;
			expect(save().disabled).toBe(true);
			fireEvent.keyDown(name, { key: "Enter" });
			fireEvent.input(name, { target: { value: "Alpha" } });
			expect(v.getByText(/already exists/)).toBeTruthy();
			expect(save().disabled).toBe(true);
			fireEvent.keyDown(name, { key: "Enter" });
			expect(v.store.getRunConfigs("claude")).toHaveLength(2);

			fireEvent.input(name, { target: { value: "gamma" } });
			fireEvent.click(v.getByText("+ Add"));
			fireEvent.click(v.getByText("+ Add"));
			const keys = v.getAllByLabelText("KEY");
			fireEvent.input(keys[0], { target: { value: "K" } });
			fireEvent.input(keys[1], { target: { value: "K" } });
			expect(v.getByText(/Duplicate env keys: K/)).toBeTruthy();
			expect(save().disabled).toBe(true);
			fireEvent.click(v.getAllByTitle("Remove")[1]);
			expect(v.queryByText(/Duplicate env keys/)).toBeNull();
			expect(save().disabled).toBe(false);
		});

		it("saves with trimmed fields, defaulting the command to the agent binary", async () => {
			const v = await open();
			fireEvent.input(v.getByLabelText("Configuration name"), { target: { value: " gamma " } });
			fireEvent.input(v.getByLabelText("Command (binary)"), { target: { value: "" } });
			fireEvent.input(v.getByLabelText("Model"), { target: { value: " m1 " } });
			fireEvent.input(v.getByLabelText("Raw arguments (advanced)"), { target: { value: "-a -b" } });
			fireEvent.click(v.getByText("+ Add"));
			fireEvent.input(v.getAllByLabelText("KEY")[0], { target: { value: "Z" } });
			fireEvent.input(v.getAllByLabelText("value")[0], { target: { value: "9" } });
			fireEvent.click(v.getByText("Save"));
			await waitFor(() => expect(v.queryByLabelText("Configuration name")).toBeNull());
			expect(v.store.getRunConfigs("claude")).toHaveLength(3);
			const added = v.store.getRunConfigs("claude")[2];
			expect(added.name).toBe("gamma");
			expect(added.command).toBe("claude");
			expect(added.model).toBe("m1");
			expect(added.args).toEqual(["-a", "-b"]);
			expect(added.env).toEqual({ Z: "9" });
		});

		it("Escape and Cancel close the form", async () => {
			const v = await open();
			fireEvent.keyDown(v.getByLabelText("Configuration name"), { key: "Escape" });
			expect(v.queryByLabelText("Configuration name")).toBeNull();
			fireEvent.click(v.getByText("Add Configuration..."));
			fireEvent.click(v.getByText("Cancel"));
			expect(v.queryByLabelText("Configuration name")).toBeNull();
		});
	});

	describe("backend interactions", () => {
		it("Enabled switch toggles the agent", async () => {
			const v = await mount();
			await expand(v);
			fireEvent.click(v.getAllByRole("switch")[0]);
			expect(h.settings.toggleAgent).toHaveBeenCalledWith("claude");
		});

		it("Edit Agent Config opens the config path in an editor tab", async () => {
			const v = await mount();
			await expand(v);
			fireEvent.click(v.getByText("Edit Agent Config"));
			await waitFor(() =>
				expect(h.editorAdd).toHaveBeenCalledWith("/repo", "/home/x/.claude.json", undefined, {
					externalEditable: true,
				}),
			);
		});

		it("Edit Agent Config does nothing for a null path and toasts on failure", async () => {
			mockInvoke.mockImplementation(async (cmd: string) => {
				if (cmd === "get_agent_config_path") return null;
				if (cmd === "get_agent_mcp_status")
					return { supported: true, installed: true, config_path: null, shared_settings_file: false };
				if (cmd === "load_config") return {};
				return "notInstalled";
			});
			const v = await mount();
			await expand(v);
			fireEvent.click(v.getByText("Edit Agent Config"));
			await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith("get_agent_config_path", { agentType: "claude" }));
			expect(h.editorAdd).not.toHaveBeenCalled();
			mockBackend({ fail: ["get_agent_config_path"] });
			fireEvent.click(v.getByText("Edit Agent Config"));
			await waitFor(() =>
				expect(h.toastAdd).toHaveBeenCalledWith("Could not open agent config", expect.any(String), "error", true),
			);
		});

		it("MCP toggle removes when installed, installs when not, toasts on failure", async () => {
			const v = await mount();
			await expand(v);
			await waitFor(() => expect(v.getByText("Remove TUIC MCP")).toBeTruthy());
			expect(v.getByText("MCP bridge installed")).toBeTruthy();
			fireEvent.click(v.getByText("Remove TUIC MCP"));
			await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith("remove_agent_mcp", { agentType: "claude" }));

			cleanup();
			mockBackend({ mcp: { supported: true, installed: false, config_path: null, shared_settings_file: true } });
			const w = await mount();
			await expand(w);
			await waitFor(() => expect(w.getByText("Install TUIC MCP")).toBeTruthy());
			expect(w.getByText("MCP bridge not installed")).toBeTruthy();
			expect(w.getByText(/Not installed automatically/)).toBeTruthy();
			fireEvent.click(w.getByText("Install TUIC MCP"));
			await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith("install_agent_mcp", { agentType: "claude" }));

			cleanup();
			mockBackend({
				mcp: { supported: true, installed: false, config_path: null, shared_settings_file: false },
				fail: ["install_agent_mcp"],
			});
			const x = await mount();
			await expand(x);
			await waitFor(() => expect(x.getByText("Install TUIC MCP")).toBeTruthy());
			fireEvent.click(x.getByText("Install TUIC MCP"));
			await waitFor(() =>
				expect(h.toastAdd).toHaveBeenCalledWith("MCP setting failed", expect.any(String), "error", true),
			);
		});

		it("survives failing mcp status and config loads without crashing", async () => {
			mockBackend({ fail: ["get_agent_mcp_status", "load_config", "get_agent_hook_state"] });
			const v = await mount();
			await expand(v);
			await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith("load_config"));
			expect(v.queryByText("MCP bridge installed")).toBeNull();
			expect(v.getByText("Install TUIC MCP")).toBeTruthy();
		});
	});

	describe("per-agent switches", () => {
		it("progress tracking is disabled when globally off and forced unchecked", async () => {
			h.settings.state = { ...h.settings.state, progressTracking: false };
			const v = await mount();
			await expand(v);
			await waitFor(() => expect(v.getByText("Collect progress")).toBeTruthy());
			const sw = v.getByText("Collect progress").closest("label")?.querySelector("input") as HTMLInputElement;
			expect(sw.disabled).toBe(true);
			expect(sw.checked).toBe(false);
		});

		it("progress tracking follows the per-agent value when enabled globally and persists changes", async () => {
			const v = await mount();
			await expand(v);
			await waitFor(() => expect(v.getByText("Collect progress")).toBeTruthy());
			const sw = v.getByText("Collect progress").closest("label")?.querySelector("input") as HTMLInputElement;
			expect(sw.checked).toBe(true);
			fireEvent.click(sw);
			await waitFor(() => expect(v.store.getProgressTracking("claude")).toBe(false));
		});

		it("auto-retry, prevent alt screen, trust dialog switches persist", async () => {
			const v = await mount();
			await expand(v);
			const toggle = (label: string) => {
				let el: HTMLElement | null = v.getByText(label);
				while (el && !el.querySelector("input")) el = el.parentElement;
				return el?.querySelector("input") as HTMLElement;
			};
			const before = v.store.isAutoRetryEnabled("claude");
			fireEvent.click(toggle("Auto-retry on server errors"));
			await waitFor(() => expect(v.store.isAutoRetryEnabled("claude")).toBe(!before));
			const altBefore = v.store.getPreventAltScreen("claude");
			fireEvent.click(toggle("Prevent alternate screen"));
			await waitFor(() => expect(v.store.getPreventAltScreen("claude")).toBe(!altBefore));
			const trustBefore = v.store.getSkipTrustDialog("claude");
			fireEvent.click(toggle("Accept workspace trust for managed spawns"));
			await waitFor(() => expect(v.store.getSkipTrustDialog("claude")).toBe(!trustBefore));
		});

		it("idle close minutes accepts integers in range and ignores invalid values", async () => {
			const v = await mount();
			await expand(v);
			const input = v.container.querySelector(
				'input[data-setting-id="agents.agents.{key}.idle_close_minutes"]',
			) as HTMLInputElement;
			fireEvent.change(input, { target: { value: "15" } });
			await waitFor(() => expect(v.store.getIdleCloseMinutes("claude")).toBe(15));
			fireEvent.change(input, { target: { value: "5000" } });
			fireEvent.change(input, { target: { value: "-3" } });
			fireEvent.change(input, { target: { value: "2.5" } });
			expect(v.store.getIdleCloseMinutes("claude")).toBe(15);
		});

		it("headless template input writes through to the store", async () => {
			const v = await mount();
			await expand(v);
			const input = v.getByPlaceholderText(/-p "\{prompt\}" --no-input/) as HTMLInputElement;
			fireEvent.input(input, { target: { value: "claude -p {prompt}" } });
			await waitFor(() => expect(v.store.getHeadlessTemplate("claude")).toBe("claude -p {prompt}"));
		});
	});

	describe("claude env flags", () => {
		it("expands, toggles boolean flags on/off, edits enum/number/string flags and clears them", async () => {
			const v = await mount();
			await expand(v);
			expect(v.queryByText("Feature flags injected into new terminal sessions")).toBeTruthy();
			fireEvent.click(v.getByText("Environment Flags"));
			const sel = '[data-setting-id="agents.agents.{key}.env_flags.{key}"]';
			const controls = Array.from(v.container.querySelectorAll<HTMLElement>(sel));
			expect(controls.length).toBeGreaterThan(3);

			const checkbox = controls.find(
				(c) => c.getAttribute("role") === "checkbox" || (c as HTMLInputElement).type === "checkbox",
			) as HTMLInputElement;
			fireEvent.click(checkbox);
			await waitFor(() => expect(Object.keys(v.store.getEnvFlags("claude")).length).toBe(1));
			expect(v.container.querySelector('[data-type="available"]')).toBeTruthy();
			fireEvent.click(checkbox);
			await waitFor(() => expect(Object.keys(v.store.getEnvFlags("claude")).length).toBe(0));

			const select = controls.find((c) => c.tagName === "SELECT") as HTMLSelectElement | undefined;
			if (select) {
				const opt = select.options[1].value;
				fireEvent.change(select, { target: { value: opt } });
				await waitFor(() => expect(Object.values(v.store.getEnvFlags("claude"))).toContain(opt));
				fireEvent.change(select, { target: { value: "" } });
				await waitFor(() => expect(Object.keys(v.store.getEnvFlags("claude")).length).toBe(0));
			}
			for (const type of ["number", "text"]) {
				const input = controls.find((c) => (c as HTMLInputElement).type === type) as HTMLInputElement | undefined;
				if (!input) continue;
				fireEvent.input(input, { target: { value: type === "number" ? "5" : "abc" } });
				await waitFor(() =>
					expect(Object.values(v.store.getEnvFlags("claude"))).toContain(type === "number" ? "5" : "abc"),
				);
				fireEvent.input(input, { target: { value: "" } });
				await waitFor(() => expect(Object.keys(v.store.getEnvFlags("claude")).length).toBe(0));
			}
			fireEvent.click(v.getByText("Environment Flags"));
			expect(v.container.querySelector(sel)).toBeNull();
		});
	});
});
