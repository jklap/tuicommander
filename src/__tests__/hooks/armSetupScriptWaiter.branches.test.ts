import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

describe("armSetupScriptWaiter branches", () => {
	let arm: typeof import("../../hooks/git/createWorktreeCreationCoordinator").armSetupScriptWaiter;
	let handler: ((e: { payload: { repoPath: string; branch: string } }) => void) | undefined;
	const unlisten = vi.fn();

	beforeEach(async () => {
		vi.useFakeTimers();
		vi.resetModules();
		unlisten.mockReset();
		handler = undefined;
		// The shared @tauri-apps/api/event mock is rebuilt by resetModules; drive this fresh copy,
		// the one invoke.ts's listen() binds to when the coordinator is imported below.
		const { listen } = await import("@tauri-apps/api/event");
		vi.mocked(listen).mockImplementation((async (_evt: string, cb: typeof handler) => {
			handler = cb;
			return unlisten;
		}) as unknown as typeof listen);
		arm = (await import("../../hooks/git/createWorktreeCreationCoordinator")).armSetupScriptWaiter;
	});
	afterEach(() => {
		vi.useRealTimers();
	});

	const emit = (repoPath: string, branch: string) => handler?.({ payload: { repoPath, branch } });

	it("ignores events for another repo and for another branch, then resolves on the matching one", async () => {
		const w = arm("/r");
		await vi.advanceTimersByTimeAsync(0);
		let done = false;
		const p = w.wait("feat").then(() => {
			done = true;
		});
		emit("/other", "feat");
		emit("/r", "different");
		await Promise.resolve();
		expect(done).toBe(false);
		emit("/r", "feat");
		await p;
		expect(done).toBe(true);
		expect(unlisten).toHaveBeenCalledTimes(1);
	});

	it("resolves immediately when the event was seen before wait, and after cancel", async () => {
		const w = arm("/r");
		await vi.advanceTimersByTimeAsync(0);
		emit("/r", "early");
		await expect(w.wait("early")).resolves.toBeUndefined();
		const c = arm("/r");
		await vi.advanceTimersByTimeAsync(0);
		c.cancel();
		c.cancel();
		await expect(c.wait("anything")).resolves.toBeUndefined();
	});

	it("events after close are ignored; the timeout resolves a never-arriving wait", async () => {
		const w = arm("/r", 1000);
		await vi.advanceTimersByTimeAsync(0);
		const p = w.wait("never");
		await vi.advanceTimersByTimeAsync(1000);
		await p;
		emit("/r", "never");
		expect(unlisten).toHaveBeenCalledTimes(1);
	});
});
