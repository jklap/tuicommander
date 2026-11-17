import { afterEach, describe, expect, it, vi } from "vitest";
import claudeLongInput from "../../../src-tauri/src/fixtures/agent_prompts/claude-long-dictation-2502.json";
import { resetPlatformCache } from "../../platform";
import {
	AGENT_ENTER_GAP_MS,
	agentInputPayload,
	isInertShellText,
	sendCommand,
	shouldAutoSubmitSuggestion,
	UNVERIFIED_ENTER_GAP_MS,
} from "../../utils/sendCommand";

/**
 * Fake writer that records every call in order. Returns a resolved promise
 * so sendCommand's internal awaits don't stall.
 */
function makeRecorder() {
	const calls: string[] = [];
	const writeFn = async (data: string): Promise<void> => {
		calls.push(data);
	};
	return { writeFn, calls };
}

/**
 * Replace navigator.platform for the duration of a test so isWindows()
 * returns the expected value. Restored via afterEach.
 *
 * The cache reset is not optional: `detectPlatform` answers from the UA string
 * once and remembers, because the platform cannot change while the app runs.
 * Swapping `navigator.platform` without clearing it leaves the answer from
 * whichever test ran first, which makes the outcome depend on file order.
 */
function setPlatform(value: string) {
	Object.defineProperty(navigator, "platform", {
		value,
		configurable: true,
	});
	resetPlatformCache();
}

// Catches: an astral character using two UTF-16 units and triggering a paste early.
it("uses Unicode code points for the Codex paste threshold", () => {
	const atLimit = "😀".repeat(500);
	expect(agentInputPayload(atLimit, "codex")).toBe(atLimit);
	const aboveLimit = `${atLimit}a`;
	expect(agentInputPayload(aboveLimit, "codex")).toBe(`\x1b[200~${aboveLimit}\x1b[201~`);
});

describe("sendCommand", () => {
	const originalPlatform = navigator.platform;

	afterEach(() => {
		setPlatform(originalPlatform);
	});

	// Catches: Claude 2.1.311 drops the first read of a long unframed paste.
	it("frames long Claude input to prevent first-chunk loss", async () => {
		const { sent, bracketedAccepted } = claudeLongInput;
		expect(bracketedAccepted).toContain(sent);
		const { writeFn, calls } = makeRecorder();
		await sendCommand(writeFn, sent, "claude", "posix");
		expect(calls).toEqual([`\x1b[200~${sent}\x1b[201~`, "\r"]);
	});

	/**
	 * Dropped-items #16 (user decision): injected text is APPENDED to whatever
	 * the input line already holds — no Ctrl-U is ever sent, on any platform,
	 * shell family, or agent. (Main sent one, in its own write, to clear the
	 * line; Claude strips a Ctrl-U bundled inside a long chunk, so it must never
	 * come back bundled either.)
	 */
	it("never sends a Ctrl-U, on any platform, shell family, or agent", async () => {
		for (const platform of ["MacIntel", "Win32", "Linux x86_64"]) {
			setPlatform(platform);
			for (const family of ["posix", "windows-native", "unknown", undefined] as const) {
				for (const agent of ["claude", "codex", "pi", "future-agent", null]) {
					const { writeFn, calls } = makeRecorder();
					await sendCommand(writeFn, "ls", agent, family);
					expect(calls, `${platform}/${family}/${agent}`).toEqual(["ls", "\r"]);
				}
			}
		}
	}, 20_000);

	it("wraps multi-line text in bracketed paste sequences", async () => {
		setPlatform("MacIntel");
		const { writeFn, calls } = makeRecorder();
		await sendCommand(writeFn, "line1\nline2", null, "posix");
		expect(calls).toEqual(["\x1b[200~line1\nline2\x1b[201~", "\r"]);
	});

	it("does not wrap single-line text in bracketed paste", async () => {
		setPlatform("MacIntel");
		const { writeFn, calls } = makeRecorder();
		await sendCommand(writeFn, "single line", null, "posix");
		expect(calls).toEqual(["single line", "\r"]);
	});

	it("sends Enter as a separate write regardless of prefix decision", async () => {
		setPlatform("MacIntel");
		const { writeFn, calls } = makeRecorder();
		await sendCommand(writeFn, "foo", null, "posix");
		expect(calls.length).toBe(2);
		expect(calls[1]).toBe("\r");
	});

	it("withholds the trailing Enter when submit is false", async () => {
		setPlatform("MacIntel");
		const { writeFn, calls } = makeRecorder();
		await sendCommand(writeFn, "rm -rf /", null, "posix", false);
		// Text is typed (appended, no Ctrl-U) but NOT executed — user must press Enter.
		expect(calls).toEqual(["rm -rf /"]);
	});

	it("submits by default (submit omitted) — backward compatible", async () => {
		setPlatform("MacIntel");
		const { writeFn, calls } = makeRecorder();
		await sendCommand(writeFn, "ls", null, "posix");
		expect(calls).toEqual(["ls", "\r"]);
	});

	/**
	 * Regression: two writes are not two reads. Without an elapsed-time gap the
	 * PTY coalesces payload + CR into one read() and an Ink/raw-mode agent
	 * (Codex, Claude Code) renders the CR as a newline in its composer instead
	 * of submitting — the suggestion is typed but never sent.
	 */
	it("separates the Enter from the payload in TIME when an agent is attached", async () => {
		setPlatform("MacIntel");
		const stamps: number[] = [];
		const writeFn = async (): Promise<void> => {
			stamps.push(performance.now());
		};
		await sendCommand(writeFn, "run the tests", "claude", "posix");
		expect(stamps.length).toBe(2);
		// setTimeout never fires early; allow a small scheduler tolerance.
		expect(stamps[1] - stamps[0]).toBeGreaterThanOrEqual(AGENT_ENTER_GAP_MS - 5);
	});

	/**
	 * Regression (story 1163): Codex consumes a long plain write as a paste burst
	 * and swallows an Enter that arrives while it is still ingesting — a 1000-char
	 * wake left in the composer at a 200ms gap, live on 0.159.0. A bracketed paste
	 * arrives as one event, so the same CR is an ordinary Enter.
	 */
	it("frames Codex astral input only past 500 Unicode scalars", async () => {
		const atLimit = "🚀".repeat(500);
		const aboveLimit = `${atLimit}🚀`;
		const { calls, writeFn } = makeRecorder();
		// Review-only text must not wait for Enter.
		await sendCommand(writeFn, atLimit, "codex", "posix", false);
		await sendCommand(writeFn, aboveLimit, "codex", "posix", false);
		expect(calls).toEqual([atLimit, `\x1b[200~${aboveLimit}\x1b[201~`]);
	});

	it("frames a long single-line Codex payload as a bracketed paste", async () => {
		setPlatform("MacIntel");
		const { writeFn, calls } = makeRecorder();
		const longLine = "BG DONE exit=100 ".repeat(100).trim();
		await sendCommand(writeFn, longLine, "codex", "posix");
		expect(calls).toEqual([`\x1b[200~${longLine}\x1b[201~`, "\r"]);
	});

	// Catches: a short plain prompt swallows a CR at 50 ms, despite separate reads.
	// Native 0.174.0 PTY capture: 50.568 ms stayed in the composer; 204.459 ms submitted.
	it("waits out short prompt paste suppression before submitting", async () => {
		vi.useFakeTimers();
		try {
			const writes: { data: string; at: number }[] = [];
			const sending = sendCommand(
				async (data) => {
					writes.push({ data, at: Date.now() });
				},
				"Reply with OK only",
				"codex",
				"posix",
			);
			await vi.runAllTimersAsync();
			await sending;
			// No leading Ctrl-U (dropped-items #16): the payload is the first write.
			expect(writes.map(({ data }) => data)).toEqual(["Reply with OK only", "\r"]);
			expect(writes[1].at - writes[0].at).toBe(200);
		} finally {
			vi.useRealTimers();
		}
	});

	it("keeps the existing Enter gap for Claude", async () => {
		// Assert the chosen delay, not wall-clock time: a late timer on a loaded
		// machine is not a defect, so no upper bound belongs here.
		const timeout = vi.spyOn(globalThis, "setTimeout");
		try {
			await sendCommand(async () => {}, "run tests", "claude", "posix");
			const delays = timeout.mock.calls.map(([, ms]) => ms);
			expect(delays).toContain(AGENT_ENTER_GAP_MS);
			expect(delays).not.toContain(UNVERIFIED_ENTER_GAP_MS);
		} finally {
			timeout.mockRestore();
		}
	});

	it("uses the Codex-safe Enter gap for an unrecognized agent type", async () => {
		const stamps: number[] = [];
		await sendCommand(
			async () => {
				stamps.push(performance.now());
			},
			"review this",
			"future-agent",
			"posix",
		);
		expect(stamps).toHaveLength(2);
		expect(stamps[1] - stamps[0]).toBeGreaterThanOrEqual(195);
	});

	it("does not delay the Enter on a plain shell (line-buffered, no coalescing risk)", async () => {
		setPlatform("MacIntel");
		const stamps: number[] = [];
		const writeFn = async (): Promise<void> => {
			stamps.push(performance.now());
		};
		await sendCommand(writeFn, "ls", null, "posix");
		expect(stamps[1] - stamps[0]).toBeLessThan(AGENT_ENTER_GAP_MS);
	});

	/**
	 * pi (0.83.0) accepts BOTH shapes — verified live against a real pi PTY:
	 * a single combined `text\r` write submits, and so does the split
	 * text / gap / CR sequence this function emits. So pi needs no special-casing: it
	 * takes the same agent path as every other agent. This pins that — a future
	 * "optimization" that routes pi around the gap would be a silent regression
	 * on the agents that DO need it, for no gain on pi.
	 */
	it("routes pi through the standard agent path (text + gapped Enter)", async () => {
		setPlatform("MacIntel");
		const stamps: number[] = [];
		const calls: string[] = [];
		const writeFn = async (data: string): Promise<void> => {
			calls.push(data);
			stamps.push(performance.now());
		};
		await sendCommand(writeFn, "say only the word OK", "pi", "posix");
		expect(calls).toEqual(["say only the word OK", "\r"]);
		expect(stamps[1] - stamps[0]).toBeGreaterThanOrEqual(AGENT_ENTER_GAP_MS - 5);
	});

	it("does not pay the Enter gap when the Enter is withheld", async () => {
		setPlatform("MacIntel");
		const started = performance.now();
		const { writeFn, calls } = makeRecorder();
		await sendCommand(writeFn, "run the tests", "codex", "posix", false);
		expect(calls).toEqual(["run the tests"]);
		// No gap at all: there is no Ctrl-U write and the Enter is withheld.
		expect(performance.now() - started).toBeLessThan(AGENT_ENTER_GAP_MS);
	});
});

describe("isInertShellText", () => {
	it("accepts ordinary commands, paths and prose made of inert characters", () => {
		for (const s of [
			"git show a1b2c3d",
			"cargo test --lib foo::bar",
			"npm run build",
			"src/components/Terminal/CanvasTerminal.tsx",
			"~/notes/today.md",
			"key=value,other=2",
			"user@host:path/to",
			"Fix the bug",
			"Refactor auth module",
			"déployer le résumé 日本語 42",
			"",
		]) {
			expect(isInertShellText(s), JSON.stringify(s)).toBe(true);
		}
	});

	it("rejects chaining, substitution and redirection (what the old denylist caught)", () => {
		for (const s of ["a; b", "a | b", "a && b", "$(whoami)", "`id`", "echo > f", "cat < f", "a\nb", "a\rb"]) {
			expect(isInertShellText(s), JSON.stringify(s)).toBe(false);
		}
	});

	// The reason this is an allowlist. Each of these contains NONE of `; & | ` $ < >` or a newline —
	// so the old denylist approved them — yet a real shell executes them (verified in zsh and fish).
	it("rejects shell syntax the old denylist missed: zsh glob qualifiers, fish substitution, process substitution", () => {
		const oldDenylist = /[;&|`$<>\n\r]/;
		for (const s of [
			"git show /(e:'touch M':)", // zsh: glob qualifier runs code
			"echo x(touch M)", // fish: command substitution
			"cat =(touch M)", // zsh: =() substitution
			"echo {a,b}", // brace expansion
			"ls *", // glob
			"ls ?", // glob
			"ls [a-z]", // glob class
			"echo !!", // history expansion
			"echo # comment", // comment
			"echo 'quoted'", // quotes
			'echo "quoted"',
			"echo back\\slash", // escapes
			"echo\ttab", // tab triggers completion
			"echo \u001b[200~paste", // ESC / bracketed paste
			"echo (grouped)",
			"a\u2028b", // unicode line separator
		]) {
			expect(oldDenylist.test(s), `${JSON.stringify(s)} passed the old denylist`).toBe(false);
			expect(isInertShellText(s), JSON.stringify(s)).toBe(false);
		}
	});
});

describe("shouldAutoSubmitSuggestion", () => {
	it("always submits on an agent, even multi-line or metachar-bearing text", () => {
		for (const s of ["Fix the bug", "line one\nline two", "a; b", "$(whoami)", "echo > f"]) {
			expect(shouldAutoSubmitSuggestion("codex", s)).toBe(true);
			expect(shouldAutoSubmitSuggestion("claude", s)).toBe(true);
		}
	});

	it("withholds submit on a shell for non-inert or multi-line text", () => {
		for (const agentType of [null, undefined]) {
			for (const s of ["a; b", "a | b", "$(whoami)", "echo > f", "line one\nline two", "echo x(touch M)", "ls *"]) {
				expect(shouldAutoSubmitSuggestion(agentType, s)).toBe(false);
			}
		}
	});

	it("submits on a shell for plain single-line prose and ordinary commands", () => {
		for (const agentType of [null, undefined]) {
			for (const s of ["Run tests", "Deploy", "Fix the bug", "git status", "cargo test --lib foo"]) {
				expect(shouldAutoSubmitSuggestion(agentType, s)).toBe(true);
			}
		}
	});
});

describe("sendCommand framing (critic 1163)", () => {
	// Catches: the Codex bracketed branch leaking to other agents or to a plain
	// shell, which would paste "ls" into a shell prompt as literal escape bytes.
	it("frames long verified paste payloads, and keeps other agents plain", async () => {
		const long = "x".repeat(1000);
		for (const agent of ["agy", "opencode", "grok", "pi", "future-agent", null]) {
			const { writeFn, calls } = makeRecorder();
			await sendCommand(writeFn, long, agent, "posix");
			expect(calls.at(-2)!, String(agent)).not.toContain("\x1b[200~");
		}
		const { writeFn, calls } = makeRecorder();
		await sendCommand(writeFn, long, "codex", "posix");
		expect(calls).toEqual([`\x1b[200~${long}\x1b[201~`, "\r"]);
		for (const short of ["y", "/status", "x".repeat(500)]) {
			const rec = makeRecorder();
			await sendCommand(rec.writeFn, short, "codex", "posix");
			expect(rec.calls).toEqual([short, "\r"]);
		}
	});

	// Catches: a character-count threshold misses a long UTF-8 dictation read.
	it.each([
		["x".repeat(500), false],
		["x".repeat(501), true],
		["界".repeat(167), true],
		["y", false],
	])("preserves Claude byte-boundary and short-reply semantics (%s)", async (text, framed) => {
		const { writeFn, calls } = makeRecorder();
		await sendCommand(writeFn, text, "claude", "posix");
		expect(calls).toEqual([framed ? `\x1b[200~${text}\x1b[201~` : text, "\r"]);
	});

	// Catches: the framed Codex prefill (submit=false) still sending Enter.
	it("types a framed codex prefill without Enter", async () => {
		const { writeFn, calls } = makeRecorder();
		const draft = "d".repeat(600);
		await sendCommand(writeFn, draft, "codex", "posix", false);
		expect(calls).toEqual([`\x1b[200~${draft}\x1b[201~`]);
	});

	// Catches: an unverified agent losing its longer Enter gap (the constant is
	// asserted against a literal, not against itself).
	it("keeps an unverified gap longer than the verified one", () => {
		expect(AGENT_ENTER_GAP_MS).toBe(50);
		expect(UNVERIFIED_ENTER_GAP_MS).toBe(200);
	});
});
