import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { SMART_PROMPTS_BUILTIN as builtinsForEdit } from "../../data/smartPromptsBuiltIn";
import type { SavedPrompt } from "../../stores/promptLibrary";
import { mockInvoke } from "../mocks/tauri";

let registered: { apply: (s: unknown) => void; read: () => Promise<unknown> } | null = null;
const reportConflicts = vi.fn();

function entry(p: Partial<SavedPrompt> & { id: string }) {
	const full = {
		name: p.id,
		content: "c",
		category: "custom",
		isFavorite: false,
		createdAt: 1,
		updatedAt: 1,
		...p,
	};
	return { id: full.id, label: full.name, text: JSON.stringify(full), pinned: full.isFavorite };
}

function builtinsEdited() {
	return builtinsForEdit.map((b) => entry({ ...b, content: `${b.content} (edited)` }));
}

describe("promptLibraryStore branches", () => {
	let mod: typeof import("../../stores/promptLibrary");
	let builtins: SavedPrompt[];

	async function load(loaded: unknown) {
		vi.resetModules();
		registered = null;
		mockInvoke.mockReset().mockImplementation(async (cmd: string) => {
			if (cmd === "load_prompt_library") return loaded;
			return undefined;
		});
		vi.doMock("../../services/settingsRefresh", () => ({
			settingsRefresh: {
				register: (r: typeof registered) => {
					registered = r;
					return () => {};
				},
			},
			reportSettingsConflicts: reportConflicts,
		}));
		mod = await import("../../stores/promptLibrary");
		builtins = (await import("../../data/smartPromptsBuiltIn")).SMART_PROMPTS_BUILTIN;
		await mod.promptLibraryStore.hydrate();
	}

	beforeEach(() => {
		vi.useFakeTimers();
		localStorage.clear();
		reportConflicts.mockReset();
	});
	afterEach(() => {
		mod?.promptLibraryStore._testCancelPendingSave();
		delete (globalThis as Record<string, unknown>).__TAURI_SHIM__;
		vi.useRealTimers();
	});

	it("hydrate with null load result still seeds built-ins", async () => {
		await load(null);
		expect(Object.keys(mod.promptLibraryStore.state.prompts)).toHaveLength(builtins.length);
	});

	it("hydrate falls back to simple format for non-JSON text and migrates placement", async () => {
		await load({ prompts: [{ id: "plain", label: "Plain", text: "not json", pinned: true }] });
		const p = mod.promptLibraryStore.getPrompt("plain");
		expect(p?.name).toBe("Plain");
		expect(p?.isFavorite).toBe(true);
		expect(p?.content).toBe("not json");
	});

	it("hydrate migrates legacy localStorage and removes the key", async () => {
		localStorage.setItem(
			"tui-commander-prompt-library",
			JSON.stringify({ a: { id: "a", name: "A", content: "x", isFavorite: true } }),
		);
		await load({ prompts: [] });
		expect(localStorage.getItem("tui-commander-prompt-library")).toBeNull();
		expect(mockInvoke).toHaveBeenCalledWith("save_prompt_library", expect.anything());
	});

	it("hydrate keeps legacy key when migration fails and tolerates null current", async () => {
		localStorage.setItem("tui-commander-prompt-library", "{bad json");
		await load(null);
		expect(localStorage.getItem("tui-commander-prompt-library")).not.toBeNull();
	});

	it("legacy migration tolerates null current library", async () => {
		localStorage.setItem("tui-commander-prompt-library", JSON.stringify({}));
		await load(null);
		expect(localStorage.getItem("tui-commander-prompt-library")).toBeNull();
	});

	it("hydrate refreshes unmodified built-ins; stale version takes built-in placement", async () => {
		const b = builtins[0];
		const stale = entry({
			...b,
			builtInVersion: 0,
			placement: ["toolbar"],
			enabled: false,
			preferredAgent: undefined,
		});
		await load({ prompts: [stale] });
		const p = mod.promptLibraryStore.getPrompt(b.id);
		expect(p?.enabled).toBe(false);
		expect(p?.placement).toEqual(b.placement);
	});

	it("hydrate keeps user placement when version is current and builtInVersion missing on builtin", async () => {
		const b = builtins[0];
		const cur = entry({ ...b, placement: ["toolbar"], preferredAgent: "claude" as never });
		await load({ prompts: [cur] });
		const p = mod.promptLibraryStore.getPrompt(b.id);
		expect(p?.placement).toEqual(["toolbar"]);
		expect(p?.preferredAgent).toBe("claude");
	});

	it("hydrate keeps user-overridden built-in content", async () => {
		const b = builtins[0];
		await load({ prompts: [entry({ ...b, content: "mine" })] });
		expect(mod.promptLibraryStore.getPrompt(b.id)?.content).toBe("mine");
	});

	it("hydrate logs error when load throws", async () => {
		await load(null);
		mockInvoke.mockRejectedValueOnce(new Error("boom"));
		await expect(mod.promptLibraryStore.hydrate()).resolves.toBeUndefined();
	});

	it("save failure logs without throwing (tauri and non-tauri)", async () => {
		for (const tauri of [true, false]) {
			await load({ prompts: [] });
			// The save itself still goes through the Tauri seam; the browser-mode branch is the
			// log level picked once it fails, so flip isTauri() off only as the call rejects.
			mockInvoke.mockImplementation(async () => {
				if (!tauri) (globalThis as Record<string, unknown>).__TAURI_SHIM__ = true;
				throw new Error("nope");
			});
			mod.promptLibraryStore.createPrompt({ name: "x", content: "y", category: "custom", isFavorite: false });
			await vi.advanceTimersByTimeAsync(600);
			mod.promptLibraryStore._testCancelPendingSave();
		}
		expect(mockInvoke).toHaveBeenCalled();
	});

	describe("remote sync apply", () => {
		it("merges remote with no pending save and reports conflicts", async () => {
			await load({ prompts: [] });
			mod.promptLibraryStore.startRemoteSync();
			expect(registered).not.toBeNull();
			registered?.apply({ prompts: [entry({ id: "r1", name: "R1" })] });
			expect(mod.promptLibraryStore.getPrompt("r1")?.name).toBe("R1");
			expect(reportConflicts).toHaveBeenCalledWith([]);
		});

		it("null remote adopts empty and keeps local-only state", async () => {
			await load({ prompts: [] });
			mod.promptLibraryStore.startRemoteSync();
			registered?.apply(null);
			expect(reportConflicts).toHaveBeenCalled();
		});

		it("re-saves local edits when a save was pending and there are no conflicts", async () => {
			await load({ prompts: [] });
			mod.promptLibraryStore.startRemoteSync();
			mod.promptLibraryStore.createPrompt({ name: "L", content: "l", category: "custom", isFavorite: false });
			mockInvoke.mockClear();
			registered?.apply({ prompts: [] });
			await vi.advanceTimersByTimeAsync(600);
			expect(mockInvoke).toHaveBeenCalledWith("save_prompt_library", expect.anything());
		});

		it("does not re-save when conflicts exist", async () => {
			await load({ prompts: [entry({ id: "k", content: "base" })] });
			mod.promptLibraryStore.startRemoteSync();
			// Both sides diverge from base on the same prompt content.
			mod.promptLibraryStore.updatePrompt("k", { content: "local" });
			mockInvoke.mockClear();
			registered?.apply({ prompts: [entry({ id: "k", content: "remote" })] });
			await vi.advanceTimersByTimeAsync(600);
			expect(reportConflicts.mock.calls[0][0].length).toBeGreaterThan(0);
			expect(mockInvoke).not.toHaveBeenCalledWith("save_prompt_library", expect.anything());
		});

		it("live decode of non-JSON entry reuses saved timestamps or zero", async () => {
			await load({ prompts: [{ id: "p", label: "P", text: "raw", pinned: false }] });
			mod.promptLibraryStore.startRemoteSync();
			registered?.apply({
				prompts: [
					{ id: "p", label: "P2", text: "raw2", pinned: false },
					{ id: "fresh", label: "F", text: "raw3", pinned: false },
				],
			});
			expect(mod.promptLibraryStore.getPrompt("fresh")?.createdAt).toBe(0);
			expect(mod.promptLibraryStore.getPrompt("p")?.createdAt).toBeGreaterThan(0);
		});
	});

	describe("importPrompts", () => {
		it("disables shell/api prompts, clears forged built-in, keeps existing createdAt", async () => {
			await load({ prompts: [] });
			const s = mod.promptLibraryStore;
			const existing = s.createPrompt({ name: "E", content: "e", category: "custom", isFavorite: false });
			const base = {
				content: "c",
				category: "custom" as const,
				isFavorite: false,
				createdAt: 5,
				updatedAt: 5,
			};
			const res = s.importPrompts([
				{ ...base, id: "sh", name: "Sh", executionMode: "shell", builtIn: true, enabled: true },
				{ ...base, id: "api", name: "Api", executionMode: "api" },
				{ ...base, id: existing.id, name: "E2", enabled: true },
				{ ...base, id: builtins[0].id, name: "B", builtIn: true },
				{ ...base, id: "fresh-id", name: "F", createdAt: undefined as never },
			]);
			expect(res.imported).toBe(5);
			expect(res.disabled).toEqual(["Sh", "Api"]);
			expect(s.getPrompt("sh")?.enabled).toBe(false);
			expect(s.getPrompt("sh")?.builtIn).toBe(false);
			expect(s.getPrompt(existing.id)?.createdAt).toBe(existing.createdAt);
			expect(s.getPrompt(builtins[0].id)?.builtIn).toBe(true);
			expect(s.getPrompt("fresh-id")?.createdAt).toBeGreaterThan(0);
		});
	});

	describe("small helpers", () => {
		beforeEach(async () => {
			await load({ prompts: [] });
		});

		it("updatePrompt/resetToDefault/toggleFavorite/markAsUsed ignore unknown ids", () => {
			const s = mod.promptLibraryStore;
			s.updatePrompt("nope", { name: "x" });
			s.resetToDefault("nope", builtins[0]);
			s.toggleFavorite("nope");
			s.markAsUsed("nope");
			expect(s.getPrompt("nope")).toBeUndefined();
			expect(s.state.recentIds).toEqual([]);
		});

		it("toggleFavorite and markAsUsed update known prompts, recents capped and deduped", () => {
			const s = mod.promptLibraryStore;
			const ids: string[] = [];
			for (let i = 0; i < 12; i++) {
				ids.push(s.createPrompt({ name: `n${i}`, content: "c", category: "custom", isFavorite: false }).id);
			}
			s.toggleFavorite(ids[0]);
			expect(s.getPrompt(ids[0])?.isFavorite).toBe(true);
			for (const id of ids) s.markAsUsed(id);
			s.markAsUsed(ids[5]);
			expect(s.state.recentIds).toHaveLength(10);
			expect(s.state.recentIds[0]).toBe(ids[5]);
		});

		it("resetToDefault keeps enabled and shortcut", () => {
			const s = mod.promptLibraryStore;
			const b = builtins[0];
			s.updatePrompt(b.id, { enabled: false, shortcut: "Ctrl+1", content: "changed" });
			s.resetToDefault(b.id, b);
			expect(s.getPrompt(b.id)?.content).toBe(b.content);
			expect(s.getPrompt(b.id)?.enabled).toBe(false);
			expect(s.getPrompt(b.id)?.shortcut).toBe("Ctrl+1");
		});

		it("isOverridden and hasUpdate handle unknown ids and missing versions", () => {
			const s = mod.promptLibraryStore;
			expect(s.isOverridden("nope", "x")).toBe(false);
			expect(s.hasUpdate("nope", 1)).toBe(false);
			const p = s.createPrompt({ name: "p", content: "a", category: "custom", isFavorite: false });
			expect(s.isOverridden(p.id, "a")).toBe(false);
			expect(s.isOverridden(p.id, "b")).toBe(true);
			expect(s.hasUpdate(p.id, 1)).toBe(true);
			expect(s.hasUpdate(p.id, 0)).toBe(false);
		});

		it("getSmartByPlacement/getSmartById/getSmartPrompts honour tags, placement, enabled", () => {
			const s = mod.promptLibraryStore;
			const a = s.createPrompt({
				name: "placed",
				content: "c",
				category: "custom",
				isFavorite: false,
				placement: ["toolbar"],
			});
			const off = s.createPrompt({
				name: "off",
				content: "c",
				category: "custom",
				isFavorite: false,
				placement: ["toolbar"],
				enabled: false,
			});
			const plain = s.createPrompt({ name: "plain", content: "c", category: "custom", isFavorite: false });
			const empty = s.createPrompt({
				name: "empty",
				content: "c",
				category: "recent",
				isFavorite: false,
				placement: [],
			});
			const ids = s.getSmartPrompts().map((p) => p.id);
			expect(ids).toContain(a.id);
			expect(ids).not.toContain(off.id);
			expect(ids).not.toContain(plain.id);
			expect(ids).not.toContain(empty.id);
			expect(s.getSmartByPlacement("toolbar").map((p) => p.id)).toContain(a.id);
			expect(s.getSmartById(a.id)).toBeUndefined();
			expect(s.getSmartById("nope")).toBeUndefined();
			expect(s.getSmartById(builtins[0].id)?.id).toBe(builtins[0].id);
		});

		it("drawer toggling and search/category setters", () => {
			const s = mod.promptLibraryStore;
			s.toggleDrawer();
			expect(s.state.drawerOpen).toBe(true);
			s.setSearchQuery("q");
			s.toggleDrawer();
			expect(s.state.drawerOpen).toBe(false);
			expect(s.state.searchQuery).toBe("");
		});

		it("getFilteredPrompts by category, search and sort", () => {
			const s = mod.promptLibraryStore;
			for (const b of builtins) s.deletePrompt(b.id);
			const a = s.createPrompt({
				name: "Alpha",
				content: "foo",
				category: "custom",
				isFavorite: true,
				description: "desc one",
			});
			const b = s.createPrompt({ name: "Beta", content: "bar", category: "recent", isFavorite: false });
			s.updatePrompt(b.id, { lastUsed: 9e15 });
			s.markAsUsed(a.id);

			s.setSelectedCategory("favorite");
			expect(s.getFilteredPrompts().map((p) => p.id)).toEqual([a.id]);
			s.setSelectedCategory("recent");
			expect(s.getFilteredPrompts().map((p) => p.id)).toEqual([a.id]);
			s.setSelectedCategory("custom");
			expect(s.getFilteredPrompts().map((p) => p.id)).toHaveLength(2);
			s.updatePrompt(a.id, { builtIn: true });
			expect(s.getFilteredPrompts().map((p) => p.id)).toEqual([b.id]);
			s.setSelectedCategory("all");
			s.updatePrompt(a.id, { builtIn: false });
			expect(s.getFilteredPrompts()[0].id).toBe(b.id);

			s.setSearchQuery("DESC ONE");
			expect(s.getFilteredPrompts().map((p) => p.id)).toEqual([a.id]);
			s.setSearchQuery("bar");
			expect(s.getFilteredPrompts().map((p) => p.id)).toEqual([b.id]);
			s.setSearchQuery("zzz");
			expect(s.getFilteredPrompts()).toEqual([]);
		});

		it("processContent chooses shell-safe command; resolveVariables falls back on error", async () => {
			const s = mod.promptLibraryStore;
			const p = s.createPrompt({ name: "p", content: "hi {x}", category: "custom", isFavorite: false });
			mockInvoke.mockResolvedValue("out");
			await s.processContent(p, { x: "1" });
			expect(mockInvoke).toHaveBeenLastCalledWith("process_prompt_content", {
				content: "hi {x}",
				variables: { x: "1" },
			});
			await s.processContent(p, { x: "1" }, { shellSafe: true });
			expect(mockInvoke).toHaveBeenLastCalledWith("process_prompt_content_shell_safe", expect.anything());
			await s.extractVariables("a");
			expect(mockInvoke).toHaveBeenLastCalledWith("extract_prompt_variables", { content: "a" });
			mockInvoke.mockRejectedValueOnce(new Error("x"));
			expect(await s.resolveVariables("/r")).toEqual({});
			mockInvoke.mockResolvedValueOnce({ a: "b" });
			expect(await s.resolveVariables("/r")).toEqual({ a: "b" });
		});
	});

	describe("save epochs and hydrate no-ops", () => {
		it("a remote adoption during an in-flight save keeps the remote baseline (stale epoch ignored)", async () => {
			await load({ prompts: [] });
			const s = mod.promptLibraryStore;
			s.startRemoteSync();
			let release: (v?: unknown) => void = () => {};
			mockInvoke.mockImplementation((cmd: string) =>
				cmd === "save_prompt_library" ? new Promise((r) => (release = r)) : Promise.resolve({ prompts: [] }),
			);
			s.createPrompt({ name: "inflight", content: "c", category: "custom", isFavorite: false });
			await vi.advanceTimersByTimeAsync(600);
			registered?.apply({ prompts: [entry({ id: "remote-only" })] });
			release(undefined);
			await vi.advanceTimersByTimeAsync(10);
			expect(s.getPrompt("remote-only")).toBeDefined();
		});

		it("a second hydrate with every built-in already stored and user-edited changes nothing", async () => {
			const edited = builtinsEdited();
			await load({ prompts: edited });
			mockInvoke.mockClear();
			await mod.promptLibraryStore.hydrate();
			await vi.advanceTimersByTimeAsync(600);
			expect(mockInvoke).not.toHaveBeenCalledWith("save_prompt_library", expect.anything());
		});

		it("smart prompts sort by category, then by name", async () => {
			await load({ prompts: [] });
			const s = mod.promptLibraryStore;
			for (const b of builtins) s.deletePrompt(b.id);
			const mk = (name: string, category: "custom" | "recent" | "favorite") =>
				s.createPrompt({ name, content: "c", category, isFavorite: false, placement: ["toolbar"] });
			mk("b", "recent");
			mk("z", "custom");
			mk("a", "custom");
			expect(s.getSmartPrompts().map((p) => p.name)).toEqual(["a", "z", "b"]);
		});
	});
});
