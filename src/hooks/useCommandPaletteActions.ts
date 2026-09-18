import { type Accessor, createEffect, createMemo, onCleanup } from "solid-js";
import { type ActionEntry, getActionEntries, SMART_PROMPTS_CATEGORY } from "../actions/actionRegistry";
import {
	entryLabel,
	entrySection,
	SETTINGS_SEARCH_CATEGORY,
	SETTINGS_SEARCH_INDEX,
	type SettingsSearchTarget,
} from "../components/SettingsPanel/settingsSearchIndex";
import { getGlobalTabs } from "../components/SettingsPanel/settingsTabs";
import { t } from "../i18n";
import { appLogger } from "../stores/appLogger";
import { commandPaletteStore } from "../stores/commandPalette";
import { contextMenuActionsStore } from "../stores/contextMenuActionsStore";
import { designModeBrowsers, designModeStore } from "../stores/designMode";
import { handTo } from "../stores/handTo";
import { pluginStore } from "../stores/pluginStore";
import { promptLibraryStore, type SavedPrompt } from "../stores/promptLibrary";
import { repositoriesStore } from "../stores/repositories";
import { terminalsStore } from "../stores/terminals";
import { updaterStore } from "../stores/updater";
import { isTauri } from "../transport";
import { runWithFeedback } from "../utils/promptContext";
import { revealRepoInSidebar } from "../utils/revealRepoInSidebar";
import type { useGitOperations } from "./useGitOperations";
import type { ShortcutHandlers } from "./useKeyboardShortcuts";
import type { SmartPromptResult } from "./useSmartPrompts";
import type { useSplitPanes } from "./useSplitPanes";

interface CommandPaletteActionOptions {
	reviewSafeWorktrees: () => void;
	shortcutHandlers: ShortcutHandlers;
	gitOps: ReturnType<typeof useGitOperations>;
	splitPanes: ReturnType<typeof useSplitPanes>;
	executeSmartPrompt: (prompt: SavedPrompt) => Promise<SmartPromptResult>;
	/** Opens Settings, optionally deep-linked to a tab and a specific control. */
	openSettings: (tab?: string, section?: string, target?: SettingsSearchTarget) => void;
}

/** Builds the command palette's static registry plus reactive repository, plugin, terminal, and prompt actions. */
export function useCommandPaletteActions(options: CommandPaletteActionOptions): Accessor<ActionEntry[]> {
	onCleanup(designModeStore.subscribe());
	createEffect(() => {
		const path = repositoriesStore.state.activeRepoPath;
		if (path && commandPaletteStore.state.isOpen) void handTo.load(path);
	});
	return createMemo(() => {
		const entries = getActionEntries(options.shortcutHandlers);
		if (isTauri()) {
			entries.push({
				id: "remove-merged-worktrees",
				label: "Remove merged worktrees…",
				category: "Repository",
				keybinding: "",
				execute: options.reviewSafeWorktrees,
			});
		}
		const path = repositoriesStore.state.activeRepoPath;
		const activeRepo = path ? repositoriesStore.state.repositories[path] : undefined;
		const workspace = activeRepo?.activeWorkspaceId ? activeRepo.workspaces[activeRepo.activeWorkspaceId] : undefined;
		const branch = workspace?.branchName;
		if (path && branch)
			for (const target of handTo.state.targets[path] ?? []) {
				if (target.disabled) continue;
				entries.push({
					id: `hand-to:${target.id}`,
					label: `Hand ${branch} to ${target.label}`,
					category: "Bots",
					keybinding: "",
					execute: () => void handTo.hand({ path: workspace?.worktreePath ?? path, branch }, target.id),
				});
			}
		const repos = Object.values(repositoriesStore.state.repositories);

		for (const repo of repos) {
			if (repo.parked) continue;
			entries.push({
				id: `switch-repo:${repo.path}`,
				label: repo.displayName,
				category: "Repository",
				keybinding: "",
				execute: () => {
					repositoriesStore.setActive(repo.path);
					revealRepoInSidebar(repo.path);
					const branch = repo.activeWorkspaceId || Object.keys(repo.workspaces)[0];
					if (branch) void options.gitOps.handleBranchSelect(repo.path, branch);
				},
			});
		}

		for (const repo of repos) {
			if (!repo.parked) continue;
			entries.push({
				id: `unpark-repo:${repo.path}`,
				label: `Unpark: ${repo.displayName}`,
				category: "Repository",
				keybinding: "",
				execute: () => {
					repositoriesStore.setPark(repo.path, false);
					repositoriesStore.setActive(repo.path);
					revealRepoInSidebar(repo.path);
					const branch = repo.activeWorkspaceId || Object.keys(repo.workspaces)[0];
					if (branch) void options.gitOps.handleBranchSelect(repo.path, branch);
				},
			});
		}

		for (const group of Object.values(repositoriesStore.state.groups)) {
			if (group.repoOrder.length === 0) continue;
			const allParked = repositoriesStore.isGroupFullyParked(group.id);
			entries.push({
				id: allParked ? `unpark-group:${group.id}` : `park-group:${group.id}`,
				label: allParked ? `Unpark Group: ${group.name}` : `Park Group: ${group.name}`,
				category: "Repository",
				keybinding: "",
				execute: () => repositoriesStore.setParkGroup(group.id, !allParked),
			});
		}

		entries.push(
			{
				id: "add-repository",
				label: "Add Repository",
				category: "Repository",
				keybinding: "",
				execute: () => options.gitOps.handleAddRepo(),
			},
			{
				id: "check-for-updates",
				label: "Check for Updates",
				category: "Application",
				keybinding: "",
				execute: () =>
					updaterStore.checkForUpdate().catch((error) => appLogger.warn("app", "Updater check failed", error)),
			},
			{
				id: "reset-panel-sizes",
				label: "Unsplit Panes / Reset Panel Sizes",
				category: "Application",
				keybinding: "",
				execute: () => options.splitPanes.resetLayout(),
			},
			{
				id: "search-terminals",
				label: "Search Terminals",
				category: "Search",
				keybinding: "",
				execute: () => commandPaletteStore.openWithQuery("~ "),
			},
			{
				id: "search-files",
				label: "Search Files",
				category: "Search",
				keybinding: "",
				execute: () => commandPaletteStore.openWithQuery("! "),
			},
			{
				id: "search-file-contents",
				label: "Search in File Contents",
				category: "Search",
				keybinding: "",
				execute: () => commandPaletteStore.openWithQuery("? "),
			},
		);

		for (const plugin of pluginStore.state.plugins) {
			const name = plugin.manifest?.name ?? plugin.id;
			entries.push({
				id: `toggle-plugin:${plugin.id}`,
				label: `${plugin.enabled ? "Disable" : "Enable"} plugin: ${name}`,
				category: "Plugins",
				keybinding: "",
				execute: () => {
					const fresh = pluginStore.getPlugin(plugin.id);
					if (!fresh) return;
					pluginStore
						.setEnabled(plugin.id, !fresh.enabled)
						.catch((error) => appLogger.error("plugin", `Failed to toggle plugin ${name}`, error));
				},
			});
		}

		const activeTermId = terminalsStore.state.activeId;
		// The active terminal only: the label names no tab, so a fallback to
		// another session would open Chrome for an agent the user cannot see.
		const designTarget = activeTermId ? terminalsStore.get(activeTermId) : undefined;
		const designSessionId = designTarget?.agentType ? designTarget.sessionId : null;
		if (designSessionId) {
			const armed = designModeStore.isArmed(designSessionId);
			if (armed)
				entries.push({
					id: "stop-design-mode",
					label: t("tabBar.stopDesignMode", "Stop Design Mode"),
					category: "Terminal",
					keybinding: "",
					execute: () => designModeStore.toggle(designSessionId),
				});
			if (!armed)
				for (const browser of designModeBrowsers)
					entries.push({
						id: `start-design-mode-${browser.id}`,
						label: `Start Design Mode in ${browser.label}`,
						category: "Terminal",
						keybinding: "",
						execute: () => designModeStore.toggle(designSessionId, browser.id),
					});
		}
		if (activeTermId) {
			for (const worktree of options.gitOps.getWorktreeTargets(activeTermId)) {
				entries.push({
					id: `move-to-worktree:${worktree.path}`,
					label: `Move to worktree: ${worktree.branchName}`,
					category: "Terminal",
					keybinding: "",
					execute: () => options.gitOps.moveTerminalToWorktree(activeTermId, worktree.path),
				});
			}
		}

		for (const prompt of promptLibraryStore.getSmartByPlacement("command-palette")) {
			entries.push({
				id: `smart:${prompt.id}`,
				label: `Smart: ${prompt.name}`,
				category: SMART_PROMPTS_CATEGORY,
				keybinding: prompt.shortcut ?? "",
				execute: () => {
					void runWithFeedback(prompt, () => options.executeSmartPrompt(prompt));
				},
			});
		}

		for (const action of contextMenuActionsStore.getActions()) {
			entries.push({
				id: `plugin-action:${action.id}`,
				label: action.label,
				category: "Plugins",
				keybinding: "",
				execute: () => {
					const activeId = terminalsStore.state.activeId;
					const terminal = activeId ? terminalsStore.get(activeId) : null;
					action.action({ sessionId: terminal?.sessionId ?? null, repoPath: null });
				},
			});
		}

		// Individual settings (settingsSearchIndex.ts) — searchable from anywhere
		// via the palette, not just inside an already-open Settings panel.
		// Selecting one opens Settings deep-linked to that control. Restricted to
		// tabs this build offers, so an AI Chat setting only appears while its
		// flag is on and desktop-only tabs stay out of browser mode — and to
		// controls this client renders (an `isTauri()`-gated entry carries
		// `platform`), the same filter the Settings search box applies.
		const client = isTauri() ? "desktop" : "browser";
		for (const tab of getGlobalTabs()) {
			for (const entry of SETTINGS_SEARCH_INDEX) {
				if (entry.tab !== tab.key || entry.label === undefined) continue;
				if (entry.platform && entry.platform !== client) continue;
				const section = entrySection(entry);
				const label = entryLabel(entry) as string;
				const target: SettingsSearchTarget = {
					section,
					label,
					...(entry.configKey ? { configKey: entry.configKey } : {}),
				};
				entries.push({
					id: `setting:${entry.tab}:${section}:${label}`,
					label: `${label} (${tab.label} settings)`,
					category: SETTINGS_SEARCH_CATEGORY,
					keybinding: "",
					execute: () => options.openSettings(entry.tab, undefined, target),
				});
			}
		}

		return entries;
	});
}
