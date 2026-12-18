import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { makeTerminal, testInScope } from "../helpers/store";

describe("remoteAutoClose branches", () => {
	let terminalsStore: typeof import("../../stores/terminals").terminalsStore;
	let schedule: typeof import("../../stores/remoteAutoClose").scheduleRemoteAutoClose;
	let AGENT_MS: number;
	let REMOTE_MS: number;

	beforeEach(async () => {
		vi.useFakeTimers();
		vi.resetModules();
		localStorage.clear();
		terminalsStore = (await import("../../stores/terminals")).terminalsStore;
		const mod = await import("../../stores/remoteAutoClose");
		schedule = mod.scheduleRemoteAutoClose;
		AGENT_MS = mod.AGENT_TAB_AUTOCLOSE_MS;
		REMOTE_MS = mod.REMOTE_TAB_AUTOCLOSE_MS;
	});
	afterEach(() => {
		terminalsStore._testCancelPendingTimers();
		vi.useRealTimers();
	});

	const remote = (extra: Record<string, unknown> = {}) => {
		const id = terminalsStore.add({ ...makeTerminal({ name: "R" }), isExternallyCreated: true, ...extra });
		terminalsStore.update(id, { shellState: "exited" });
		return id;
	};

	it("an agent hint of null overrides the stored agent type and uses the longer delay", () => {
		testInScope(() => {
			const id = remote({ agentType: "claude" });
			schedule(id, null);
			vi.advanceTimersByTime(AGENT_MS + 1000);
			expect(terminalsStore.get(id)).toBeDefined();
			vi.advanceTimersByTime(REMOTE_MS);
			expect(terminalsStore.get(id)).toBeUndefined();
		});
	});

	it("without a hint the stored agent type selects the shorter delay", () => {
		testInScope(() => {
			const id = remote({ agentType: "claude" });
			schedule(id);
			vi.advanceTimersByTime(AGENT_MS + 1500);
			expect(terminalsStore.get(id)).toBeUndefined();
		});
	});

	it("a second schedule call while counting down is ignored", () => {
		testInScope(() => {
			const id = remote();
			schedule(id);
			vi.advanceTimersByTime(2000);
			schedule(id);
			vi.advanceTimersByTime(REMOTE_MS);
			expect(terminalsStore.get(id)).toBeUndefined();
		});
	});

	it("a rename mid-countdown stops the label rewrite and the rename survives", () => {
		testInScope(() => {
			const id = remote();
			schedule(id);
			vi.advanceTimersByTime(2000);
			terminalsStore.update(id, { name: "mine" }, { echo: false });
			vi.advanceTimersByTime(3000);
			expect(terminalsStore.get(id)?.name).toBe("mine");
		});
	});

	it("reviving the session mid-countdown cancels it and restores the base name when the label is still ours", () => {
		testInScope(() => {
			const id = remote();
			schedule(id);
			vi.advanceTimersByTime(2000);
			terminalsStore.update(id, { shellState: "idle" });
			vi.advanceTimersByTime(1000);
			expect(terminalsStore.get(id)?.name).toBe("R");
			vi.advanceTimersByTime(REMOTE_MS);
			expect(terminalsStore.get(id)).toBeDefined();
		});
	});

	it("a tab that stops being remote mid-countdown is left alone", () => {
		testInScope(() => {
			const id = remote();
			schedule(id);
			terminalsStore.update(id, { isExternallyCreated: false });
			vi.advanceTimersByTime(REMOTE_MS + 1000);
			expect(terminalsStore.get(id)).toBeDefined();
		});
	});

	it("removing the tab mid-countdown clears its ticker", () => {
		testInScope(() => {
			const id = remote();
			schedule(id);
			terminalsStore.remove(id);
			vi.advanceTimersByTime(REMOTE_MS + 1000);
			expect(terminalsStore.get(id)).toBeUndefined();
		});
	});
});
