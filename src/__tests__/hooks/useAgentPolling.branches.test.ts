import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import "../mocks/tauri";
import { makeTerminal } from "../helpers/store";
import { mockInvoke } from "../mocks/tauri";

describe("useAgentPolling guard branches", () => {
	let store: typeof import("../../stores/terminals").terminalsStore;
	let polling: typeof import("../../hooks/useAgentPolling");

	beforeEach(async () => {
		vi.resetModules();
		vi.useFakeTimers();
		mockInvoke.mockReset();
		store = (await import("../../stores/terminals")).terminalsStore;
		polling = await import("../../hooks/useAgentPolling");
	});
	afterEach(() => {
		vi.useRealTimers();
	});

	it("detectAgentForTerminal ignores unknown terminals and terminals without a session", async () => {
		await polling.detectAgentForTerminal("nope");
		const id = store.add(makeTerminal({ sessionId: null }));
		await polling.detectAgentForTerminal(id);
		expect(mockInvoke).not.toHaveBeenCalledWith("get_session_foreground_process", expect.anything());
		store.remove(id);
	});

	it("detectAgentForTerminal survives a failing foreground-process lookup", async () => {
		const id = store.add(makeTerminal({ sessionId: "s-fail" }));
		mockInvoke.mockRejectedValueOnce(new Error("gone"));
		await expect(polling.detectAgentForTerminal(id)).resolves.toBeUndefined();
		expect(store.get(id)?.agentType ?? null).toBeNull();
		store.remove(id);
	});

	it("a poll or busy detection never clears a known agent, but an idle one does", async () => {
		const id = store.add(makeTerminal({ sessionId: "s-clear" }));
		store.update(id, { agentType: "claude" });
		mockInvoke.mockResolvedValue(null);
		await polling.detectAgentForTerminal(id, "poll");
		expect(store.get(id)?.agentType).toBe("claude");
		await polling.detectAgentForTerminal(id, "busy");
		expect(store.get(id)?.agentType).toBe("claude");
		await polling.detectAgentForTerminal(id, "idle");
		expect(store.get(id)?.agentType ?? null).toBeNull();
		store.remove(id);
	});

	it("applySessionStateEvent ignores payloads without a string session id or an unknown session", () => {
		polling.applySessionStateEvent(null);
		polling.applySessionStateEvent({ session_id: 5 });
		polling.applySessionStateEvent({ session_id: "unknown", state: { agent_type: "claude" } });
		expect(store.getIds()).toEqual([]);
	});

	it("syncAgentLifecycleStates tolerates a failing list and a non-array reply", async () => {
		const id = store.add(makeTerminal({ sessionId: "s-live" }));
		mockInvoke.mockRejectedValueOnce(new Error("list failed"));
		await polling.syncAgentLifecycleStates();
		expect(store.get(id)?.shellState ?? null).not.toBe("exited");
		mockInvoke.mockResolvedValueOnce({ not: "an array" });
		await polling.syncAgentLifecycleStates();
		expect(store.get(id)?.shellState ?? null).not.toBe("exited");
		store.remove(id);
	});

	it("a session missing from a fresh snapshot is marked exited", async () => {
		const id = store.add(makeTerminal({ sessionId: "s-gone" }));
		store.update(id, { shellState: "idle" });
		mockInvoke.mockResolvedValue([]);
		await polling.syncAgentLifecycleStates();
		expect(store.get(id)?.shellState).toBe("exited");
		expect(store.get(id)?.sessionId).toBeNull();
		store.remove(id);
	});
});
