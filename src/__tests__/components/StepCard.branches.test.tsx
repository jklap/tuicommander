import { fireEvent, render } from "@solidjs/testing-library";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../components/ui/DiffViewer", () => ({
	DiffViewer: (props: { diff: string }) => <div data-testid="diff-stub">{props.diff}</div>,
}));

const h = vi.hoisted(() => ({
	selectedHunkIdx: null as number | null,
	setSelected: (_s: Set<number>) => {},
	clear: vi.fn(),
	sendDiffComment: vi.fn(),
	findTerminalWithSession: vi.fn(),
	sendCommand: vi.fn(),
	logError: vi.fn(),
}));

vi.mock("../../components/DiffTab/useLineSelection", async () => {
	const { createSignal } = await import("solid-js");
	return {
		createLineSelection: () => {
			const [sel, setSel] = createSignal<Set<number>>(new Set());
			h.setSelected = setSel;
			return {
				selectedLines: sel,
				selectedHunkIdx: () => h.selectedHunkIdx,
				handlers: { onMouseDown: () => {}, onMouseMove: () => {}, onMouseUp: () => {} },
				setContentRef: () => {},
				clear: () => {
					h.clear();
					setSel(new Set<number>());
				},
				invalidate: () => {},
			};
		},
	};
});

vi.mock("../../components/DiffTab/sendDiffComment", () => ({ sendDiffComment: h.sendDiffComment }));
vi.mock("../../hooks/usePty", () => ({ usePty: () => ({ sendCommand: h.sendCommand }) }));
vi.mock("../../stores/appLogger", () => ({ appLogger: { error: h.logError, info: vi.fn(), warn: vi.fn() } }));
vi.mock("../../stores/terminals", () => ({
	terminalsStore: { findTerminalWithSession: h.findTerminalWithSession },
}));

import { StepCard } from "../../components/SessionDiffTab/StepCard";
import type { EditStep } from "../../types/sessionDiff";

const STEP: EditStep = {
	step_index: 0,
	tool_use_id: "toolu_abc",
	timestamp: null,
	kind: "edit",
	abs_path: "/repo/a.ts",
	rel_path: "a.ts",
	in_repo: true,
	patch: "@@ -3,1 +7,1 @@\n-a\n+b\n",
	additions: 1,
	deletions: 1,
	is_sidechain: false,
	agent_name: null,
	user_modified: false,
	replace_all: false,
	turn_index: 0,
	turn_started_at: null,
	prompt_preview: null,
	agent_id: null,
	agent_display_name: null,
};

function mount(step: EditStep = STEP, extra: Partial<Parameters<typeof StepCard>[0]> = {}) {
	const handlers = { onOpenAtLine: vi.fn(), onRevertStep: vi.fn(), onCopyStep: vi.fn() };
	const r = render(() => <StepCard step={step} mode="unified" {...handlers} {...extra} />);
	return { ...r, ...handlers };
}

beforeEach(() => {
	h.selectedHunkIdx = null;
	h.clear.mockClear();
	h.sendDiffComment.mockReset();
	h.findTerminalWithSession.mockReset();
	h.sendCommand.mockReset();
	h.logError.mockReset();
	h.findTerminalWithSession.mockReturnValue({ sessionId: "pty-1", agentType: "claude" });
});

describe("StepCard header branches", () => {
	it("renders a time label for a valid timestamp and none for an invalid one", () => {
		const good = mount({ ...STEP, timestamp: "2026-01-02T03:04:05Z" });
		expect(good.container.querySelector("[class*=stepTime]")).not.toBeNull();
		good.unmount();
		const bad = mount({ ...STEP, timestamp: "not-a-date" });
		expect(bad.container.querySelector("[class*=stepTime]")).toBeNull();
	});

	it("shows file path (abs_path fallback when rel_path is null) only with showFilePath", () => {
		const a = mount({ ...STEP, rel_path: null }, { showFilePath: true });
		expect(a.container.textContent).toContain("/repo/a.ts");
		a.unmount();
		const b = mount();
		expect(b.container.textContent).not.toContain("a.ts");
	});

	it("subagent badge falls back to agent_name, then to a bare 'subagent' label", () => {
		const named = mount({ ...STEP, is_sidechain: true, agent_name: "agent-x", agent_display_name: null });
		expect(named.container.textContent).toContain("subagent: agent-x");
		named.unmount();
		const bare = mount({ ...STEP, is_sidechain: true });
		expect(bare.getByTitle("Subagent edit").textContent).toBe("subagent");
	});

	it("jump-to-agent button without a name uses 'this agent' in its title and calls the handler", () => {
		const onJumpToAgent = vi.fn();
		const { getByTitle } = mount({ ...STEP, is_sidechain: true }, { onJumpToAgent });
		getByTitle("Jump to this agent's tab").click();
		expect(onJumpToAgent).toHaveBeenCalledTimes(1);
	});

	it("jump prev/next buttons call their handlers without toggling collapse", () => {
		const onJumpPrev = vi.fn();
		const onJumpNext = vi.fn();
		const onToggleCollapsed = vi.fn();
		const { getByLabelText } = mount(STEP, { showFilePath: true, onJumpPrev, onJumpNext, onToggleCollapsed });
		getByLabelText("Jump to the earlier change to this file").click();
		getByLabelText("Jump to the later change to this file").click();
		expect(onJumpPrev).toHaveBeenCalledTimes(1);
		expect(onJumpNext).toHaveBeenCalledTimes(1);
		expect(onToggleCollapsed).not.toHaveBeenCalled();
	});

	it("stat spans appear only for non-zero additions/deletions", () => {
		const { container } = mount({ ...STEP, additions: 0, deletions: 0 });
		expect(container.querySelector("[class*=statAdd]")).toBeNull();
		expect(container.querySelector("[class*=statDel]")).toBeNull();
	});

	it("header click/keyboard toggles collapse; without a handler Enter is a harmless no-op", () => {
		const onToggleCollapsed = vi.fn();
		const a = mount(STEP, { onToggleCollapsed });
		const header = a.container.querySelector('[role="button"]') as HTMLElement;
		fireEvent.keyDown(header, { key: "Enter" });
		expect(onToggleCollapsed).toHaveBeenCalledTimes(1);
		a.unmount();
		const b = mount();
		fireEvent.keyDown(b.container.querySelector('[role="button"]') as HTMLElement, { key: "Enter" });
	});

	it("collapsed hides the diff and selection bar", () => {
		const { queryByTestId } = mount(STEP, { collapsed: true });
		expect(queryByTestId("diff-stub")).toBeNull();
	});

	it("open-at-line uses the first hunk's new-file start line, and 1 for an unparseable/empty patch", () => {
		const a = mount();
		a.getByLabelText("Open file at this change").click();
		expect(a.onOpenAtLine).toHaveBeenCalledWith(STEP, 7);
		a.unmount();
		const b = mount({ ...STEP, patch: "" });
		b.getByLabelText("Open file at this change").click();
		expect(b.onOpenAtLine).toHaveBeenCalledWith(expect.anything(), 1);
		b.unmount();
		const c = mount({ ...STEP, patch: "@@ weird @@\n+x\n" });
		c.getByLabelText("Open file at this change").click();
		expect(c.onOpenAtLine).toHaveBeenCalledWith(expect.anything(), 1);
	});

	it("copy and revert buttons pass the step through", () => {
		const { getByLabelText, onCopyStep, onRevertStep } = mount();
		getByLabelText("Copy this step's diff").click();
		getByLabelText("Revert just this step").click();
		expect(onCopyStep).toHaveBeenCalledWith(STEP);
		expect(onRevertStep).toHaveBeenCalledWith(STEP);
	});
});

describe("StepCard comment flow", () => {
	function select(r: ReturnType<typeof mount>, lines: number[], hunk: number | null = 0) {
		h.selectedHunkIdx = hunk;
		h.setSelected(new Set(lines));
		return r;
	}
	async function openAndType(r: ReturnType<typeof mount>, text: string) {
		(r.getByText(/Comment on/) as HTMLElement).click();
		const ta = r.container.querySelector("textarea") as HTMLTextAreaElement;
		fireEvent.input(ta, { target: { value: text } });
		return ta;
	}

	it("the selection bar pluralizes and Clear resets selection and closes the comment box", async () => {
		const r = mount();
		expect(r.queryByText(/Comment on/)).toBeNull();
		select(r, [1]);
		expect(r.getByText("Comment on 1 line")).toBeTruthy();
		h.setSelected(new Set([1, 2]));
		expect(r.getByText("Comment on 2 lines")).toBeTruthy();
		await openAndType(r, "hi");
		expect(r.container.querySelector("textarea")).not.toBeNull();
		r.getByText("Clear").click();
		expect(h.clear).toHaveBeenCalled();
		expect(r.container.querySelector("textarea")).toBeNull();
	});

	it("Cancel closes the comment box", async () => {
		const r = select(mount(), [1]);
		await openAndType(r, "hi");
		r.getByText("Cancel").click();
		expect(r.container.querySelector("textarea")).toBeNull();
	});

	it("does nothing when there is no selected hunk", async () => {
		const r = select(mount(), [1], null);
		const ta = await openAndType(r, "hi");
		fireEvent.keyDown(ta, { key: "Enter", metaKey: true });
		await Promise.resolve();
		expect(h.sendDiffComment).not.toHaveBeenCalled();
	});

	it("on ok: sends with the terminal's session/agent, then clears text, selection and closes", async () => {
		h.sendDiffComment.mockResolvedValue("ok");
		const r = select(mount(), [1]);
		const ta = await openAndType(r, "looks off");
		fireEvent.keyDown(ta, { key: "Enter", metaKey: true });
		await vi.waitFor(() => expect(h.clear).toHaveBeenCalled());
		const [target, text, sessionId, agentType, send] = h.sendDiffComment.mock.calls[0];
		expect(target.filePath).toBe("a.ts");
		expect(text).toBe("looks off");
		expect(sessionId).toBe("pty-1");
		expect(agentType).toBe("claude");
		send("pty-1", "msg", "claude");
		expect(h.sendCommand).toHaveBeenCalledWith("pty-1", "msg", "claude");
		expect(r.container.querySelector("textarea")).toBeNull();
	});

	it("falls back to abs_path as the comment's file path and tolerates no terminal", async () => {
		h.findTerminalWithSession.mockReturnValue(undefined);
		h.sendDiffComment.mockResolvedValue("no-terminal");
		const r = select(mount({ ...STEP, rel_path: null }), [1]);
		const ta = await openAndType(r, "x");
		fireEvent.keyDown(ta, { key: "Enter", ctrlKey: true });
		await vi.waitFor(() => expect(r.getByText(/No terminal with active session/)).toBeTruthy());
		const [target, , sessionId, agentType] = h.sendDiffComment.mock.calls[0];
		expect(target.filePath).toBe("/repo/a.ts");
		expect(sessionId).toBeUndefined();
		expect(agentType).toBeUndefined();
	});

	it("on error: logs and shows a failure message, keeping the box open", async () => {
		h.sendDiffComment.mockResolvedValue("error");
		const r = select(mount(), [1]);
		const ta = await openAndType(r, "x");
		fireEvent.keyDown(ta, { key: "Enter", metaKey: true });
		await vi.waitFor(() => expect(r.getByText(/Failed to send/)).toBeTruthy());
		expect(h.logError).toHaveBeenCalledWith("git", expect.any(String));
		expect(r.container.querySelector("textarea")).not.toBeNull();
	});

	it("on 'empty' neither clears nor shows an error", async () => {
		h.sendDiffComment.mockResolvedValue("empty");
		const r = select(mount(), [1]);
		const ta = await openAndType(r, "x");
		fireEvent.keyDown(ta, { key: "Enter", metaKey: true });
		await vi.waitFor(() => expect(h.sendDiffComment).toHaveBeenCalled());
		await Promise.resolve();
		expect(h.clear).not.toHaveBeenCalled();
		expect(r.container.querySelector("textarea")).not.toBeNull();
		expect(r.queryByText(/Failed to send|No terminal/)).toBeNull();
	});
});
