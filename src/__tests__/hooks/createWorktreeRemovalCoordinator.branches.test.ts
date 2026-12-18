import { createSignal } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { testInScopeAsync } from "../helpers/store";

const mockInvoke = vi.fn().mockResolvedValue(undefined);
vi.mock("@tauri-apps/api/core", () => ({ invoke: mockInvoke }));

describe("createWorktreeRemovalCoordinator branches", () => {
	let create: typeof import("../../hooks/git/createWorktreeRemovalCoordinator").createWorktreeRemovalCoordinator;
	let repositoriesStore: typeof import("../../stores/repositories").repositoriesStore;
	let terminalsStore: typeof import("../../stores/terminals").terminalsStore;

	const REPO = "/Gits/alpha";
	const WS = "feature-x";
	const SAFE = { dirtyFiles: 0, commitStatus: "in_sync", removalSafety: "safe" };

	beforeEach(async () => {
		vi.resetModules();
		mockInvoke.mockReset().mockResolvedValue(undefined);
		vi.doMock("@tauri-apps/api/core", () => ({ invoke: mockInvoke }));
		create = (await import("../../hooks/git/createWorktreeRemovalCoordinator")).createWorktreeRemovalCoordinator;
		repositoriesStore = (await import("../../stores/repositories")).repositoriesStore;
		terminalsStore = (await import("../../stores/terminals")).terminalsStore;
		repositoriesStore._testSetHydrated(true);
	});
	afterEach(() => repositoriesStore._testCancelPendingSave());

	function setup(terminals: string[] = []) {
		const worktreePath = `${REPO}__wt/${WS}`;
		repositoriesStore.add({ path: REPO, displayName: "alpha" });
		repositoriesStore.setWorkspace(REPO, WS, { worktreePath, terminals: [] });
		for (const id of terminals) {
			terminalsStore.register(id, { sessionId: null, fontSize: 14, name: id, cwd: worktreePath } as never);
		}
		return worktreePath;
	}

	function make(
		o: {
			lifecycle?: unknown;
			lifecycleFn?: ReturnType<typeof vi.fn>;
			dialogs?: Record<string, unknown>;
			repo?: Record<string, unknown>;
		} = {},
	) {
		const [removing, setRemoving] = createSignal<Set<string>>(new Set());
		const status: string[] = [];
		const removeWorktree = vi.fn().mockResolvedValue({});
		const getWorkspaceLifecycle = o.lifecycleFn ?? vi.fn().mockResolvedValue(o.lifecycle ?? SAFE);
		const closeTerminal = vi.fn().mockResolvedValue(undefined);
		const dialogs = {
			confirmRemoveWorktree: vi.fn().mockResolvedValue(true),
			confirmRemoveLockedWorktree: vi.fn().mockResolvedValue(true),
			confirmRemoveBusyWorktree: vi.fn().mockResolvedValue(true),
			...o.dialogs,
		};
		const coordinator = create({
			repo: {
				removeWorktree,
				getWorkspaceLifecycle,
				getInfo: vi.fn().mockResolvedValue({ is_git_repo: false }),
				...o.repo,
			},
			dialogs,
			closeTerminal,
			setStatusInfo: (m: string) => status.push(m),
			removingBranches: removing,
			setRemovingBranches: setRemoving,
		} as never);
		return { coordinator, status, removeWorktree, getWorkspaceLifecycle, closeTerminal, dialogs };
	}

	const stillThere = () => repositoriesStore.get(REPO)?.workspaces[WS];

	it("refuses when the lifecycle preflight throws", async () => {
		await testInScopeAsync(async () => {
			setup();
			const { coordinator, status, removeWorktree } = make({
				lifecycleFn: vi.fn().mockRejectedValue(new Error("boom")),
			});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(removeWorktree).not.toHaveBeenCalled();
			expect(status.join("\n")).toContain("Cannot verify whether");
			expect(stillThere()).toBeDefined();
		});
	});

	it("refuses an unmerged branch delete with no archive checklist, and offers keep-branch removal", async () => {
		await testInScopeAsync(async () => {
			setup();
			const { coordinator, status, removeWorktree, dialogs } = make({
				lifecycle: { ...SAFE, commitStatus: "unmerged" },
			});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(status.join("\n")).toContain("unmerged commits");
			expect(removeWorktree).not.toHaveBeenCalled();
			expect(dialogs.confirmRemoveWorktree).not.toHaveBeenCalled();
		});
	});

	it("keepBranch skips the unmerged refusal", async () => {
		await testInScopeAsync(async () => {
			setup();
			const { coordinator, removeWorktree } = make({ lifecycle: { ...SAFE, commitStatus: "unmerged" } });
			await coordinator.handleRemoveWorkspace(REPO, WS, true);
			expect(removeWorktree).toHaveBeenCalledWith(REPO, WS, false, false);
		});
	});

	it("an in-use dialog that throws counts as not confirmed", async () => {
		await testInScopeAsync(async () => {
			setup(["t1"]);
			const { coordinator, removeWorktree, closeTerminal } = make({
				dialogs: { confirmRemoveBusyWorktree: vi.fn().mockRejectedValue(new Error("dialog")) },
			});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(removeWorktree).not.toHaveBeenCalled();
			expect(closeTerminal).not.toHaveBeenCalled();
		});
	});

	it("reports a failure when the lock-override dialog throws", async () => {
		await testInScopeAsync(async () => {
			setup();
			const { coordinator, status, removeWorktree } = make({
				dialogs: { confirmRemoveLockedWorktree: vi.fn().mockRejectedValue(new Error("x")) },
			});
			removeWorktree.mockRejectedValueOnce(new Error("worktree_locked: held"));
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(status.join("\n")).toContain("Failed to confirm force-remove");
			expect(stillThere()?.isRemoving).toBe(false);
		});
	});

	it("never overrides a lock when no lock dialog is wired", async () => {
		await testInScopeAsync(async () => {
			setup();
			const { coordinator, removeWorktree } = make({ dialogs: { confirmRemoveLockedWorktree: undefined } });
			removeWorktree.mockRejectedValueOnce(new Error("worktree_locked: held"));
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(removeWorktree).toHaveBeenCalledTimes(1);
			expect(stillThere()).toBeDefined();
		});
	});

	it("worktree_busy with a failing live-session lookup still asks once, counting at least one session", async () => {
		await testInScopeAsync(async () => {
			setup();
			const lifecycleFn = vi.fn().mockResolvedValueOnce(SAFE).mockRejectedValue(new Error("lookup"));
			const { coordinator, removeWorktree, dialogs } = make({ lifecycleFn });
			removeWorktree.mockRejectedValueOnce(new Error("worktree_busy: 3 sessions")).mockResolvedValue({});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(dialogs.confirmRemoveBusyWorktree).toHaveBeenCalledWith(
				WS,
				expect.objectContaining({ terminalCount: 3, terminals: [] }),
				{ liveSessions: true },
			);
			expect(stillThere()).toBeUndefined();
		});
	});

	it("a force removal of a missing checkout confirms the missing checkout", async () => {
		await testInScopeAsync(async () => {
			setup();
			const { coordinator, removeWorktree } = make({
				lifecycle: { ...SAFE, removalSafety: "requires_force", missingCheckout: true },
			});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(removeWorktree).toHaveBeenCalledWith(REPO, WS, true, true, false, undefined, true);
		});
	});

	it("a force removal without a verified fingerprint is rejected", async () => {
		await testInScopeAsync(async () => {
			setup();
			const { coordinator, removeWorktree, status } = make({
				lifecycle: { ...SAFE, removalSafety: "requires_force" },
			});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(removeWorktree).not.toHaveBeenCalled();
			expect(status.join("\n")).toContain("Cannot verify the confirmed worktree state");
		});
	});

	it("remove-keep-branch confirmation removes without deleting the branch and never takes overrides", async () => {
		await testInScopeAsync(async () => {
			setup();
			const { coordinator, removeWorktree, status } = make({
				dialogs: { confirmRemoveWorktree: vi.fn().mockResolvedValue("remove_keep_branch") },
			});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(removeWorktree).toHaveBeenCalledWith(REPO, WS, false, false, false, undefined, false, true);
			expect(status.join("\n")).toContain("Removed");
		});
	});

	it("permanent delete with no live sessions removes with the delete flags", async () => {
		await testInScopeAsync(async () => {
			setup();
			const { coordinator, removeWorktree } = make({
				dialogs: { confirmRemoveWorktree: vi.fn().mockResolvedValue("delete") },
			});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(removeWorktree).toHaveBeenCalledWith(REPO, WS, true, false, false, undefined, false, true);
		});
	});

	it("permanent delete refuses when the workspace changed since confirmation", async () => {
		await testInScopeAsync(async () => {
			setup();
			const lifecycleFn = vi
				.fn()
				.mockResolvedValueOnce({ ...SAFE, liveSessions: [{ sessionId: "s1", name: "one" }] })
				.mockResolvedValue({
					...SAFE,
					archiveChecklist: { can_delete: true },
					liveSessions: [
						{ sessionId: "s1", name: "one" },
						{ sessionId: "s2", name: "two" },
					],
				});
			const { coordinator, removeWorktree, status } = make({
				lifecycleFn,
				dialogs: { confirmRemoveWorktree: vi.fn().mockResolvedValue("delete") },
			});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(removeWorktree).not.toHaveBeenCalled();
			expect(status.join("\n")).toContain("Workspace changed since confirmation");
		});
	});

	it("permanent delete fails when a reviewed session has no terminal in this window", async () => {
		await testInScopeAsync(async () => {
			setup();
			const sessions = [{ sessionId: "s1", name: "one" }];
			const lifecycleFn = vi
				.fn()
				.mockResolvedValueOnce({ ...SAFE, liveSessions: sessions })
				.mockResolvedValue({ ...SAFE, archiveChecklist: { can_delete: true }, liveSessions: sessions });
			const { coordinator, removeWorktree, status } = make({
				lifecycleFn,
				dialogs: { confirmRemoveWorktree: vi.fn().mockResolvedValue("delete") },
			});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(removeWorktree).not.toHaveBeenCalled();
			expect(status.join("\n")).toContain("Cannot close one from this window");
		});
	});

	it("permanent delete closes only terminals whose session and cwd match", async () => {
		await testInScopeAsync(async () => {
			const worktreePath = setup();
			terminalsStore.register("tin", { sessionId: "s1", fontSize: 14, name: "in", cwd: worktreePath } as never);
			terminalsStore.setSessionId("tin", "s1");
			terminalsStore.register("tout", { sessionId: "s2", fontSize: 14, name: "out", cwd: "/elsewhere" } as never);
			terminalsStore.setSessionId("tout", "s2");
			const sessions = [
				{ sessionId: "s1", name: "in" },
				{ sessionId: "s2", name: "out" },
			];
			const lifecycleFn = vi
				.fn()
				.mockResolvedValueOnce({ ...SAFE, liveSessions: sessions })
				.mockResolvedValue({ ...SAFE, archiveChecklist: { can_delete: true }, liveSessions: sessions });
			const { coordinator, removeWorktree, closeTerminal } = make({
				lifecycleFn,
				dialogs: { confirmRemoveWorktree: vi.fn().mockResolvedValue("delete") },
			});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(closeTerminal).toHaveBeenCalledWith("tin", true);
			expect(closeTerminal).not.toHaveBeenCalledWith("tout", true);
			expect(removeWorktree).toHaveBeenCalled();
		});
	});

	it("archive requires finalizeMergedWorktree and a fingerprint, else fails", async () => {
		await testInScopeAsync(async () => {
			setup();
			const { coordinator, status, removeWorktree } = make({
				dialogs: { confirmRemoveWorktree: vi.fn().mockResolvedValue("archive") },
			});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(removeWorktree).not.toHaveBeenCalled();
			expect(status.join("\n")).toContain("Cannot verify the confirmed workspace state before archiving");
		});
	});

	it("archive succeeds when finalize reports archived and fails otherwise", async () => {
		await testInScopeAsync(async () => {
			setup();
			const finalize = vi.fn().mockResolvedValueOnce({ action: "archived" });
			const { coordinator, status } = make({
				lifecycle: { ...SAFE, dirtyFingerprint: "fp" },
				repo: { finalizeMergedWorktree: finalize },
				dialogs: { confirmRemoveWorktree: vi.fn().mockResolvedValue("archive") },
			});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(finalize).toHaveBeenCalledWith(REPO, WS, "archive", true, "fp");
			expect(status.join("\n")).toContain("Archived");
			expect(stillThere()).toBeUndefined();
		});
		await testInScopeAsync(async () => {
			setup();
			const finalize = vi.fn().mockResolvedValue({ action: "nope" });
			const { coordinator, status } = make({
				lifecycle: { ...SAFE, dirtyFingerprint: "fp" },
				repo: { finalizeMergedWorktree: finalize },
				dialogs: { confirmRemoveWorktree: vi.fn().mockResolvedValue("archive") },
			});
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(status.join("\n")).toContain("Workspace was not archived");
			expect(stillThere()).toBeDefined();
		});
	});

	it("a non-Error rejection is reported by its string form", async () => {
		await testInScopeAsync(async () => {
			setup();
			const { coordinator, status, removeWorktree } = make();
			removeWorktree.mockRejectedValueOnce("plain string");
			await coordinator.handleRemoveWorkspace(REPO, WS);
			expect(status.join("\n")).toContain("plain string");
		});
	});

	it("unknown repo reports not a worktree", async () => {
		await testInScopeAsync(async () => {
			const { coordinator, status } = make();
			await coordinator.handleRemoveWorkspace("/none", "x");
			expect(status.join("\n")).toContain("not a worktree");
		});
	});
});
