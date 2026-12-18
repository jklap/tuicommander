import { fireEvent, render } from "@solidjs/testing-library";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "../../mocks/tauri";

const { mockIsMacOS, mockSettings } = vi.hoisted(() => ({
	mockIsMacOS: vi.fn().mockReturnValue(false),
	mockSettings: { prHideDrafts: true, prHideConflicting: true, prHideCiFailing: true },
}));

vi.mock("../../../platform", () => ({ isMacOS: mockIsMacOS }));
vi.mock("../../../stores/settings", () => ({ settingsStore: { state: mockSettings } }));

import { RepoWorktreeTab } from "../../../components/SettingsPanel/tabs/RepoWorktreeTab";
import type { RepoDefaults } from "../../../stores/repoDefaults";
import type { RepoSettings } from "../../../stores/repoSettings";

function makeSettings(overrides: Partial<RepoSettings> = {}): RepoSettings {
	return {
		path: "/repo",
		displayName: "my-repo",
		autoConsolidateWorktrees: false,
		baseBranch: null,
		copyIgnoredFiles: null,
		copyUntrackedFiles: null,
		warmIgnoredDirectories: null,
		setupScript: null,
		runScript: null,
		archiveScript: null,
		color: "#58a6ff",
		terminalMetaHotkeys: null,
		worktreeStorage: null,
		promptOnCreate: null,
		deleteBranchOnRemove: null,
		autoArchiveMerged: null,
		orphanCleanup: null,
		prMergeStrategy: null,
		afterMerge: null,
		autoFetchIntervalMinutes: null,
		autoDeleteOnPrClose: null,
		archiveRetentionDays: null,
		mcpUpstreams: null,
		prHideDrafts: null,
		prHideConflicting: null,
		prHideCiFailing: null,
		branchLabels: {},
		devServerUrl: null,
		copyPaths: [],
		...overrides,
	};
}

const defaults: RepoDefaults = {
	baseBranch: "main",
	copyIgnoredFiles: true,
	copyUntrackedFiles: false,
	warmIgnoredDirectories: true,
	setupScript: "",
	runScript: "",
	archiveScript: "",
	worktreeStorage: "sibling",
	archiveRetentionDays: 0,
	promptOnCreate: true,
	deleteBranchOnRemove: false,
	autoArchiveMerged: true,
	orphanCleanup: "ask",
	orphanCleanupCountdownSeconds: 10,
	prMergeStrategy: "merge",
	afterMerge: "ask",
	autoFetchIntervalMinutes: 0,
	autoDeleteOnPrClose: "off",
};

describe("RepoWorktreeTab branches", () => {
	let onUpdate: ReturnType<typeof vi.fn>;

	beforeEach(() => {
		onUpdate = vi.fn();
		mockIsMacOS.mockReturnValue(false);
	});

	const mount = (settings: RepoSettings = makeSettings()) =>
		render(() => <RepoWorktreeTab settings={settings} defaults={defaults} onUpdate={onUpdate as never} />);

	it("falls back to 'Repository' and empty fields when display name and color are null", () => {
		const { container } = mount(makeSettings({ displayName: null as never, color: null as never }));
		expect(container.textContent).toContain("Repository");
		expect((container.querySelector("#repo-field-1") as HTMLInputElement).value).toBe("");
	});

	it("shows the 'Disabled' global auto-fetch default and selects a configured interval", () => {
		const a = mount();
		expect(a.container.textContent).toContain("Use global default (Disabled)");
		a.unmount();
		const b = mount(makeSettings({ autoFetchIntervalMinutes: 30 }));
		expect((b.container.querySelector("#repo-field-2") as HTMLSelectElement).value).toBe("30");
		fireEvent.change(b.container.querySelector("#repo-field-2") as HTMLSelectElement, { target: { value: "5" } });
		expect(onUpdate).toHaveBeenLastCalledWith("autoFetchIntervalMinutes", 5);
		fireEvent.change(b.container.querySelector("#repo-field-2") as HTMLSelectElement, {
			target: { value: "__inherit__" },
		});
		expect(onUpdate).toHaveBeenLastCalledWith("autoFetchIntervalMinutes", null);
	});

	it("every inheritable select maps its inherit option to null and a concrete option to a value", () => {
		const { container } = mount();
		const selects = (Array.from(container.querySelectorAll("select")) as HTMLSelectElement[]).filter((sel) =>
			Array.from(sel.options).some((o) => o.value === "__inherit__"),
		);
		expect(selects.length).toBeGreaterThan(8);
		for (const sel of selects) {
			const concrete = Array.from(sel.options).find((o) => o.value !== "__inherit__") as HTMLOptionElement;
			onUpdate.mockClear();
			fireEvent.change(sel, { target: { value: concrete.value } });
			expect(onUpdate).toHaveBeenCalledOnce();
			expect(onUpdate.mock.calls[0][1]).not.toBeNull();
			onUpdate.mockClear();
			// Force a change event even when the select already shows the inherit option.
			sel.selectedIndex = Array.from(sel.options).findIndex((o) => o.value === concrete.value);
			fireEvent.change(sel, { target: { value: "__inherit__" } });
			expect(onUpdate).toHaveBeenCalledOnce();
			expect(onUpdate.mock.calls[0][1]).toBeNull();
		}
	});

	it("labels the PR visibility global defaults from the global store and honours explicit overrides", () => {
		const a = mount();
		expect(a.container.textContent).toContain("Use global default (Hide)");
		a.unmount();
		mockSettings.prHideDrafts = false;
		mockSettings.prHideConflicting = false;
		mockSettings.prHideCiFailing = false;
		const b = mount(makeSettings({ prHideDrafts: true, prHideConflicting: false, prHideCiFailing: true }));
		expect(b.container.textContent).toContain("Use global default (Show)");
		const draft = b.container.querySelector(
			'[data-setting-id="repositories.repos.{key}.pr_hide_drafts"]',
		) as HTMLSelectElement;
		expect(draft.value).toBe("true");
		fireEvent.change(draft, { target: { value: "false" } });
		expect(onUpdate).toHaveBeenLastCalledWith("prHideDrafts", false);
		mockSettings.prHideDrafts = true;
		mockSettings.prHideConflicting = true;
		mockSettings.prHideCiFailing = true;
	});

	it("archive retention accepts empty (null) and valid integers, ignoring invalid values", () => {
		const { container } = mount(makeSettings({ archiveRetentionDays: 7 }));
		const input = container.querySelector(
			'[data-setting-id="repositories.repos.{key}.archive_retention_days"]',
		) as HTMLInputElement;
		expect(input.value).toBe("7");
		fireEvent.input(input, { target: { value: "" } });
		expect(onUpdate).toHaveBeenLastCalledWith("archiveRetentionDays", null);
		fireEvent.input(input, { target: { value: "30" } });
		expect(onUpdate).toHaveBeenLastCalledWith("archiveRetentionDays", 30);
		onUpdate.mockClear();
		fireEvent.input(input, { target: { value: "1.5" } });
		fireEvent.input(input, { target: { value: "-3" } });
		fireEvent.input(input, { target: { value: "4294967296" } });
		expect(onUpdate).not.toHaveBeenCalled();
	});

	describe("always-copy paths", () => {
		const addInput = (c: HTMLElement) => c.querySelector('input[placeholder^="e.g. .env"]') as HTMLInputElement;

		it("adds on Enter, ignores other keys, blanks and duplicates", () => {
			const { container } = mount(makeSettings({ copyPaths: [{ path: ".env", mode: "copy" }] as never }));
			const input = addInput(container);
			fireEvent.input(input, { target: { value: "node_modules" } });
			fireEvent.keyDown(input, { key: "a" });
			expect(onUpdate).not.toHaveBeenCalled();
			fireEvent.keyDown(input, { key: "Enter" });
			expect(onUpdate).toHaveBeenLastCalledWith("copyPaths", [
				{ path: ".env", mode: "copy" },
				{ path: "node_modules", mode: "copy" },
			]);
			expect(input.value).toBe("");

			onUpdate.mockClear();
			fireEvent.input(input, { target: { value: "   " } });
			fireEvent.keyDown(input, { key: "Enter" });
			fireEvent.input(input, { target: { value: ".env" } });
			fireEvent.keyDown(input, { key: "Enter" });
			expect(onUpdate).not.toHaveBeenCalled();
		});

		it("removes an entry and updates another entry's mode", () => {
			const { container } = mount(
				makeSettings({
					copyPaths: [
						{ path: ".env", mode: "copy" },
						{ path: "cache", mode: "copy" },
					] as never,
				}),
			);
			const rows = Array.from(container.querySelectorAll("button")).filter((b) => b.textContent === "Remove");
			fireEvent.click(rows[0]);
			expect(onUpdate).toHaveBeenLastCalledWith("copyPaths", [{ path: "cache", mode: "copy" }]);

			const modeSelect = Array.from(container.querySelectorAll("select")).find(
				(sel) => !Array.from(sel.options).some((o) => o.value === "__inherit__") && sel.value === "copy",
			) as HTMLSelectElement;
			const other = Array.from(modeSelect.options).find((o) => o.value !== "copy") as HTMLOptionElement;
			fireEvent.change(modeSelect, { target: { value: other.value } });
			const updated = onUpdate.mock.calls.at(-1)?.[1] as Array<{ path: string; mode: string }>;
			expect(updated[0]).toEqual({ path: ".env", mode: other.value });
			expect(updated[1]).toEqual({ path: "cache", mode: "copy" });
		});
	});

	it("shows the macOS-only terminal hotkey override", () => {
		const off = mount();
		expect(off.container.textContent).not.toContain("terminal hotkeys");
		off.unmount();
		mockIsMacOS.mockReturnValue(true);
		const on = mount();
		expect(on.container.textContent).toContain("terminal hotkeys");
	});
});
