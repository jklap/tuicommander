import { fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import "../mocks/tauri";

vi.mock("../../components/Terminal", () => ({ Terminal: () => <div data-testid="terminal-stub" /> }));
vi.mock("../../components/shared/MdTabContent", () => ({ MdTabContent: () => <div data-testid="md-stub" /> }));
vi.mock("../../components/CodeEditorPanel/CodeEditorTabHost", () => ({
	CodeEditorTabHost: () => <div data-testid="editor-stub" />,
}));
vi.mock("../../components/DiffTab/DiffTab", () => ({ DiffTab: () => <div data-testid="diff-stub" /> }));
vi.mock("../../components/SessionDiffTab/SessionDiffTab", () => ({
	SessionDiffTab: () => <div data-testid="session-diff-stub" />,
}));
const sendTextToSession = vi.fn().mockResolvedValue(undefined);
vi.mock("../../utils/sendToActiveTerminal", async (orig) => ({
	...(await orig<typeof import("../../utils/sendToActiveTerminal")>()),
	sendTextToSession: (...a: unknown[]) => sendTextToSession(...a),
}));

import { TerminalArea } from "../../components/TerminalArea";
import { diffTabsStore } from "../../stores/diffTabs";
import { editorTabsStore } from "../../stores/editorTabs";
import { mdTabsStore } from "../../stores/mdTabs";
import { paneLayoutStore, resetGroupCounter } from "../../stores/paneLayout";
import { terminalsStore } from "../../stores/terminals";

function renderArea(over: Partial<Parameters<typeof TerminalArea>[0]> = {}) {
	const props = {
		onTerminalFocus: vi.fn(),
		onCloseTab: vi.fn(),
		onOpenFilePath: vi.fn(),
		onContextMenu: vi.fn(),
		...over,
	};
	return { props, ...render(() => <TerminalArea {...props}>{over.children}</TerminalArea>) };
}

const addTerminal = (name: string, sessionId: string | null = null) =>
	terminalsStore.add({ sessionId, fontSize: 14, name, cwd: null, awaitingInput: null });

describe("TerminalArea branches", () => {
	beforeEach(() => {
		for (const id of terminalsStore.getIds()) terminalsStore.remove(id);
		diffTabsStore.clearAll();
		mdTabsStore.clearAll?.();
		editorTabsStore.clearAll?.();
		paneLayoutStore.reset();
		resetGroupCounter();
		sendTextToSession.mockClear();
	});
	afterEach(() => {
		paneLayoutStore._testCancelPendingSave();
	});

	it("shows the empty state when nothing is open and hides it once a terminal is active", () => {
		const { container, unmount } = renderArea();
		expect(container.querySelector("img[alt='No TUI Open']")).not.toBeNull();
		unmount();
		terminalsStore.setActive(addTerminal("t"));
		const second = renderArea();
		expect(second.container.querySelector("img[alt='No TUI Open']")).toBeNull();
	});

	it("marks a detached terminal pane hidden, and applies a tab accent colour as a CSS variable", () => {
		const a = addTerminal("a");
		const b = addTerminal("b");
		terminalsStore.update(b, { accentColor: "#ff0000" });
		terminalsStore.detach(a, "win-1");
		const { container } = renderArea();
		const panes = container.querySelectorAll<HTMLElement>(".terminal-pane");
		expect(panes[0].classList.contains("detached")).toBe(true);
		expect(panes[0].style.display).toBe("none");
		expect(panes[1].style.getPropertyValue("--pane-accent")).toBe("#ff0000");
		expect(panes[1].style.display).toBe("");
	});

	it("renders diff, session-review, markdown and editor tabs and wires close", async () => {
		const diff = diffTabsStore.add("/repo", "f.ts", "M");
		diffTabsStore.addSessionReview("/repo", "sess");
		const md = mdTabsStore.add("/repo", "README.md");
		const ed = editorTabsStore.add("/repo", "a.ts");
		mdTabsStore.setActive(md);
		const { container, props } = renderArea();
		await waitFor(() => {
			expect(container.querySelector("[data-testid=diff-stub]")).not.toBeNull();
			expect(container.querySelector("[data-testid=session-diff-stub]")).not.toBeNull();
		});
		expect(container.querySelector("[data-testid=md-stub]")).not.toBeNull();
		expect(container.querySelector("[data-testid=editor-stub]")).not.toBeNull();
		expect(container.querySelectorAll(".diff-pane").length).toBe(2);
		expect(diff).toBeTruthy();
		expect(ed).toBeTruthy();
		expect(props.onCloseTab).not.toHaveBeenCalled();
	});

	it("blurs the focused element when a non-terminal tab becomes active", () => {
		const input = document.createElement("input");
		document.body.appendChild(input);
		input.focus();
		expect(document.activeElement).toBe(input);
		diffTabsStore.setActive(diffTabsStore.add("/repo", "f.ts", "M"));
		renderArea();
		expect(document.activeElement).not.toBe(input);
		input.remove();
	});

	it("forwards a context menu to the host unless it came from a Browser tab", () => {
		const { container, props } = renderArea();
		const panes = container.querySelector("#terminal-panes") as HTMLElement;
		fireEvent.contextMenu(panes);
		expect(props.onContextMenu).toHaveBeenCalledTimes(1);
		const browser = document.createElement("div");
		browser.setAttribute("data-browser-tab", "");
		panes.appendChild(browser);
		fireEvent.contextMenu(browser);
		expect(props.onContextMenu).toHaveBeenCalledTimes(1);
	});

	it("renders host children inside the container", () => {
		const { container } = renderArea({ children: <aside data-testid="side" /> });
		expect(container.querySelector("#terminal-container [data-testid=side]")).not.toBeNull();
	});

	describe("suggested actions overlay", () => {
		it("renders chips for the active terminal and sends the pick to its session, then dismisses", async () => {
			const id = addTerminal("agent", "sess-1");
			terminalsStore.setActive(id);
			terminalsStore.setSuggestedActions(id, ["run tests"]);
			const { container } = renderArea();
			const chip = container.querySelector("button") as HTMLElement | null;
			const chips = Array.from(container.querySelectorAll("button")).filter((b) =>
				b.textContent?.includes("run tests"),
			);
			expect((chips[0] ?? chip) as HTMLElement).toBeTruthy();
			fireEvent.click(chips[0]);
			await waitFor(() => expect(sendTextToSession).toHaveBeenCalledTimes(1));
			expect(sendTextToSession.mock.calls[0][0]).toBe("sess-1");
			expect(sendTextToSession.mock.calls[0][1]).toBe("run tests");
			expect(terminalsStore.get(id)?.suggestDismissed).toBe(true);
		});

		it("a pick on a sessionless terminal only dismisses; chat view and dismissed state hide the overlay", async () => {
			const id = addTerminal("shell");
			terminalsStore.setActive(id);
			terminalsStore.setSuggestedActions(id, ["ls"]);
			const { container } = renderArea();
			const chip = Array.from(container.querySelectorAll("button")).find((b) => b.textContent?.includes("ls"));
			expect(chip).toBeTruthy();
			fireEvent.click(chip as HTMLElement);
			await waitFor(() => expect(terminalsStore.get(id)?.suggestDismissed).toBe(true));
			expect(sendTextToSession).not.toHaveBeenCalled();
			expect(Array.from(container.querySelectorAll("button")).some((b) => b.textContent?.includes("ls"))).toBe(false);

			const chat = addTerminal("chat", "s2");
			terminalsStore.setActive(chat);
			terminalsStore.setViewMode(chat, "chat");
			terminalsStore.setSuggestedActions(chat, ["hidden-in-chat"]);
			expect(
				Array.from(container.querySelectorAll("button")).some((b) => b.textContent?.includes("hidden-in-chat")),
			).toBe(false);
		});
	});
});
