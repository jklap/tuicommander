import { beforeEach, describe, expect, it, vi } from "vitest";

const { mockDialogs, mockInvoke, mockNavigate, mockStores } = vi.hoisted(() => ({
	mockDialogs: { open: vi.fn(), save: vi.fn() },
	mockInvoke: vi.fn(),
	mockNavigate: vi.fn(),
	mockStores: {
		diff: { state: { activeId: null as string | null }, getHandle: vi.fn(), add: vi.fn(), addSessionReview: vi.fn() },
		editor: {
			state: { activeId: null as string | null },
			getHandle: vi.fn(),
			zoomIn: vi.fn(),
			zoomOut: vi.fn(),
			zoomReset: vi.fn(),
		},
		markdown: {
			state: { activeId: null as string | null },
			getHandle: vi.fn(),
			zoomIn: vi.fn(),
			zoomOut: vi.fn(),
			zoomReset: vi.fn(),
			addCommandOverview: vi.fn(),
		},
		prompts: { getAllPrompts: vi.fn(), markAsUsed: vi.fn(), toggleDrawer: vi.fn() },
		repositories: {
			getRepoPathForTerminal: vi.fn(() => null),
			state: { activeRepoPath: "/repo" as string | null, repositories: { "/repo": { activeBranch: "main" } } },
		},
		terminals: {
			state: { activeId: "term-1" as string | null },
			getActive: vi.fn(),
			getPreviousActiveId: vi.fn(),
			stepHistory: vi.fn(),
			getIds: vi.fn(),
			get: vi.fn(),
			isDetached: vi.fn(),
			toggleBlockFold: vi.fn(),
		},
		toasts: { add: vi.fn() },
		ui: {
			toggleFocusMode: vi.fn(),
			toggleMarkdownPanel: vi.fn(),
			toggleSidebar: vi.fn(),
			toggleIdeasPanel: vi.fn(),
			toggleFileBrowserPanel: vi.fn(),
			requestFileBrowserContentSearch: vi.fn(),
			toggleOutlinePanel: vi.fn(),
			isDetached: vi.fn(),
			toggleGitPanelOnTab: vi.fn(),
			setDiffViewMode: vi.fn(),
			toggleAiTriagePanel: vi.fn(),
		},
	},
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({ open: mockDialogs.open, save: mockDialogs.save }));
vi.mock("../../invoke", () => ({ invoke: mockInvoke }));
vi.mock("../../keybindingDefaults", () => ({ normalizeCombo: (value: string) => value.toLowerCase() }));
vi.mock("../../panelRouter", () => ({ detachPanel: vi.fn(), togglePanel: vi.fn() }));

vi.mock("../../stores/agentsSection", () => ({
	agentsSection: {
		overview: () => ({ needsYou: [{ type: "agent", row: { agent: { id: "term-2" } } }] }),
		reveal: vi.fn(),
	},
}));
vi.mock("../../stores/branchSwitcher", () => ({ branchSwitcherStore: { toggle: vi.fn() } }));
vi.mock("../../stores/commandPalette", () => ({ commandPaletteStore: { toggle: vi.fn() } }));
vi.mock("../../stores/diffTabs", () => ({ diffTabsStore: mockStores.diff }));
vi.mock("../../stores/editorTabs", () => ({ editorTabsStore: mockStores.editor }));
vi.mock("../../stores/errorLog", () => ({ errorLogStore: { toggle: vi.fn() } }));
vi.mock("../../stores/globalWorkspace", () => ({
	globalWorkspaceStore: {
		hasPromoted: vi.fn(() => false),
		isActive: vi.fn(),
		activate: vi.fn(),
		deactivate: vi.fn(),
		isManualWorkspaceActive: vi.fn(() => false),
		setScope: vi.fn(),
		getLiveManualMembers: vi.fn(() => []),
	},
	MANUAL_SCOPE: "__manual__",
}));
vi.mock("../../stores/mcpPopup", () => ({ mcpPopupStore: { toggle: vi.fn() } }));
vi.mock("../../stores/mdTabs", () => ({ mdTabsStore: mockStores.markdown }));
vi.mock("../../stores/promptLibrary", () => ({ promptLibraryStore: mockStores.prompts }));
vi.mock("../../stores/repositories", () => ({ repositoriesStore: mockStores.repositories }));
vi.mock("../../stores/savedPaneLayouts", () => ({ paneLayoutKey: vi.fn(() => "layout-key") }));
vi.mock("../../stores/settings", () => ({
	settingsStore: { state: { defaultFontSize: 13 }, isAiTriageEnabled: vi.fn(() => true) },
}));
vi.mock("../../stores/terminals", () => ({ terminalsStore: mockStores.terminals }));
vi.mock("../../stores/toasts", () => ({ toastsStore: mockStores.toasts }));
vi.mock("../../stores/ui", () => ({ uiStore: mockStores.ui }));
vi.mock("../../stores/worktreeManager", () => ({ worktreeManagerStore: { toggle: vi.fn() } }));
vi.mock("../../transport", () => ({ isTauri: () => true }));
vi.mock("../../utils/navigateToTerminal", () => ({ navigateToTerminal: mockNavigate }));
vi.mock("../../utils/nextWaitingTerminal", () => ({ nextWaitingTerminal: vi.fn(() => "term-2") }));

import { useAppShortcutHandlers } from "../../hooks/useAppShortcutHandlers";
import { globalWorkspaceStore } from "../../stores/globalWorkspace";

function createOptions() {
	const terminalLifecycle = new Proxy(
		{ zoomIn: vi.fn(), zoomOut: vi.fn(), zoomReset: vi.fn() },
		{ get: (target, key) => Reflect.get(target, key) ?? (key === "terminalIds" ? vi.fn(() => []) : vi.fn()) },
	);
	return {
		terminalLifecycle,
		gitOps: {
			handleNewTab: vi.fn(),
			handleRunCommand: vi.fn(),
			activeWorktreePath: vi.fn((): string | undefined => "/worktree"),
		},
		splitPanes: { toggleZoomPane: vi.fn(), closeActivePane: vi.fn(), handleSplit: vi.fn() },
		quickSwitcher: { switchToBranchByIndex: vi.fn() },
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

describe("useAppShortcutHandlers", () => {
	beforeEach(() => {
		mockStores.repositories.state.activeRepoPath = "/repo";
		mockStores.diff.state.activeId = null;
		mockStores.editor.state.activeId = null;
		mockStores.markdown.state.activeId = null;
		mockStores.terminals.getActive.mockReset().mockReturnValue({ ref: { openSearch: vi.fn() }, commandBlocks: [] });
		mockStores.terminals.getPreviousActiveId.mockReset().mockReturnValue("term-previous");
		mockStores.terminals.getIds.mockReset().mockReturnValue([]);
		mockStores.terminals.get.mockReset();
		mockStores.prompts.getAllPrompts.mockReset().mockReturnValue([]);
		mockInvoke.mockReset().mockResolvedValue(undefined);
		vi.clearAllMocks();
	});

	it("routes standard zoom actions to the active code editor", () => {
		const options = createOptions();
		const handlers = useAppShortcutHandlers(options as never);
		mockStores.editor.state.activeId = "editor";
		handlers.zoomIn();
		handlers.zoomOut();
		handlers.zoomReset();
		expect(mockStores.editor.zoomIn).toHaveBeenCalledOnce();
		expect(mockStores.editor.zoomOut).toHaveBeenCalledOnce();
		expect(mockStores.editor.zoomReset).toHaveBeenCalledOnce();
		expect(options.terminalLifecycle.zoomIn).not.toHaveBeenCalled();
		expect(options.terminalLifecycle.zoomOut).not.toHaveBeenCalled();
		expect(options.terminalLifecycle.zoomReset).not.toHaveBeenCalled();
	});

	it("routes search to diff, markdown, editor, then terminal in priority order", () => {
		const diffSearch = vi.fn();
		const markdownSearch = vi.fn();
		const editorSearch = vi.fn();
		const terminalSearch = vi.fn();
		mockStores.terminals.getActive.mockReturnValue({ ref: { openSearch: terminalSearch }, commandBlocks: [] });
		mockStores.diff.getHandle.mockReturnValue({ openSearch: diffSearch });
		mockStores.markdown.getHandle.mockReturnValue({ openSearch: markdownSearch });
		mockStores.editor.getHandle.mockReturnValue({ openSearch: editorSearch });
		const handlers = useAppShortcutHandlers(createOptions() as never);

		mockStores.diff.state.activeId = "diff";
		handlers.findInTerminal();
		mockStores.diff.state.activeId = null;
		mockStores.markdown.state.activeId = "markdown";
		handlers.findInTerminal();
		mockStores.markdown.state.activeId = null;
		mockStores.editor.state.activeId = "editor";
		handlers.findInTerminal();
		mockStores.editor.state.activeId = null;
		handlers.findInTerminal();

		expect(diffSearch).toHaveBeenCalledOnce();
		expect(markdownSearch).toHaveBeenCalledOnce();
		expect(editorSearch).toHaveBeenCalledOnce();
		expect(terminalSearch).toHaveBeenCalledOnce();
	});

	it("reloadActiveTab reloads an active preview and reports whether it did", () => {
		const reload = vi.fn();
		const options = createOptions();
		const handlers = useAppShortcutHandlers(options as never);
		mockStores.markdown.state.activeId = "preview";
		mockStores.markdown.getHandle.mockReturnValue({ reload });

		expect(handlers.reloadActiveTab()).toBe(true);
		expect(reload).toHaveBeenCalledOnce();

		mockStores.markdown.state.activeId = null;
		expect(handlers.reloadActiveTab()).toBe(false);
	});

	it("handleRunCommand runs the command even while a preview is active", () => {
		const reload = vi.fn();
		const options = createOptions();
		const handlers = useAppShortcutHandlers(options as never);
		mockStores.markdown.state.activeId = "preview";
		mockStores.markdown.getHandle.mockReturnValue({ reload });

		handlers.handleRunCommand(false);
		expect(reload).not.toHaveBeenCalled();
		expect(options.gitOps.handleRunCommand).toHaveBeenCalledWith(false, expect.any(Function));
	});

	it("routes typed paths by stat result", async () => {
		const options = createOptions();
		options.promptOpenPath.mockResolvedValueOnce("/folder").mockResolvedValueOnce("/file");
		mockInvoke
			.mockResolvedValueOnce({ exists: true, is_dir: true })
			.mockResolvedValueOnce({ exists: true, is_dir: false });
		const handlers = useAppShortcutHandlers(options as never);

		handlers.openPath();
		await Promise.resolve();
		await Promise.resolve();
		handlers.openPath();
		await Promise.resolve();
		await Promise.resolve();

		expect(options.revealFolderInBrowser).toHaveBeenCalledWith("/folder");
		expect(options.handleOpenFilePath).toHaveBeenCalledWith("/file");
	});

	it("navigates previous terminals and waiting terminals through the shared navigator", () => {
		mockStores.terminals.getIds.mockReturnValue(["term-1", "term-2"]);
		mockStores.terminals.get.mockReturnValue({ awaitingInput: "question" });
		mockStores.terminals.isDetached.mockReturnValue(false);
		const handlers = useAppShortcutHandlers(createOptions() as never);

		handlers.focusLastTerminal();
		handlers.jumpWaitingTerminal();

		expect(mockNavigate).toHaveBeenNthCalledWith(1, "term-previous");
		expect(mockNavigate).toHaveBeenNthCalledWith(2, "term-2");
	});

	it("history back/forward navigate to the terminal the store steps to, and do nothing at the ends", () => {
		const handlers = useAppShortcutHandlers(createOptions() as never);
		mockStores.terminals.stepHistory.mockReturnValueOnce("term-older").mockReturnValueOnce(null);

		handlers.historyBack();
		handlers.historyForward();

		expect(mockStores.terminals.stepHistory).toHaveBeenNthCalledWith(1, "back");
		expect(mockStores.terminals.stepHistory).toHaveBeenNthCalledWith(2, "forward");
		expect(mockNavigate).toHaveBeenCalledTimes(1);
		expect(mockNavigate).toHaveBeenCalledWith("term-older");
	});

	it("executes and marks matching smart-prompt shortcuts", async () => {
		const prompt = { id: "prompt-1", name: "Review", shortcut: "Cmd+R", enabled: true };
		mockStores.prompts.getAllPrompts.mockReturnValue([prompt]);
		const options = createOptions();
		const handlers = useAppShortcutHandlers(options as never);

		expect(handlers.runSmartPromptByCombo("cmd+r")).toBe(true);
		await Promise.resolve();

		expect(mockStores.prompts.markAsUsed).toHaveBeenCalledWith("prompt-1");
		expect(options.executeSmartPrompt).toHaveBeenCalledWith(prompt);
	});

	describe("worktree-scoped tab openers", () => {
		// Regression coverage: openSessionReview/toggleDiffScroll used to read only
		// repositoriesStore.state.activeRepoPath (always the main checkout root), so
		// opening either from a worktree tab silently operated on the wrong repo path
		// (Session Diff showed "No Claude sessions found" for a worktree that had live
		// sessions). Both must prefer gitOps.activeWorktreePath(), same as
		// openFile/openFolder/newFile in this same file.
		it("opens session review against the active worktree path, not the repo root", () => {
			const options = createOptions();
			options.gitOps.activeWorktreePath.mockReturnValue("/repo/.claude/worktrees/session-diff");
			const handlers = useAppShortcutHandlers(options as never);

			handlers.openSessionReview();

			expect(mockStores.diff.addSessionReview).toHaveBeenCalledWith("/repo/.claude/worktrees/session-diff");
		});

		it("falls back to the repo root for session review when no worktree is active", () => {
			const options = createOptions();
			options.gitOps.activeWorktreePath.mockReturnValue(undefined);
			const handlers = useAppShortcutHandlers(options as never);

			handlers.openSessionReview();

			expect(mockStores.diff.addSessionReview).toHaveBeenCalledWith("/repo");
		});

		it("no-ops opening session review when neither a worktree nor a repo is active", () => {
			const options = createOptions();
			options.gitOps.activeWorktreePath.mockReturnValue(undefined);
			mockStores.repositories.state.activeRepoPath = null;
			const handlers = useAppShortcutHandlers(options as never);

			handlers.openSessionReview();

			expect(mockStores.diff.addSessionReview).not.toHaveBeenCalled();
		});

		it("toggles diff scroll against the active worktree path, not the repo root", () => {
			const options = createOptions();
			options.gitOps.activeWorktreePath.mockReturnValue("/repo/.claude/worktrees/session-diff");
			const handlers = useAppShortcutHandlers(options as never);

			handlers.toggleDiffScroll();

			expect(mockStores.diff.add).toHaveBeenCalledWith("/repo/.claude/worktrees/session-diff", "", "M");
		});

		it("falls back to the repo root for diff scroll when no worktree is active", () => {
			const options = createOptions();
			options.gitOps.activeWorktreePath.mockReturnValue(undefined);
			const handlers = useAppShortcutHandlers(options as never);

			handlers.toggleDiffScroll();

			expect(mockStores.diff.add).toHaveBeenCalledWith("/repo", "", "M");
		});

		it("no-ops toggling diff scroll when neither a worktree nor a repo is active", () => {
			const options = createOptions();
			options.gitOps.activeWorktreePath.mockReturnValue(undefined);
			mockStores.repositories.state.activeRepoPath = null;
			const handlers = useAppShortcutHandlers(options as never);

			handlers.toggleDiffScroll();

			expect(mockStores.diff.add).not.toHaveBeenCalled();
		});
	});

	describe("block navigation and folding", () => {
		it("delegates blockPrev/blockNext to the active terminal's ref", () => {
			// blockFoldToggle deliberately does NOT delegate to the ref: it picks the
			// nearest block and routes through terminalsStore.toggleBlockFold (the
			// central fold gate) — covered by the viewport-centre test below.
			const ref = { scrollToBlock: vi.fn(), toggleBlockFold: vi.fn(), openSearch: vi.fn() };
			mockStores.terminals.getActive.mockReturnValue({ ref, commandBlocks: [] });
			const handlers = useAppShortcutHandlers(createOptions() as never);

			handlers.blockPrev();
			handlers.blockNext();

			expect(ref.scrollToBlock).toHaveBeenNthCalledWith(1, "previous");
			expect(ref.scrollToBlock).toHaveBeenNthCalledWith(2, "next");
		});

		// This handler picks WHICH block to fold; whether folding is allowed at all
		// is `blockFoldingEnabled`, enforced inside `toggleBlockFold`.
		// Catches: eviction leaves the viewport centre relative while stored blocks are absolute.
		it("folds the block nearest the viewport centre after eviction", async () => {
			mockStores.terminals.getActive.mockReturnValue({
				id: "term-1",
				ref: { getSessionId: () => "session-1" },
				historyBase: 100,
				commandBlocks: [{ promptLine: 40 }, { promptLine: 140 }, { promptLine: 190 }],
			});
			// [displayOffset, historySize, screenRows] — centres the view on absolute line 190
			mockInvoke.mockResolvedValue([0, 80, 20]);
			const handlers = useAppShortcutHandlers(createOptions() as never);

			handlers.blockFoldToggle();
			await Promise.resolve();
			await Promise.resolve();

			expect(mockStores.terminals.toggleBlockFold).toHaveBeenCalledWith("term-1", 190);
		});

		it("opens search and toggles block scope for blockSearchToggle", () => {
			const ref = { openSearch: vi.fn(), toggleSearchBlockScope: vi.fn() };
			mockStores.terminals.getActive.mockReturnValue({ ref, commandBlocks: [] });
			const handlers = useAppShortcutHandlers(createOptions() as never);

			handlers.blockSearchToggle();

			expect(ref.openSearch).toHaveBeenCalledOnce();
			expect(ref.toggleSearchBlockScope).toHaveBeenCalledOnce();
		});

		it("no-ops when there is no active terminal", () => {
			mockStores.terminals.getActive.mockReturnValue(undefined);
			const handlers = useAppShortcutHandlers(createOptions() as never);

			expect(() => {
				handlers.blockPrev();
				handlers.blockNext();
				handlers.blockFoldToggle();
				handlers.blockSearchToggle();
			}).not.toThrow();
		});
	});

	/**
	 * Mirrors the sidebar pill's own one-way behavior (GlobalWorkspaceEntry.tsx)
	 * — this shortcut used to toggle activate/deactivate; it's now one-way,
	 * matching the pill exactly, and had zero test coverage before this.
	 */
	describe("toggleGlobalWorkspace", () => {
		beforeEach(() => {
			vi.mocked(globalWorkspaceStore.isManualWorkspaceActive).mockReturnValue(false);
			vi.mocked(globalWorkspaceStore.getLiveManualMembers).mockReturnValue([]);
			vi.mocked(globalWorkspaceStore.isActive).mockReturnValue(false);
		});

		it("does nothing when nothing is manually promoted", () => {
			const handlers = useAppShortcutHandlers(createOptions() as never);
			handlers.toggleGlobalWorkspace();

			expect(globalWorkspaceStore.setScope).not.toHaveBeenCalled();
			expect(globalWorkspaceStore.activate).not.toHaveBeenCalled();
		});

		it("does nothing when the manual workspace is already the active view (one-way, never deactivates)", () => {
			vi.mocked(globalWorkspaceStore.isManualWorkspaceActive).mockReturnValue(true);
			vi.mocked(globalWorkspaceStore.getLiveManualMembers).mockReturnValue(["t1"]);
			const handlers = useAppShortcutHandlers(createOptions() as never);
			handlers.toggleGlobalWorkspace();

			expect(globalWorkspaceStore.setScope).not.toHaveBeenCalled();
			expect(globalWorkspaceStore.activate).not.toHaveBeenCalled();
			expect(globalWorkspaceStore.deactivate).not.toHaveBeenCalled();
		});

		it("switches scope to MANUAL_SCOPE and activates when promoted and not already active", () => {
			vi.mocked(globalWorkspaceStore.getLiveManualMembers).mockReturnValue(["t1"]);
			const handlers = useAppShortcutHandlers(createOptions() as never);
			handlers.toggleGlobalWorkspace();

			expect(globalWorkspaceStore.setScope).toHaveBeenCalledWith("__manual__");
			expect(globalWorkspaceStore.activate).toHaveBeenCalledOnce();
		});

		it("switches scope but skips activate() when some other scope is already active (setScope alone re-syncs)", () => {
			vi.mocked(globalWorkspaceStore.getLiveManualMembers).mockReturnValue(["t1"]);
			vi.mocked(globalWorkspaceStore.isActive).mockReturnValue(true);
			const handlers = useAppShortcutHandlers(createOptions() as never);
			handlers.toggleGlobalWorkspace();

			expect(globalWorkspaceStore.setScope).toHaveBeenCalledWith("__manual__");
			expect(globalWorkspaceStore.activate).not.toHaveBeenCalled();
		});
	});
});
