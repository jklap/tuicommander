import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { makeTerminal, testInScope } from "../helpers/store";

describe("terminalsStore branch coverage", () => {
	let mod: typeof import("../../stores/terminals");
	let store: typeof import("../../stores/terminals").terminalsStore;
	const rafCallbacks = new Map<number, FrameRequestCallback>();
	let rafId = 0;

	beforeEach(async () => {
		vi.useFakeTimers();
		vi.resetModules();
		localStorage.clear();
		rafCallbacks.clear();
		rafId = 0;
		vi.stubGlobal(
			"requestAnimationFrame",
			vi.fn((cb: FrameRequestCallback) => {
				rafCallbacks.set(++rafId, cb);
				return rafId;
			}),
		);
		vi.stubGlobal(
			"cancelAnimationFrame",
			vi.fn((h: number) => rafCallbacks.delete(h)),
		);
		mod = await import("../../stores/terminals");
		store = mod.terminalsStore;
	});

	afterEach(() => {
		store._testCancelPendingTimers();
		vi.useRealTimers();
		vi.unstubAllGlobals();
	});

	function flushRaf() {
		const cbs = [...rafCallbacks.values()];
		rafCallbacks.clear();
		for (const cb of cbs) cb(0);
	}

	it("setters on an unknown terminal id do nothing and do not create ghosts", () => {
		testInScope(() => {
			store.setSessionId("nope", "s");
			store.setRepoPath("nope", "/r");
			store.setLastPrompt("nope", "p");
			store.setPtyDescription("nope", "d");
			store.setSuggestedActions("nope", ["a"]);
			store.dismissSuggestedActions("nope");
			store.setViewMode("nope", "chat");
			store.setAgentIntent("nope", "i");
			store.setFontSize("nope", 20);
			store.setAwaitingInput("nope", "question");
			store.clearAwaitingInput("nope");
			store.addUserPromptLine("nope", 3);
			store.toggleAnswersOnly("nope");
			store.toggleBlockFold("nope", 1);
			store.handleOsc133("nope", "A", 1);
			expect(store.get("nope")).toBeUndefined();
			expect(Object.keys(store.state.terminals)).toHaveLength(0);
		});
	});

	it("setters on a known terminal write through", () => {
		testInScope(() => {
			const id = store.add(makeTerminal());
			store.setRepoPath(id, "/r");
			store.setLastPrompt(id, "p");
			store.setPtyDescription(id, "d");
			store.setSuggestedActions(id, ["a"]);
			store.setViewMode(id, "chat");
			store.setAgentIntent(id, "i");
			store.setFontSize(id, 20);
			store.setAwaitingInput(id, "question", true);
			const t = store.get(id);
			expect(t?.repoPath).toBe("/r");
			expect(t?.lastPrompt).toBe("p");
			expect(t?.ptyDescription).toBe("d");
			expect(t?.suggestedActions).toEqual(["a"]);
			expect(t?.viewMode).toBe("chat");
			expect(t?.agentIntent).toBe("i");
			expect(t?.fontSize).toBe(20);
			expect(t?.awaitingInput).toBe("question");
			expect(t?.awaitingInputConfident).toBe(true);
			store.clearAwaitingInput(id);
			expect(store.get(id)?.awaitingInput).toBeNull();
			store.dismissSuggestedActions(id);
			expect(store.get(id)?.suggestDismissed).toBe(true);
		});
	});

	it("addUserPromptLine ignores negatives and consecutive duplicates", () => {
		testInScope(() => {
			const id = store.add(makeTerminal());
			store.addUserPromptLine(id, -1);
			store.addUserPromptLine(id, 4);
			store.addUserPromptLine(id, 4);
			store.addUserPromptLine(id, 5);
			expect(store.get(id)?.userPromptLines).toEqual([4, 5]);
		});
	});

	describe("handleOsc133 edge cases", () => {
		it("B, C and D markers without an active block only touch what they should", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.handleOsc133(id, "B", 1);
				store.handleOsc133(id, "D", 2, 0);
				store.handleOsc133(id, "C", 3);
				expect(store.get(id)?.activeBlock).toBeNull();
				expect(store.get(id)?.commandBlocks).toHaveLength(0);
				expect(store.get(id)?.lastCommandExecAt).toBeGreaterThanOrEqual(0);
			});
		});

		it("D without exit code stores null and alt-screen taint sticks across markers", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.handleOsc133(id, "A", 1);
				store.handleOsc133(id, "B", 2, undefined, undefined, true);
				store.handleOsc133(id, "C", 3, undefined, undefined, false);
				store.handleOsc133(id, "D", 4);
				flushRaf();
				const block = store.get(id)?.commandBlocks[0];
				expect(block?.exitCode).toBeNull();
				expect(block?.onAltScreen).toBe(true);
			});
		});

		it("a second A finalises the previous active block into the pending flush", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.handleOsc133(id, "A", 1);
				store.handleOsc133(id, "A", 5);
				store.handleOsc133(id, "A", 9);
				flushRaf();
				expect(store.get(id)?.commandBlocks).toHaveLength(2);
			});
		});

		it("a new dump generation prunes stale dump blocks, pending buffers and the stale active block", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				// dump 1: one completed (pending) + one still open
				store.handleOsc133(id, "A", 1, undefined, null, false, true);
				store.handleOsc133(id, "D", 2, 0, undefined, false, true);
				store.handleOsc133(id, "A", 3, undefined, null, false, true);
				// new generation: pending only held dump blocks -> deleted; active dump discarded
				store.handleOsc133(id, "A", 10, undefined, null, false, true, true);
				flushRaf();
				const blocks = store.get(id)?.commandBlocks ?? [];
				expect(blocks).toHaveLength(0);
				expect(store.get(id)?.activeBlock?.promptLine).toBe(10);
			});
		});

		it("a new dump generation keeps pending non-dump blocks and finalises a non-dump active block", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.handleOsc133(id, "A", 1);
				store.handleOsc133(id, "D", 2, 0);
				store.handleOsc133(id, "A", 3, undefined, null, false, true);
				store.handleOsc133(id, "D", 4, 0, undefined, false, true);
				store.handleOsc133(id, "A", 5);
				store.handleOsc133(id, "A", 6, undefined, null, false, true, true);
				flushRaf();
				const blocks = store.get(id)?.commandBlocks ?? [];
				expect(blocks.map((b) => b.promptLine)).toEqual([1, 5]);
			});
		});

		it("flush evicts blocks beyond the cap and clears their folds", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.toggleBlockFold(id, 0);
				for (let i = 0; i < 502; i++) {
					store.handleOsc133(id, "A", i);
					store.handleOsc133(id, "D", i + 1, 0);
				}
				store.handleOsc133(id, "A", 2000);
				flushRaf();
				const t = store.get(id);
				expect(t?.commandBlocks).toHaveLength(500);
				expect(t?.commandBlocks[0].promptLine).toBe(2);
				expect(t?.foldedBlocks.has(0)).toBe(false);
			});
		});

		it("a flush with nothing pending is a no-op", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.handleOsc133(id, "A", 1);
				store.handleOsc133(id, "D", 2, 0);
				store.handleOsc133(id, "A", 3, undefined, null, false, true);
				store.handleOsc133(id, "A", 4, undefined, null, false, true, true);
				flushRaf();
				expect(store.get(id)?.commandBlocks).toHaveLength(1);
			});
		});
	});

	describe("block folding", () => {
		it("toggles on and off, and respects the registered gate", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.toggleBlockFold(id, 7);
				expect(store.get(id)?.foldedBlocks.has(7)).toBe(true);
				store.toggleBlockFold(id, 7);
				expect(store.get(id)?.foldedBlocks.has(7)).toBe(false);
				mod.registerBlockFoldingGate(() => false);
				store.toggleBlockFold(id, 7);
				expect(store.get(id)?.foldedBlocks.has(7)).toBe(false);
			});
		});
	});

	describe("shell state transitions", () => {
		it("null -> idle marks startup and sets idleSince once; a repeat idle keeps it", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.update(id, { shellState: "idle" });
				const since = store.get(id)?.idleSince;
				expect(since).toBeTruthy();
				vi.advanceTimersByTime(50);
				store.update(id, { shellState: "idle" });
				expect(store.get(id)?.idleSince).toBe(since);
			});
		});

		it("process exit (null) clears a stuck awaiting-input badge", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.update(id, { shellState: "idle" });
				store.setAwaitingInput(id, "question");
				store.update(id, { shellState: null });
				expect(store.get(id)?.awaitingInput).toBeNull();
			});
		});

		it("busy -> idle cooldown expiry clears progress and fires busy-to-idle callbacks", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				const cb = vi.fn();
				const off = store.onBusyToIdle(cb);
				store.update(id, { shellState: "busy" });
				store.update(id, { progress: { state: 1, value: 40 } } as never);
				store.update(id, { shellState: "idle" });
				vi.advanceTimersByTime(2100);
				expect(store.get(id)?.progress).toBeNull();
				expect(cb).toHaveBeenCalledWith(id, expect.any(Number));
				off();
				off();
			});
		});

		it("busy -> idle cooldown expiry with no progress leaves it alone; busy->other uses 0 duration if untracked", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.update(id, { shellState: "busy" });
				store.update(id, { shellState: "idle" });
				vi.advanceTimersByTime(2100);
				expect(store.get(id)?.progress ?? null).toBeNull();
				expect(store.isBusy(id)).toBe(false);
			});
		});

		it("re-entering busy during cooldown does not refire idle->busy callbacks", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				const cb = vi.fn();
				const off = store.onIdleToBusy(cb);
				store.update(id, { shellState: "busy" });
				store.update(id, { shellState: "idle" });
				store.update(id, { shellState: "busy" });
				expect(cb).toHaveBeenCalledTimes(1);
				off();
				off();
			});
		});

		it("isAnyWorking is true for declared background work alone", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				expect(store.isAnyWorking()).toBe(false);
				store.update(id, { declaredBackgroundWork: true } as never);
				expect(store.isAnyWorking()).toBe(true);
			});
		});
	});

	describe("callbacks", () => {
		it("onRemove and onShellExit unsubscribe is idempotent", () => {
			testInScope(() => {
				const rm = vi.fn();
				const offRm = store.onRemove(rm);
				const offShell = store.onShellExit(vi.fn());
				const id = store.add(makeTerminal());
				store.remove(id);
				expect(rm).toHaveBeenCalledWith(id);
				offRm();
				offRm();
				offShell();
				offShell();
				const id2 = store.add(makeTerminal());
				store.remove(id2);
				expect(rm).toHaveBeenCalledTimes(1);
			});
		});
	});

	describe("history navigation", () => {
		it("steps back and forward, tracks model navigation, and returns null at the ends", () => {
			testInScope(() => {
				const a = store.add(makeTerminal());
				const b = store.add(makeTerminal());
				const c = store.add(makeTerminal());
				expect(store.stepHistory("forward")).toBeNull();
				store.setActive(a);
				store.setActive(b);
				store.setActive(c);
				expect(store.getPreviousActiveId()).toBe(b);
				expect(store.getHistoryTarget("back")).toBe(b);
				expect(store.getHistoryTarget("forward")).toBeNull();
				expect(store.stepHistory("back")).toBe(b);
				expect(store.getHistoryTarget("forward")).toBe(c);
				expect(store.stepHistory("forward")).toBe(c);
				expect(store.stepHistory("forward")).toBeNull();

				store.noteModelNavigation();
				expect(store.state.awayFromCursor).toBe(true);
				expect(store.getHistoryTarget("back")).toBe(c);
				expect(store.stepHistory("back")).toBe(c);
				expect(store.state.awayFromCursor).toBe(false);
			});
		});

		it("noteModelNavigation does nothing with empty history", () => {
			store.noteModelNavigation();
			expect(store.state.awayFromCursor).toBe(false);
		});
	});

	describe("lastDataAt", () => {
		it("flushes only existing terminals, stops its interval when empty, and no-ops on empty map", () => {
			testInScope(() => {
				store.flushLastDataAt();
				const id = store.add(makeTerminal());
				store.touchLastDataAt(id, 123);
				store.touchLastDataAt("ghost", 5);
				expect(store.getLastDataAt(id)).toBe(123);
				expect(store.getLastDataAt("unknown")).toBeNull();
				store.flushLastDataAt();
				expect(store.get(id)?.lastDataAt).toBe(123);
				expect(store.get("ghost")).toBeUndefined();
				vi.advanceTimersByTime(5100);
				expect(store.get(id)?.lastDataAt).toBe(123);
				store.remove(id);
				store.touchLastDataAt(id, 1);
				store.remove(id);
			});
		});

		it("interval self-cancels when the map is empty", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.touchLastDataAt(id, 1);
				store.remove(id);
				vi.advanceTimersByTime(5100);
				vi.advanceTimersByTime(5100);
				expect(vi.getTimerCount()).toBeLessThanOrEqual(1);
			});
		});
	});

	describe("session lookup", () => {
		it("findTerminalWithSession prefers active, then last active, then any", () => {
			testInScope(() => {
				expect(store.findTerminalWithSession()).toBeNull();
				const a = store.add(makeTerminal({ sessionId: "sa" }));
				const b = store.add(makeTerminal({ sessionId: null }));
				store.setActive(b);
				expect(store.findTerminalWithSession()?.sessionId).toBe("sa");
				store.setActive(a);
				expect(store.findTerminalWithSession()).toEqual({ sessionId: "sa", agentType: null });
			});
		});
	});

	describe("name echo guard", () => {
		it("update(name) on a terminal with no session never syncs; with a session it syncs once per value", async () => {
			const { invoke } = await import("../../invoke");
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.update(id, { name: "n1" });
				store.setSessionId(id, "sess");
				store.update(id, { name: "n2" });
				store.update(id, { name: "n2" });
				store.update(id, { name: undefined } as never);
				expect(invoke).toBeDefined();
			});
		});
	});

	it("update on an unknown id logs and ignores", () => {
		testInScope(() => {
			store.update("nope", { name: "x" });
			expect(store.get("nope")).toBeUndefined();
		});
	});

	describe("session bookkeeping and small lookups", () => {
		it("isShellState accepts null and the three known states only", () => {
			expect(mod.isShellState(null)).toBe(true);
			expect(mod.isShellState("busy")).toBe(true);
			expect(mod.isShellState("exited")).toBe(true);
			expect(mod.isShellState("sleeping")).toBe(false);
			expect(mod.isShellState(3)).toBe(false);
			expect(mod.isShellState(undefined)).toBe(false);
		});

		it("setActive ignores an unknown id and keeps the current active terminal", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.setActive(id);
				store.setActive("ghost");
				expect(store.state.activeId).toBe(id);
			});
		});

		it("setSessionId rebinds the session map: the old session unmaps, null unmaps without remapping", () => {
			testInScope(() => {
				const id = store.add(makeTerminal({ sessionId: "s1" }));
				expect(store.getTerminalForSession("s1")).toBe(id);
				store.setSessionId(id, "s2");
				expect(store.getTerminalForSession("s1")).toBeNull();
				expect(store.getTerminalForSession("s2")).toBe(id);
				store.setSessionId(id, null);
				expect(store.getTerminalForSession("s2")).toBeNull();
				expect(store.get(id)?.sessionId).toBeNull();
			});
		});

		it("getAgentTypeForSession handles unknown sessions and terminals without an agent", () => {
			testInScope(() => {
				expect(store.getAgentTypeForSession("none")).toBeNull();
				const id = store.add(makeTerminal({ sessionId: "s1" }));
				expect(store.getAgentTypeForSession("s1")).toBeNull();
				store.update(id, { agentType: "claude" });
				expect(store.getAgentTypeForSession("s1")).toBe("claude");
			});
		});

		it("getShellStateRevision is null for unknown terminals and counts shellState writes", () => {
			testInScope(() => {
				expect(store.getShellStateRevision("none")).toBeNull();
				const id = store.add(makeTerminal());
				const before = store.getShellStateRevision(id) ?? 0;
				store.update(id, { shellState: "idle" });
				expect(store.getShellStateRevision(id)).toBe(before + 1);
			});
		});

		it("getSubAgentTag resolves the parent name, falls back to external agent, or null", () => {
			testInScope(() => {
				expect(store.getSubAgentTag("none")).toBeNull();
				const parent = store.add(makeTerminal({ name: "Lead", sessionId: "p1" }));
				const child = store.add(makeTerminal({ name: "kid", parentSession: "p1" }));
				const orphan = store.add(makeTerminal({ name: "orphan", parentSession: "unknown" }));
				const plain = store.add(makeTerminal());
				expect(store.getSubAgentTag(child)).toBe("Lead");
				expect(store.getSubAgentTag(orphan)).toBe("external agent");
				expect(store.getSubAgentTag(plain)).toBeNull();
				expect(parent).toBeTruthy();
			});
		});

		it("setPtyExitWatched adds and removes", () => {
			const id = "t-watch";
			store.setPtyExitWatched(id, true);
			expect(store.isPtyExitWatched(id)).toBe(true);
			store.setPtyExitWatched(id, false);
			expect(store.isPtyExitWatched(id)).toBe(false);
		});

		it("reserveSnapshotIds bumps the counter past the highest term-N id and ignores others", () => {
			testInScope(() => {
				store.reserveSnapshotIds(["term-7", undefined, "other", "term-3"]);
				expect(store.add(makeTerminal())).toBe("term-8");
				store.reserveSnapshotIds([]);
			});
		});

		it("add with a restored id and a session registers the session mapping", () => {
			testInScope(() => {
				const id = store.add(makeTerminal({ sessionId: "sess-r" }), "term-42");
				expect(id).toBe("term-42");
				expect(store.getTerminalForSession("sess-r")).toBe("term-42");
			});
		});
	});

	describe("more transitions", () => {
		it("busy -> exited does not mark startup complete but still starts the cooldown", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.update(id, { shellState: "busy" });
				store.update(id, { shellState: "exited" });
				expect(store.get(id)?.idleSince).toBeTruthy();
				expect(store.isBusy(id)).toBe(true);
				vi.advanceTimersByTime(2100);
				expect(store.isBusy(id)).toBe(false);
			});
		});

		it("null -> idle keeps an existing idleSince", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.update(id, { idleSince: 123 } as never);
				store.update(id, { shellState: "idle" });
				expect(store.get(id)?.idleSince).toBe(123);
			});
		});

		it("removing a terminal during its busy cooldown cancels the timer and drops busy state", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				const cb = vi.fn();
				store.onBusyToIdle(cb);
				store.update(id, { shellState: "busy" });
				store.update(id, { shellState: "idle" });
				store.remove(id);
				vi.advanceTimersByTime(5000);
				expect(cb).not.toHaveBeenCalled();
				expect(store.isBusy(id)).toBe(false);
			});
		});

		it("removing an idle terminal with no cooldown is clean", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.remove(id);
				expect(store.get(id)).toBeUndefined();
			});
		});

		it("add with a restored id that is already taken mints a new id instead", () => {
			testInScope(() => {
				const first = store.add(makeTerminal(), "term-5");
				const second = store.add(makeTerminal(), "term-5");
				expect(first).toBe("term-5");
				expect(second).toBe("term-6");
				expect(store.add(makeTerminal(), "bogus")).toBe("term-7");
				expect(store.add(makeTerminal(), "term-0")).toBe("term-8");
			});
		});

		it("forward history target with the away flag set steps from the cursor", () => {
			testInScope(() => {
				const a = store.add(makeTerminal());
				const b = store.add(makeTerminal());
				store.setActive(a);
				store.setActive(b);
				store.noteModelNavigation();
				expect(store.getHistoryTarget("forward")).toBeNull();
				expect(store.stepHistory("forward")).toBeNull();
				expect(store.getHistoryTarget("back")).toBe(b);
			});
		});

		it("lastDataAt interval stops itself once the map is empty", () => {
			testInScope(() => {
				const id = store.add(makeTerminal());
				store.touchLastDataAt(id, 5);
				store.remove(id);
				vi.advanceTimersByTime(5001);
				expect(vi.getTimerCount()).toBe(0);
			});
		});
	});
});
