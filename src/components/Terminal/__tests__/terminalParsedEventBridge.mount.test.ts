/**
 * Real-mount coverage for Terminal.tsx's event bridge — the layer that has
 * had zero direct tests despite being the exact convergence point for two
 * things this session's diagnosis and fixes both touched:
 *
 *  - the `"agent-block"` ParsedEvent case, which calls
 *    `terminalsStore.handleOsc133("A"/"D", ...)` (the hook-driven block
 *    source) — never exercised through the real component before this file.
 *  - the duplicate `pty-osc133-<sessionId>` listener `e63fc9ee` removed —
 *    this pins that there is now exactly ONE registration for that event
 *    name at the component-tree level (mounting the real `Terminal`, not
 *    just unit-testing the transport class in isolation, which is what
 *    `canvasTerminalTransport.test.ts` already does and would NOT catch a
 *    regression where some component re-adds a raw `listen()` call outside
 *    the transport abstraction).
 *
 * `CanvasTerminal` and `TerminalSearch` are stubbed — their own mount
 * behavior is covered elsewhere (`canvasTerminalGestures.pin.test.ts`,
 * `canvasTerminalScrollbarMarks.mount.test.ts`, etc.); this file is only
 * about what Terminal.tsx itself wires up around them.
 */

import { render, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { makeTerminal } from "../../../__tests__/helpers/store";
import { terminalsStore } from "../../../stores/terminals";
import { Terminal } from "../Terminal";

type Handler = (event: { payload: unknown }) => void;

const listenHandlers = vi.hoisted(() => new Map<string, Handler[]>());
const listenCalls = vi.hoisted(() => [] as string[]);

vi.mock("@tauri-apps/api/event", () => ({
	listen: vi.fn((eventName: string, handler: Handler) => {
		listenCalls.push(eventName);
		const arr = listenHandlers.get(eventName) ?? [];
		arr.push(handler);
		listenHandlers.set(eventName, arr);
		return Promise.resolve(() => {
			const remaining = (listenHandlers.get(eventName) ?? []).filter((h) => h !== handler);
			listenHandlers.set(eventName, remaining);
		});
	}),
	emit: vi.fn().mockResolvedValue(undefined),
}));

vi.mock("../CanvasTerminal", () => ({
	default: (props: { onRef?: (ref: unknown) => void }) => {
		props.onRef?.({
			focus: vi.fn(),
			scrollToBlock: vi.fn(),
			toggleBlockFold: vi.fn(),
			getSelectionText: vi.fn(() => ""),
			refresh: vi.fn(),
			paste: vi.fn(),
			toggleSearchBlockScope: vi.fn(),
			toggleCompose: vi.fn(),
			openComposeWithText: vi.fn(),
			searchBuffer: vi.fn(() => Promise.resolve([])),
			scrollToLine: vi.fn(),
			scrollToTop: vi.fn(),
			scrollToBottom: vi.fn(),
			scrollPages: vi.fn(),
			getBufferLines: vi.fn(() => Promise.resolve([])),
			openSearch: vi.fn(),
		});
		return document.createElement("div");
	},
}));

vi.mock("../TerminalSearch", () => ({
	TerminalSearch: (props: { onRef?: (ref: unknown) => void }) => {
		props.onRef?.({ open: vi.fn(), close: vi.fn(), toggleBlockScope: vi.fn() });
		return document.createElement("div");
	},
}));

function fire(eventName: string, payload: unknown) {
	for (const handler of listenHandlers.get(eventName) ?? []) {
		handler({ payload });
	}
}

const TERMINAL_ID = "bridge-t1";
const SESSION_ID = "bridge-s1";

beforeEach(() => {
	listenHandlers.clear();
	listenCalls.length = 0;
	terminalsStore.register(TERMINAL_ID, makeTerminal({ sessionId: SESSION_ID }));
});

afterEach(() => {
	terminalsStore.remove(TERMINAL_ID);
});

describe("Terminal.tsx event bridge (real mount)", () => {
	it("registers zero pty-osc133 listeners itself (CanvasTerminal owns the one that remains)", async () => {
		// e63fc9ee removed Terminal.tsx's own pty-osc133-<sid> listener, which used
		// to double-dispatch alongside the one CanvasTerminal's transport layer
		// already owned. CanvasTerminal is stubbed out in this file (its own mount
		// behavior is covered elsewhere), so this specifically pins that
		// Terminal.tsx itself doesn't reintroduce a second one — combined with
		// canvasTerminalTransport.test.ts's "exactly one" test on the surviving
		// listener, the two together cover the full guarantee without needing a
		// single test to mount both real components at once.
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		expect(listenCalls.filter((name) => name === `pty-osc133-${SESSION_ID}`)).toHaveLength(0);

		unmount();
	});

	it('routes a "agent-block" start event through handleOsc133("A")', async () => {
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		fire(`pty-parsed-${SESSION_ID}`, {
			type: "agent-block",
			action: "start",
			line: 42,
			prompt_text: "fix the parser",
		});

		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.activeBlock?.promptLine).toBe(42);
		});
		expect(terminalsStore.get(TERMINAL_ID)?.activeBlock?.promptText).toBe("fix the parser");

		unmount();
	});

	it('routes a "agent-block" end event through handleOsc133("D") with the real exit code', async () => {
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		fire(`pty-parsed-${SESSION_ID}`, { type: "agent-block", action: "start", line: 10 });
		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.activeBlock?.promptLine).toBe(10);
		});

		fire(`pty-parsed-${SESSION_ID}`, { type: "agent-block", action: "end", line: 20, exit_code: 1 });

		await waitFor(() => {
			const blocks = terminalsStore.get(TERMINAL_ID)?.commandBlocks ?? [];
			expect(blocks.length).toBe(1);
		});
		const block = terminalsStore.get(TERMINAL_ID)!.commandBlocks[0];
		expect(block.endLine).toBe(20);
		expect(block.exitCode).toBe(1);

		unmount();
	});

	it("passes on_alt_screen through to CommandBlock.onAltScreen on both start and end (fullscreen-mode fix)", async () => {
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		fire(`pty-parsed-${SESSION_ID}`, {
			type: "agent-block",
			action: "start",
			line: 3,
			on_alt_screen: true,
		});
		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.activeBlock?.onAltScreen).toBe(true);
		});

		fire(`pty-parsed-${SESSION_ID}`, {
			type: "agent-block",
			action: "end",
			line: 1,
			on_alt_screen: true,
		});
		await waitFor(() => {
			const blocks = terminalsStore.get(TERMINAL_ID)?.commandBlocks ?? [];
			expect(blocks.length).toBe(1);
		});
		expect(terminalsStore.get(TERMINAL_ID)!.commandBlocks[0].onAltScreen).toBe(true);

		unmount();
	});

	// Scrollback-ring-eviction fix's sibling for #11 (repeated `[`-dump gesture):
	// a `new_dump_generation: true` start event must prune every existing
	// `fromTranscriptDump: true` block — including a still-open activeBlock left
	// over from the previous dump — before adding the new one, so a repeat
	// gesture never leaves a second, overlapping copy sitting in commandBlocks[].
	it("prunes stale transcript-dump blocks on new_dump_generation, but never a real shell block", async () => {
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		// A real shell block, unrelated to any dump, closes normally.
		fire(`pty-parsed-${SESSION_ID}`, { type: "agent-block", action: "start", line: 1, from_transcript_dump: false });
		fire(`pty-parsed-${SESSION_ID}`, { type: "agent-block", action: "end", line: 2, from_transcript_dump: false });

		// First dump: two closed turns plus a third left open (the user left
		// transcript mode before its "done" marker ever appeared).
		fire(`pty-parsed-${SESSION_ID}`, {
			type: "agent-block",
			action: "start",
			line: 10,
			from_transcript_dump: true,
			new_dump_generation: true,
		});
		fire(`pty-parsed-${SESSION_ID}`, { type: "agent-block", action: "end", line: 20, from_transcript_dump: true });
		fire(`pty-parsed-${SESSION_ID}`, { type: "agent-block", action: "start", line: 20, from_transcript_dump: true });
		fire(`pty-parsed-${SESSION_ID}`, { type: "agent-block", action: "end", line: 30, from_transcript_dump: true });
		fire(`pty-parsed-${SESSION_ID}`, { type: "agent-block", action: "start", line: 30, from_transcript_dump: true });
		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.activeBlock?.promptLine).toBe(30);
		});
		// commandBlocks is RAF-batched (_scheduleOsc133Flush) — wait for the flush.
		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)!.commandBlocks).toHaveLength(3);
		});

		// Second dump (a repeat `[` gesture) — its first start event carries
		// new_dump_generation: true.
		fire(`pty-parsed-${SESSION_ID}`, {
			type: "agent-block",
			action: "start",
			line: 100,
			from_transcript_dump: true,
			new_dump_generation: true,
		});

		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.activeBlock?.promptLine).toBe(100);
		});
		const term = terminalsStore.get(TERMINAL_ID)!;
		// Every dump-1 block (2 closed + the stale open one, discarded rather
		// than resurrected into commandBlocks) is gone; the one real shell
		// block from before the first dump survives untouched.
		expect(term.commandBlocks).toHaveLength(1);
		expect(term.commandBlocks[0].fromTranscriptDump).toBe(false);
		expect(term.commandBlocks[0].promptLine).toBe(1);

		unmount();
	});

	it('routes a "progress" normal-state event into terminalsStore.progress', async () => {
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		fire(`pty-parsed-${SESSION_ID}`, { type: "progress", state: 1, value: 42 });

		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.progress).toEqual({ kind: "normal", value: 42 });
		});

		unmount();
	});

	it('routes a "progress" error-state event with its value', async () => {
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		fire(`pty-parsed-${SESSION_ID}`, { type: "progress", state: 2, value: 30 });

		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.progress).toEqual({ kind: "error", value: 30 });
		});

		unmount();
	});

	it('routes a "progress" error-state event with a null value through unchanged', async () => {
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		fire(`pty-parsed-${SESSION_ID}`, { type: "progress", state: 2, value: null });

		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.progress).toEqual({ kind: "error", value: null });
		});

		unmount();
	});

	it('routes a "progress" error-state event with the value key entirely omitted (the real wire shape)', async () => {
		// Rust's `#[serde(skip_serializing_if = "Option::is_none")]` omits the
		// `value` key altogether for `\x1b]9;4;2;\x07` — it never sends an
		// explicit `null`. A handler that only checks `=== null` lets this fall
		// through to `Math.max(0, undefined)` (NaN), which CSSOM then silently
		// drops, leaving the bar frozen at its previous width. Regression pin.
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		fire(`pty-parsed-${SESSION_ID}`, { type: "progress", state: 2 });

		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.progress).toEqual({ kind: "error", value: null });
		});

		unmount();
	});

	// Main's design: indeterminate progress is ignored (the tab already shows
	// detected activity), so it neither shows a bar nor clears a measured one.
	it('ignores a "progress" indeterminate-state event', async () => {
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		fire(`pty-parsed-${SESSION_ID}`, { type: "progress", state: 1, value: 40 });
		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.progress).toEqual({ kind: "normal", value: 40 });
		});

		fire(`pty-parsed-${SESSION_ID}`, { type: "progress", state: 3, value: 77 });
		// A later event proves the indeterminate one was handled before asserting.
		fire(`pty-parsed-${SESSION_ID}`, { type: "status-line", task_name: "after-indeterminate" });
		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.currentTask).toBe("after-indeterminate");
		});
		expect(terminalsStore.get(TERMINAL_ID)?.progress).toEqual({ kind: "normal", value: 40 });

		unmount();
	});

	it('routes a "progress" warning-state event with its value', async () => {
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		fire(`pty-parsed-${SESSION_ID}`, { type: "progress", state: 4, value: 65 });

		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.progress).toEqual({ kind: "warning", value: 65 });
		});

		unmount();
	});

	it('routes a "progress" clear event (state=0) back to null', async () => {
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		fire(`pty-parsed-${SESSION_ID}`, { type: "progress", state: 1, value: 50 });
		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.progress).toEqual({ kind: "normal", value: 50 });
		});

		fire(`pty-parsed-${SESSION_ID}`, { type: "progress", state: 0, value: 0 });
		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.progress).toBeNull();
		});

		unmount();
	});

	it('an unknown "progress" state digit is a no-op, not a clear', async () => {
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		fire(`pty-parsed-${SESSION_ID}`, { type: "progress", state: 1, value: 60 });
		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.progress).toEqual({ kind: "normal", value: 60 });
		});

		// state=9 is not a defined OSC 9;4 state (mirrors state.rs's own
		// "unknown state leaves existing progress unchanged" test).
		fire(`pty-parsed-${SESSION_ID}`, { type: "progress", state: 9, value: 1 });

		// There is no event to await here — assert the store still holds the
		// prior value rather than racing a state change that shouldn't happen.
		expect(terminalsStore.get(TERMINAL_ID)?.progress).toEqual({ kind: "normal", value: 60 });

		unmount();
	});

	it('an "agent-block" end event with no exit_code carries exitCode null, not 0', async () => {
		// Regression pin for the `?? undefined` -> `?? null` distinction: a clean
		// turn must not paint a false-successful (0) or false-failed gutter tick.
		const { unmount } = render(() => Terminal({ id: TERMINAL_ID }));
		await waitFor(() => {
			if (!listenCalls.includes(`pty-parsed-${SESSION_ID}`)) throw new Error("not attached yet");
		});

		fire(`pty-parsed-${SESSION_ID}`, { type: "agent-block", action: "start", line: 5 });
		await waitFor(() => {
			expect(terminalsStore.get(TERMINAL_ID)?.activeBlock?.promptLine).toBe(5);
		});
		fire(`pty-parsed-${SESSION_ID}`, { type: "agent-block", action: "end", line: 9 });

		await waitFor(() => {
			const blocks = terminalsStore.get(TERMINAL_ID)?.commandBlocks ?? [];
			expect(blocks.length).toBe(1);
		});
		expect(terminalsStore.get(TERMINAL_ID)!.commandBlocks[0].exitCode).toBeNull();

		unmount();
	});
});
