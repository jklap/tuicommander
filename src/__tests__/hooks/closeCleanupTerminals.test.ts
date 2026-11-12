import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { mockInvoke } = vi.hoisted(() => ({ mockInvoke: vi.fn() }));
vi.mock("../../invoke", () => ({ invoke: mockInvoke }));
vi.mock("../../stores/appLogger", () => ({
	appLogger: { info: vi.fn(), warn: vi.fn(), error: vi.fn(), debug: vi.fn() },
}));

import { closeCleanupTerminals } from "../../hooks/usePostMergeCleanup";
import { repositoriesStore } from "../../stores/repositories";
import { terminalsStore } from "../../stores/terminals";

// The post-merge cleanup used to send each terminal-store id ("term-3") as `sessionId`, so every
// `close_pty` failed with "Session not found". Terminal ids are never PTY session ids.
describe("closeCleanupTerminals", () => {
	const clear = () => {
		for (const id of terminalsStore.getIds()) terminalsStore.remove(id);
	};

	// The stores share the mocked `invoke` for their own persistence, so look only at `close_pty`.
	const closeCalls = () => mockInvoke.mock.calls.filter(([command]) => command === "close_pty");

	function addTerminal(sessionId: string | null) {
		return terminalsStore.add({ name: "t", sessionId, fontSize: 14, cwd: "/repo-feature", awaitingInput: null });
	}

	beforeEach(() => {
		clear();
		mockInvoke.mockReset().mockResolvedValue(undefined);
		repositoriesStore.add({ path: "/repo", displayName: "repo" });
		repositoriesStore.setWorkspace("/repo", "feature", { branchName: "feature", worktreePath: "/repo-feature" });
	});

	afterEach(clear);

	it("closes each terminal's PTY by its session id, never by its terminal id", async () => {
		const a = addTerminal("pty-aaa");
		const b = addTerminal("pty-bbb");

		await closeCleanupTerminals("/repo", "feature");

		expect(closeCalls()).toHaveLength(2);
		expect(mockInvoke).toHaveBeenCalledWith("close_pty", { sessionId: "pty-aaa", cleanupWorktree: false });
		expect(mockInvoke).toHaveBeenCalledWith("close_pty", { sessionId: "pty-bbb", cleanupWorktree: false });
		const sent = closeCalls().map(([, args]) => args.sessionId);
		expect(sent).not.toContain(a);
		expect(sent).not.toContain(b);
	});

	it("skips a tab with no PTY yet instead of asking the backend to close a non-session", async () => {
		addTerminal(null);
		addTerminal("pty-live");

		await closeCleanupTerminals("/repo", "feature");

		expect(closeCalls()).toHaveLength(1);
		expect(mockInvoke).toHaveBeenCalledWith("close_pty", { sessionId: "pty-live", cleanupWorktree: false });
	});

	it("keeps closing the rest when one close fails, then reports the failure", async () => {
		addTerminal("pty-bad");
		addTerminal("pty-good");
		mockInvoke.mockImplementation(async (command: string, args: { sessionId?: string }) => {
			if (command === "close_pty" && args.sessionId === "pty-bad") throw new Error("boom");
		});

		await expect(closeCleanupTerminals("/repo", "feature")).rejects.toThrow();

		expect(closeCalls()).toHaveLength(2);
	});

	it("does nothing for an unknown repo or workspace", async () => {
		await closeCleanupTerminals("/nope", "feature");
		await closeCleanupTerminals("/repo", "no-such-workspace");
		expect(closeCalls()).toHaveLength(0);
	});
});
