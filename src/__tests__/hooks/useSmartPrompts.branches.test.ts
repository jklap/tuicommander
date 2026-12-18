/**
 * Remaining guard/fallback branches of useSmartPrompts: friendlyError wording,
 * shellSplit escapes, output routing targets, disabled prompts, default inject
 * mode, headless agent resolution fallbacks and path fallbacks.
 */
import { createRoot } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({
	terminals: { active: null as Record<string, unknown> | null },
	repositories: {
		active: null as { path: string; activeWorkspaceId?: string } | null,
		byPath: {} as Record<string, unknown>,
	},
	agent: {
		headless: null as string | null,
		templates: {} as Record<string, string | undefined>,
		runConfigs: {} as Record<string, unknown[]>,
	},
	sendCommand: vi.fn(async () => {}),
	markAsUsed: vi.fn(),
}));

vi.mock("../../stores/toasts", () => ({ toastsStore: { add: vi.fn() } }));
vi.mock("../../stores/settings", () => ({ settingsStore: { isAcpConfigured: () => true } }));
vi.mock("../../stores/terminals", () => ({
	terminalsStore: { getActive: () => h.terminals.active, isBusy: () => false },
}));
vi.mock("../../stores/repositories", () => ({
	repositoriesStore: {
		getActive: () => h.repositories.active,
		get: (p: string) => h.repositories.byPath[p],
		getGitRevision: () => 1,
		state: { repositories: {} },
	},
}));
vi.mock("../../stores/github", () => ({ githubStore: { getBranchPrData: () => null } }));
vi.mock("../../stores/promptLibrary", () => ({
	promptLibraryStore: {
		markAsUsed: h.markAsUsed,
		processContent: async (prompt: { content: string }) => prompt.content,
	},
}));
vi.mock("../../stores/agentConfigs", () => ({
	agentConfigsStore: {
		getHeadlessAgent: () => h.agent.headless,
		getHeadlessTemplate: (t: string) => h.agent.templates[t],
		getRunConfigs: (t: string) => h.agent.runConfigs[t] ?? [],
	},
}));
vi.mock("../../utils/clipboard", () => ({ writeClipboard: vi.fn(async () => {}) }));
vi.mock("../../hooks/usePty", () => ({ usePty: () => ({ sendCommand: h.sendCommand }) }));

import { friendlyError, routeHeadlessOutput, shellSplit, useSmartPrompts } from "../../hooks/useSmartPrompts";
import { appLogger } from "../../stores/appLogger";
import type { SavedPrompt } from "../../stores/promptLibrary";
import { mockInvoke } from "../mocks/tauri";

function prompt(over: Partial<SavedPrompt> = {}): SavedPrompt {
	return {
		id: "p1",
		name: "Demo",
		content: "do it",
		category: "custom",
		isFavorite: false,
		createdAt: 1,
		updatedAt: 1,
		...over,
	} as SavedPrompt;
}

beforeEach(() => {
	vi.clearAllMocks();
	h.terminals.active = { id: "t1", cwd: "/repo" };
	h.repositories.active = { path: "/repo" };
	h.repositories.byPath = {};
	h.agent.headless = null;
	h.agent.templates = {};
	h.agent.runConfigs = {};
	mockInvoke.mockImplementation(async (cmd: string) =>
		cmd === "resolve_prompt_variables" ? { vars: {}, needed: [] } : "OUT",
	);
	vi.spyOn(appLogger, "info").mockImplementation(() => {});
	vi.spyOn(appLogger, "warn").mockImplementation(() => {});
	vi.spyOn(appLogger, "error").mockImplementation(() => {});
});

afterEach(() => {
	vi.restoreAllMocks();
});

describe("friendlyError", () => {
	it("explains a missing staged diff", () => {
		expect(friendlyError({ reason: "unresolved_variables", output: JSON.stringify(["staged_diff"]) }, "P")).toContain(
			"Stage some files first",
		);
	});

	it("lists other missing variables", () => {
		expect(friendlyError({ reason: "unresolved_variables", output: JSON.stringify(["a", "b"]) }, "P")).toBe(
			"Missing context: a, b",
		);
	});

	it("falls through to the reason when the output is not JSON", () => {
		expect(friendlyError({ reason: "unresolved_variables", output: "not json" }, "P")).toBe("unresolved_variables");
	});

	it("uses the reason, else a generic failure message naming the prompt", () => {
		expect(friendlyError({ reason: "boom" }, "P")).toBe("boom");
		expect(friendlyError({}, "P")).toBe('"P" failed');
		expect(friendlyError({ reason: "unresolved_variables" }, "P")).toBe("unresolved_variables");
	});
});

describe("shellSplit escapes", () => {
	it("treats a backslash outside quotes as escaping the next character", () => {
		expect(shellSplit("a\\ b c")).toEqual(["a b", "c"]);
	});
});

describe("routeHeadlessOutput targets", () => {
	it("ignores empty output", () => {
		routeHeadlessOutput(prompt({ outputTarget: "toast" }), "");
		expect(appLogger.info).not.toHaveBeenCalled();
	});

	it("logs a truncated toast message", () => {
		routeHeadlessOutput(prompt({ outputTarget: "toast" }), "x".repeat(600));
		expect(appLogger.info).toHaveBeenCalledWith("prompts", `Demo: ${"x".repeat(500)}`);
	});

	it("dispatches a commit-message event", () => {
		const seen: string[] = [];
		const listener = (e: Event) => seen.push((e as CustomEvent<string>).detail);
		window.addEventListener("smart-prompt:commit-message", listener);
		routeHeadlessOutput(prompt({ outputTarget: "commit-message" }), "feat: x");
		window.removeEventListener("smart-prompt:commit-message", listener);
		expect(seen).toEqual(["feat: x"]);
	});

	it("logs panel output and does nothing for an unset target", () => {
		routeHeadlessOutput(prompt({ outputTarget: "panel" }), "result");
		expect(appLogger.info).toHaveBeenCalledWith("prompts", "Demo result:\nresult");
		vi.mocked(appLogger.info).mockClear();
		routeHeadlessOutput(prompt({ outputTarget: undefined }), "result");
		expect(appLogger.info).not.toHaveBeenCalled();
	});
});

describe("useSmartPrompts guards", () => {
	it("refuses a disabled prompt in canExecute and executeSmartPrompt", async () => {
		const sp = useSmartPrompts();
		const disabled = prompt({ enabled: false });
		expect(sp.canExecute(disabled)).toEqual({ ok: false, reason: "Prompt is disabled" });
		const result = await sp.executeSmartPrompt(disabled);
		expect(result).toEqual({ ok: false, reason: "Prompt is disabled" });
		expect(appLogger.warn).toHaveBeenCalledWith("prompts", expect.stringContaining("Cannot execute"));
		expect(mockInvoke).not.toHaveBeenCalled();
	});

	it("defaults to inject mode and reports no active terminal without a session", async () => {
		const result = await useSmartPrompts().executeSmartPrompt(prompt());
		expect(result).toEqual({ ok: false, reason: "No active terminal" });
		expect(h.sendCommand).not.toHaveBeenCalled();
	});

	it("resolves checkout context from the terminal cwd when no repo is active (inside an owner)", () => {
		h.repositories.active = null;
		createRoot((dispose) => {
			const sp = useSmartPrompts();
			expect(sp.canExecute(prompt({ executionMode: "shell" })).ok).toBe(true);
			dispose();
		});
		h.terminals.active = null;
		createRoot((dispose) => {
			const sp = useSmartPrompts();
			expect(sp.canExecute(prompt({ executionMode: "shell" })).ok).toBe(true);
			dispose();
		});
	});

	it("tolerates a repo whose active workspace has no matching workspace entry", async () => {
		h.repositories.active = { path: "/repo", activeWorkspaceId: "w1" };
		h.repositories.byPath = { "/repo": { activeWorkspaceId: "w1", workspaces: {} } };
		h.terminals.active = { id: "t1", cwd: "/repo", sessionId: undefined };
		const result = await useSmartPrompts().executeSmartPrompt(prompt());
		expect(result.reason).toBe("No active terminal");
	});
});

describe("api mode path and refusal reporting", () => {
	it("runs against the caller's targetPath", async () => {
		await useSmartPrompts().executeSmartPrompt(prompt({ executionMode: "api" }), undefined, "/other");
		expect(mockInvoke).toHaveBeenCalledWith("acp_one_shot_prompt", { root: "/other", prompt: "do it" });
	});

	it("reports a single refused permission in the singular", async () => {
		mockInvoke.mockImplementation(async (cmd: string) =>
			cmd === "resolve_prompt_variables" ? { vars: {}, needed: [] } : { text: "", stopReason: "end_turn", declined: 1 },
		);
		const result = await useSmartPrompts().executeSmartPrompt(prompt({ executionMode: "api" }));
		expect(result.ok).toBe(false);
		expect(result.reason).toContain("asked for 1 permission this mode");
	});
});

describe("headless resolution fallbacks", () => {
	const headless = () => prompt({ executionMode: "headless" });

	it("fails when no headless agent is configured", async () => {
		const result = await useSmartPrompts().executeSmartPrompt(headless());
		expect(result.ok).toBe(false);
		expect(result.reason).toContain("No headless agent configured");
	});

	it("fails when the configured agent has neither a run config nor a template", async () => {
		h.agent.headless = "claude";
		const result = await useSmartPrompts().executeSmartPrompt(headless());
		expect(result.reason).toBe("No headless template found for the configured agent");
	});

	it("passes env from a matching run config, and omits it when empty", async () => {
		h.agent.headless = "claude:Fast";
		h.agent.runConfigs = {
			claude: [{ name: "Fast", command: "claude", args: ["-p", "{prompt}"], env: { K: "V" }, is_default: false }],
		};
		await useSmartPrompts().executeSmartPrompt(headless());
		expect(mockInvoke).toHaveBeenCalledWith(
			"execute_headless_prompt",
			expect.objectContaining({ command: "claude", args: ["-p"], env: { K: "V" } }),
		);

		mockInvoke.mockClear();
		h.agent.runConfigs = {
			claude: [{ name: "Fast", command: "claude", args: [], env: {}, is_default: false }],
		};
		await useSmartPrompts().executeSmartPrompt(headless());
		const call = mockInvoke.mock.calls.find((c) => c[0] === "execute_headless_prompt");
		expect(call?.[1].env).toBeUndefined();
	});

	it("falls back to the agent template when the named run config is missing", async () => {
		h.agent.headless = "claude:Gone";
		h.agent.templates = { claude: "claude -p {prompt}" };
		await useSmartPrompts().executeSmartPrompt(headless());
		expect(mockInvoke).toHaveBeenCalledWith(
			"execute_headless_prompt",
			expect.objectContaining({ command: "claude", args: ["-p"] }),
		);
	});

	it("runs in an empty repoPath when neither a terminal nor a repository is active", async () => {
		h.agent.headless = "claude";
		h.agent.templates = { claude: "claude" };
		h.terminals.active = null;
		h.repositories.active = null;
		await useSmartPrompts().executeSmartPrompt(headless());
		expect(mockInvoke).toHaveBeenCalledWith("execute_headless_prompt", expect.objectContaining({ repoPath: "" }));
	});
});
