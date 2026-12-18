import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mockInvoke } from "../mocks/tauri";

const h = vi.hoisted(() => ({
	navigate: vi.fn(),
	open: vi.fn(),
	save: vi.fn(),
	togglePanel: vi.fn(),
	detachPanel: vi.fn(),
	nextWaiting: vi.fn((): string | null => null),
	diff: { state: { activeId: null as string | null }, getHandle: vi.fn(), add: vi.fn(), addSessionReview: vi.fn() },
	editor: { state: { activeId: null as string | null }, getHandle: vi.fn(), zoomIn: vi.fn() },
	md: {
		state: { activeId: null as string | null },
		getHandle: vi.fn(),
		zoomIn: vi.fn(),
		zoomOut: vi.fn(),
		zoomReset: vi.fn(),
		addBrowser: vi.fn(),
	},
	prompts: { getAllPrompts: vi.fn((): unknown[] => []), markAsUsed: vi.fn(), toggleDrawer: vi.fn() },
	repos: {
		state: { activeRepoPath: "/repo" as string | null, repositories: {} as Record<string, unknown> },
	},
	terminals: {
		state: { activeId: "t1" as string | null },
		getActive: vi.fn(),
		getPreviousActiveId: vi.fn(),
		stepHistory: vi.fn(),
		getIds: vi.fn((): string[] => []),
		get: vi.fn(),
		toggleBlockFold: vi.fn(),
	},
	toasts: { add: vi.fn() },
	ui: { isDetached: vi.fn(), toggleGitPanelOnTab: vi.fn() },
	gw: {
		isActive: vi.fn(() => false),
		activate: vi.fn(),
		isManualWorkspaceActive: vi.fn(() => false),
		setScope: vi.fn(),
		getLiveManualMembers: vi.fn(() => ["a"]),
	},
	paneLayoutKey: vi.fn(() => "layout-key"),
}));

vi.mock("../../utils/nativeDialog", () => ({ openDialog: h.open, saveDialog: h.save }));
vi.mock("../../keybindingDefaults", () => ({ normalizeCombo: (v: string) => v.toLowerCase() }));
vi.mock("../../panelRouter", () => ({ detachPanel: h.detachPanel, togglePanel: h.togglePanel }));
vi.mock("../../stores/agentsSection", () => ({
	agentsSection: { overview: () => ({ needsYou: [] }), reveal: vi.fn() },
}));
vi.mock("../../stores/branchSwitcher", () => ({ branchSwitcherStore: { toggle: vi.fn() } }));
vi.mock("../../stores/commandPalette", () => ({ commandPaletteStore: { toggle: vi.fn() } }));
vi.mock("../../stores/diffTabs", () => ({ diffTabsStore: h.diff }));
vi.mock("../../stores/editorTabs", () => ({ editorTabsStore: h.editor }));
vi.mock("../../stores/errorLog", () => ({ errorLogStore: { toggle: vi.fn() } }));
vi.mock("../../stores/globalWorkspace", () => ({ globalWorkspaceStore: h.gw, MANUAL_SCOPE: "__manual__" }));
vi.mock("../../stores/mcpPopup", () => ({ mcpPopupStore: { toggle: vi.fn() } }));
vi.mock("../../stores/mdTabs", () => ({ mdTabsStore: h.md }));
vi.mock("../../stores/promptLibrary", () => ({ promptLibraryStore: h.prompts }));
vi.mock("../../stores/repositories", () => ({ repositoriesStore: h.repos }));
vi.mock("../../stores/savedPaneLayouts", () => ({ paneLayoutKey: h.paneLayoutKey }));
vi.mock("../../stores/settings", () => ({ settingsStore: { state: { defaultFontSize: 13 } } }));
vi.mock("../../stores/terminals", () => ({ terminalsStore: h.terminals }));
vi.mock("../../stores/toasts", () => ({ toastsStore: h.toasts }));
vi.mock("../../stores/ui", () => ({ uiStore: h.ui }));
vi.mock("../../stores/worktreeManager", () => ({ worktreeManagerStore: { toggle: vi.fn() } }));
vi.mock("../../utils/navigateToTerminal", () => ({ navigateToTerminal: h.navigate }));
vi.mock("../../utils/nextWaitingTerminal", () => ({ nextWaitingTerminal: h.nextWaiting }));

import { useAppShortcutHandlers } from "../../hooks/useAppShortcutHandlers";

function makeOptions(worktree: string | null = "/worktree") {
	const terminalLifecycle = new Proxy(
		{ zoomIn: vi.fn(), zoomOut: vi.fn(), zoomReset: vi.fn() },
		{ get: (t, k) => Reflect.get(t, k) ?? vi.fn() },
	);
	return {
		terminalLifecycle,
		gitOps: {
			handleNewTab: vi.fn(),
			handleRunCommand: vi.fn(),
			activeWorktreePath: vi.fn(() => worktree ?? undefined),
		},
		splitPanes: {},
		quickSwitcher: {},
		quickSwitcherVisible: () => false,
		closeActiveTabOrPane: vi.fn(),
		setRunCommandDialogVisible: vi.fn(),
		setSettingsPanelVisible: vi.fn(),
		setTaskQueueVisible: vi.fn(),
		setHelpPanelVisible: vi.fn(),
		setShowProcessManager: vi.fn(),
		setShowGenerators: vi.fn(),
		setShowRemoteQr: vi.fn(),
		promptOpenPath: vi.fn().mockResolvedValue(null),
		handleOpenFilePath: vi.fn(),
		revealFolderInBrowser: vi.fn(),
		executeSmartPrompt: vi.fn().mockResolvedValue({ ok: true }),
	};
}

const flush = () => new Promise((r) => setTimeout(r, 0));

// isTauri() is false while the shim flag is set; the real transport stays in place.
function setTauri(on: boolean): void {
	if (on) delete (globalThis as Record<string, unknown>).__TAURI_SHIM__;
	else (globalThis as Record<string, unknown>).__TAURI_SHIM__ = true;
}

describe("useAppShortcutHandlers branches", () => {
	afterEach(() => setTauri(true));

	beforeEach(() => {
		vi.clearAllMocks();
		setTauri(true);
		h.diff.state.activeId = null;
		h.editor.state.activeId = null;
		h.md.state.activeId = null;
		h.repos.state.activeRepoPath = "/repo";
		h.repos.state.repositories = {};
		h.terminals.getActive.mockReset().mockReturnValue(undefined);
		mockInvoke.mockReset().mockResolvedValue(undefined);
		h.prompts.getAllPrompts.mockReset().mockReturnValue([]);
		h.gw.isManualWorkspaceActive.mockReturnValue(false);
		h.gw.getLiveManualMembers.mockReturnValue(["a"]);
		h.gw.isActive.mockReturnValue(false);
		h.nextWaiting.mockReturnValue(null);
	});

	it("routes zoom to the active markdown tab, else to the terminal", () => {
		const o = makeOptions();
		const handlers = useAppShortcutHandlers(o as never);
		h.md.state.activeId = "md";
		handlers.zoomIn();
		handlers.zoomOut();
		handlers.zoomReset();
		expect(h.md.zoomIn).toHaveBeenCalledOnce();
		expect(h.md.zoomOut).toHaveBeenCalledOnce();
		expect(h.md.zoomReset).toHaveBeenCalledOnce();
		h.md.state.activeId = null;
		handlers.zoomIn();
		handlers.zoomOut();
		handlers.zoomReset();
		expect(o.terminalLifecycle.zoomIn).toHaveBeenCalledOnce();
		expect(o.terminalLifecycle.zoomOut).toHaveBeenCalledOnce();
		expect(o.terminalLifecycle.zoomReset).toHaveBeenCalledOnce();
	});

	it("history/previous/waiting navigation is a no-op when nothing resolves", () => {
		const handlers = useAppShortcutHandlers(makeOptions() as never);
		h.terminals.getPreviousActiveId.mockReturnValue(null);
		h.terminals.stepHistory.mockReturnValue(null);
		handlers.focusLastTerminal();
		handlers.historyBack();
		handlers.historyForward();
		handlers.jumpWaitingTerminal();
		expect(h.navigate).not.toHaveBeenCalled();
		h.terminals.stepHistory.mockReturnValue("t9");
		handlers.historyForward();
		expect(h.navigate).toHaveBeenCalledWith("t9");
	});

	it("toggleBranchesTab uses the detached git panel when detached, else the in-panel tab", () => {
		const handlers = useAppShortcutHandlers(makeOptions() as never);
		h.ui.isDetached.mockReturnValue(true);
		handlers.toggleBranchesTab();
		expect(h.togglePanel).toHaveBeenCalledWith("git");
		h.ui.isDetached.mockReturnValue(false);
		handlers.toggleBranchesTab();
		expect(h.ui.toggleGitPanelOnTab).toHaveBeenCalledWith("branches");
	});

	describe("toggleGlobalWorkspace layout key", () => {
		it("passes a pane layout key when the active repo has an active workspace", () => {
			h.repos.state.repositories = { "/repo": { activeWorkspaceId: "ws1" } };
			useAppShortcutHandlers(makeOptions() as never).toggleGlobalWorkspace();
			expect(h.paneLayoutKey).toHaveBeenCalledWith("/repo", "ws1");
			expect(h.gw.activate).toHaveBeenCalledWith("layout-key");
		});

		it("activates without a key when the repo has no active workspace", () => {
			h.repos.state.repositories = { "/repo": {} };
			useAppShortcutHandlers(makeOptions() as never).toggleGlobalWorkspace();
			expect(h.gw.activate).toHaveBeenCalledWith(undefined);
		});

		it("activates without a key when there is no active repo", () => {
			h.repos.state.activeRepoPath = null;
			useAppShortcutHandlers(makeOptions() as never).toggleGlobalWorkspace();
			expect(h.gw.activate).toHaveBeenCalledWith(undefined);
		});
	});

	describe("open dialogs", () => {
		it("openFile/openFolder fall back to the repo root, then undefined, and ignore non-string results", async () => {
			const o = makeOptions(null);
			const handlers = useAppShortcutHandlers(o as never);
			h.open.mockResolvedValue(null);
			handlers.openFile();
			handlers.openFolder();
			await flush();
			expect(h.open).toHaveBeenNthCalledWith(1, expect.objectContaining({ defaultPath: "/repo", directory: false }));
			expect(o.handleOpenFilePath).not.toHaveBeenCalled();
			expect(o.revealFolderInBrowser).not.toHaveBeenCalled();

			h.repos.state.activeRepoPath = null;
			handlers.openFile();
			await flush();
			expect(h.open).toHaveBeenLastCalledWith(expect.objectContaining({ defaultPath: undefined }));
		});

		it("openFile/openFolder dispatch string selections and toast on failure", async () => {
			const o = makeOptions();
			const handlers = useAppShortcutHandlers(o as never);
			h.open.mockResolvedValueOnce("/a/file").mockResolvedValueOnce("/a/dir");
			handlers.openFile();
			handlers.openFolder();
			await flush();
			expect(o.handleOpenFilePath).toHaveBeenCalledWith("/a/file");
			expect(o.revealFolderInBrowser).toHaveBeenCalledWith("/a/dir");

			h.open.mockRejectedValue(new Error("boom"));
			handlers.openFile();
			handlers.openFolder();
			await flush();
			expect(h.toasts.add).toHaveBeenCalledWith("Open file failed", expect.stringContaining("boom"), "error", true);
			expect(h.toasts.add).toHaveBeenCalledWith("Open folder failed", expect.stringContaining("boom"), "error", true);
		});

		it("openPath does nothing for an empty prompt and warns when the path does not exist", async () => {
			const o = makeOptions();
			const handlers = useAppShortcutHandlers(o as never);
			handlers.openPath();
			await flush();
			expect(mockInvoke).not.toHaveBeenCalled();

			o.promptOpenPath.mockResolvedValue("/missing");
			mockInvoke.mockResolvedValue({ exists: false, is_dir: false });
			handlers.openPath();
			await flush();
			expect(h.toasts.add).toHaveBeenCalledWith("Path does not exist", "/missing", "warn", true);
			expect(o.handleOpenFilePath).not.toHaveBeenCalled();
			expect(o.revealFolderInBrowser).not.toHaveBeenCalled();
		});

		it("openPath toasts when the prompt rejects", async () => {
			const o = makeOptions();
			o.promptOpenPath.mockRejectedValue(new Error("nope"));
			useAppShortcutHandlers(o as never).openPath();
			await flush();
			expect(h.toasts.add).toHaveBeenCalledWith("Open path failed", expect.stringContaining("nope"), "error", true);
		});

		it("newFile ignores a cancelled save dialog and creates a file otherwise", async () => {
			const o = makeOptions();
			const handlers = useAppShortcutHandlers(o as never);
			h.save.mockResolvedValueOnce(null);
			handlers.newFile();
			await flush();
			expect(mockInvoke).not.toHaveBeenCalled();

			h.save.mockResolvedValueOnce("/x/new.txt");
			handlers.newFile();
			await flush();
			expect(mockInvoke).toHaveBeenCalledWith("write_external_file", { path: "/x/new.txt", content: "" });
			expect(o.handleOpenFilePath).toHaveBeenCalledWith("/x/new.txt");
		});

		it("newFile falls back to the repo root / undefined default path", async () => {
			const o = makeOptions(null);
			const handlers = useAppShortcutHandlers(o as never);
			h.save.mockResolvedValue(null);
			handlers.newFile();
			await flush();
			expect(h.save).toHaveBeenLastCalledWith(expect.objectContaining({ defaultPath: "/repo" }));
			h.repos.state.activeRepoPath = null;
			handlers.newFile();
			await flush();
			expect(h.save).toHaveBeenLastCalledWith(expect.objectContaining({ defaultPath: undefined }));
		});
	});

	it("openBrowser passes undefined when no repo is active", () => {
		const handlers = useAppShortcutHandlers(makeOptions() as never);
		handlers.openBrowser();
		expect(h.md.addBrowser).toHaveBeenLastCalledWith("", "/repo");
		h.repos.state.activeRepoPath = null;
		handlers.openBrowser();
		expect(h.md.addBrowser).toHaveBeenLastCalledWith("", undefined);
	});

	it("detachActivityDashboard is skipped outside Tauri and detaches inside it", () => {
		h.detachPanel.mockResolvedValue(undefined);
		const handlers = useAppShortcutHandlers(makeOptions() as never);
		setTauri(false);
		handlers.detachActivityDashboard();
		expect(h.detachPanel).not.toHaveBeenCalled();
		setTauri(true);
		handlers.detachActivityDashboard();
		expect(h.detachPanel).toHaveBeenCalledWith("activity");
	});

	it("runSmartPromptByCombo returns false when no enabled prompt matches", () => {
		h.prompts.getAllPrompts.mockReturnValue([{ id: "off", enabled: false, shortcut: "Cmd+K" }, { id: "noshortcut" }]);
		const handlers = useAppShortcutHandlers(makeOptions() as never);
		expect(handlers.runSmartPromptByCombo?.("cmd+k")).toBe(false);
		expect(h.prompts.markAsUsed).not.toHaveBeenCalled();
	});

	describe("blockFoldToggle edge cases", () => {
		function term(over: Record<string, unknown>) {
			return {
				id: "t1",
				historyBase: 0,
				commandBlocks: [{ promptLine: 10 }, { promptLine: 50 }],
				ref: { getSessionId: () => "s1" },
				...over,
			};
		}

		it("no-ops without a session id", async () => {
			h.terminals.getActive.mockReturnValue(term({ ref: { getSessionId: () => null } }));
			useAppShortcutHandlers(makeOptions() as never).blockFoldToggle();
			await flush();
			expect(mockInvoke).not.toHaveBeenCalled();
		});

		it("no-ops when every block precedes historyBase", async () => {
			h.terminals.getActive.mockReturnValue(term({ historyBase: 100 }));
			mockInvoke.mockResolvedValue([0, 120, 20]);
			useAppShortcutHandlers(makeOptions() as never).blockFoldToggle();
			await flush();
			expect(h.terminals.toggleBlockFold).not.toHaveBeenCalled();
		});

		it("picks the nearer of several blocks, keeping the first when it is closest", async () => {
			h.terminals.getActive.mockReturnValue(term({}));
			// viewCenter = 0 + 100 - 50 + 10 = 60 -> block 50 is nearest
			mockInvoke.mockResolvedValue([50, 100, 20]);
			useAppShortcutHandlers(makeOptions() as never).blockFoldToggle();
			await flush();
			expect(h.terminals.toggleBlockFold).toHaveBeenCalledWith("t1", 50);

			// viewCenter = 0 + 100 - 90 + 10 = 20 -> first block (10) stays nearest
			mockInvoke.mockResolvedValue([90, 100, 20]);
			useAppShortcutHandlers(makeOptions() as never).blockFoldToggle();
			await flush();
			expect(h.terminals.toggleBlockFold).toHaveBeenLastCalledWith("t1", 10);
		});
	});
});
