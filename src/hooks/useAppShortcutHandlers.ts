import { type Accessor, batch, type Setter } from "solid-js";
import { invoke } from "../invoke";
import { normalizeCombo } from "../keybindingDefaults";
import { detachPanel, togglePanel } from "../panelRouter";
import { agentsSection } from "../stores/agentsSection";
import { appLogger } from "../stores/appLogger";
import { branchSwitcherStore } from "../stores/branchSwitcher";
import { commandPaletteStore } from "../stores/commandPalette";
import { diffTabsStore } from "../stores/diffTabs";
import { editorTabsStore } from "../stores/editorTabs";
import { errorLogStore } from "../stores/errorLog";
import { globalWorkspaceStore, MANUAL_SCOPE } from "../stores/globalWorkspace";
import { mcpPopupStore } from "../stores/mcpPopup";
import { mdTabsStore } from "../stores/mdTabs";
import { promptLibraryStore, type SavedPrompt } from "../stores/promptLibrary";
import { repositoriesStore } from "../stores/repositories";
import { paneLayoutKey } from "../stores/savedPaneLayouts";
import { settingsStore } from "../stores/settings";
import { terminalsStore } from "../stores/terminals";
import { toastsStore } from "../stores/toasts";
import { uiStore } from "../stores/ui";
import { worktreeManagerStore } from "../stores/worktreeManager";
import { isTauri } from "../transport";
import { openDialog, saveDialog } from "../utils/nativeDialog";
import { navigateToTerminal } from "../utils/navigateToTerminal";
import { nextWaitingTerminal } from "../utils/nextWaitingTerminal";
import { runWithFeedback } from "../utils/promptContext";
import type { useGitOperations } from "./useGitOperations";
import type { ShortcutHandlers } from "./useKeyboardShortcuts";
import type { useQuickSwitcher } from "./useQuickSwitcher";
import type { SmartPromptResult } from "./useSmartPrompts";
import type { useSplitPanes } from "./useSplitPanes";
import type { useTerminalLifecycle } from "./useTerminalLifecycle";

interface AppShortcutHandlerOptions {
	terminalLifecycle: ReturnType<typeof useTerminalLifecycle>;
	gitOps: ReturnType<typeof useGitOperations>;
	splitPanes: ReturnType<typeof useSplitPanes>;
	quickSwitcher: ReturnType<typeof useQuickSwitcher>;
	quickSwitcherVisible: Accessor<boolean>;
	closeActiveTabOrPane: () => void;
	setRunCommandDialogVisible: Setter<boolean>;
	setSettingsPanelVisible: Setter<boolean>;
	setTaskQueueVisible: Setter<boolean>;
	setHelpPanelVisible: Setter<boolean>;
	setShowProcessManager: Setter<boolean>;
	setShowGenerators: Setter<boolean>;
	setShowRemoteQr: Setter<boolean>;
	promptOpenPath: () => Promise<string | null>;
	handleOpenFilePath: (absolutePath: string) => void;
	revealFolderInBrowser: (absolutePath: string) => void;
	executeSmartPrompt: (prompt: SavedPrompt) => Promise<SmartPromptResult>;
}

/** Constructs the shared keyboard, palette, and native-menu action callbacks. */
export function useAppShortcutHandlers(options: AppShortcutHandlerOptions): ShortcutHandlers {
	const { terminalLifecycle, gitOps, splitPanes, quickSwitcher } = options;
	const zoomAll = (action: "zoomIn" | "zoomOut" | "zoomReset") => {
		batch(() => {
			terminalLifecycle[`${action}All`]();
			for (const id of mdTabsStore.getIds()) mdTabsStore[action](id);
			for (const id of editorTabsStore.getIds()) {
				editorTabsStore[action](settingsStore.state.defaultFontSize, id);
			}
		});
	};
	return {
		zoomIn: () =>
			editorTabsStore.state.activeId
				? editorTabsStore.zoomIn(settingsStore.state.defaultFontSize)
				: mdTabsStore.state.activeId
					? mdTabsStore.zoomIn()
					: terminalLifecycle.zoomIn(),
		zoomOut: () =>
			editorTabsStore.state.activeId
				? editorTabsStore.zoomOut(settingsStore.state.defaultFontSize)
				: mdTabsStore.state.activeId
					? mdTabsStore.zoomOut()
					: terminalLifecycle.zoomOut(),
		zoomReset: () =>
			editorTabsStore.state.activeId
				? editorTabsStore.zoomReset(settingsStore.state.defaultFontSize)
				: mdTabsStore.state.activeId
					? mdTabsStore.zoomReset()
					: terminalLifecycle.zoomReset(),
		zoomInAll: () => zoomAll("zoomIn"),
		zoomOutAll: () => zoomAll("zoomOut"),
		zoomResetAll: () => zoomAll("zoomReset"),
		createNewTerminal: gitOps.handleNewTab,
		closeTerminal: terminalLifecycle.closeTerminal,
		reopenClosedTab: terminalLifecycle.reopenClosedTab,
		navigateTab: terminalLifecycle.navigateTab,
		focusLastTerminal: () => {
			const previousId = terminalsStore.getPreviousActiveId();
			if (previousId) navigateToTerminal(previousId);
		},
		historyBack: () => {
			const id = terminalsStore.stepHistory("back");
			if (id) navigateToTerminal(id);
		},
		historyForward: () => {
			const id = terminalsStore.stepHistory("forward");
			if (id) navigateToTerminal(id);
		},
		jumpWaitingTerminal: () => {
			// Visit the agent rows from the same list as the pinned section.
			const waiting = agentsSection
				.overview()
				.needsYou.flatMap((item) => (item.type === "agent" || item.type === "report" ? [item.row.agent.id] : []));
			const next = nextWaitingTerminal(waiting, terminalsStore.state.activeId);
			if (next) navigateToTerminal(next);
			else if (agentsSection.overview().needsYou.length) agentsSection.reveal();
		},
		clearTerminal: terminalLifecycle.clearTerminal,
		refreshTerminal: terminalLifecycle.refreshTerminal,
		clearScrollback: terminalLifecycle.clearScrollback,
		scrollToTop: terminalLifecycle.scrollToTop,
		scrollToBottom: terminalLifecycle.scrollToBottom,
		scrollPageUp: terminalLifecycle.scrollPageUp,
		scrollPageDown: terminalLifecycle.scrollPageDown,
		toggleZoomPane: splitPanes.toggleZoomPane,
		toggleFocusMode: uiStore.toggleFocusMode,
		closeActivePane: splitPanes.closeActivePane,
		closeActiveTabOrPane: options.closeActiveTabOrPane,
		terminalIds: terminalLifecycle.terminalIds,
		handleTerminalSelect: terminalLifecycle.handleTerminalSelect,
		handleSplit: splitPanes.handleSplit,
		handleRunCommand: (forceDialog) => {
			gitOps.handleRunCommand(forceDialog, () => options.setRunCommandDialogVisible(true));
		},
		reloadActiveTab: () => {
			const activeId = mdTabsStore.state.activeId;
			const handle = activeId ? mdTabsStore.getHandle<{ reload?: () => void }>(activeId) : undefined;
			if (!handle?.reload) return false;
			handle.reload();
			return true;
		},
		switchToBranchByIndex: quickSwitcher.switchToBranchByIndex,
		isQuickSwitcherOpen: options.quickSwitcherVisible,
		toggleMarkdownPanel: uiStore.toggleMarkdownPanel,
		toggleSidebar: uiStore.toggleSidebar,
		togglePromptLibrary: promptLibraryStore.toggleDrawer,
		toggleSettings: () => options.setSettingsPanelVisible((visible) => !visible),
		toggleTaskQueue: () => options.setTaskQueueVisible((visible) => !visible),
		toggleGitOpsPanel: () => togglePanel("git"),
		toggleHelpPanel: () => options.setHelpPanelVisible((visible) => !visible),
		toggleIdeasPanel: uiStore.toggleIdeasPanel,
		toggleFileBrowserPanel: uiStore.toggleFileBrowserPanel,
		requestFileBrowserContentSearch: uiStore.requestFileBrowserContentSearch,
		toggleOutlinePanel: uiStore.toggleOutlinePanel,
		// Lazy: the Discussion store pulls in the Progress journal.
		askSideQuestion: () => void import("../stores/discussion").then((m) => m.discussionStore.requestAsk()),
		findInTerminal: () => {
			const diffId = diffTabsStore.state.activeId;
			if (diffId) {
				diffTabsStore.getHandle<{ openSearch: () => void }>(diffId)?.openSearch();
				return;
			}
			const markdownId = mdTabsStore.state.activeId;
			if (markdownId) {
				mdTabsStore.getHandle<{ openSearch: () => void }>(markdownId)?.openSearch();
				return;
			}
			const editorId = editorTabsStore.state.activeId;
			if (editorId) {
				editorTabsStore.getHandle<{ openSearch: () => void }>(editorId)?.openSearch();
				return;
			}
			terminalsStore.getActive()?.ref?.openSearch();
		},
		toggleCommandPalette: commandPaletteStore.toggle,
		toggleActivityDashboard: () => togglePanel("activity"),
		toggleWorktreeManager: worktreeManagerStore.toggle,
		toggleBranchSwitcher: branchSwitcherStore.toggle,
		toggleErrorLog: errorLogStore.toggle,
		toggleBranchesTab: () => (uiStore.isDetached("git") ? togglePanel("git") : uiStore.toggleGitPanelOnTab("branches")),
		toggleAiChatPanel: () => togglePanel("ai-chat"),
		toggleMcpPopup: mcpPopupStore.toggle,
		// One-way, matching the sidebar pill (GlobalWorkspaceEntry.tsx): always
		// means "show the manual Global Workspace," never deactivates. The only
		// way to leave it is clicking a terminal within a repo in the sidebar.
		toggleGlobalWorkspace: () => {
			if (globalWorkspaceStore.isManualWorkspaceActive()) return;
			if (globalWorkspaceStore.getLiveManualMembers().length === 0) return;
			globalWorkspaceStore.setScope(MANUAL_SCOPE);
			if (!globalWorkspaceStore.isActive()) {
				const repoPath = repositoriesStore.state.activeRepoPath;
				const repo = repoPath ? repositoriesStore.state.repositories[repoPath] : null;
				const key = repoPath && repo?.activeWorkspaceId ? paneLayoutKey(repoPath, repo.activeWorkspaceId) : undefined;
				globalWorkspaceStore.activate(key);
			}
		},
		toggleDiffScroll: () => {
			const repoPath = gitOps.activeWorktreePath() || repositoriesStore.state.activeRepoPath;
			if (!repoPath) return;
			// The Diff Scroll tab is identified structurally (`filePath === ""`),
			// not by a shared global view mode — opening it must never affect any
			// other open per-file diff tab.
			diffTabsStore.add(repoPath, "", "M");
		},
		openSessionReview: () => {
			const repoPath = gitOps.activeWorktreePath() || repositoriesStore.state.activeRepoPath;
			if (!repoPath) return;
			diffTabsStore.addSessionReview(repoPath);
		},
		openFile: () => {
			const defaultPath = gitOps.activeWorktreePath() || repositoriesStore.state.activeRepoPath || undefined;
			void openDialog({ multiple: false, directory: false, defaultPath })
				.then((selected) => {
					if (typeof selected === "string") options.handleOpenFilePath(selected);
				})
				.catch((error) => {
					appLogger.error("app", "Open file dialog failed", error);
					toastsStore.add("Open file failed", String(error), "error", true);
				});
		},
		openFolder: () => {
			const defaultPath = gitOps.activeWorktreePath() || repositoriesStore.state.activeRepoPath || undefined;
			void openDialog({ multiple: false, directory: true, defaultPath })
				.then((selected) => {
					if (typeof selected === "string") options.revealFolderInBrowser(selected);
				})
				.catch((error) => {
					appLogger.error("app", "Open folder dialog failed", error);
					toastsStore.add("Open folder failed", String(error), "error", true);
				});
		},
		openPath: () => {
			void options
				.promptOpenPath()
				.then(async (path) => {
					if (!path) return;
					const stat = await invoke<{ exists: boolean; is_dir: boolean }>("stat_path", { path });
					if (!stat.exists) {
						appLogger.warn("app", "Open Path: path does not exist", { path });
						toastsStore.add("Path does not exist", path, "warn", true);
						return;
					}
					if (stat.is_dir) options.revealFolderInBrowser(path);
					else options.handleOpenFilePath(path);
				})
				.catch((error) => {
					appLogger.error("app", "Open path failed", error);
					toastsStore.add("Open path failed", String(error), "error", true);
				});
		},
		openSecondaryWindow: () => {
			invoke("open_secondary_window", {}).catch((error) =>
				appLogger.error("app", "Failed to open secondary window", error),
			);
		},
		toggleCommandOverview: mdTabsStore.addCommandOverview,
		openTasks: mdTabsStore.addTasks,
		openBrowser: () => mdTabsStore.addBrowser("", repositoriesStore.state.activeRepoPath ?? undefined),
		toggleComposePanel: () => terminalsStore.getActive()?.ref?.toggleCompose(),
		detachActivityDashboard: () => {
			if (!isTauri()) return;
			detachPanel("activity").catch((error) =>
				appLogger.error("app", "Failed to detach Activity Dashboard", { error: String(error) }),
			);
		},
		toggleProcessManager: () => options.setShowProcessManager((visible) => !visible),
		toggleGenerators: () => options.setShowGenerators((visible) => !visible),
		showRemoteQr: () => options.setShowRemoteQr(true),
		blockPrev: () => terminalsStore.getActive()?.ref?.scrollToBlock("previous"),
		blockNext: () => terminalsStore.getActive()?.ref?.scrollToBlock("next"),
		blockFoldToggle: toggleNearestCommandBlock,
		blockSearchToggle: () => {
			const ref = terminalsStore.getActive()?.ref;
			ref?.openSearch();
			ref?.toggleSearchBlockScope();
		},
		newFile: () => {
			const defaultPath = gitOps.activeWorktreePath() || repositoriesStore.state.activeRepoPath || undefined;
			void saveDialog({ title: "New File", defaultPath })
				.then(async (target) => {
					if (typeof target !== "string") return;
					await invoke("write_external_file", { path: target, content: "" });
					options.handleOpenFilePath(target);
				})
				.catch((error) => {
					appLogger.error("app", "New file creation failed", error);
					toastsStore.add("New file failed", String(error), "error", true);
				});
		},
		runSmartPromptByCombo: (combo) => {
			const prompt = promptLibraryStore
				.getAllPrompts()
				.find(
					(candidate) =>
						candidate.enabled !== false && candidate.shortcut && normalizeCombo(candidate.shortcut) === combo,
				);
			if (!prompt) return false;
			promptLibraryStore.markAsUsed(prompt.id);
			void runWithFeedback(prompt, () => options.executeSmartPrompt(prompt));
			return true;
		},
	};
}

function toggleNearestCommandBlock(): void {
	// No `blockFoldingEnabled` check here on purpose: `toggleBlockFold` enforces
	// it for every caller, so this path cannot drift from CanvasTerminal's.
	const terminal = terminalsStore.getActive();
	if (!terminal?.ref || terminal.commandBlocks.length === 0) return;
	const sessionId = terminal.ref.getSessionId();
	if (!sessionId) return;
	invoke<[number, number, number]>("terminal_scroll_info", { sessionId })
		.then(([offset, total, screenRows]) => {
			const viewCenter = terminal.historyBase + total - offset + Math.floor(screenRows / 2);
			const blocks = terminal.commandBlocks.filter((block) => block.promptLine >= terminal.historyBase);
			if (blocks.length === 0) return;
			let nearest = blocks[0];
			let bestDistance = Math.abs(nearest.promptLine - viewCenter);
			for (let index = 1; index < blocks.length; index++) {
				const distance = Math.abs(blocks[index].promptLine - viewCenter);
				if (distance < bestDistance) {
					nearest = blocks[index];
					bestDistance = distance;
				}
			}
			terminalsStore.toggleBlockFold(terminal.id, nearest.promptLine);
		})
		.catch(() => {});
}
