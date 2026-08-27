import { beforeEach, describe, expect, it, vi } from "vitest";

const { mockSendCommand, mockGetActive, mockGetAgentType, mockGetShellFamily, mockInvoke, mockToastAdd } = vi.hoisted(
	() => ({
		mockSendCommand: vi.fn(),
		mockGetActive: vi.fn(),
		mockGetAgentType: vi.fn(() => null as string | null),
		mockGetShellFamily: vi.fn().mockResolvedValue("posix"),
		mockInvoke: vi.fn().mockResolvedValue(undefined),
		mockToastAdd: vi.fn(),
	}),
);

vi.mock("../../invoke", () => ({ invoke: mockInvoke }));
vi.mock("../../utils/sendCommand", () => ({
	sendCommand: mockSendCommand,
	getShellFamily: mockGetShellFamily,
}));
vi.mock("../../stores/terminals", () => ({
	terminalsStore: { getActive: mockGetActive, getAgentTypeForSession: mockGetAgentType },
}));
vi.mock("../../stores/toasts", () => ({ toastsStore: { add: mockToastAdd } }));

import { sendTextToActiveTerminal, sendTextToSession } from "../../utils/sendToActiveTerminal";

describe("sendTextToSession", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		mockGetShellFamily.mockResolvedValue("posix");
		mockInvoke.mockResolvedValue(undefined);
	});

	it("looks up the agent type and shell family, then routes through sendCommand with a write_pty writer", async () => {
		mockGetAgentType.mockReturnValue("claude");

		await sendTextToSession("s1", "ls -la", true);

		expect(mockGetAgentType).toHaveBeenCalledWith("s1");
		expect(mockGetShellFamily).toHaveBeenCalledWith("s1");
		expect(mockSendCommand).toHaveBeenCalledWith(expect.any(Function), "ls -la", "claude", "posix", true, "s1");

		// The writer passed to sendCommand must invoke() write_pty for this session.
		const writer = mockSendCommand.mock.calls.at(-1)?.[0] as (data: string) => Promise<void>;
		await writer("hello");
		expect(mockInvoke).toHaveBeenCalledWith("write_pty", { sessionId: "s1", data: "hello" });
	});

	it("defaults submit to true when omitted", async () => {
		await sendTextToSession("s2", "echo hi");
		expect(mockSendCommand).toHaveBeenCalledWith(
			expect.any(Function),
			"echo hi",
			expect.anything(),
			"posix",
			true,
			"s2",
		);
	});
});

describe("sendTextToActiveTerminal", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		mockGetShellFamily.mockResolvedValue("posix");
		vi.stubGlobal("requestAnimationFrame", (cb: () => void) => cb());
	});

	// Catches: callers marking an idea as used when nothing was sent (review #87).
	it("resolves false and tells the user when there is no active session", async () => {
		mockGetActive.mockReturnValue(undefined);
		expect(await sendTextToActiveTerminal("hello")).toBe(false);
		expect(mockSendCommand).not.toHaveBeenCalled();
		expect(mockToastAdd).toHaveBeenCalled();
	});

	it("resolves false when the active terminal has no sessionId", async () => {
		mockGetActive.mockReturnValue({ sessionId: null, ref: { focus: vi.fn() } });
		expect(await sendTextToActiveTerminal("hello")).toBe(false);
		expect(mockSendCommand).not.toHaveBeenCalled();
	});

	it("resolves false and tells the user when the write fails", async () => {
		mockGetActive.mockReturnValue({ sessionId: "s1", ref: undefined });
		mockSendCommand.mockRejectedValueOnce(new Error("write_pty failed"));
		expect(await sendTextToActiveTerminal("hello")).toBe(false);
		expect(mockToastAdd).toHaveBeenCalled();
	});

	it("resolves true when the text was written, and refocuses the active ref", async () => {
		const focus = vi.fn();
		mockGetActive.mockReturnValue({ sessionId: "s1", ref: { focus } });
		mockSendCommand.mockResolvedValueOnce(undefined);
		expect(await sendTextToActiveTerminal("hello")).toBe(true);
		expect(mockSendCommand).toHaveBeenCalledWith(expect.any(Function), "hello", expect.anything(), "posix", true, "s1");
		expect(focus).toHaveBeenCalled();
		expect(mockToastAdd).not.toHaveBeenCalled();
	});
});
