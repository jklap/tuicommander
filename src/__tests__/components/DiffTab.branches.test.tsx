import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mockInvoke } from "../mocks/tauri";
import "../mocks/tauri";

const h = vi.hoisted(() => ({
	getFileDiff: vi.fn(),
	sendCommand: vi.fn(),
	viewer: "table" as "table" | "noref" | "orphan",
	provideHandle: true,
	handleIndex: 0,
	handleRows: 3,
	scrollToIndex: vi.fn(),
	allChangesContentRef: true,
}));

vi.mock("../../hooks/useRepository", () => ({ useRepository: () => ({ getFileDiff: h.getFileDiff }) }));
vi.mock("../../hooks/usePty", () => ({ usePty: () => ({ sendCommand: h.sendCommand }) }));
vi.mock("../../components/ui/DiffViewer", () => ({
	DiffViewer: (props: { contentRef?: (el: HTMLElement) => void; emptyMessage?: string }) => {
		if (h.viewer === "orphan") {
			return (
				<div ref={(el) => props.contentRef?.(el)}>
					<span class="diff-line-hunk-content">orphan hunk</span>
				</div>
			);
		}
		return (
			<div ref={(el) => h.viewer === "table" && props.contentRef?.(el)}>
				<span data-testid="empty-message">{props.emptyMessage}</span>
				<table>
					<tbody>
						<tr>
							<td class="diff-line-hunk-content">hunk header</td>
						</tr>
						<tr>
							<td data-line-new-num="1" data-line-old-num="1">
								ctx alpha
							</td>
						</tr>
						<tr>
							<td data-line-old-num="2">old beta</td>
						</tr>
						<tr>
							<td data-line-new-num="2">new beta</td>
						</tr>
						<tr>
							<td data-line-new-num="3" data-line-old-num="3">
								tail beta
							</td>
						</tr>
					</tbody>
				</table>
			</div>
		);
	},
}));
vi.mock("../../components/DiffTab/AllChangesView", () => ({
	AllChangesView: (props: { ref?: (handle: unknown) => void; contentRef?: (el: HTMLElement) => void }) => {
		if (h.provideHandle) {
			props.ref?.({
				scrollToIndex: h.scrollToIndex,
				currentIndex: () => h.handleIndex,
				rowCount: () => h.handleRows,
				visibleIndices: () => new Set<number>(),
			});
		}
		return (
			<div
				data-testid="all-changes"
				ref={(el) => {
					if (h.allChangesContentRef) props.contentRef?.(el);
				}}
			>
				findme in all changes
			</div>
		);
	},
}));

import { DiffTab } from "../../components/DiffTab/DiffTab";
import { appLogger } from "../../stores/appLogger";
import { diffTabsStore } from "../../stores/diffTabs";
import { editorTabsStore } from "../../stores/editorTabs";
import { repositoriesStore } from "../../stores/repositories";
import { terminalsStore } from "../../stores/terminals";
import { uiStore } from "../../stores/ui";

const DIFF =
	"diff --git a/f.txt b/f.txt\n--- a/f.txt\n+++ b/f.txt\n@@ -1,3 +1,3 @@\n ctx alpha\n-old beta\n+new beta\n tail beta\n";

let n = 0;
let repo = "";

beforeEach(() => {
	vi.clearAllMocks();
	repo = `/dt-branches-${++n}`;
	h.viewer = "table";
	h.provideHandle = true;
	h.handleIndex = 0;
	h.handleRows = 3;
	h.allChangesContentRef = true;
	h.getFileDiff.mockResolvedValue(DIFF);
	h.sendCommand.mockResolvedValue(undefined);
	mockInvoke.mockResolvedValue(undefined);
	uiStore.setDiffViewMode("split");
	uiStore._testCancelPendingSave();
});
afterEach(() => {
	cleanup();
	vi.restoreAllMocks();
	uiStore._testCancelPendingSave();
});

type Props = Partial<Parameters<typeof DiffTab>[0]>;
function mount(props: Props = {}) {
	const view = render(() => <DiffTab tabId="tb" repoPath={repo} filePath="f.txt" {...props} />);
	return view;
}

async function mounted(props: Props = {}) {
	const view = mount(props);
	await waitFor(() => expect(view.getByText("hunk header")).toBeInTheDocument());
	return view;
}

/** Drag-select the "-old beta"/"+new beta" rows (body lines 1 and 2). */
function selectTwo(view: ReturnType<typeof render>) {
	fireEvent.mouseDown(view.getByText("old beta"), { button: 0 });
	fireEvent.mouseMove(view.getByText("new beta"));
	fireEvent.mouseUp(document);
}
function selectOne(view: ReturnType<typeof render>) {
	fireEvent.mouseDown(view.getByText("old beta"), { button: 0 });
	fireEvent.mouseUp(document);
}

describe("DiffTab branches: loading", () => {
	it("does not fetch without a file path and shows no diff", async () => {
		const view = mount({ filePath: "" });
		await Promise.resolve();
		expect(h.getFileDiff).not.toHaveBeenCalled();
		expect(view.getByTestId("all-changes")).toBeInTheDocument();
	});

	it("does not fetch without a repo path", async () => {
		const view = mount({ repoPath: "" });
		await Promise.resolve();
		expect(h.getFileDiff).not.toHaveBeenCalled();
		expect(view.getByTestId("empty-message").textContent).toBe("No changes");
	});

	it("shows the loading message while the diff is pending", async () => {
		h.getFileDiff.mockReturnValue(new Promise(() => {}));
		const view = mount();
		await waitFor(() => expect(view.getByTestId("empty-message").textContent).toBe("Loading diff..."));
	});

	it("shows the error message when the diff fails to load", async () => {
		h.getFileDiff.mockRejectedValue(new Error("kaput"));
		const view = mount();
		await waitFor(() => expect(view.getByTestId("empty-message").textContent).toContain("kaput"));
	});

	it("a failure from a superseded fetch is ignored", async () => {
		let rejectFirst: (e: unknown) => void = () => {};
		h.getFileDiff.mockImplementationOnce(() => new Promise((_, rej) => (rejectFirst = rej))).mockResolvedValue(DIFF);
		const view = mount();
		await waitFor(() => expect(h.getFileDiff).toHaveBeenCalledTimes(1));
		repositoriesStore.bumpRevision(repo);
		await waitFor(() => expect(view.getByText("hunk header")).toBeInTheDocument());
		rejectFirst(new Error("stale failure"));
		await new Promise((r) => setTimeout(r, 10));
		expect(view.getByTestId("empty-message").textContent).not.toContain("stale failure");
	});
});

describe("DiffTab branches: hunk revert", () => {
	it("hovering a hunk header highlights its revert button; leaving clears it", async () => {
		const view = await mounted();
		const btn = view.getByRole("button", { name: "Discard hunk" });
		expect(btn.className).not.toContain("revertBtnVisible");
		fireEvent.mouseOver(view.getByText("hunk header"));
		await waitFor(() => expect(btn.className).toContain("revertBtnVisible"));
		fireEvent.mouseOut(view.getByText("hunk header"));
		await waitFor(() => expect(btn.className).not.toContain("revertBtnVisible"));
	});

	it("hovering a non-hunk row resolves no hunk index", async () => {
		const view = await mounted();
		const btn = view.getByRole("button", { name: "Discard hunk" });
		fireEvent.mouseOver(view.getByText("ctx alpha"));
		expect(btn.className).not.toContain("revertBtnVisible");
	});

	it("committed (scope=hash) and untracked diffs have no restore overlay or hover handling", async () => {
		const a = await mounted({ scope: "abc1234" });
		fireEvent.mouseOver(a.getByText("hunk header"));
		expect(a.queryByRole("button", { name: "Discard hunk" })).toBeNull();
		cleanup();
		const b = await mounted({ untracked: true });
		expect(b.queryByRole("button", { name: "Discard hunk" })).toBeNull();
	});

	it("a click on an element that is not a revert button does nothing", async () => {
		const view = await mounted();
		fireEvent.click(view.getByText("ctx alpha"));
		expect(view.queryByText("This will permanently discard this change. This cannot be undone.")).toBeNull();
	});

	it("a revert button with a missing or out-of-range hunk index opens no confirmation", async () => {
		const view = await mounted();
		const btn = view.getByRole("button", { name: "Discard hunk" });
		btn.setAttribute("data-hunk-idx", "7");
		fireEvent.click(btn);
		expect(view.queryByText("Discard this change?")).toBeNull();
		btn.removeAttribute("data-hunk-idx");
		fireEvent.click(btn);
		expect(view.queryByText("Discard this change?")).toBeNull();
	});

	it("unstaged revert shows discard copy and cancelling does not call the backend", async () => {
		const view = await mounted();
		fireEvent.click(view.getByRole("button", { name: "Discard hunk" }));
		expect(view.getByText("Discard this change?")).toBeInTheDocument();
		fireEvent.click(view.getByRole("button", { name: "Cancel" }));
		expect(view.queryByText("Discard this change?")).toBeNull();
		expect(mockInvoke).not.toHaveBeenCalledWith("git_apply_reverse_patch", expect.anything());
	});

	it("staged revert shows unstage copy and sends scope=staged", async () => {
		const view = await mounted({ scope: "staged" });
		const btn = view.getByRole("button", { name: "Unstage hunk" });
		fireEvent.click(btn);
		expect(view.getByText("Unstage this change?")).toBeInTheDocument();
		expect(view.getByText(/remove this hunk from the staging area/)).toBeInTheDocument();
		fireEvent.click(view.getByRole("button", { name: "Unstage" }));
		await waitFor(() =>
			expect(mockInvoke).toHaveBeenCalledWith(
				"git_apply_reverse_patch",
				expect.objectContaining({ path: repo, scope: "staged" }),
			),
		);
	});

	it("a failing reverse patch is logged and does not throw", async () => {
		const err = vi.spyOn(appLogger, "error").mockImplementation(() => {});
		mockInvoke.mockRejectedValue(new Error("patch failed"));
		const view = await mounted();
		fireEvent.click(view.getByRole("button", { name: "Discard hunk" }));
		fireEvent.click(view.getByRole("button", { name: "Discard" }));
		await waitFor(() => expect(err).toHaveBeenCalledWith("git", "Failed to revert hunk", expect.anything()));
	});

	it("without a rendered content root the overlay has no buttons", async () => {
		h.viewer = "noref";
		const view = mount();
		await waitFor(() => expect(h.getFileDiff).toHaveBeenCalled());
		await new Promise((r) => setTimeout(r, 10));
		expect(view.queryByRole("button", { name: "Discard hunk" })).toBeNull();
	});

	it("hunk elements outside a table row get no revert button", async () => {
		h.viewer = "orphan";
		const view = mount();
		await waitFor(() => expect(view.getByText("orphan hunk")).toBeInTheDocument());
		expect(view.queryByRole("button", { name: "Discard hunk" })).toBeNull();
	});
});

describe("DiffTab branches: line selection actions", () => {
	it("shows plural 'Discard 2 lines' and a plural confirm title, and the patch is sent on confirm", async () => {
		const view = await mounted();
		selectTwo(view);
		await waitFor(() => expect(view.getByRole("button", { name: /Discard 2 lines/ })).toBeInTheDocument());
		fireEvent.click(view.getByRole("button", { name: /Discard 2 lines/ }));
		expect(view.getByText("Discard 2 selected lines?")).toBeInTheDocument();
		fireEvent.click(view.getByRole("button", { name: "Discard" }));
		await waitFor(() =>
			expect(mockInvoke).toHaveBeenCalledWith(
				"git_apply_reverse_patch",
				expect.objectContaining({ patch: expect.stringContaining("@@") }),
			),
		);
		await waitFor(() => expect(view.queryByRole("button", { name: /Discard 2 lines/ })).toBeNull());
	});

	it("singular wording for one selected line, staged scope", async () => {
		const view = await mounted({ scope: "staged" });
		selectOne(view);
		await waitFor(() => expect(view.getByRole("button", { name: /Unstage 1 line$/ })).toBeInTheDocument());
		fireEvent.click(view.getByRole("button", { name: /Unstage 1 line$/ }));
		expect(view.getByText("Unstage 1 selected line?")).toBeInTheDocument();
	});

	it("singular discard wording for one selected line", async () => {
		const view = await mounted();
		selectOne(view);
		fireEvent.click(await view.findByRole("button", { name: /Discard 1 line$/ }));
		expect(view.getByText("Discard 1 selected line?")).toBeInTheDocument();
	});

	it("a committed diff offers Comment but not Discard on a selection", async () => {
		const view = await mounted({ scope: "abc1234" });
		selectOne(view);
		await view.findByRole("button", { name: "Comment" });
		expect(view.queryByRole("button", { name: /Discard/ })).toBeNull();
	});

	it("the revert-button area is ignored by drag selection", async () => {
		const view = await mounted();
		fireEvent.mouseDown(view.getByRole("button", { name: "Discard hunk" }), { button: 0 });
		expect(view.queryByRole("button", { name: "Comment" })).toBeNull();
	});
});

describe("DiffTab branches: comments", () => {
	async function openComment(view: ReturnType<typeof render>, text: string) {
		selectTwo(view);
		fireEvent.click(await view.findByRole("button", { name: "Comment" }));
		const box = view.getByRole("textbox");
		fireEvent.input(box, { target: { value: text } });
		return box;
	}

	it("sends the comment to the active terminal and closes the box", async () => {
		vi.spyOn(terminalsStore, "findTerminalWithSession").mockReturnValue({ sessionId: "s1", agentType: "claude" });
		const view = await mounted();
		const box = await openComment(view, "please fix");
		fireEvent.keyDown(box, { key: "Enter", metaKey: true });
		await waitFor(() =>
			expect(h.sendCommand).toHaveBeenCalledWith("s1", expect.stringContaining("please fix"), "claude"),
		);
		await waitFor(() => expect(view.queryByRole("textbox")).toBeNull());
		expect(h.sendCommand.mock.calls[0][1]).toContain("[f.txt:");
	});

	it("tells the user to open a terminal when none has a session", async () => {
		vi.spyOn(terminalsStore, "findTerminalWithSession").mockReturnValue(null);
		const view = await mounted();
		const box = await openComment(view, "hello");
		fireEvent.keyDown(box, { key: "Enter", ctrlKey: true });
		await waitFor(() => expect(view.getByText(/No terminal with active session/)).toBeInTheDocument());
		expect(h.sendCommand).not.toHaveBeenCalled();
	});

	it("logs and reports a failed send", async () => {
		const err = vi.spyOn(appLogger, "error").mockImplementation(() => {});
		vi.spyOn(terminalsStore, "findTerminalWithSession").mockReturnValue({ sessionId: "s1", agentType: null });
		h.sendCommand.mockRejectedValue(new Error("pty gone"));
		const view = await mounted();
		const box = await openComment(view, "hello");
		fireEvent.keyDown(box, { key: "Enter", metaKey: true });
		await waitFor(() => expect(view.getByText(/Failed to send/)).toBeInTheDocument());
		expect(err).toHaveBeenCalledWith("git", "Failed to send comment to terminal");
	});

	it("an empty comment sent via the keyboard leaves the box open without sending", async () => {
		vi.spyOn(terminalsStore, "findTerminalWithSession").mockReturnValue({ sessionId: "s1", agentType: null });
		const view = await mounted();
		const box = await openComment(view, "   ");
		fireEvent.keyDown(box, { key: "Enter", metaKey: true });
		await new Promise((r) => setTimeout(r, 10));
		expect(h.sendCommand).not.toHaveBeenCalled();
		expect(view.queryByRole("textbox")).not.toBeNull();
	});
});

describe("DiffTab branches: search", () => {
	function openSearch(tabId = "tb") {
		const handle = diffTabsStore.getHandle<{ openSearch: () => void }>(tabId);
		expect(handle).toBeDefined();
		handle?.openSearch();
	}

	it("finds matches, steps with Enter / Shift+Enter, and clears on an empty term", async () => {
		const view = await mounted();
		openSearch();
		const input = (await view.findByPlaceholderText("Find…")) as HTMLInputElement;
		fireEvent.input(input, { target: { value: "beta" } });
		await waitFor(() => expect(view.getByText(/1 of 3/)).toBeInTheDocument());
		fireEvent.keyDown(input, { key: "Enter" });
		await waitFor(() => expect(view.getByText(/2 of 3/)).toBeInTheDocument());
		fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
		await waitFor(() => expect(view.getByText(/1 of 3/)).toBeInTheDocument());
		fireEvent.input(input, { target: { value: "" } });
		await waitFor(() => expect(view.queryByText(/of 3/)).toBeNull());
	});

	it("reports no results and ignores next/prev with zero matches", async () => {
		const view = await mounted();
		openSearch();
		const input = (await view.findByPlaceholderText("Find…")) as HTMLInputElement;
		fireEvent.keyDown(input, { key: "Enter" });
		fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
		fireEvent.input(input, { target: { value: "zzzz-no-match" } });
		await waitFor(() => expect(view.getByText("No results")).toBeInTheDocument());
		fireEvent.keyDown(input, { key: "Enter" });
		fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
		expect(view.getByText("No results")).toBeInTheDocument();
	});

	it("closing the search bar resets state", async () => {
		const view = await mounted();
		openSearch();
		const input = (await view.findByPlaceholderText("Find…")) as HTMLInputElement;
		fireEvent.input(input, { target: { value: "beta" } });
		await waitFor(() => expect(view.getByText(/1 of 3/)).toBeInTheDocument());
		fireEvent.keyDown(input, { key: "Escape" });
		await waitFor(() => expect(view.queryByPlaceholderText("Find…")).toBeNull());
	});

	it("re-runs the search when the diff reloads while the bar is open", async () => {
		const view = await mounted();
		openSearch();
		const input = (await view.findByPlaceholderText("Find…")) as HTMLInputElement;
		fireEvent.input(input, { target: { value: "beta" } });
		await waitFor(() => expect(view.getByText(/1 of 3/)).toBeInTheDocument());
		h.getFileDiff.mockResolvedValue(`${DIFF}\n`);
		repositoriesStore.bumpRevision(repo);
		await waitFor(() => expect(h.getFileDiff.mock.calls.length).toBeGreaterThanOrEqual(2));
		await new Promise((r) => requestAnimationFrame(() => r(null)));
		await waitFor(() => expect(view.getByText(/1 of 3/)).toBeInTheDocument());
	});

	it("searches the all-files view's content root on the scroll tab", async () => {
		const view = mount({ filePath: "" });
		await waitFor(() => expect(view.getByTestId("all-changes")).toBeInTheDocument());
		openSearch();
		const input = (await view.findByPlaceholderText("Find…")) as HTMLInputElement;
		fireEvent.input(input, { target: { value: "findme" } });
		await waitFor(() => expect(view.getByText(/1 of 1/)).toBeInTheDocument());
	});

	it("on the scroll tab without a content root a search finds nothing", async () => {
		h.allChangesContentRef = false;
		const view = mount({ filePath: "" });
		openSearch();
		const input = (await view.findByPlaceholderText("Find…")) as HTMLInputElement;
		fireEvent.input(input, { target: { value: "findme" } });
		await new Promise((r) => setTimeout(r, 250));
		expect(view.queryByText(/of 1/)).toBeNull();
	});
});

describe("DiffTab branches: toolbar", () => {
	it("Side-by-side / Inline buttons switch the shared mode", async () => {
		const view = await mounted();
		fireEvent.click(view.getByRole("button", { name: "Inline" }));
		expect(uiStore.state.diffViewMode).toBe("unified");
		expect(view.getByRole("button", { name: "Inline" })).toHaveAttribute("aria-pressed", "true");
		fireEvent.click(view.getByRole("button", { name: "Side-by-side" }));
		expect(uiStore.state.diffViewMode).toBe("split");
	});

	it("'All files' opens the scroll tab for the repo and 'Edit file' opens the editor", async () => {
		const add = vi.spyOn(diffTabsStore, "add").mockImplementation(() => "x" as never);
		const edit = vi.spyOn(editorTabsStore, "add").mockImplementation(() => "y" as never);
		const view = await mounted();
		fireEvent.click(view.getByRole("button", { name: "All files" }));
		expect(add).toHaveBeenCalledWith(repo, "", "M");
		fireEvent.click(view.getByRole("button", { name: "Edit file" }));
		expect(edit).toHaveBeenCalledWith(repo, "f.txt");
	});

	it("scroll tab: file nav is disabled without a handle, and 'All files' is disabled", async () => {
		h.provideHandle = false;
		const view = mount({ filePath: "" });
		await waitFor(() => expect(view.getByTestId("all-changes")).toBeInTheDocument());
		expect(view.getByRole("button", { name: "Previous file" })).toBeDisabled();
		expect(view.getByRole("button", { name: "Next file" })).toBeDisabled();
		expect(view.getByRole("button", { name: "All files" })).toBeDisabled();
	});

	it("scroll tab: Next at the middle row scrolls forward, Previous scrolls back, clamped at 0", async () => {
		h.handleIndex = 1;
		h.handleRows = 3;
		const view = mount({ filePath: "" });
		await waitFor(() => expect(view.getByRole("button", { name: "Next file" })).not.toBeDisabled());
		fireEvent.click(view.getByRole("button", { name: "Next file" }));
		expect(h.scrollToIndex).toHaveBeenLastCalledWith(2, { align: "center" });
		fireEvent.click(view.getByRole("button", { name: "Previous file" }));
		expect(h.scrollToIndex).toHaveBeenLastCalledWith(0, { align: "center" });
	});
});
