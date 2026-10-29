import { createComputed, createRoot } from "solid-js";
import { unwrap } from "solid-js/store";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { savedTerminalsFor } from "../../stores/workspaceIdentity";
import { testInScope, testInScopeAsync } from "../helpers/store";

/**
 * The `repositories-changed` broadcast: one backend serves the desktop WebView,
 * the browser and the PWA, so a save by any of them must reach the others.
 *
 * The property under test is not "the store updates" but "the store and the
 * compare-and-swap baseline move together". Refreshing only one of the two makes
 * the *next* local save diff against a document the client never held, and that
 * diff reverts whatever the other client just wrote — which is why every test
 * here also inspects the mutation the following save emits.
 */

const mockInvoke = vi.fn().mockResolvedValue(undefined);
const listeners = new Map<string, (event: { payload: unknown }) => void>();
const mockListen = vi.fn((event: string, handler: (e: { payload: unknown }) => void) => {
	listeners.set(event, handler);
	return Promise.resolve(() => {
		listeners.delete(event);
	});
});

vi.mock("@tauri-apps/api/core", () => ({ invoke: mockInvoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: mockListen, emit: vi.fn() }));

type DiskRepo = Record<string, unknown>;

function repoRecord(path: string, displayName: string, branches: Record<string, unknown> = {}): DiskRepo {
	return {
		path,
		displayName,
		initials: "",
		isGitRepo: true,
		expanded: true,
		collapsed: false,
		parked: false,
		branches,
		activeBranch: null,
	};
}

function groupRecord(id: string, name: string, repoOrder: string[] = []): Record<string, unknown> {
	return { id, name, color: "", collapsed: false, repoOrder };
}

function branchRecord(name: string, overrides: Record<string, unknown> = {}): Record<string, unknown> {
	return {
		name,
		isMain: true,
		worktreePath: null,
		terminals: [],
		hadTerminals: false,
		lastActiveTerminal: null,
		additions: 0,
		deletions: 0,
		isMerged: false,
		lastCommitTs: null,
		...overrides,
	};
}

describe("repositoriesStore remote sync", () => {
	let store: typeof import("../../stores/repositories").repositoriesStore;

	/** The document `load_repositories` returns. Reassigned to stand in for a write
	 *  another client made between the last save and the broadcast. */
	let disk: {
		repos: Record<string, DiskRepo>;
		repoOrder: string[];
		activeRepoPath: string | null;
		groups: Record<string, unknown>;
		groupOrder: string[];
	};

	function setDisk(next: Partial<typeof disk>): void {
		disk = { repos: {}, repoOrder: [], activeRepoPath: null, groups: {}, groupOrder: [], ...next };
	}

	/** Deliver the broadcast and let the re-read settle. */
	async function broadcast(): Promise<void> {
		const handler = listeners.get("repositories-changed");
		expect(handler, "hydrate must subscribe to repositories-changed").toBeDefined();
		handler!({ payload: {} });
		await vi.advanceTimersByTimeAsync(0);
	}

	/** The keyed delta of the most recent save, or null when nothing was saved. */
	function lastSavedMutation(): {
		repos: Array<{ id: string; before: unknown; after: unknown }>;
		groups: Array<{ id: string; before: unknown; after: unknown }>;
		repoOrder?: { before: string[]; after: string[] };
		activeRepoPath?: { before: string | null; after: string | null };
	} | null {
		const calls = mockInvoke.mock.calls.filter((call: unknown[]) => call[0] === "save_repositories");
		if (calls.length === 0) return null;
		return (calls.at(-1)![1] as { config: ReturnType<typeof lastSavedMutation> }).config;
	}

	beforeEach(async () => {
		vi.resetModules();
		vi.useFakeTimers();
		listeners.clear();
		mockListen.mockClear();
		localStorage.clear();
		setDisk({});
		mockInvoke.mockReset().mockImplementation((command: string) => {
			if (command === "load_repositories") return Promise.resolve(structuredClone(disk));
			return Promise.resolve(undefined);
		});

		vi.doMock("@tauri-apps/api/event", () => ({ listen: mockListen, emit: vi.fn() }));

		store = (await import("../../stores/repositories")).repositoriesStore;
	});

	afterEach(() => {
		vi.useRealTimers();
	});

	// Catches: every changed record flushing consumers against a partial remote document.
	it.each(["add and reorder", "remove and regroup", "unchanged echo"] as const)(
		"publishes one coherent consumer snapshot for %s",
		async (change) => {
			setDisk({
				repos: { "/old": repoRecord("/old", "Old"), "/keep": repoRecord("/keep", "Keep") },
				repoOrder: ["/old", "/keep"],
				groups: { g1: groupRecord("g1", "Before", ["/old"]) },
				groupOrder: ["g1"],
			});
			await store.hydrate();
			await vi.advanceTimersByTimeAsync(0);
			const seen: unknown[] = [];
			const dispose = createRoot((dispose) => {
				createComputed(() => {
					seen.push({
						names: Object.values(store.state.repositories)
							.map((repo) => repo.displayName)
							.sort(),
						order: [...store.state.repoOrder],
						groups: Object.values(store.state.groups).map((group) => ({
							name: group.name,
							paths: [...group.repoOrder],
						})),
						groupOrder: [...store.state.groupOrder],
					});
				});
				return dispose;
			});
			try {
				seen.length = 0;
				if (change === "add and reorder") {
					setDisk({
						repos: {
							"/old": repoRecord("/old", "Renamed"),
							"/keep": repoRecord("/keep", "Keep"),
							"/new": repoRecord("/new", "New"),
						},
						repoOrder: ["/new", "/keep", "/old"],
						groups: { g1: groupRecord("g1", "After", ["/new"]) },
						groupOrder: ["g1"],
					});
				} else if (change === "remove and regroup") {
					setDisk({
						repos: { "/keep": repoRecord("/keep", "Renamed") },
						repoOrder: ["/keep"],
						groups: { g2: groupRecord("g2", "After", ["/keep"]) },
						groupOrder: ["g2"],
					});
				}
				await broadcast();
				const expected =
					change === "add and reorder"
						? [
								{
									names: ["Keep", "New", "Renamed"],
									order: ["/new", "/keep", "/old"],
									groups: [{ name: "After", paths: ["/new"] }],
									groupOrder: ["g1"],
								},
							]
						: change === "remove and regroup"
							? [
									{
										names: ["Renamed"],
										order: ["/keep"],
										groups: [{ name: "After", paths: ["/keep"] }],
										groupOrder: ["g2"],
									},
								]
							: [];
				expect(seen).toEqual(expected);
			} finally {
				dispose();
			}
		},
	);

	// Catches: the legacy event and settings publication doing independent reads/adoptions.
	it("coalesces paired legacy and settings notifications into one repository read", async () => {
		await testInScopeAsync(async () => {
			await store.hydrate();
			await vi.advanceTimersByTimeAsync(0);
			mockInvoke.mockClear();
			setDisk({ repos: { "/other": repoRecord("/other", "Other") }, repoOrder: ["/other"] });
			listeners.get("repositories-changed")!({ payload: {} });
			listeners.get("settings-changed")!({
				payload: { section: "repositories_registration", generation: 1, persisted: true, applied: true },
			});
			await vi.advanceTimersByTimeAsync(0);
			expect(store.get("/other")?.displayName).toBe("Other");
			expect(mockInvoke.mock.calls.filter(([command]) => command === "load_repositories")).toHaveLength(1);
			expect(mockInvoke.mock.calls.filter(([command]) => command === "set_hot_repos")).toHaveLength(1);
		});
	});

	// Catches: the own-save echo re-adopting every repo whose diffstat drifted. The
	// baseline holds live stats, disk does not, so whole-record equality never holds
	// and each drifted record is replaced and its sidebar section re-rendered.
	it("does not re-adopt a stat-drifted repo when this window's save echoes back", async () => {
		setDisk({
			repos: {
				"/a": repoRecord("/a", "A", { main: branchRecord("main") }),
				"/b": repoRecord("/b", "B", { main: branchRecord("main") }),
			},
			repoOrder: ["/a", "/b"],
		});
		/** The backend half of a save: write every `after` of the last delta to disk. */
		const applyLastSaveToDisk = () => {
			const repos = { ...disk.repos };
			for (const entry of lastSavedMutation()!.repos) repos[entry.id] = entry.after as DiskRepo;
			setDisk({ ...disk, repos });
		};
		await testInScopeAsync(async () => {
			await store.hydrate();
			await vi.advanceTimersByTimeAsync(0);
			// Settle the legacy `branches` migration first: its first save rewrites every record.
			store.setDisplayName("/a", "A0");
			await vi.advanceTimersByTimeAsync(500);
			applyLastSaveToDisk();
			await broadcast();
			store.updateWorkspaceStats("/b", "main", 42, 7);
			let runs = 0;
			const dispose = createRoot((dispose) => {
				createComputed(() => {
					void store.state.repositories["/b"];
					runs++;
				});
				return dispose;
			});
			try {
				runs = 0;
				store.setDisplayName("/a", "Renamed");
				await vi.advanceTimersByTimeAsync(500);
				expect(lastSavedMutation()?.repos.map((entry) => entry.id)).toEqual(["/a"]);
				applyLastSaveToDisk();
				await broadcast();

				expect(runs, "the echo must not replace /b").toBe(0);
				expect(store.get("/b")?.workspaces["main"].additions).toBe(42);
				store.setDisplayName("/a", "Again");
				await vi.advanceTimersByTimeAsync(500);
				expect(lastSavedMutation()?.repos.map((entry) => entry.id)).toEqual(["/a"]);
			} finally {
				dispose();
			}
		});
	});

	// Catches: the paired repositories-changed/settings-changed of one write landing
	// in separate ticks and costing two full document reads.
	it("reads once for a pair of notices that carry the same generation", async () => {
		await testInScopeAsync(async () => {
			await store.hydrate();
			await vi.advanceTimersByTimeAsync(0);
			mockInvoke.mockClear();
			setDisk({ repos: { "/other": repoRecord("/other", "Other") }, repoOrder: ["/other"] });
			listeners.get("repositories-changed")!({ payload: { generation: 5 } });
			await vi.advanceTimersByTimeAsync(0);
			listeners.get("settings-changed")!({
				payload: { section: "repositories_registration", generation: 5, persisted: true, applied: true },
			});
			await vi.advanceTimersByTimeAsync(0);
			expect(store.get("/other")?.displayName).toBe("Other");
			expect(mockInvoke.mock.calls.filter(([command]) => command === "load_repositories")).toHaveLength(1);
		});
	});

	// Catches: this window re-reading the whole document for the echo of its own
	// write, while a later write by anyone else must still be read.
	it("skips the read for its own save generation and reads a later one", async () => {
		let generation = 6;
		const announce = (value: number) => {
			listeners.get("repositories-changed")!({ payload: { generation: value } });
			listeners.get("settings-changed")!({
				payload: { section: "repositories_registration", generation: value, persisted: true, applied: true },
			});
		};
		await testInScopeAsync(async () => {
			await store.hydrate();
			await vi.advanceTimersByTimeAsync(0);
			mockInvoke.mockImplementation((command: string) => {
				if (command === "load_repositories") return Promise.resolve(structuredClone(disk));
				if (command === "save_repositories") {
					// Desktop order: the events are emitted before the command replies.
					generation += 1;
					announce(generation);
					return Promise.resolve({ generation });
				}
				return Promise.resolve(undefined);
			});
			mockInvoke.mockClear();
			store.add({ path: "/mine", displayName: "Mine" });
			await vi.advanceTimersByTimeAsync(500);
			expect(mockInvoke.mock.calls.filter(([command]) => command === "load_repositories")).toHaveLength(0);

			setDisk({ repos: { "/other": repoRecord("/other", "Other") }, repoOrder: ["/other"] });
			announce(generation + 1);
			await vi.advanceTimersByTimeAsync(0);
			expect(mockInvoke.mock.calls.filter(([command]) => command === "load_repositories")).toHaveLength(1);
			expect(store.get("/other")?.displayName).toBe("Other");
		});
	});

	// Catches: overlapping legacy reads letting an older snapshot overwrite a newer write.
	it("discards an invalidated in-flight read and adopts the latest repository document", async () => {
		await testInScopeAsync(async () => {
			await store.hydrate();
			await vi.advanceTimersByTimeAsync(0);
			let finishOld!: (value: typeof disk) => void;
			mockInvoke.mockImplementationOnce(
				() =>
					new Promise((resolve) => {
						finishOld = resolve;
					}),
			);
			listeners.get("repositories-changed")!({ payload: {} });
			await vi.advanceTimersByTimeAsync(0);
			setDisk({ repos: { "/other": repoRecord("/other", "Latest") }, repoOrder: ["/other"] });
			listeners.get("repositories-changed")!({ payload: {} });
			await vi.advanceTimersByTimeAsync(0);
			expect(store.get("/other")).toBeUndefined();
			finishOld({ ...disk, repos: { "/other": repoRecord("/other", "Stale") } });
			await vi.advanceTimersByTimeAsync(0);
			expect(store.get("/other")?.displayName).toBe("Latest");
		});
	});

	// Catches: a one-record remote edit serializing every unrelated live workspace.
	it("does not traverse saved terminal metadata of unchanged live repositories", async () => {
		setDisk({
			repos: {
				"/changed": repoRecord("/changed", "Before"),
				"/untouched": repoRecord("/untouched", "Keep", { main: branchRecord("main") }),
			},
			repoOrder: ["/changed", "/untouched"],
		});
		await testInScopeAsync(async () => {
			await store.hydrate();
			await vi.advanceTimersByTimeAsync(0);
			const workspace = unwrap(store.get("/untouched")!.workspaces.main);
			const metadata = workspace.savedTerminalsByClient;
			let reads = 0;
			Object.defineProperty(workspace, "savedTerminalsByClient", {
				configurable: true,
				enumerable: true,
				get: () => {
					reads++;
					return metadata;
				},
			});
			disk.repos["/changed"].displayName = "After";
			await broadcast();
			expect(store.get("/changed")?.displayName).toBe("After");
			expect(reads).toBe(0);
		});
	});

	it("adopts a repository another client added", async () => {
		await testInScopeAsync(async () => {
			await store.hydrate();

			setDisk({ repos: { "/other": repoRecord("/other", "Other") }, repoOrder: ["/other"] });
			await broadcast();

			expect(store.get("/other")?.displayName).toBe("Other");
			expect(store.state.repoOrder).toEqual(["/other"]);
		});
	});

	it("does not revert the adopted repository on the next local save", async () => {
		await testInScopeAsync(async () => {
			await store.hydrate();

			setDisk({ repos: { "/other": repoRecord("/other", "Other") }, repoOrder: ["/other"] });
			await broadcast();

			store.add({ path: "/mine", displayName: "Mine" });
			await vi.advanceTimersByTimeAsync(500);

			const mutation = lastSavedMutation();
			expect(mutation).not.toBeNull();
			// The baseline moved with the store, so `/other` produces no delta at all.
			// Had only one of the two moved, this save would carry an `/other` mutation
			// whose `after` is stale — silently undoing the other client's write.
			expect(mutation!.repos.map((entry) => entry.id)).toEqual(["/mine"]);
		});
	});

	it("keeps a local edit that has not been saved yet", async () => {
		setDisk({ repos: { "/repo": repoRecord("/repo", "Original") }, repoOrder: ["/repo"] });

		await testInScopeAsync(async () => {
			await store.hydrate();

			store.setDisplayName("/repo", "Mine");
			store._testCancelPendingSave();

			setDisk({ repos: { "/repo": repoRecord("/repo", "Theirs") }, repoOrder: ["/repo"] });
			await broadcast();

			expect(store.get("/repo")?.displayName).toBe("Mine");

			// Untouched baseline: this client still offers the document it last saw, so
			// the backend's compare-and-swap rejects it and the rebase decides the winner.
			store.setDisplayName("/repo", "Mine");
			await vi.advanceTimersByTimeAsync(500);
			const repoMutation = lastSavedMutation()?.repos.find((entry) => entry.id === "/repo");
			expect(repoMutation?.before).toEqual(expect.objectContaining({ displayName: "Original" }));
			expect(repoMutation?.after).toEqual(expect.objectContaining({ displayName: "Mine" }));
		});
	});

	// Catches: the debounced save serializing the order captured when it was armed, writing
	// another client's reorder back to the previous order.
	it("does not write back the old order when a remote reorder is adopted before the save fires", async () => {
		setDisk({
			repos: { "/a": repoRecord("/a", "A"), "/b": repoRecord("/b", "B") },
			repoOrder: ["/a", "/b"],
		});

		await testInScopeAsync(async () => {
			await store.hydrate();

			store.setDisplayName("/a", "Mine"); // arms the 500 ms save
			setDisk({
				repos: { "/a": repoRecord("/a", "A"), "/b": repoRecord("/b", "B") },
				repoOrder: ["/b", "/a"],
			});
			await broadcast();
			expect(store.state.repoOrder).toEqual(["/b", "/a"]);

			await vi.advanceTimersByTimeAsync(500);
			const mutation = lastSavedMutation();
			expect(mutation).not.toBeNull();
			expect(mutation?.repoOrder, "the other client's reorder must not be reverted").toBeUndefined();
		});
	});

	it("never moves the repo this window is looking at", async () => {
		setDisk({
			repos: { "/a": repoRecord("/a", "A"), "/b": repoRecord("/b", "B") },
			repoOrder: ["/a", "/b"],
			activeRepoPath: "/a",
		});

		await testInScopeAsync(async () => {
			await store.hydrate();
			expect(store.state.activeRepoPath).toBe("/a");

			// Another client (a phone, say) switched repo. Focus is per-window.
			setDisk({
				repos: { "/a": repoRecord("/a", "A"), "/b": repoRecord("/b", "B") },
				repoOrder: ["/a", "/b"],
				activeRepoPath: "/b",
			});
			await broadcast();

			expect(store.state.activeRepoPath).toBe("/a");
		});
	});

	it("keeps live terminals when it adopts the record holding them", async () => {
		setDisk({
			repos: { "/repo": repoRecord("/repo", "Original", { main: branchRecord("main") }) },
			repoOrder: ["/repo"],
		});

		await testInScopeAsync(async () => {
			await store.hydrate();
			store.addTerminalToWorkspace("/repo", "main", "term-1");
			await vi.advanceTimersByTimeAsync(500);

			// Tab placement is memory-only: disk never carries it, so an adoption that
			// copies the record verbatim would close the pane the user is looking at.
			setDisk({
				repos: {
					"/repo": repoRecord("/repo", "Renamed", { main: branchRecord("main", { hadTerminals: true }) }),
				},
				repoOrder: ["/repo"],
			});
			await broadcast();

			expect(store.get("/repo")?.displayName).toBe("Renamed");
			expect(store.get("/repo")?.workspaces["main"].terminals).toEqual(["term-1"]);
		});
	});

	it("adopts a brand-new branch on a repo this window already has open, without disturbing the existing branch's live fields", async () => {
		setDisk({
			repos: { "/repo": repoRecord("/repo", "Repo", { main: branchRecord("main") }) },
			repoOrder: ["/repo"],
		});

		await testInScopeAsync(async () => {
			await store.hydrate();
			store.addTerminalToWorkspace("/repo", "main", "term-1");
			await vi.advanceTimersByTimeAsync(500);

			// Another client created a new branch/worktree under the same repo. This
			// window has no live record for "feature" at all, so there is nothing to
			// merge in for it — it must be adopted as-is.
			setDisk({
				repos: {
					"/repo": repoRecord("/repo", "Repo", {
						main: branchRecord("main"),
						feature: branchRecord("feature", { isMain: false }),
					}),
				},
				repoOrder: ["/repo"],
			});
			await broadcast();

			expect(store.get("/repo")?.workspaces["feature"]).toBeDefined();
			expect(store.get("/repo")?.workspaces["feature"].isMain).toBe(false);
			// The existing branch's live-only field survives the same adoption.
			expect(store.get("/repo")?.workspaces["main"].terminals).toEqual(["term-1"]);
		});
	});

	it("refuses a removal that would orphan live terminals", async () => {
		setDisk({
			repos: { "/repo": repoRecord("/repo", "Original", { main: branchRecord("main") }) },
			repoOrder: ["/repo"],
		});

		await testInScopeAsync(async () => {
			await store.hydrate();
			store.addTerminalToWorkspace("/repo", "main", "term-1");
			await vi.advanceTimersByTimeAsync(500);

			setDisk({ repos: {}, repoOrder: [] });
			await broadcast();

			expect(store.get("/repo")).toBeDefined();
			expect(store.get("/repo")?.workspaces["main"].terminals).toEqual(["term-1"]);
			// The record survives, and so must its place in the order: the sidebar renders
			// from `repoOrder`, so keeping the record alone leaves the pane running behind
			// a row that no longer exists.
			expect(store.state.repoOrder).toEqual(["/repo"]);
		});
	});

	it("keeps a branch another client deleted while a terminal is open in it", async () => {
		setDisk({
			repos: {
				"/repo": repoRecord("/repo", "Repo", {
					main: branchRecord("main"),
					feature: branchRecord("feature", { isMain: false }),
				}),
			},
			repoOrder: ["/repo"],
		});

		await testInScopeAsync(async () => {
			await store.hydrate();
			store.addTerminalToWorkspace("/repo", "feature", "term-1");
			await vi.advanceTimersByTimeAsync(500);

			// Another client archived the worktree. The repo record stays, so the
			// repo-level guard never runs — only the branch-level one can save the pane.
			setDisk({
				repos: { "/repo": repoRecord("/repo", "Repo", { main: branchRecord("main") }) },
				repoOrder: ["/repo"],
			});
			await broadcast();

			expect(store.get("/repo")?.workspaces["feature"]?.terminals).toEqual(["term-1"]);
			expect(store.getRepoPathForTerminal("term-1")).toBe("/repo");
		});
	});

	it("adopts a rename while this window's diffstat is ahead of its baseline", async () => {
		setDisk({
			repos: { "/repo": repoRecord("/repo", "Original", { main: branchRecord("main") }) },
			repoOrder: ["/repo"],
		});

		await testInScopeAsync(async () => {
			await store.hydrate();

			// `updateWorkspaceStats` never saves, so a repo under active work drifts from its
			// own baseline every few seconds. Reading that as an edit would refuse every
			// remote change for exactly the repos the user is working in.
			store.updateWorkspaceStats("/repo", "main", 42, 7);

			setDisk({
				repos: { "/repo": repoRecord("/repo", "Renamed", { main: branchRecord("main") }) },
				repoOrder: ["/repo"],
			});
			await broadcast();

			expect(store.get("/repo")?.displayName).toBe("Renamed");
			// This window's own count is the fresher one; disk's zero must not win.
			expect(store.get("/repo")?.workspaces["main"].additions).toBe(42);
		});
	});

	it("normalizes a record an older client wrote", async () => {
		await testInScopeAsync(async () => {
			await store.hydrate();

			// A build that dropped an agent leaves its name on disk; every index into
			// `AGENT_DISPLAY` is exhaustive, so a stale name throws inside a render.
			// Legacy records also predate collapsed/parked/isMerged.
			setDisk({
				repos: {
					"/legacy": {
						path: "/legacy",
						displayName: "Legacy",
						initials: "",
						isGitRepo: true,
						branches: {
							main: {
								name: "main",
								isMain: true,
								worktreePath: null,
								terminals: [],
								hadTerminals: false,
								lastActiveTerminal: null,
								additions: 0,
								deletions: 0,
								lastCommitTs: null,
								savedTerminals: [{ id: "t1", agentType: "fx" }],
							},
						},
					},
				},
				repoOrder: ["/legacy"],
			});
			await broadcast();

			const adopted = store.get("/legacy");
			expect(adopted?.collapsed).toBe(false);
			expect(adopted?.expanded).toBe(true);
			expect(adopted?.parked).toBe(false);
			expect(adopted?.workspaces["main"].isMerged).toBe(false);
			expect(savedTerminalsFor(adopted!.workspaces["main"])[0]?.agentType).toBeNull();
		});
	});

	/**
	 * B.5: the restart-recovery snapshot used to be a single flat array every
	 * open client overwrote wholesale on every save, so whichever client saved
	 * last silently discarded every other client's terminal set. Verifies the
	 * fix at the actual seam this bug lived in — adopting a fresher disk record
	 * (`withLiveBranchFields`) must merge `savedTerminalsByClient` per-key, not
	 * replace the whole map.
	 */
	it("merges savedTerminalsByClient per-key instead of one client's save clobbering another's", async () => {
		setDisk({
			repos: { "/repo": repoRecord("/repo", "Repo", { main: branchRecord("main") }) },
			repoOrder: ["/repo"],
		});

		await testInScopeAsync(async () => {
			await store.hydrate();

			// This window saves its own terminal set for "main" FIRST, and the save
			// is allowed to actually flush (advancing past SAVE_DEBOUNCE_MS) — this
			// moves `persistedSnapshot` (this window's own baseline) to include
			// "this-window"'s key, matching what a real client does before any
			// remote update arrives. Adoption's own intent-guard
			// (`repositoryIntentView`) would otherwise treat an UNSAVED local edit
			// as "leave it to the save path" and skip merging entirely — this is
			// deliberately not the race this test is about.
			store.setWorkspace("/repo", "main", {
				savedTerminalsByClient: {
					"this-window": {
						savedAt: Date.now(),
						terminals: [{ name: "mine", cwd: "/repo", fontSize: 14, agentType: null }],
					},
				},
			});
			await vi.advanceTimersByTimeAsync(500);

			// Another client saved its OWN terminal set and the resulting disk
			// write is what this window's broadcast handler re-reads. It carries
			// no knowledge of "this-window"'s key at all — a real cross-client
			// write never does.
			setDisk({
				repos: {
					"/repo": repoRecord("/repo", "Repo", {
						main: branchRecord("main", {
							savedTerminalsByClient: {
								"other-window": {
									savedAt: Date.now(),
									terminals: [{ name: "theirs", cwd: "/repo", fontSize: 14, agentType: null }],
								},
							},
						}),
					}),
				},
				repoOrder: ["/repo"],
			});
			await broadcast();

			// Both clients' saves survive — neither clobbered the other.
			const names = savedTerminalsFor(store.get("/repo")!.workspaces["main"])
				.map((t) => t.name)
				.sort();
			expect(names).toEqual(["mine", "theirs"]);
		});
	});

	it("adopts a group another client created, and the order that places it", async () => {
		setDisk({ repos: { "/repo": repoRecord("/repo", "Repo") }, repoOrder: ["/repo"] });

		await testInScopeAsync(async () => {
			await store.hydrate();

			setDisk({
				repos: { "/repo": repoRecord("/repo", "Repo") },
				repoOrder: ["/repo"],
				groups: { g1: groupRecord("g1", "Work", ["/repo"]) },
				groupOrder: ["g1"],
			});
			await broadcast();

			expect(store.state.groups["g1"]?.name).toBe("Work");
			expect(store.state.groupOrder).toEqual(["g1"]);
			// Grouping is an overlay on `repoOrder`, not a move out of it —
			// `getGroupedLayout` filters the grouped paths out at render time.
			expect(store.getGroupedLayout().ungrouped).toEqual([]);
		});
	});

	it("drops a group deleted elsewhere from the order too", async () => {
		setDisk({
			repos: { "/repo": repoRecord("/repo", "Repo") },
			repoOrder: ["/repo"],
			groups: { g1: groupRecord("g1", "Work", ["/repo"]) },
			groupOrder: ["g1"],
		});

		await testInScopeAsync(async () => {
			await store.hydrate();

			setDisk({ repos: { "/repo": repoRecord("/repo", "Repo") }, repoOrder: ["/repo"] });
			await broadcast();

			expect(store.state.groups["g1"]).toBeUndefined();
			// A `groupOrder` entry with no group behind it renders an empty accordion.
			expect(store.state.groupOrder).toEqual([]);
			expect(store.getGroupedLayout().ungrouped.map((repo) => repo.path)).toEqual(["/repo"]);
		});
	});

	it("leaves a group this window edited but has not saved", async () => {
		setDisk({
			repos: {},
			repoOrder: [],
			groups: { g1: groupRecord("g1", "Work") },
			groupOrder: ["g1"],
		});

		await testInScopeAsync(async () => {
			await store.hydrate();

			store.renameGroup("g1", "Mine");
			store._testCancelPendingSave();

			setDisk({
				repos: {},
				repoOrder: [],
				groups: { g1: groupRecord("g1", "Theirs") },
				groupOrder: ["g1"],
			});
			await broadcast();

			expect(store.state.groups["g1"]?.name).toBe("Mine");
		});
	});

	it("waits for an in-flight save before adopting", async () => {
		let releaseSave: (() => void) | null = null;
		mockInvoke.mockImplementation((command: string) => {
			if (command === "load_repositories") return Promise.resolve(structuredClone(disk));
			// Only the first save is held open; later ones resolve normally.
			if (command === "save_repositories" && !releaseSave) {
				return new Promise<void>((resolve) => {
					releaseSave = () => resolve();
				});
			}
			return Promise.resolve(undefined);
		});

		await testInScopeAsync(async () => {
			await store.hydrate();

			store.add({ path: "/mine", displayName: "Mine" });
			await vi.advanceTimersByTimeAsync(500);
			expect(releaseSave, "the save must still be in flight").not.toBeNull();

			// A save ends by assigning the baseline it computed before it was sent.
			// Adopting now would have that assignment overwrite the adopted baseline
			// while the adopted store changes stay — the two out of step, which is the
			// one thing this path exists to prevent.
			setDisk({
				repos: { "/mine": repoRecord("/mine", "Mine"), "/other": repoRecord("/other", "Other") },
				repoOrder: ["/mine", "/other"],
			});
			await broadcast();
			expect(store.get("/other"), "adoption must wait for the save").toBeUndefined();

			releaseSave!();
			await vi.advanceTimersByTimeAsync(0);

			expect(store.get("/other")?.displayName).toBe("Other");

			// And the baseline moved with it: the next save carries no `/other` delta.
			store.setDisplayName("/mine", "Renamed");
			await vi.advanceTimersByTimeAsync(500);
			expect(lastSavedMutation()?.repos.map((entry) => entry.id)).toEqual(["/mine"]);
		});
	});

	// Catches: removal mutating placement before the incoming order/group intent is checked.
	it("adopts removal and placement changes with a matching baseline for the next save", async () => {
		setDisk({
			repos: {
				"/repo": repoRecord("/repo", "Original"),
				"/keep": repoRecord("/keep", "Keep"),
				"/also": repoRecord("/also", "Also"),
			},
			repoOrder: ["/repo", "/keep", "/also"],
			groups: { g1: groupRecord("g1", "Before", ["/repo"]) },
			groupOrder: ["g1"],
		});

		await testInScopeAsync(async () => {
			await store.hydrate();
			setDisk({
				repos: { "/keep": repoRecord("/keep", "Keep"), "/also": repoRecord("/also", "Also") },
				repoOrder: ["/also", "/keep"],
				groups: { g1: groupRecord("g1", "After") },
				groupOrder: ["g1"],
			});
			await broadcast();
			expect(store.get("/repo")).toBeUndefined();
			expect(store.state.repoOrder).toEqual(["/also", "/keep"]);
			expect(store.state.groups.g1.name).toBe("After");
			store.add({ path: "/new", displayName: "New" });
			await vi.advanceTimersByTimeAsync(500);
			expect(lastSavedMutation()?.repoOrder?.before).toEqual(["/also", "/keep"]);
			expect(lastSavedMutation()?.groups).toEqual([]);
		});
	});

	it("ignores the echo of this client's own save", async () => {
		await testInScopeAsync(async () => {
			await store.hydrate();

			store.add({ path: "/mine", displayName: "Mine" });
			await vi.advanceTimersByTimeAsync(500);

			// The backend announces every write, including this client's. Disk now holds
			// exactly what was just sent, so the echo must change nothing.
			setDisk({ repos: { "/mine": repoRecord("/mine", "Mine") }, repoOrder: ["/mine"] });
			await broadcast();

			expect(store.get("/mine")?.displayName).toBe("Mine");

			const savesBefore = mockInvoke.mock.calls.filter((call: unknown[]) => call[0] === "save_repositories").length;
			await vi.advanceTimersByTimeAsync(500);
			const savesAfter = mockInvoke.mock.calls.filter((call: unknown[]) => call[0] === "save_repositories").length;
			expect(savesAfter).toBe(savesBefore);
		});
	});

	it("subscribes once even if hydrate runs again", async () => {
		await testInScopeAsync(async () => {
			await store.hydrate();
			await store.hydrate();
		});

		const subscriptions = mockListen.mock.calls.filter((call) => call[0] === "repositories-changed");
		expect(subscriptions).toHaveLength(1);
	});

	it("logs and does not crash when the remote re-read itself fails", async () => {
		// The re-read now belongs to the shared settings-refresh owner, which reports a
		// failed reload as a `config` warning rather than a `store` error.
		const { appLogger } = await import("../../stores/appLogger");
		let loadCount = 0;
		mockInvoke.mockImplementation((command: string) => {
			if (command === "load_repositories") {
				loadCount += 1;
				// The first call is hydrate's own read; only the broadcast-triggered
				// re-read (the second) should fail.
				if (loadCount === 1) return Promise.resolve(structuredClone(disk));
				return Promise.reject(new Error("network error"));
			}
			return Promise.resolve(undefined);
		});

		await testInScopeAsync(async () => {
			await store.hydrate();
			await broadcast();

			expect(vi.mocked(appLogger.warn)).toHaveBeenCalledWith("config", "Settings reload failed", expect.any(Error));
		});
	});

	it("resets remote-sync state on a failed listener registration, so a later hydrate can retry", async () => {
		const { appLogger } = await import("../../stores/appLogger");
		mockListen.mockImplementationOnce(() => Promise.reject(new Error("channel closed")));

		await testInScopeAsync(async () => {
			await store.hydrate();
			await vi.advanceTimersByTimeAsync(0);

			expect(vi.mocked(appLogger.error)).toHaveBeenCalledWith(
				"store",
				"Failed to register the repositories-changed listener",
				expect.any(Error),
			);
			expect(listeners.has("repositories-changed")).toBe(false);

			// A later hydrate must be able to retry registration rather than staying
			// permanently wedged with no subscription at all.
			await store.hydrate();
			expect(listeners.has("repositories-changed")).toBe(true);
		});
	});

	it("defers adoption when a local save starts while the remote re-read is in flight, then adopts once the save settles", async () => {
		let resolveLoad!: (value: unknown) => void;
		const loadPromise = new Promise((resolve) => {
			resolveLoad = resolve;
		});
		let resolveSave!: (value: unknown) => void;
		const savePromise = new Promise((resolve) => {
			resolveSave = resolve;
		});

		await testInScopeAsync(async () => {
			await store.hydrate();

			// "Another client" adds a repo only now, after this window already
			// hydrated — the disk this test controls diverges from what's live here.
			setDisk({ repos: { "/other": repoRecord("/other", "Other") }, repoOrder: ["/other"] });

			// From here on every disk read is held open until released — the
			// broadcast's own re-read, and also settingsRefresh's initial owner read,
			// which can land in this same window — and save_repositories is held too.
			let loadsReleased = false;
			mockInvoke.mockImplementation((command: string) => {
				if (command === "load_repositories") {
					if (!loadsReleased) return loadPromise;
					return Promise.resolve(structuredClone(disk));
				}
				if (command === "save_repositories") return savePromise;
				return Promise.resolve(undefined);
			});

			// Start the remote re-read — its load_repositories call is now pending.
			const handler = listeners.get("repositories-changed");
			expect(handler).toBeDefined();
			handler!({ payload: {} });
			await vi.advanceTimersByTimeAsync(0);

			// A local edit starts and reaches "save in flight" while that read is
			// still pending.
			store.add({ path: "/mine", displayName: "Mine" });
			await vi.advanceTimersByTimeAsync(500);

			// The read resolves now, with the save still in flight — adoption must
			// defer rather than run against a baseline the in-flight save is about
			// to move.
			loadsReleased = true;
			resolveLoad(structuredClone(disk));
			await vi.advanceTimersByTimeAsync(0);
			expect(store.get("/other")).toBeUndefined();

			// Once the save settles, the deferred sync must run on its own.
			resolveSave(undefined);
			await vi.advanceTimersByTimeAsync(0);
			expect(store.get("/other")?.displayName).toBe("Other");
		});
	});

	it("does not adopt anything before hydrate has a baseline", () => {
		testInScope(() => {
			expect(listeners.has("repositories-changed")).toBe(false);
		});
	});
});
