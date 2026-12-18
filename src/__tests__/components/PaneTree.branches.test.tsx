import { cleanup, fireEvent, render } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../components/Terminal", () => ({ Terminal: () => null }));
vi.mock("../../components/shared/MdTabContent", () => ({ MdTabContent: () => null }));
vi.mock("../../components/CodeEditorPanel/CodeEditorTabHost", () => ({ CodeEditorTabHost: () => null }));
vi.mock("../../components/DiffTab/DiffTab", () => ({ DiffTab: () => <div data-testid="diff-stub" /> }));
vi.mock("../../components/SessionDiffTab/SessionDiffTab", () => ({
	SessionDiffTab: () => <div data-testid="session-diff-stub" />,
}));

import { PaneNodeView } from "../../components/PaneTree/PaneTree";
import { diffTabsStore } from "../../stores/diffTabs";
import { editorTabsStore } from "../../stores/editorTabs";
import { mdTabsStore } from "../../stores/mdTabs";
import { type PaneNode, paneLayoutStore } from "../../stores/paneLayout";
import { terminalsStore } from "../../stores/terminals";

function resetAll() {
	for (const id of terminalsStore.getIds()) terminalsStore.remove(id);
	for (const id of diffTabsStore.getIds()) diffTabsStore.remove(id);
	for (const id of mdTabsStore.getIds()) mdTabsStore.remove(id);
	for (const id of editorTabsStore.getIds()) editorTabsStore.remove(id);
	paneLayoutStore.reset();
}

function renderRoot(root: PaneNode, extra: Record<string, unknown> = {}) {
	paneLayoutStore.setRoot(root);
	const node = paneLayoutStore.getRoot()!;
	return render(() => (
		<PaneNodeView
			node={node}
			onCloseTab={vi.fn()}
			onOpenFilePath={vi.fn()}
			onTerminalFocus={vi.fn()}
			{...(extra as object)}
		/>
	));
}

describe("PaneTree branches", () => {
	beforeEach(resetAll);
	afterEach(() => {
		cleanup();
		resetAll();
		paneLayoutStore._testCancelPendingSave();
	});

	describe("mini tab bar titles", () => {
		function titlesFor(tabs: { id: string; type: "markdown" | "diff" | "editor" | "terminal" }[]) {
			const groupId = paneLayoutStore.createGroup();
			for (const t of tabs) paneLayoutStore.addTab(groupId, t);
			const { container } = renderRoot({ type: "leaf", id: groupId });
			return Array.from(container.querySelectorAll(".pane-tab-bar .pane-tab")).map((b) => (b as HTMLElement).title);
		}

		it("names usage / ops / pr-diff / plugin / virtual markdown tabs", () => {
			const claude = mdTabsStore.addClaudeUsage();
			const codex = mdTabsStore.addCodexUsage();
			const grok = mdTabsStore.addGrokUsage();
			const ops = mdTabsStore.addGithubOps("/repo");
			const plugin = mdTabsStore.addPluginPanel("plug", "k", "My Panel", "<b/>");
			const pr = mdTabsStore.addPrDiff("/repo", 42, "T", "diff");
			const virt = mdTabsStore.addVirtual("Virtual Doc", "mdkb://x");
			expect(
				titlesFor([claude, codex, grok, ops, plugin, pr, virt].map((id) => ({ id, type: "markdown" as const }))),
			).toEqual(["Claude Usage", "Codex Usage", "Grok Usage", "GitHub Ops", "My Panel", "PR #42", "Virtual Doc"]);
		});

		it("uses the file name for diff, session-review and editor tabs", () => {
			const diff = diffTabsStore.add("/repo", "/repo/src/change.ts", "M");
			const review = diffTabsStore.addSessionReview("/repo", "s1");
			const editor = editorTabsStore.add("/repo", "/repo/src/edit.ts");
			expect(
				titlesFor([
					{ id: diff, type: "diff" },
					{ id: review, type: "diff" },
					{ id: editor, type: "editor" },
				]),
			).toEqual(["change.ts", "Session Review", "edit.ts"]);
		});

		it("renders the right content pane per tab type, session review vs file diff", async () => {
			const diff = diffTabsStore.add("/repo", "/repo/a.ts", "M");
			const review = diffTabsStore.addSessionReview("/repo", "s1");
			const groupId = paneLayoutStore.createGroup();
			paneLayoutStore.addTab(groupId, { id: diff, type: "diff" });
			paneLayoutStore.addTab(groupId, { id: review, type: "diff" });
			const { findByTestId } = renderRoot({ type: "leaf", id: groupId });
			expect(await findByTestId("diff-stub")).toBeTruthy();
			expect(await findByTestId("session-diff-stub")).toBeTruthy();
		});
	});

	describe("tab bar interaction", () => {
		function twoTerminals() {
			const a = terminalsStore.add({ name: "A", sessionId: null, fontSize: 14, cwd: null, awaitingInput: null });
			const b = terminalsStore.add({ name: "B", sessionId: null, fontSize: 14, cwd: null, awaitingInput: null });
			const groupId = paneLayoutStore.createGroup();
			paneLayoutStore.addTab(groupId, { id: a, type: "terminal" });
			paneLayoutStore.addTab(groupId, { id: b, type: "terminal" });
			paneLayoutStore.setActiveTab(groupId, a);
			return { groupId, a, b };
		}

		it("clicking a tab activates it and focuses the terminal ref on the next frame", () => {
			const { groupId, a, b } = twoTerminals();
			const focus = vi.fn();
			terminalsStore.update(b, { ref: { focus, fit: vi.fn() } as never });
			const raf = vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => {
				cb(0);
				return 0;
			});
			const { container } = renderRoot({ type: "leaf", id: groupId });
			const tabs = container.querySelectorAll(".pane-tab-bar .pane-tab");
			expect(paneLayoutStore.state.groups[groupId].activeTabId).toBe(a);
			fireEvent.click(tabs[1]);
			expect(paneLayoutStore.state.groups[groupId].activeTabId).toBe(b);
			expect(focus).toHaveBeenCalled();
			raf.mockRestore();
		});

		it("clicking the group focuses the active terminal; wheel activates an inactive group once", () => {
			const { groupId, a } = twoTerminals();
			const focus = vi.fn();
			terminalsStore.update(a, { ref: { focus, fit: vi.fn() } as never });
			const other = paneLayoutStore.createGroup();
			paneLayoutStore.setActiveGroup(other);
			const onTerminalFocus = vi.fn();
			paneLayoutStore.setRoot({ type: "leaf", id: groupId });
			const node = paneLayoutStore.getRoot()!;
			const { container } = render(() => (
				<PaneNodeView node={node} onCloseTab={vi.fn()} onOpenFilePath={vi.fn()} onTerminalFocus={onTerminalFocus} />
			));
			const group = container.querySelector(".pane-group")!;
			expect(paneLayoutStore.state.activeGroupId).toBe(other);
			fireEvent.wheel(group);
			expect(paneLayoutStore.state.activeGroupId).toBe(groupId);
			// already active: second wheel is a no-op
			fireEvent.wheel(group);
			expect(paneLayoutStore.state.activeGroupId).toBe(groupId);

			paneLayoutStore.setActiveGroup(other);
			fireEvent.click(group);
			expect(paneLayoutStore.state.activeGroupId).toBe(groupId);
			expect(onTerminalFocus).toHaveBeenCalledWith(a);
			expect(focus).toHaveBeenCalled();
		});

		it("the close x calls onCloseTab without activating the tab", () => {
			const { groupId, a, b } = twoTerminals();
			const onCloseTab = vi.fn();
			paneLayoutStore.setRoot({ type: "leaf", id: groupId });
			const node = paneLayoutStore.getRoot()!;
			const { container } = render(() => (
				<PaneNodeView node={node} onCloseTab={onCloseTab} onOpenFilePath={vi.fn()} onTerminalFocus={vi.fn()} />
			));
			fireEvent.click(container.querySelectorAll(".pane-tab-close")[1]);
			expect(onCloseTab).toHaveBeenCalledWith(b);
			expect(paneLayoutStore.state.groups[groupId].activeTabId).toBe(a);
		});

		it("sets --pane-accent on the group when the active terminal has an accent color", () => {
			const { groupId, a } = twoTerminals();
			terminalsStore.update(a, { accentColor: "#123456" });
			const { container } = renderRoot({ type: "leaf", id: groupId });
			expect((container.querySelector(".pane-group") as HTMLElement).style.getPropertyValue("--pane-accent")).toBe(
				"#123456",
			);
		});

		it("the non-terminal context menu offers only Close Tab", () => {
			const diff = diffTabsStore.add("/repo", "/repo/a.ts", "M");
			const editor = editorTabsStore.add("/repo", "/repo/b.ts");
			const groupId = paneLayoutStore.createGroup();
			paneLayoutStore.addTab(groupId, { id: diff, type: "diff" });
			paneLayoutStore.addTab(groupId, { id: editor, type: "editor" });
			const { container } = renderRoot({ type: "leaf", id: groupId });
			fireEvent.contextMenu(container.querySelectorAll(".pane-tab-bar .pane-tab")[0]);
			const labels = Array.from(container.querySelectorAll(".menu .label")).map((l) => l.textContent);
			expect(labels).toContain("Close Tab");
			expect(labels).not.toContain("Promote to Global Workspace");
		});
	});

	describe("placeholder", () => {
		it("double-clicking an empty pane asks to create a terminal in that group", () => {
			const groupId = paneLayoutStore.createGroup();
			const onNewTerminal = vi.fn();
			const { container } = renderRoot({ type: "leaf", id: groupId }, { onNewTerminal });
			fireEvent.dblClick(container.querySelector(".pane-placeholder")!);
			expect(onNewTerminal).toHaveBeenCalledWith(groupId);
		});
	});

	describe("split resize handle", () => {
		function twoPaneBranch(direction: "vertical" | "horizontal") {
			const g1 = paneLayoutStore.createGroup();
			const g2 = paneLayoutStore.createGroup();
			const root: PaneNode = {
				type: "branch",
				id: "b1",
				direction,
				children: [
					{ type: "leaf", id: g1 },
					{ type: "leaf", id: g2 },
				],
				ratios: [0.5, 0.5],
			} as PaneNode;
			return root;
		}

		function setup(direction: "vertical" | "horizontal") {
			const root = twoPaneBranch(direction);
			const { container } = renderRoot(root);
			const handle = container.querySelector(".pane-resize-handle") as HTMLElement;
			vi.spyOn(handle.parentElement as HTMLElement, "getBoundingClientRect").mockReturnValue({
				left: 0,
				top: 0,
				width: 1000,
				height: 500,
				right: 1000,
				bottom: 500,
				x: 0,
				y: 0,
				toJSON: () => {},
			} as DOMRect);
			return { container, handle, root: paneLayoutStore.getRoot() as Extract<PaneNode, { type: "branch" }> };
		}

		beforeEach(() => {
			vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => {
				cb(0);
				return 0;
			});
		});
		afterEach(() => vi.restoreAllMocks());

		it("one divider between two children, with the vertical/horizontal class", () => {
			const v = setup("vertical");
			expect(v.container.querySelectorAll(".pane-resize-handle")).toHaveLength(1);
			expect(v.handle.classList.contains("pane-resize-vertical")).toBe(true);
			cleanup();
			const h = setup("horizontal");
			expect(h.handle.classList.contains("pane-resize-horizontal")).toBe(true);
		});

		it("dragging a vertical split updates ratios from clientX and clamps to the minimum", () => {
			const { handle, root } = setup("vertical");
			fireEvent.mouseDown(handle, { clientX: 500, clientY: 0 });
			expect(document.body.style.cursor).toBe("col-resize");
			expect(document.body.style.userSelect).toBe("none");
			document.dispatchEvent(new MouseEvent("mousemove", { clientX: 300 }));
			expect(root.ratios[0]).toBeCloseTo(0.3);
			expect(root.ratios[1]).toBeCloseTo(0.7);
			// A second move while the first rAF was already flushed still works; extreme left clamps.
			document.dispatchEvent(new MouseEvent("mousemove", { clientX: -5000 }));
			expect(root.ratios[0]).toBeGreaterThan(0);
			expect(root.ratios[0] + root.ratios[1]).toBeCloseTo(1);
			document.dispatchEvent(new MouseEvent("mouseup"));
			expect(document.body.style.cursor).toBe("");
			expect(document.body.style.userSelect).toBe("");
		});

		it("dragging a horizontal split uses clientY, and mouseup refits terminal tabs", () => {
			const term = terminalsStore.add({ name: "T", sessionId: null, fontSize: 14, cwd: null, awaitingInput: null });
			const fit = vi.fn();
			terminalsStore.update(term, { ref: { fit, focus: vi.fn() } as never });
			const { handle, root } = setup("horizontal");
			const firstGroup = (root.children[0] as { id: string }).id;
			paneLayoutStore.addTab(firstGroup, { id: term, type: "terminal" });
			fireEvent.mouseDown(handle, { clientX: 0, clientY: 100 });
			expect(document.body.style.cursor).toBe("row-resize");
			document.dispatchEvent(new MouseEvent("mousemove", { clientY: 100 }));
			expect(root.ratios[0]).toBeCloseTo(0.2);
			document.dispatchEvent(new MouseEvent("mouseup"));
			expect(fit).toHaveBeenCalled();
		});

		it("coalesces moves that arrive before the pending frame runs", () => {
			const pending: FrameRequestCallback[] = [];
			vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => {
				pending.push(cb);
				return pending.length;
			});
			const { handle, root } = setup("vertical");
			fireEvent.mouseDown(handle, { clientX: 500 });
			document.dispatchEvent(new MouseEvent("mousemove", { clientX: 200 }));
			document.dispatchEvent(new MouseEvent("mousemove", { clientX: 800 }));
			expect(pending).toHaveLength(1);
			pending[0](0);
			expect(root.ratios[0]).toBeCloseTo(0.2);
			document.dispatchEvent(new MouseEvent("mouseup"));
		});
	});
});
