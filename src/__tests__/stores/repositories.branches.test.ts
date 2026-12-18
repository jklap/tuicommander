import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { testInScope, testInScopeAsync } from "../helpers/store";

vi.unmock("../../stores/appLogger");

const mockInvoke = vi.fn().mockResolvedValue(undefined);
vi.mock("@tauri-apps/api/core", () => ({ invoke: mockInvoke }));

describe("repositoriesStore branch coverage", () => {
	let store: typeof import("../../stores/repositories").repositoriesStore;
	let CLIENT: string;

	beforeEach(async () => {
		vi.resetModules();
		vi.useFakeTimers();
		mockInvoke.mockReset().mockResolvedValue(undefined);
		localStorage.clear();
		vi.doMock("@tauri-apps/api/core", () => ({ invoke: mockInvoke }));
		store = (await import("../../stores/repositories")).repositoriesStore;
		CLIENT = (await import("../../stores/clientInstance")).CLIENT_INSTANCE_ID;
		store._testSetHydrated(true);
	});
	afterEach(() => {
		vi.useRealTimers();
	});

	function seed() {
		store.add({ path: "/r", displayName: "r" });
		store.setWorkspace("/r", "w1", { branchName: "w1", worktreePath: "/wt1" } as never);
		store.setWorkspace("/r", "w2", { branchName: "w2" } as never);
		return "/r";
	}

	it("mutators targeting an unknown repo or workspace are silent no-ops", () => {
		testInScope(() => {
			store.setDisplayName("/none", "x");
			store.setWorktreeDiagnostics("/none", []);
			store.setDetachedWorktrees("/none", []);
			store.setDeclaredWorktree("/none", "peer", { workspaceId: "w", branch: "b", worktreePath: "/p" });
			store.setRunCommand("/none", "w", "x");
			store.setCiAutoHeal("/none", "w", undefined);
			store.updateWorkspaceStats("/none", "w", 1, 2);
			store.removeWorkspace("/none", "w");
			store.renameBranch("/none", "a", "b");
			store.mergeWorkspaceState("/none", "a", "b");
			store.toggleWorkspaceTabsCollapsed("/none", "w");
			expect(store.get("/none")).toBeUndefined();
			expect(store.getPaths()).toEqual([]);

			const repo = seed();
			store.setRunCommand(repo, "nope", "x");
			store.setCiAutoHeal(repo, "nope", undefined);
			store.updateWorkspaceStats(repo, "nope", 1, 2);
			store.removeWorkspace(repo, "nope");
			store.renameBranch(repo, "nope", "z");
			store.mergeWorkspaceState(repo, "w1", "nope");
			store.mergeWorkspaceState(repo, "nope", "w1");
			expect(Object.keys(store.get(repo)?.workspaces ?? {}).sort()).toEqual(["w1", "w2"]);
		});
	});

	it("known-repo setters write through", () => {
		testInScope(() => {
			const repo = seed();
			store.setDisplayName(repo, "renamed");
			store.setWorktreeDiagnostics(repo, [{ path: "/x" } as never]);
			store.setDetachedWorktrees(repo, [{ path: "/d" } as never]);
			store.setDeclaredWorktree(repo, "peer", { workspaceId: "w1", branch: "w1", worktreePath: "/wt1" });
			store.setRunCommand(repo, "w1", "npm start");
			store.setCiAutoHeal(repo, "w1", { healing: true } as never);
			store.updateWorkspaceStats(repo, "w1", 3, 4);
			const r = store.get(repo);
			expect(r?.displayName).toBe("renamed");
			expect(r?.worktreeDiagnostics).toHaveLength(1);
			expect(r?.detachedWorktrees).toHaveLength(1);
			expect(r?.declaredWorktrees?.peer.workspaceId).toBe("w1");
			expect(r?.workspaces.w1.runCommand).toBe("npm start");
			expect(r?.workspaces.w1.additions).toBe(3);
			// removing the workspace drops the peer placement pointing at it
			store.removeWorkspace(repo, "w1");
			expect(store.get(repo)?.declaredWorktrees?.peer).toBeUndefined();
		});
	});

	it("removeTerminalFromWorkspace clears only this client's saved set when last terminal leaves", () => {
		testInScope(() => {
			const repo = seed();
			store.addTerminalToWorkspace(repo, "w1", "t1");
			store.setWorkspace(repo, "w1", {
				savedTerminalsByClient: {
					[CLIENT]: { savedAt: 1, terminals: [{ name: "x", cwd: null } as never] },
				},
			} as never);
			store.removeTerminalFromWorkspace(repo, "w1", "t1");
			expect(store.get(repo)?.workspaces.w1.savedTerminalsByClient?.[CLIENT]?.terminals).toEqual([]);
			// no saved terminals for this client: the clear branch is skipped
			store.addTerminalToWorkspace(repo, "w2", "t2");
			store.removeTerminalFromWorkspace(repo, "w2", "t2");
			expect(store.get(repo)?.workspaces.w2.savedTerminalsByClient?.[CLIENT]).toBeUndefined();
			// still has another terminal: untouched
			store.addTerminalToWorkspace(repo, "w2", "a");
			store.addTerminalToWorkspace(repo, "w2", "b");
			store.removeTerminalFromWorkspace(repo, "w2", "a");
			expect(store.get(repo)?.workspaces.w2.terminals).toEqual(["b"]);
		});
	});

	it("mergeWorkspaceState moves terminals and carries flags only when target lacks them", () => {
		testInScope(() => {
			const repo = seed();
			store.addTerminalToWorkspace(repo, "w1", "a");
			store.addTerminalToWorkspace(repo, "w1", "dup");
			store.addTerminalToWorkspace(repo, "w2", "dup");
			store.setWorkspace(repo, "w1", {
				hadTerminals: true,
				lastActiveTerminal: "a",
				savedTerminalsByClient: { c1: { savedAt: 1, terminals: [] } },
			} as never);
			store.mergeWorkspaceState(repo, "w1", "w2");
			const t = store.get(repo)?.workspaces.w2;
			expect(t?.terminals).toEqual(["dup", "a"]);
			expect(t?.hadTerminals).toBe(true);
			expect(t?.lastActiveTerminal).toBe("a");
			expect(t?.savedTerminalsByClient?.c1).toBeDefined();
			expect(store.get(repo)?.workspaces.w1.terminals).toEqual([]);

			// Target already has saved terminals and a last-active terminal: both kept.
			store.setWorkspace(repo, "w1", {
				lastActiveTerminal: "zzz",
				savedTerminalsByClient: { c2: { savedAt: 2, terminals: [] } },
			} as never);
			store.mergeWorkspaceState(repo, "w1", "w2");
			expect(store.get(repo)?.workspaces.w2.lastActiveTerminal).toBe("a");
			expect(store.get(repo)?.workspaces.w2.savedTerminalsByClient?.c2).toBeUndefined();
		});
	});

	it("renameBranch moves the workspace key", () => {
		testInScope(() => {
			const repo = seed();
			store.renameBranch(repo, "w2", "main");
			expect(store.get(repo)?.workspaces.main?.isMain).toBe(true);
			expect(store.get(repo)?.workspaces.w2).toBeUndefined();
		});
	});

	describe("groups", () => {
		it("operations on unknown groups are no-ops", () => {
			testInScope(() => {
				store.deleteGroup("nope");
				store.setGroupColor("nope", "red");
				store.toggleGroupCollapsed("nope");
				store.addRepoToGroup("/r", "nope");
				store.reorderRepoInGroup("nope", 0, 1);
				store.moveRepoBetweenGroups("/r", "nope", "nope2", 0);
				expect(store.getGroupForRepo("/r")).toBeUndefined();
			});
		});

		it("create/rename/delete groups, assign and move repos, layout caches and ordering", () => {
			testInScope(() => {
				store.add({ path: "/a", displayName: "a" });
				store.add({ path: "/b", displayName: "b" });
				store.add({ path: "/c", displayName: "c" });
				const g1 = store.createGroup("One") as string;
				const g2 = store.createGroup("Two") as string;
				expect(store.createGroup("one")).toBeNull();
				expect(store.renameGroup(g1, "two")).toBe(false);
				expect(store.renameGroup(g1, "Uno")).toBe(true);
				store.setGroupColor(g1, "#fff");
				store.toggleGroupCollapsed(g1);
				expect(store.state.groups[g1].collapsed).toBe(true);
				store.addRepoToGroup("/a", g1);
				store.addRepoToGroup("/b", g1);
				store.reorderRepoInGroup(g1, 0, 1);
				expect(store.state.groups[g1].repoOrder).toEqual(["/b", "/a"]);
				store.moveRepoBetweenGroups("/a", g1, g2, 0);
				expect(store.getGroupForRepo("/a")?.id).toBe(g2);
				store.reorderGroups(0, 1);
				const l1 = store.getGroupedLayout();
				expect(store.getGroupedLayout()).toBe(l1);
				expect(l1.ungrouped.map((r) => r.path)).toEqual(["/c"]);
				store.setPark("/b", true);
				const l2 = store.getGroupedLayout();
				expect(l2.groups.flatMap((g) => g.repos.map((r) => r.path))).not.toContain("/b");
				expect(
					store
						.getAllReposOrdered()
						.map((r) => r.path)
						.sort(),
				).toEqual(["/a", "/b", "/c"]);
				store.removeRepoFromGroup("/a");
				store.removeRepoFromGroup("/a");
				store.deleteGroup(g1);
				const l3 = store.getGroupedLayout();
				expect(l3.groups.map((g) => g.group.id)).toEqual([g2]);
			});
		});
	});

	describe("lookups", () => {
		it("findOwnerForTerminal and getRepoForTerminal handle unknown terminals", () => {
			testInScope(() => {
				const repo = seed();
				expect(store.findOwnerForTerminal("zz")).toBeNull();
				store.addTerminalToWorkspace(repo, "w1", "t1");
				expect(store.findOwnerForTerminal("t1")).toEqual({ repoPath: repo, workspaceId: "w1" });
				expect(store.getRepoPathForTerminal("t1")).toBe(repo);
				expect(store.getRepoPathForTerminal("zz")).toBeNull();
			});
		});

		it("setActiveWorkspace ignores unknown workspace; null clears", () => {
			testInScope(() => {
				const repo = seed();
				store.setActiveWorkspace(repo, "nope");
				store.setActiveWorkspace(repo, "w1");
				expect(store.get(repo)?.activeWorkspaceId).toBe("w1");
				store.setActiveWorkspace(repo, null);
				expect(store.get(repo)?.activeWorkspaceId).toBeNull();
			});
		});
	});

	describe("misc accessors and snapshots", () => {
		it("lookups on unknown repos return neutral values", () => {
			testInScope(() => {
				expect(store.getConnectionId("/none")).toBeUndefined();
				expect(store.getWorkspace("/none", "w")).toBeUndefined();
				expect(store.branchNameFor("/none", "w")).toBe("w");
				expect(store.workspaceIdOnBranch("/none", "b")).toBeNull();
				expect(store.isGitRepo("/none")).toBe(true);
				expect(store.getActive()).toBeUndefined();
				expect(store.getActiveTerminals()).toEqual([]);
				expect(store.getRepoForTerminal("zz")).toBeNull();
				expect(store.isGroupFullyParked("nope")).toBe(false);
				store.setPark("/none", true);
				store.setParkGroup("nope", true);
			});
		});

		it("lookups on a known repo", () => {
			testInScope(() => {
				const repo = seed();
				store.setActive(repo);
				store.setActiveWorkspace(repo, "w1");
				store.addTerminalToWorkspace(repo, "w1", "t1");
				store.addTerminalToWorkspace(repo, "w1", "t2");
				expect(store.branchNameFor(repo, "w1")).toBe("w1");
				expect(store.workspaceIdOnBranch(repo, "w2")).toBe("w2");
				expect(store.workspaceIdOnBranch(repo, "zzz")).toBeNull();
				expect(store.getActiveTerminals()).toEqual(["t1", "t2"]);
				expect(store.getRepoForTerminal("t1")).toBe("r");
				store.setActiveWorkspace(repo, null);
				expect(store.getActiveTerminals()).toEqual([]);
				store.reorderTerminals(repo, "w1", 0, 1);
				expect(store.get(repo)?.workspaces.w1.terminals).toEqual(["t2", "t1"]);
				store.reorderRepo(0, 0);
			});
		});

		it("park, park group and group-fully-parked", () => {
			testInScope(() => {
				store.add({ path: "/a", displayName: "a" });
				store.add({ path: "/b", displayName: "b" });
				const g = store.createGroup("G") as string;
				expect(store.isGroupFullyParked(g)).toBe(false);
				store.addRepoToGroup("/a", g);
				store.addRepoToGroup("/b", g);
				store.setParkGroup(g, true);
				expect(store.isGroupFullyParked(g)).toBe(true);
				expect(store.getParkedRepos()).toHaveLength(2);
				expect(store.getOrderedRepos()).toHaveLength(0);
				expect(mockInvoke).toHaveBeenCalledWith("stop_repo_watcher", { repoPath: "/a" });
				store.setPark("/a", false);
				expect(store.isGroupFullyParked(g)).toBe(false);
			});
		});

		it("park logs a warning when the watcher command fails", async () => {
			store.add({ path: "/a", displayName: "a" });
			mockInvoke.mockRejectedValue(new Error("nope"));
			store.setPark("/a", true);
			await vi.advanceTimersByTimeAsync(10);
			expect(store.get("/a")?.parked).toBe(true);
		});

		it("snapshotTerminals skips unknown repos/workspaces and clearSavedTerminals only touches this client", () => {
			testInScope(() => {
				const repo = seed();
				store.snapshotTerminals(
					new Map([
						["/none", new Map([["w1", []]])],
						[
							repo,
							new Map([
								["nope", []],
								["w1", [{ name: "x", cwd: null } as never]],
							]),
						],
					]),
				);
				expect(store.get(repo)?.workspaces.w1.savedTerminalsByClient?.[CLIENT]?.terminals).toHaveLength(1);
				expect(store.get(repo)?.workspaces.w2.savedTerminalsByClient?.[CLIENT]).toBeUndefined();
				store.clearSavedTerminals();
				expect(store.get(repo)?.workspaces.w1.savedTerminalsByClient?.[CLIENT]?.terminals).toEqual([]);
				expect(store.get(repo)?.workspaces.w2.savedTerminalsByClient).toBeUndefined();
			});
		});

		it("revisions start at zero and git revision follows bumps", () => {
			testInScope(() => {
				expect(store.getRevision("/x")).toBe(0);
				expect(store.getGitRevision("/x")).toBe(0);
				store.bumpRevision("/x");
				expect(store.getRevision("/x")).toBe(1);
				expect(store.getGitRevision("/x")).toBe(0);
				store.bumpGitRevision("/x");
				expect(store.getGitRevision("/x")).toBe(1);
				expect(store.getRevision("/x")).toBe(2);
				expect(store.isEmpty()).toBe(true);
			});
		});
	});

	describe("lifecycle edge cases", () => {
		it("re-adding an existing path keeps a single repoOrder entry; removing an unknown path is harmless", () => {
			testInScope(() => {
				store.add({ path: "/r", displayName: "r" });
				store.add({ path: "/r", displayName: "r2" });
				expect(store.state.repoOrder.filter((p) => p === "/r")).toHaveLength(1);
				expect(store.get("/r")?.displayName).toBe("r2");
				store.remove("/never");
				expect(store.getPaths()).toEqual(["/r"]);
			});
		});

		it("removing a repo clears the terminal ownership index", () => {
			testInScope(() => {
				const repo = seed();
				store.addTerminalToWorkspace(repo, "w1", "t1");
				expect(store.getRepoPathForTerminal("t1")).toBe(repo);
				store.remove(repo);
				expect(store.getRepoPathForTerminal("t1")).toBeNull();
			});
		});

		it("removing the active workspace falls back to a remaining one, or null when none are left", () => {
			testInScope(() => {
				const repo = seed();
				store.setActiveWorkspace(repo, "w1");
				store.removeWorkspace(repo, "w1");
				expect(store.get(repo)?.activeWorkspaceId).toBe("w2");
				store.removeWorkspace(repo, "w2");
				expect(store.get(repo)?.activeWorkspaceId).toBeNull();
			});
		});

		it("removing a non-active workspace keeps the active one", () => {
			testInScope(() => {
				const repo = seed();
				store.setActiveWorkspace(repo, "w1");
				store.removeWorkspace(repo, "w2");
				expect(store.get(repo)?.activeWorkspaceId).toBe("w1");
			});
		});

		it("getAllReposOrdered de-duplicates and skips ids with no repository", () => {
			testInScope(() => {
				store.add({ path: "/a", displayName: "a" });
				const g = store.createGroup("G") as string;
				store.addRepoToGroup("/a", g);
				store.state.groups[g]; // grouped repo lives only in the group order
				expect(store.getAllReposOrdered().map((r) => r.path)).toEqual(["/a"]);
				store.remove("/a");
				expect(store.getAllReposOrdered()).toEqual([]);
			});
		});

		it("branchKeyFor resolves the active workspace key or undefined", async () => {
			const { branchKeyFor } = await import("../../stores/repositories");
			testInScope(() => {
				expect(branchKeyFor(null)).toBeUndefined();
				expect(branchKeyFor("/none")).toBeUndefined();
				const repo = seed();
				expect(branchKeyFor(repo)).toBeUndefined();
				store.setActiveWorkspace(repo, "w1");
				expect(branchKeyFor(repo)).toContain("w1");
			});
		});

		it("flushSave resolves immediately with nothing queued", async () => {
			await expect(store.flushSave()).resolves.toBeUndefined();
		});

		it("setActive records a null path and refreshes a repo that is not hot", () => {
			testInScope(() => {
				store.setActive(null);
				expect(store.state.activeRepoPath).toBeNull();
				store.add({ path: "/a", displayName: "a" });
				store.setActive("/a");
				expect(store.state.activeRepoPath).toBe("/a");
				expect(store.getActive()?.path).toBe("/a");
			});
		});
	});

	describe("hydrate normalization", () => {
		const ws = (extra: Record<string, unknown> = {}) => ({
			main: { name: "main", branchName: "main", isMain: true, worktreePath: "/repo", terminals: ["x"], ...extra },
		});

		it("repairs a blank display name, folds legacy savedTerminals and drops stale client entries", async () => {
			const old = Date.now() - 365 * 24 * 3600 * 1000;
			mockInvoke.mockResolvedValueOnce({
				repos: {
					"/work/blank": {
						path: "/work/blank",
						displayName: "   ",
						workspaces: ws({ savedTerminals: [{ name: "a" }] }),
					},
					"/work/nonstring": { path: "/work/nonstring", displayName: 7, workspaces: ws() },
					"/work/stale": {
						path: "/work/stale",
						displayName: "stale",
						workspaces: ws({ savedTerminalsByClient: { gone: { savedAt: old, terminals: [{ name: "b" }] } } }),
					},
					"/work/emptylegacy": {
						path: "/work/emptylegacy",
						displayName: "e",
						workspaces: ws({ savedTerminals: [] }),
					},
					"/work/haslegacy": {
						path: "/work/haslegacy",
						displayName: "h",
						workspaces: ws({
							savedTerminals: [{ name: "c" }],
							savedTerminalsByClient: { legacy: { savedAt: Date.now(), terminals: [{ name: "kept" }] } },
						}),
					},
				},
			});
			await testInScopeAsync(async () => {
				await store.hydrate();
				expect(store.get("/work/blank")?.displayName).toBe("blank");
				expect(store.get("/work/nonstring")?.displayName).toBe("nonstring");
				expect(store.get("/work/blank")?.workspaces.main.savedTerminalsByClient?.legacy?.terminals).toHaveLength(1);
				expect(store.get("/work/stale")?.workspaces.main.savedTerminalsByClient?.gone).toBeUndefined();
				expect(store.get("/work/emptylegacy")?.workspaces.main.savedTerminalsByClient?.legacy).toBeUndefined();
				expect(
					store.get("/work/haslegacy")?.workspaces.main.savedTerminalsByClient?.legacy?.terminals[0],
				).toMatchObject({ name: "kept" });
			});
		});
	});
});
