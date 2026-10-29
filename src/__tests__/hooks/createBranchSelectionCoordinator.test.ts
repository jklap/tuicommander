import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { testInScope } from "../helpers/store";

const mockInvoke = vi.fn().mockResolvedValue(undefined);
vi.mock("@tauri-apps/api/core", () => ({ invoke: mockInvoke }));

// Real verifyAndBuildResumeCommand would otherwise round-trip through the
// (unmocked, in this file) rpc/transport layer — mocked here so tests can
// control exactly what a restored agent tab's resume verification returns,
// independent of that layer's own behavior in a test environment.
const mockVerifyAndBuildResumeCommand = vi.fn<(...args: unknown[]) => Promise<string | null>>();
vi.mock("../../utils/agentSession", () => ({
	verifyAndBuildResumeCommand: (...args: unknown[]) => mockVerifyAndBuildResumeCommand(...args),
}));

describe("createBranchSelectionCoordinator", () => {
	let createBranchSelectionCoordinator: typeof import("../../hooks/git/createBranchSelectionCoordinator").createBranchSelectionCoordinator;
	let repositoriesStore: typeof import("../../stores/repositories").repositoriesStore;
	let terminalsStore: typeof import("../../stores/terminals").terminalsStore;
	let paneLayoutStore: typeof import("../../stores/paneLayout").paneLayoutStore;
	let settingsStore: typeof import("../../stores/settings").settingsStore;
	let savedTerminalsFor: typeof import("../../stores/workspaceIdentity").savedTerminalsFor;

	beforeEach(async () => {
		vi.resetModules();
		mockInvoke.mockReset().mockResolvedValue(undefined);
		mockVerifyAndBuildResumeCommand.mockReset().mockResolvedValue(null);
		createBranchSelectionCoordinator = (await import("../../hooks/git/createBranchSelectionCoordinator"))
			.createBranchSelectionCoordinator;
		repositoriesStore = (await import("../../stores/repositories")).repositoriesStore;
		terminalsStore = (await import("../../stores/terminals")).terminalsStore;
		paneLayoutStore = (await import("../../stores/paneLayout")).paneLayoutStore;
		settingsStore = (await import("../../stores/settings")).settingsStore;
		savedTerminalsFor = (await import("../../stores/workspaceIdentity")).savedTerminalsFor;
		repositoriesStore._testSetHydrated(true);
	});

	afterEach(() => {
		repositoriesStore._testCancelPendingSave();
		paneLayoutStore._testCancelPendingSave();
		settingsStore._testCancelPendingSave();
	});

	const makeCoordinator = () =>
		createBranchSelectionCoordinator({
			repo: { getDiffStats: async () => ({ additions: 0, deletions: 0 }) },
			pty: { canSpawn: async () => true },
			setStatusInfo: () => {},
			getDefaultFontSize: () => 14,
		});

	// `TerminalData.repoPath` is the owning repo of record — the field
	// `reconcileTerminalOwnership` trusts over the branch arrays, where `null`
	// means "no registered repo claims this cwd, the placement is a guess". This
	// path is the opposite of a guess: it is handed the repo. Leaving the field
	// null here filed a deliberately placed terminal as parked.
	it("records the owning repo on a terminal it adds to a branch", async () => {
		await testInScope(async () => {
			repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
			repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: "/Gits/alpha" });
			repositoriesStore.setActiveWorkspace("/Gits/alpha", "main");

			const id = await makeCoordinator().handleAddTerminalToWorkspace("/Gits/alpha", "main");

			expect(id).toBeTruthy();
			expect(terminalsStore.get(id!)?.repoPath).toBe("/Gits/alpha");
			expect(repositoriesStore.findOwnerForTerminal(id!)).toEqual({
				repoPath: "/Gits/alpha",
				workspaceId: "main",
			});
		});
	});

	// `crypto.randomUUID` is only defined in a secure context (https, or
	// localhost). TUIC is also reached over plain http on a LAN address, where
	// a bare call throws instead of minting the terminal's `tuicSession` id.
	it("still adds a terminal when crypto.randomUUID is unavailable (non-secure-context remote clients)", async () => {
		const realCrypto = globalThis.crypto;
		vi.stubGlobal("crypto", {});
		try {
			await testInScope(async () => {
				repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
				repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: "/Gits/alpha" });
				repositoriesStore.setActiveWorkspace("/Gits/alpha", "main");

				const id = await makeCoordinator().handleAddTerminalToWorkspace("/Gits/alpha", "main");

				expect(id).toBeTruthy();
				expect(terminalsStore.get(id!)?.tuicSession).toBeTruthy();
			});
		} finally {
			vi.stubGlobal("crypto", realCrypto);
		}
	});

	describe("pane docking of a terminal added to a branch", () => {
		const setup = () => {
			repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
			repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: "/Gits/alpha" });
			repositoriesStore.setActive("/Gits/alpha");
			repositoriesStore.setActiveWorkspace("/Gits/alpha", "main");
		};
		const addViewed = (name: string) => {
			const id = terminalsStore.add({ sessionId: null, fontSize: 14, name, cwd: null, awaitingInput: null });
			terminalsStore.setActive(id);
			return id;
		};
		const userSplitWith = (tabId?: string) => {
			const g = paneLayoutStore.createGroup();
			if (tabId) paneLayoutStore.addTab(g, { id: tabId, type: "terminal" });
			paneLayoutStore.setRoot({ type: "leaf", id: g });
			paneLayoutStore.setActiveGroup(g);
			paneLayoutStore.split(g, "vertical");
		};

		it("docks into the split when the viewed terminal is in a pane", async () => {
			await testInScope(async () => {
				setup();
				const viewed = addViewed("viewed");
				userSplitWith(viewed);

				const id = await makeCoordinator().handleAddTerminalToWorkspace("/Gits/alpha", "main");

				expect(paneLayoutStore.getGroupForTab(id!)).toBeTruthy();
			});
		});

		it("leaves the new terminal an orphan when the viewed terminal overlays the split", async () => {
			await testInScope(async () => {
				setup();
				userSplitWith("pane-term");
				addViewed("orphan");

				const id = await makeCoordinator().handleAddTerminalToWorkspace("/Gits/alpha", "main");

				expect(paneLayoutStore.getGroupForTab(id!)).toBeNull();
				expect(terminalsStore.state.activeId).toBe(id);
			});
		});

		it("keeps the new terminal out of a tmux-shim split", async () => {
			await testInScope(async () => {
				setup();
				paneLayoutStore.arrangeSessionsAsLayout(["s1", "s2"], "tiled");

				const id = await makeCoordinator().handleAddTerminalToWorkspace("/Gits/alpha", "main");

				expect(paneLayoutStore.getGroupForTab(id!)).toBeNull();
			});
		});

		it("ignores the previously viewed terminal when it switches to another branch", async () => {
			await testInScope(async () => {
				setup();
				repositoriesStore.setWorkspace("/Gits/alpha", "feature", { worktreePath: "/Gits/alpha__wt/feature" });
				// Viewing an orphan on `main`; the target branch has its own user split on file.
				addViewed("orphan-on-main");
				const live = terminalsStore.add({ sessionId: null, fontSize: 14, name: "f1", cwd: null, awaitingInput: null });
				const live2 = terminalsStore.add({ sessionId: null, fontSize: 14, name: "f2", cwd: null, awaitingInput: null });
				repositoriesStore.addTerminalToWorkspace("/Gits/alpha", "feature", live);
				repositoriesStore.addTerminalToWorkspace("/Gits/alpha", "feature", live2);
				const { savedPaneLayouts, paneLayoutKey } = await import("../../stores/savedPaneLayouts");
				const g1 = paneLayoutStore.createGroup();
				const g2 = paneLayoutStore.createGroup();
				savedPaneLayouts.set(paneLayoutKey("/Gits/alpha", "feature"), {
					root: {
						type: "branch",
						direction: "vertical",
						children: [
							{ type: "leaf", id: g1 },
							{ type: "leaf", id: g2 },
						],
						ratios: [0.5, 0.5],
					},
					groups: {
						[g1]: { id: g1, tabs: [{ id: live, type: "terminal" }], activeTabId: live },
						[g2]: { id: g2, tabs: [{ id: live2, type: "terminal" }], activeTabId: live2 },
					},
					activeGroupId: g1,
				});

				const id = await makeCoordinator().handleAddTerminalToWorkspace("/Gits/alpha", "feature");

				expect(paneLayoutStore.getGroupForTab(id!)).toBe(g1);
			});
		});
	});

	/**
	 * `cwd: null` is not "the default directory" — the backend spawns the PTY in the
	 * user's HOME. A workspace row whose `worktreePath` was never filled in (a row
	 * created by `setWorkspace` before the first refresh writes the path) therefore
	 * opened a terminal on `~` inside a repo tab. Seen live.
	 */
	it("spawns in the repo when the workspace carries no worktree path", async () => {
		await testInScope(async () => {
			repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
			repositoriesStore.setWorkspace("/Gits/alpha", "main");

			const id = await makeCoordinator().handleAddTerminalToWorkspace("/Gits/alpha", "main");

			expect(terminalsStore.get(id!)?.cwd).toBe("/Gits/alpha");
		});
	});

	it("keeps a linked worktree's own path as the cwd", async () => {
		await testInScope(async () => {
			repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
			repositoriesStore.setWorkspace("/Gits/alpha", "feature", { worktreePath: "/Gits/alpha__wt/feature" });

			const id = await makeCoordinator().handleAddTerminalToWorkspace("/Gits/alpha", "feature");

			expect(terminalsStore.get(id!)?.cwd).toBe("/Gits/alpha__wt/feature");
		});
	});

	/** The id named a workspace that had been pruned: the terminal joined nothing,
	 *  so it rendered without a tab, and its cwd fell through to HOME. */
	it("still spawns in the repo when the workspace id names no row", async () => {
		await testInScope(async () => {
			repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
			repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: "/Gits/alpha" });

			const id = await makeCoordinator().handleAddTerminalToWorkspace("/Gits/alpha", "branch-that-was-pruned");

			expect(terminalsStore.get(id!)?.cwd).toBe("/Gits/alpha");
			// The row it was asked to join does not exist, so the pointer must not follow it.
			expect(repositoriesStore.get("/Gits/alpha")?.activeWorkspaceId).not.toBe("branch-that-was-pruned");
		});
	});

	/**
	 * The alias is an address other agents already hold. A restore that drops it
	 * hands the tab a fresh number, so "notify tu-3" reaches a different terminal
	 * — or nothing at all — after every restart.
	 */
	it("carries a saved alias onto the terminal it restores", async () => {
		await testInScope(async () => {
			repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
			repositoriesStore.setWorkspace("/Gits/alpha", "main", {
				worktreePath: "/Gits/alpha",
				savedTerminalsByClient: {
					"test-client": {
						savedAt: Date.now(),
						terminals: [
							{
								name: "claude",
								cwd: "/Gits/alpha",
								fontSize: 14,
								agentType: "claude",
								agentSessionId: null,
								tuicSession: "tab-uuid",
								agentLaunchCommand: null,
								alias: "al-3",
							},
						],
					},
				},
			});

			await makeCoordinator().handleBranchSelectInner("/Gits/alpha", "main");

			const restored = terminalsStore.getIds().map((id) => terminalsStore.get(id));
			expect(restored.map((t) => t?.alias)).toEqual(["al-3"]);
			expect(restored.map((t) => t?.tuicSession)).toEqual(["tab-uuid"]);
		});
	});

	// Catches: recreating a remote repo's saved tab, which the remote daemon refuses
	// with 403 because it cannot know an identity this desktop saved.
	it("leaves a remote repo's saved tabs to live-session adoption", async () => {
		const { setRepoConnectionLookup } = await import("../../transportRuntime");
		setRepoConnectionLookup((path) => (path.startsWith("/remote/") ? "conn-1" : undefined));
		try {
			await testInScope(async () => {
				repositoriesStore.add({ path: "/remote/beta", displayName: "beta" });
				const saved = {
					name: "brew",
					cwd: "/remote/beta",
					fontSize: 14,
					agentType: "claude" as const,
					agentSessionId: null,
					tuicSession: "remote-tab",
					agentLaunchCommand: null,
				};
				repositoriesStore.setWorkspace("/remote/beta", "main", {
					worktreePath: "/remote/beta",
					savedTerminalsByClient: { "client-a": { savedAt: Date.now(), terminals: [saved] } },
				});

				await makeCoordinator().handleBranchSelectInner("/remote/beta", "main");

				expect(terminalsStore.getIds()).toEqual([]);
				expect(
					repositoriesStore.get("/remote/beta")?.workspaces.main?.savedTerminalsByClient?.["client-a"]?.terminals,
				).toEqual([saved]);
			});
		} finally {
			setRepoConnectionLookup(() => undefined);
		}
	});

	/**
	 * A restored tab used to say only "Agent session was active" — the user had to
	 * resume it to find out what it was. The snapshot carries the last intent and
	 * prompt so the banner can name the work before the click.
	 */
	it("carries the saved intent and prompt onto the terminal it restores", async () => {
		await testInScope(async () => {
			repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
			repositoriesStore.setWorkspace("/Gits/alpha", "main", {
				worktreePath: "/Gits/alpha",
				savedTerminalsByClient: {
					"test-client": {
						savedAt: Date.now(),
						terminals: [
							{
								name: "claude",
								cwd: "/Gits/alpha",
								fontSize: 14,
								agentType: "claude",
								agentSessionId: null,
								tuicSession: "tab-uuid",
								agentLaunchCommand: null,
								alias: null,
								agentIntent: "finishing the resume banner",
								lastPrompt: "show the intent on the recovery banner",
							},
						],
					},
				},
			});

			await makeCoordinator().handleBranchSelectInner("/Gits/alpha", "main");

			const restored = terminalsStore.getIds().map((id) => terminalsStore.get(id));
			expect(restored.map((t) => t?.agentIntent)).toEqual(["finishing the resume banner"]);
			expect(restored.map((t) => t?.lastPrompt)).toEqual(["show the intent on the recovery banner"]);
		});
	});

	it("uses workspace worktreePath as cwd when no override is given (regression)", async () => {
		await testInScope(async () => {
			repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
			repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: "/Gits/alpha" });

			const id = await makeCoordinator().handleAddTerminalToWorkspace("/Gits/alpha", "main");

			expect(terminalsStore.get(id!)?.cwd).toBe("/Gits/alpha");
		});
	});

	it("uses the override cwd instead of workspace worktreePath when given", async () => {
		await testInScope(async () => {
			repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
			repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: "/Gits/alpha" });

			const id = await makeCoordinator().handleAddTerminalToWorkspace(
				"/Gits/alpha",
				"main",
				"/Gits/alpha/packages/app",
			);

			expect(terminalsStore.get(id!)?.cwd).toBe("/Gits/alpha/packages/app");
		});
	});

	it("does not change workspace association or repoPath when a cwd override is given", async () => {
		await testInScope(async () => {
			repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
			repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: "/Gits/alpha" });

			const id = await makeCoordinator().handleAddTerminalToWorkspace(
				"/Gits/alpha",
				"main",
				"/Gits/alpha/packages/app",
			);

			expect(terminalsStore.get(id!)?.repoPath).toBe("/Gits/alpha");
			expect(repositoriesStore.findOwnerForTerminal(id!)).toEqual({
				repoPath: "/Gits/alpha",
				workspaceId: "main",
			});
		});
	});

	it("does not create a terminal when the spawn budget is exhausted", async () => {
		await testInScope(async () => {
			repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
			repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: "/Gits/alpha" });

			const messages: string[] = [];
			const coordinator = createBranchSelectionCoordinator({
				repo: { getDiffStats: async () => ({ additions: 0, deletions: 0 }) },
				pty: { canSpawn: async () => false },
				setStatusInfo: (message) => messages.push(message),
				getDefaultFontSize: () => 14,
			});

			expect(await coordinator.handleAddTerminalToWorkspace("/Gits/alpha", "main")).toBeUndefined();
			expect(terminalsStore.getIds()).toHaveLength(0);
			expect(messages).toEqual(["Max sessions reached (50)"]);
		});
	});

	// Regression (2026-09-28): sidebar "Add Terminal" on a repo/branch that ISN'T the
	// currently active one flips activeRepoPath/activeWorkspaceId directly, bypassing
	// handleBranchSelectInner — the only place that used to reset/restore paneLayoutStore
	// per branch. A real split left live on the outgoing branch stayed live under the new
	// terminal, which was never docked into any pane group, rendering as an orphan on top
	// of a still-split view that belonged to a different branch entirely.
	describe("cross-branch Add Terminal and paneLayoutStore", () => {
		it("does not leave the previous branch's split live under a terminal added to a different repo/branch", async () => {
			await testInScope(async () => {
				repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
				repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: "/Gits/alpha" });
				repositoriesStore.setActive("/Gits/alpha");
				repositoriesStore.setActiveWorkspace("/Gits/alpha", "main");

				const coordinator = makeCoordinator();
				const t1 = await coordinator.handleAddTerminalToWorkspace("/Gits/alpha", "main");
				const t2 = await coordinator.handleAddTerminalToWorkspace("/Gits/alpha", "main");

				// Manually split alpha/main into two panes, one terminal per pane —
				// this is what a real user-driven split looks like at rest.
				const g1 = paneLayoutStore.createGroup();
				paneLayoutStore.addTab(g1, { id: t1!, type: "terminal" });
				const g2 = paneLayoutStore.split(g1, "vertical");
				paneLayoutStore.addTab(g2!, { id: t2!, type: "terminal" });
				expect(paneLayoutStore.isSplit()).toBe(true);

				repositoriesStore.add({ path: "/Gits/beta", displayName: "beta" });
				repositoriesStore.setWorkspace("/Gits/beta", "main", { worktreePath: "/Gits/beta" });

				// Sidebar "Add Terminal" on beta/main, while alpha/main (a different
				// repo/branch) is still active — the `needsSwitch` path.
				const t3 = await coordinator.handleAddTerminalToWorkspace("/Gits/beta", "main");

				expect(repositoriesStore.getActive()?.path).toBe("/Gits/beta");
				// beta/main has no saved split of its own, so the new terminal must land
				// in a flat, single-pane view — not inherit alpha's still-live split tree.
				expect(paneLayoutStore.isSplit()).toBe(false);
				expect(paneLayoutStore.getAllGroupIds()).toEqual([]);
				expect(terminalsStore.state.activeId).toBe(t3);

				// alpha's split must have been preserved (saved), not discarded, so
				// switching back to it restores exactly what the user had.
				await coordinator.handleBranchSelectInner("/Gits/alpha", "main");
				expect(paneLayoutStore.isSplit()).toBe(true);
				expect(new Set(paneLayoutStore.getTerminalTabIds())).toEqual(new Set([t1, t2]));
			});
		});

		// Batch 40 review (PROBLEM 664c58d1f): with the manual Global Workspace
		// showing, Add Terminal on another repo saved the WORKSPACE's layout under the
		// outgoing branch's key — overwriting (here: deleting, since it is flat) the
		// real split `globalWorkspaceStore.activate` had stashed for that branch.
		it("keeps the outgoing branch's real split when Add Terminal leaves the Global Workspace", async () => {
			await testInScope(async () => {
				const { globalWorkspaceStore } = await import("../../stores/globalWorkspace");
				const { paneLayoutKey } = await import("../../stores/savedPaneLayouts");
				repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
				repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: "/Gits/alpha" });
				repositoriesStore.setActive("/Gits/alpha");
				repositoriesStore.setActiveWorkspace("/Gits/alpha", "main");

				const coordinator = makeCoordinator();
				const t1 = await coordinator.handleAddTerminalToWorkspace("/Gits/alpha", "main");
				const t2 = await coordinator.handleAddTerminalToWorkspace("/Gits/alpha", "main");
				const g1 = paneLayoutStore.createGroup();
				paneLayoutStore.addTab(g1, { id: t1!, type: "terminal" });
				const g2 = paneLayoutStore.split(g1, "vertical");
				paneLayoutStore.addTab(g2!, { id: t2!, type: "terminal" });
				expect(paneLayoutStore.isSplit()).toBe(true);

				globalWorkspaceStore.promote(t1!);
				globalWorkspaceStore.activate(paneLayoutKey("/Gits/alpha", "main"));
				expect(globalWorkspaceStore.isManualWorkspaceActive()).toBe(true);
				expect(paneLayoutStore.isSplit()).toBe(false); // the workspace's own flat view

				repositoriesStore.add({ path: "/Gits/beta", displayName: "beta" });
				repositoriesStore.setWorkspace("/Gits/beta", "main", { worktreePath: "/Gits/beta" });
				await coordinator.handleAddTerminalToWorkspace("/Gits/beta", "main");

				expect(globalWorkspaceStore.isActive()).toBe(false);
				await coordinator.handleBranchSelectInner("/Gits/alpha", "main");
				expect(paneLayoutStore.isSplit()).toBe(true);
				expect(new Set(paneLayoutStore.getTerminalTabIds())).toEqual(new Set([t1, t2]));
			});
		});

		// A terminal closed while its branch was off-screen never reaches the saved copy
		// (the live-layout `onRemove` sweep only sees what's live). The whole split used to be
		// discarded on return; now only that terminal's pane goes.
		it("keeps the rest of a split when one of its terminals was closed while the branch was off-screen", async () => {
			await testInScope(async () => {
				repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
				repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: "/Gits/alpha" });
				repositoriesStore.setActive("/Gits/alpha");
				repositoriesStore.setActiveWorkspace("/Gits/alpha", "main");

				const coordinator = makeCoordinator();
				const t1 = (await coordinator.handleAddTerminalToWorkspace("/Gits/alpha", "main"))!;
				const t2 = (await coordinator.handleAddTerminalToWorkspace("/Gits/alpha", "main"))!;
				const t3 = (await coordinator.handleAddTerminalToWorkspace("/Gits/alpha", "main"))!;
				const g1 = paneLayoutStore.createGroup();
				paneLayoutStore.addTab(g1, { id: t1, type: "terminal" });
				const g2 = paneLayoutStore.split(g1, "vertical")!;
				paneLayoutStore.addTab(g2, { id: t2, type: "terminal" });
				const g3 = paneLayoutStore.split(g2, "horizontal")!;
				paneLayoutStore.addTab(g3, { id: t3, type: "terminal" });

				repositoriesStore.add({ path: "/Gits/beta", displayName: "beta" });
				repositoriesStore.setWorkspace("/Gits/beta", "main", { worktreePath: "/Gits/beta" });
				await coordinator.handleAddTerminalToWorkspace("/Gits/beta", "main");
				expect(paneLayoutStore.isSplit()).toBe(false);

				terminalsStore.remove(t3); // closed while alpha is off-screen

				await coordinator.handleBranchSelectInner("/Gits/alpha", "main");

				expect(paneLayoutStore.isSplit()).toBe(true);
				expect(new Set(paneLayoutStore.getTerminalTabIds())).toEqual(new Set([t1, t2]));
			});
		});

		it("falls back to a flat view when the closed terminals leave fewer than two panes", async () => {
			await testInScope(async () => {
				repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
				repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: "/Gits/alpha" });
				repositoriesStore.setActive("/Gits/alpha");
				repositoriesStore.setActiveWorkspace("/Gits/alpha", "main");

				const coordinator = makeCoordinator();
				const t1 = (await coordinator.handleAddTerminalToWorkspace("/Gits/alpha", "main"))!;
				const t2 = (await coordinator.handleAddTerminalToWorkspace("/Gits/alpha", "main"))!;
				const g1 = paneLayoutStore.createGroup();
				paneLayoutStore.addTab(g1, { id: t1, type: "terminal" });
				const g2 = paneLayoutStore.split(g1, "vertical")!;
				paneLayoutStore.addTab(g2, { id: t2, type: "terminal" });

				repositoriesStore.add({ path: "/Gits/beta", displayName: "beta" });
				repositoriesStore.setWorkspace("/Gits/beta", "main", { worktreePath: "/Gits/beta" });
				await coordinator.handleAddTerminalToWorkspace("/Gits/beta", "main");
				terminalsStore.remove(t2);

				await coordinator.handleBranchSelectInner("/Gits/alpha", "main");

				expect(paneLayoutStore.isSplit()).toBe(false);
			});
		});

		it("restores each branch's own split when hopping between two split branches", async () => {
			await testInScope(async () => {
				const coordinator = makeCoordinator();
				const open = async (repo: string, activate: boolean): Promise<[string, string]> => {
					repositoriesStore.add({ path: repo, displayName: repo });
					repositoriesStore.setWorkspace(repo, "main", { worktreePath: repo });
					if (activate) {
						repositoriesStore.setActive(repo);
						repositoriesStore.setActiveWorkspace(repo, "main");
					}
					// For the second repo this is the real "Add Terminal" click: it flips the active repo itself.
					const a = (await coordinator.handleAddTerminalToWorkspace(repo, "main"))!;
					const b = (await coordinator.handleAddTerminalToWorkspace(repo, "main"))!;
					return [a, b];
				};
				const splitLive = (x: string, y: string) => {
					const g = paneLayoutStore.createGroup();
					paneLayoutStore.addTab(g, { id: x, type: "terminal" });
					paneLayoutStore.addTab(paneLayoutStore.split(g, "vertical")!, { id: y, type: "terminal" });
				};

				const [a1, a2] = await open("/Gits/alpha", true);
				splitLive(a1, a2);
				const [b1, b2] = await open("/Gits/beta", false); // switching away saves alpha's split
				splitLive(b1, b2);

				await coordinator.handleBranchSelectInner("/Gits/alpha", "main");
				expect(new Set(paneLayoutStore.getTerminalTabIds())).toEqual(new Set([a1, a2]));

				await coordinator.handleBranchSelectInner("/Gits/beta", "main");
				expect(new Set(paneLayoutStore.getTerminalTabIds())).toEqual(new Set([b1, b2]));
			});
		});
	});

	// `handleBranchSelectInner`'s own orphan-adoption scan (lines ~267-293): a
	// terminal whose cwd matches a branch's worktreePath but was never attached to
	// it (the same race `createRepositoryRefreshCoordinator.ts`'s
	// `reconcileTerminalOwnership()` call and `RepoSection.tsx`'s chevron fix close
	// for their own trigger points) gets adopted into `branch.terminals` the
	// moment that branch is selected.
	describe("orphan adoption on branch select", () => {
		const flushRaf = () => new Promise<void>((resolve) => setTimeout(resolve, 50));

		it("adopts an unclaimed terminal whose cwd matches the branch's worktree path", async () => {
			await testInScope(async () => {
				repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
				repositoriesStore.setWorkspace("/Gits/alpha", "feature", {
					worktreePath: "/Gits/alpha-wt-feature",
				});

				const orphanId = terminalsStore.add({
					sessionId: null,
					fontSize: 14,
					name: "orphan",
					cwd: "/Gits/alpha-wt-feature",
					awaitingInput: null,
				});

				expect(repositoriesStore.get("/Gits/alpha")?.workspaces.feature?.terminals).not.toContain(orphanId);

				await makeCoordinator().handleBranchSelectInner("/Gits/alpha", "feature");
				await flushRaf();

				expect(repositoriesStore.get("/Gits/alpha")?.workspaces.feature?.terminals).toContain(orphanId);
				expect(terminalsStore.state.activeId).toBe(orphanId);
			});
		});

		// Guards the `claimedIds` set: two workspaces can point at the same
		// directory (e.g. a same-named sibling branch), and a cwd match alone must
		// not be enough to pull a terminal out of the workspace that already owns it.
		it("does not steal a terminal already claimed by a sibling workspace with the same cwd", async () => {
			await testInScope(async () => {
				repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
				repositoriesStore.setWorkspace("/Gits/alpha", "feat-1", {
					worktreePath: "/Gits/alpha-wt-shared",
				});
				repositoriesStore.setWorkspace("/Gits/alpha", "feat-2", {
					worktreePath: "/Gits/alpha-wt-shared",
				});

				const sibTermId = terminalsStore.add({
					sessionId: null,
					fontSize: 14,
					name: "sibling",
					cwd: "/Gits/alpha-wt-shared",
					awaitingInput: null,
				});
				repositoriesStore.addTerminalToWorkspace("/Gits/alpha", "feat-1", sibTermId);

				await makeCoordinator().handleBranchSelectInner("/Gits/alpha", "feat-2");
				await flushRaf();

				expect(repositoriesStore.get("/Gits/alpha")?.workspaces["feat-2"]?.terminals).not.toContain(sibTermId);
				expect(repositoriesStore.get("/Gits/alpha")?.workspaces["feat-1"]?.terminals).toContain(sibTermId);
			});
		});
	});

	// --- Characterization tests for savedTerminals restore (createBranchSelectionCoordinator.ts:235-304) ---
	// These pin down TODAY's behavior — agent-only restore — before a later change
	// makes shell restoration configurable. Any intentional behavior change here
	// must update these assertions, not just make them pass.
	describe("savedTerminals restore", () => {
		// handleBranchSelectInner schedules two nested requestAnimationFrame calls
		// to focus the active terminal. Let those real timers fire before the test
		// ends, or vitest's async-leak detector flags them as leaked.
		const flushRaf = () => new Promise<void>((resolve) => setTimeout(resolve, 50));

		const shellSaved = { name: "shell", cwd: "/Gits/alpha", fontSize: 14, agentType: null };
		const agentSaved = {
			name: "claude",
			cwd: "/Gits/alpha",
			fontSize: 14,
			agentType: "claude" as const,
			agentSessionId: "sess-1",
			tuicSession: "tuic-1",
			agentLaunchCommand: null,
		};

		function setupBranch(savedTerminals: unknown[]) {
			repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
			repositoriesStore.setWorkspace("/Gits/alpha", "main", {
				worktreePath: "/Gits/alpha",
				hadTerminals: true,
				savedTerminalsByClient: {
					"test-client": {
						savedAt: Date.now(),
						// biome-ignore lint/suspicious/noExplicitAny: test fixture, shape matches SavedTerminal
						terminals: savedTerminals as any,
					},
				},
			});
		}

		it("restores an agent tab and clears savedTerminals (consume-once)", async () => {
			await testInScope(async () => {
				setupBranch([agentSaved]);

				await makeCoordinator().handleBranchSelect("/Gits/alpha", "main");
				await flushRaf();

				const ids = terminalsStore.getIds();
				expect(ids).toHaveLength(1);
				const term = terminalsStore.get(ids[0]);
				expect(term?.cwd).toBe("/Gits/alpha");
				expect(term?.agentType).toBe("claude");
				expect(term?.agentSessionId).toBe("sess-1");
				expect(term?.tuicSession).toBe("tuic-1");
				expect(savedTerminalsFor(repositoriesStore.get("/Gits/alpha")!.workspaces.main)).toEqual([]);
			});
		});

		it("sets pendingResumeCommand on a restored agent tab when verification returns a command", async () => {
			await testInScope(async () => {
				mockVerifyAndBuildResumeCommand.mockResolvedValue("claude --resume sess-1");
				setupBranch([agentSaved]);

				await makeCoordinator().handleBranchSelect("/Gits/alpha", "main");
				await flushRaf();

				const ids = terminalsStore.getIds();
				expect(ids).toHaveLength(1);
				const term = terminalsStore.get(ids[0]);
				expect(mockVerifyAndBuildResumeCommand).toHaveBeenCalledWith("claude", "/Gits/alpha", "tuic-1", "sess-1", null);
				expect(term?.pendingResumeCommand).toBe("claude --resume sess-1");
			});
		});

		it("leaves pendingResumeCommand unset when verification returns null", async () => {
			await testInScope(async () => {
				mockVerifyAndBuildResumeCommand.mockResolvedValue(null);
				setupBranch([agentSaved]);

				await makeCoordinator().handleBranchSelect("/Gits/alpha", "main");
				await flushRaf();

				const ids = terminalsStore.getIds();
				expect(ids).toHaveLength(1);
				const term = terminalsStore.get(ids[0]);
				expect(mockVerifyAndBuildResumeCommand).toHaveBeenCalled();
				expect(term?.pendingResumeCommand).toBeNull();
			});
		});

		it("restores a shell tab as a fresh live shell in its saved cwd (restoreShellTerminals default on)", async () => {
			await testInScope(async () => {
				setupBranch([shellSaved]);

				await makeCoordinator().handleBranchSelect("/Gits/alpha", "main");
				await flushRaf();

				const ids = terminalsStore.getIds();
				expect(ids).toHaveLength(1);
				const term = terminalsStore.get(ids[0]);
				expect(term?.cwd).toBe("/Gits/alpha");
				expect(term?.name).toBe("shell");
				expect(term?.agentType == null).toBe(true);
				expect(savedTerminalsFor(repositoriesStore.get("/Gits/alpha")!.workspaces.main)).toEqual([]);
			});
		});

		it("restores both the shell and the agent tab from a mixed list (restoreShellTerminals default on)", async () => {
			await testInScope(async () => {
				setupBranch([shellSaved, agentSaved]);

				await makeCoordinator().handleBranchSelect("/Gits/alpha", "main");
				await flushRaf();

				const ids = terminalsStore.getIds();
				expect(ids).toHaveLength(2);
				const agentTypes = ids.map((id) => terminalsStore.get(id)?.agentType);
				expect(agentTypes).toContain("claude");
				expect(agentTypes).toContain(null);
			});
		});

		it("discards shell-only savedTerminals and spawns one fresh terminal when restoreShellTerminals is off", async () => {
			await testInScope(async () => {
				settingsStore.setRestoreShellTerminals(false);
				setupBranch([shellSaved]);

				await makeCoordinator().handleBranchSelect("/Gits/alpha", "main");
				await flushRaf();

				const ids = terminalsStore.getIds();
				expect(ids).toHaveLength(1);
				const term = terminalsStore.get(ids[0]);
				// The fresh spawn (handleAddTerminalToBranch), not a restored shell:
				// it gets a fresh sessionId=null tab with no agentType, not the saved name.
				expect(term?.agentType == null).toBe(true);
				expect(term?.name).not.toBe("shell");
				expect(savedTerminalsFor(repositoriesStore.get("/Gits/alpha")!.workspaces.main)).toEqual([]);
			});
		});

		it("restores only the agent tab from a mixed shell+agent savedTerminals list when restoreShellTerminals is off", async () => {
			await testInScope(async () => {
				settingsStore.setRestoreShellTerminals(false);
				setupBranch([shellSaved, agentSaved]);

				await makeCoordinator().handleBranchSelect("/Gits/alpha", "main");
				await flushRaf();

				const ids = terminalsStore.getIds();
				expect(ids).toHaveLength(1);
				expect(terminalsStore.get(ids[0])?.agentType).toBe("claude");
			});
		});

		it("leaves savedTerminals untouched when live valid terminals already exist", async () => {
			await testInScope(async () => {
				repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
				const id = terminalsStore.add({
					sessionId: "s1",
					fontSize: 14,
					name: "live",
					cwd: "/Gits/alpha",
					awaitingInput: null,
				});
				repositoriesStore.setWorkspace("/Gits/alpha", "main", {
					worktreePath: "/Gits/alpha",
					hadTerminals: true,
					terminals: [id],
					savedTerminalsByClient: {
						"test-client": { savedAt: Date.now(), terminals: [agentSaved] },
					},
				});

				await makeCoordinator().handleBranchSelect("/Gits/alpha", "main");
				await flushRaf();

				expect(terminalsStore.getIds()).toEqual([id]);
				expect(savedTerminalsFor(repositoriesStore.get("/Gits/alpha")!.workspaces.main)).toEqual([agentSaved]);
			});
		});

		it("auto-spawns a terminal the first time a branch is selected (hadTerminals=false)", async () => {
			await testInScope(async () => {
				repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
				repositoriesStore.setWorkspace("/Gits/alpha", "main", {
					worktreePath: "/Gits/alpha",
					hadTerminals: false,
				});

				await makeCoordinator().handleBranchSelect("/Gits/alpha", "main");
				await flushRaf();

				expect(terminalsStore.getIds()).toHaveLength(1);
			});
		});

		it("shows empty state when hadTerminals=true and no valid or saved terminals remain", async () => {
			await testInScope(async () => {
				repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
				repositoriesStore.setWorkspace("/Gits/alpha", "main", {
					worktreePath: "/Gits/alpha",
					hadTerminals: true,
					terminals: ["stale-gone-id"],
				});

				await makeCoordinator().handleBranchSelect("/Gits/alpha", "main");
				await flushRaf();

				expect(terminalsStore.getIds()).toHaveLength(0);
				expect(terminalsStore.state.activeId).toBeNull();
			});
		});

		it("remaps a disk-restored pane layout's terminal ids onto the newly restored terminals", async () => {
			await testInScope(async () => {
				mockInvoke.mockImplementation(async (cmd: string) => {
					if (cmd === "load_pane_layout") {
						return {
							root: { type: "leaf", id: "g1" },
							groups: {
								g1: { id: "g1", tabs: [{ id: "old-term-id", type: "terminal" }], activeTabId: "old-term-id" },
							},
							activeGroupId: "g1",
						};
					}
					return undefined;
				});
				await paneLayoutStore.loadFromDisk();

				setupBranch([agentSaved]);

				await makeCoordinator().handleBranchSelect("/Gits/alpha", "main");
				await flushRaf();

				const [newId] = terminalsStore.getIds();
				const remapped = paneLayoutStore.getTerminalTabIds();
				expect(remapped).toEqual([newId]);
			});
		});
	});

	/**
	 * A branch-row click is the same kind of "ordinary sidebar row" click as a
	 * terminal-row click (navigateToTerminal.ts) — it's another place that can
	 * exit the manual Global Workspace view. isManualWorkspaceActive() (not bare
	 * isActive()) is what keeps this from also tearing down a repo's own
	 * auto-consolidated worktree view when switching branches within it.
	 */
	describe("Global Workspace exit on branch select", () => {
		// handleBranchSelectInner schedules a requestAnimationFrame for focus
		// restoration — flush it so it doesn't leak past the test.
		const flushRaf = () => new Promise<void>((resolve) => setTimeout(resolve, 50));

		it("deactivates the manual Global Workspace before switching branches", async () => {
			await testInScope(async () => {
				const { makeTerminal } = await import("../helpers/store");
				const gw = await import("../../stores/globalWorkspace");
				const term = terminalsStore.add(makeTerminal({ name: "manual" }));
				gw.globalWorkspaceStore.promote(term);
				gw.globalWorkspaceStore.activate();
				expect(gw.globalWorkspaceStore.isManualWorkspaceActive()).toBe(true);

				repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
				repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: "/Gits/alpha" });

				await makeCoordinator().handleBranchSelectInner("/Gits/alpha", "main");
				await flushRaf();

				expect(gw.globalWorkspaceStore.isManualWorkspaceActive()).toBe(false);
			});
		});

		it("does not touch a repo's own auto-consolidated view when switching branches within it", async () => {
			await testInScope(async () => {
				const gw = await import("../../stores/globalWorkspace");
				const repoSettingsStore = (await import("../../stores/repoSettings")).repoSettingsStore;
				const hook = await import("../../hooks/useWorktreeConsolidation");

				repositoriesStore.add({ path: "/Gits/alpha", displayName: "alpha" });
				repositoriesStore.setWorkspace("/Gits/alpha", "main", { worktreePath: null, isMain: true });
				repositoriesStore.setWorkspace("/Gits/alpha", "feat-1", { worktreePath: "/Gits/alpha-wt-1" });
				repositoriesStore.setWorkspace("/Gits/alpha", "feat-2", { worktreePath: "/Gits/alpha-wt-2" });
				repoSettingsStore.getOrCreate("/Gits/alpha", "alpha");
				repoSettingsStore.update("/Gits/alpha", { autoConsolidateWorktrees: true });
				// Normally kept populated in the background by
				// useWorktreeConsolidation()'s first effect.
				gw.globalWorkspaceStore.syncScopeMembers("/Gits/alpha", hook.worktreeTerminalsOf("/Gits/alpha"));
				repositoriesStore.setActive("/Gits/alpha");
				hook.syncScopeForActiveRepo();
				expect(gw.globalWorkspaceStore.isActive()).toBe(false); // no worktree terminals yet
				gw.globalWorkspaceStore.activate();
				expect(gw.globalWorkspaceStore.getScope()).toBe("/Gits/alpha");
				expect(gw.globalWorkspaceStore.isManualWorkspaceActive()).toBe(false);

				await makeCoordinator().handleBranchSelectInner("/Gits/alpha", "feat-1");
				await flushRaf();

				// Still the repo's own scope, still active — a branch switch
				// within the same consolidated repo must not have deactivated it.
				expect(gw.globalWorkspaceStore.getScope()).toBe("/Gits/alpha");
				expect(gw.globalWorkspaceStore.isActive()).toBe(true);
			});
		});
	});
});
