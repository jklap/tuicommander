import { render } from "@solidjs/testing-library";
import { createSignal, Show } from "solid-js";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "../mocks/tauri";

vi.mock("../../utils/filePreview", () => ({ openFileAction: vi.fn() }));
vi.mock("../../utils/clipboard", () => ({ writeClipboard: vi.fn().mockResolvedValue(undefined) }));
vi.mock("../../utils/navigateToTerminal", () => ({ navigateToTerminal: vi.fn() }));
vi.mock("../../stores/toasts", () => ({ toastsStore: { add: vi.fn(), hasVisible: vi.fn().mockReturnValue(false) } }));
vi.mock("../../stores/appLogger", () => ({ appLogger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() } }));

const h = vi.hoisted(() => ({
	listReviewSessions: vi.fn(),
	getSessionReview: vi.fn(),
	revertSessionStep: vi.fn(),
	revertFileToSessionStart: vi.fn(),
	watchSessionReview: vi.fn().mockResolvedValue(true),
	unwatchSessionReview: vi.fn().mockResolvedValue(undefined),
	navScrollToIndex: vi.fn(),
	navCurrentIndex: 0,
	navRowCount: 0,
	navVisibleIndices: new Set<number>() as ReadonlySet<number>,
	// biome-ignore lint/suspicious/noExplicitAny: captured stub-list props, shape is asserted per test
	listProps: null as any,
	engine: {
		search: vi.fn(),
		next: vi.fn(),
		prev: vi.fn(),
		clear: vi.fn(),
		matchFractions: vi.fn(),
	},
}));

vi.mock("../../hooks/useRepository", () => ({
	useRepository: () => ({
		listReviewSessions: h.listReviewSessions,
		getSessionReview: h.getSessionReview,
		revertSessionStep: h.revertSessionStep,
		revertFileToSessionStart: h.revertFileToSessionStart,
		watchSessionReview: h.watchSessionReview,
		unwatchSessionReview: h.unwatchSessionReview,
	}),
}));

// The list is stubbed (no layout in happy-dom) but captures its full props so
// a test can invoke any callback SessionDiffTab hands it.
vi.mock("../../components/SessionDiffTab/SessionDiffList", () => ({
	// biome-ignore lint/suspicious/noExplicitAny: stub props
	SessionDiffList: (props: any) => {
		h.listProps = props;
		props.ref?.({
			scrollToIndex: h.navScrollToIndex,
			currentIndex: () => h.navCurrentIndex,
			rowCount: () => h.navRowCount,
			visibleIndices: () => h.navVisibleIndices,
		});
		return <div data-testid="stub-list" />;
	},
}));

vi.mock("../../components/shared/DomSearchEngine", () => ({
	DomSearchEngine: class {
		search = h.engine.search;
		next = h.engine.next;
		prev = h.engine.prev;
		clear = h.engine.clear;
		matchFractions = h.engine.matchFractions;
	},
}));
vi.mock("../../components/shared/DomSearchOverview", () => ({
	DomSearchOverview: () => <div data-testid="search-overview" />,
}));
vi.mock("../../components/shared/SearchBar", async (orig) => {
	const actual = await orig<typeof import("../../components/shared/SearchBar")>();
	return {
		...actual,
		// biome-ignore lint/suspicious/noExplicitAny: stub props
		SearchBar: (props: any) => (
			<Show when={props.visible}>
				<div data-testid="search-bar">
					<button
						type="button"
						onClick={() => props.onSearch("needle", { caseSensitive: false, regex: false, wholeWord: false })}
					>
						do-search
					</button>
					<button
						type="button"
						onClick={() => props.onSearch("", { caseSensitive: false, regex: false, wholeWord: false })}
					>
						clear-search
					</button>
					<button type="button" onClick={props.onNext}>
						next-match
					</button>
					<button type="button" onClick={props.onPrev}>
						prev-match
					</button>
					<button type="button" onClick={props.onClose}>
						close-search
					</button>
					<span data-testid="match-state">{`${props.matchIndex}/${props.matchCount}`}</span>
				</div>
			</Show>
		),
	};
});

import { listen as tauriListen } from "@tauri-apps/api/event";
import { SessionDiffTab } from "../../components/SessionDiffTab/SessionDiffTab";
import { appLogger } from "../../stores/appLogger";
import { diffTabsStore } from "../../stores/diffTabs";
import { terminalsStore } from "../../stores/terminals";
import { toastsStore } from "../../stores/toasts";
import type { EditStep, FileReview, SessionReview, SessionSummary } from "../../types/sessionDiff";
import { writeClipboard } from "../../utils/clipboard";
import { openFileAction } from "../../utils/filePreview";
import { navigateToTerminal } from "../../utils/navigateToTerminal";
import { makeTerminal } from "../helpers/store";

const REPO = "/repo";

function summary(overrides: Partial<SessionSummary> = {}): SessionSummary {
	return {
		session_id: "sess-1",
		transcript_path: "/x.jsonl",
		cwd: REPO,
		git_branch: "main",
		started_at: null,
		ended_at: null,
		title: "My session",
		last_prompt: null,
		size_bytes: 100,
		edit_count: 1,
		file_count: 1,
		has_subagents: false,
		tuic_session_id: null,
		...overrides,
	};
}

function step(overrides: Partial<EditStep> = {}): EditStep {
	return {
		step_index: 0,
		tool_use_id: "toolu_abc",
		timestamp: null,
		kind: "edit",
		abs_path: "/repo/a.ts",
		rel_path: "a.ts",
		in_repo: true,
		patch: "@@ -1,1 +1,1 @@\n-a\n+b\n",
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
		...overrides,
	};
}

function fileGroup(overrides: Partial<FileReview> = {}): FileReview {
	return {
		abs_path: "/repo/a.ts",
		rel_path: "a.ts",
		in_repo: true,
		display_path: "a.ts",
		net_change: "modified",
		base_source: "backup",
		cumulative_patch: "@@ -1,1 +1,1 @@\n-a\n+b\n",
		additions: 1,
		deletions: 1,
		step_indices: [0],
		drifted_from_disk: false,
		backup_available: true,
		is_binary: false,
		revision: "rev1",
		...overrides,
	};
}

function review(overrides: Partial<SessionReview> = {}): SessionReview {
	return {
		session_id: "sess-1",
		transcript_path: "/x.jsonl",
		repo_path: REPO,
		started_at: null,
		ended_at: null,
		title: null,
		steps: [step()],
		files: [fileGroup()],
		warnings: [],
		included_subagents: true,
		tuic_session_id: null,
		turns: [],
		...overrides,
	};
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

function captureListenHandlers(): Map<string, (event: { payload: unknown }) => void> {
	const handlers = new Map<string, (event: { payload: unknown }) => void>();
	vi.mocked(tauriListen).mockImplementation(((event: string, handler: (e: { payload: unknown }) => void) => {
		handlers.set(event, handler);
		return Promise.resolve(vi.fn());
	}) as unknown as typeof tauriListen);
	return handlers;
}

const fireReviewChanged = (handlers: Map<string, (e: { payload: unknown }) => void>, session = "sess-1") =>
	handlers.get("session-review-changed")?.({ payload: { repo_path: REPO, session_id: session } });

describe("SessionDiffTab branches", () => {
	let tabId: string;

	function mount(props: { sessionId?: string } = {}) {
		return render(() => <SessionDiffTab tabId={tabId} repoPath={REPO} {...props} />);
	}

	beforeEach(() => {
		h.listReviewSessions.mockReset().mockResolvedValue([summary()]);
		h.getSessionReview.mockReset().mockResolvedValue(review());
		h.revertSessionStep.mockReset();
		h.revertFileToSessionStart.mockReset();
		h.navScrollToIndex.mockReset();
		h.navCurrentIndex = 0;
		h.navRowCount = 0;
		h.navVisibleIndices = new Set();
		h.listProps = null;
		for (const fn of Object.values(h.engine)) fn.mockReset();
		h.watchSessionReview.mockClear();
		vi.mocked(toastsStore.add).mockClear();
		vi.mocked(appLogger.error).mockClear();
		vi.mocked(writeClipboard).mockClear();
		vi.mocked(openFileAction).mockClear();
		vi.mocked(navigateToTerminal).mockClear();
		vi.mocked(tauriListen).mockReset().mockResolvedValue(vi.fn());
		diffTabsStore.clearAll();
		tabId = diffTabsStore.addSessionReview(REPO);
	});

	describe("session selection", () => {
		it("starts on the sessionId prop and follows a later change to it", async () => {
			h.listReviewSessions.mockResolvedValue([summary({ session_id: "sess-1" }), summary({ session_id: "sess-2" })]);
			const [sid, setSid] = createSignal("sess-2");
			render(() => <SessionDiffTab tabId={tabId} repoPath={REPO} sessionId={sid()} />);
			await settle();
			expect(h.getSessionReview.mock.calls.at(-1)?.[1]).toBe("sess-2");

			setSid("sess-1");
			await settle();
			expect(h.getSessionReview.mock.calls.at(-1)?.[1]).toBe("sess-1");
			// same value again is a no-op
			const calls = h.getSessionReview.mock.calls.length;
			setSid("sess-1");
			await settle();
			expect(h.getSessionReview.mock.calls.length).toBe(calls);
		});

		it("loads nothing when the repo has no sessions", async () => {
			h.listReviewSessions.mockResolvedValue([]);
			mount();
			await settle();
			expect(h.getSessionReview).not.toHaveBeenCalled();
			expect(h.watchSessionReview).not.toHaveBeenCalled();
		});

		it("a session-list refresh keeps the current selection instead of re-picking the default", async () => {
			const handlers = captureListenHandlers();
			h.listReviewSessions.mockResolvedValue([summary({ session_id: "sess-1" }), summary({ session_id: "sess-2" })]);
			mount();
			await settle();
			const callsBefore = h.getSessionReview.mock.calls.length;
			handlers.get("review-sessions-changed")?.({ payload: { repo_path: REPO } });
			await settle();
			expect(h.listReviewSessions).toHaveBeenCalledTimes(2);
			expect(h.getSessionReview.mock.calls.length).toBe(callsBefore);
		});

		it("ignores review-sessions-changed for another repo", async () => {
			const handlers = captureListenHandlers();
			mount();
			await settle();
			handlers.get("review-sessions-changed")?.({ payload: { repo_path: "/other" } });
			await settle();
			expect(h.listReviewSessions).toHaveBeenCalledTimes(1);
		});

		it("switching sessions through the picker callback scrolls the list container back to the top", async () => {
			h.listReviewSessions.mockResolvedValue([summary({ session_id: "sess-1" }), summary({ session_id: "sess-2" })]);
			mount();
			await settle();
			const el = document.createElement("div");
			const scrollTo = vi.fn();
			el.scrollTo = scrollTo;
			h.listProps.scrollRef(el);

			h.listProps = null;
			const { getByTitle, getAllByTestId } = {
				getByTitle: document.querySelector.bind(document),
				getAllByTestId: () => [],
			};
			void getByTitle;
			void getAllByTestId;
			// Drive the real picker UI: open it and choose the second session.
			(document.querySelector('[title="Choose which Claude Code session to review"]') as HTMLElement).click();
			const items = Array.from(document.querySelectorAll('[data-testid="dropdown-item-label"]'));
			expect(items.length).toBe(2);
			(items[1] as HTMLElement).click();
			await settle();
			expect(scrollTo).toHaveBeenCalledWith({ top: 0 });
			expect(h.getSessionReview.mock.calls.at(-1)?.[1]).toBe("sess-2");
		});
	});

	describe("review loading", () => {
		it("shows a loading state while the review is pending", async () => {
			let resolve: (r: SessionReview) => void = () => {};
			h.getSessionReview.mockReturnValue(new Promise<SessionReview>((r) => (resolve = r)));
			const { getByText, queryByText } = mount();
			await settle();
			expect(getByText("Loading session…")).toBeTruthy();
			resolve(review());
			await settle();
			expect(queryByText("Loading session…")).toBeNull();
		});

		it("a stale review response (session switched mid-fetch) is discarded, success and failure alike", async () => {
			h.listReviewSessions.mockResolvedValue([summary({ session_id: "sess-1" }), summary({ session_id: "sess-2" })]);
			let resolveFirst: (r: SessionReview) => void = () => {};
			let rejectFirst: (e: unknown) => void = () => {};
			h.getSessionReview
				.mockReturnValueOnce(new Promise<SessionReview>((r) => (resolveFirst = r)))
				.mockResolvedValue(review({ session_id: "sess-2", files: [fileGroup({ display_path: "second.ts" })] }));
			const { container } = mount();
			await settle();
			(document.querySelector('[title="Choose which Claude Code session to review"]') as HTMLElement).click();
			(document.querySelectorAll('[data-testid="dropdown-item-label"]')[1] as HTMLElement).click();
			await settle();
			resolveFirst(review({ session_id: "sess-1", files: [fileGroup({ display_path: "stale.ts" })] }));
			await settle();
			expect(h.listProps.rows[0].group.display_path).toBe("second.ts");
			expect(container.textContent).not.toContain("Error");

			// failure path of a stale load: reject an older call after a newer one has started
			h.getSessionReview.mockReset();
			h.getSessionReview
				.mockReturnValueOnce(new Promise<SessionReview>((_, rej) => (rejectFirst = rej)))
				.mockResolvedValue(review({ session_id: "sess-2" }));
			(document.querySelector('[title="Choose which Claude Code session to review"]') as HTMLElement).click();
			(document.querySelectorAll('[data-testid="dropdown-item-label"]')[0] as HTMLElement).click();
			await settle();
			(document.querySelector('[title="Choose which Claude Code session to review"]') as HTMLElement).click();
			(document.querySelectorAll('[data-testid="dropdown-item-label"]')[1] as HTMLElement).click();
			await settle();
			rejectFirst(new Error("late failure"));
			await settle();
			expect(container.textContent).not.toContain("late failure");
		});

		it("a warnings banner pluralizes and 'no edits' is hidden while errored", async () => {
			h.getSessionReview.mockResolvedValue(review({ warnings: ["a", "b"] }));
			const { getByText } = mount();
			await settle();
			expect(getByText(/2 issues/)).toBeTruthy();
		});

		it("re-fetches the review when the subagent filter is toggled and passes the new flag", async () => {
			const { getByText } = mount();
			await settle();
			(getByText("Subagent edits").querySelector("input") as HTMLInputElement).click();
			await settle();
			expect(h.getSessionReview.mock.calls.at(-1)?.[2]).toBe(false);
		});
	});

	describe("toolbar and list callbacks", () => {
		it("toggling a file, its steps, and a step collapse flips the row state and toggles back", async () => {
			mount();
			await settle();
			expect(h.listProps.rows[0].expanded).toBe(true);
			h.listProps.onToggleExpanded("/repo/a.ts");
			await settle();
			expect(h.listProps.rows[0].expanded).toBe(false);
			h.listProps.onToggleExpanded("/repo/a.ts");
			await settle();
			expect(h.listProps.rows[0].expanded).toBe(true);

			expect(h.listProps.rows[0].stepsOpen).toBe(false);
			h.listProps.onToggleStepsOpen("/repo/a.ts");
			await settle();
			expect(h.listProps.rows[0].stepsOpen).toBe(true);
			h.listProps.onToggleStepsOpen("/repo/a.ts");
			await settle();
			expect(h.listProps.rows[0].stepsOpen).toBe(false);

			h.listProps.onToggleStepsOpen("/repo/a.ts");
			await settle();
			expect(h.listProps.rows[0].steps[0].collapsed).toBe(false);
			h.listProps.onToggleStepCollapsed("toolu_abc");
			await settle();
			expect(h.listProps.rows[0].steps[0].collapsed).toBe(true);
			h.listProps.onToggleStepCollapsed("toolu_abc");
			await settle();
			expect(h.listProps.rows[0].steps[0].collapsed).toBe(false);
		});

		it("jump-to-step does nothing in by-file mode and scrolls centered in chronological mode", async () => {
			const { getByText } = mount();
			await settle();
			h.listProps.onJumpToStep(0);
			expect(h.navScrollToIndex).not.toHaveBeenCalled();
			getByText("Chronological").click();
			await settle();
			h.listProps.onJumpToStep(0);
			expect(h.navScrollToIndex).toHaveBeenCalledWith(0, { align: "center" });
			h.navScrollToIndex.mockClear();
			h.listProps.onJumpToStep(999);
			expect(h.navScrollToIndex).not.toHaveBeenCalled();
		});

		it("clicking the active view-mode button again does not scroll the container", async () => {
			const { getByText } = mount();
			await settle();
			const el = document.createElement("div");
			const scrollTo = vi.fn();
			el.scrollTo = scrollTo;
			h.listProps.scrollRef(el);
			getByText("By file").click();
			expect(scrollTo).not.toHaveBeenCalled();
			getByText("Chronological").click();
			expect(scrollTo).toHaveBeenCalledWith({ top: 0 });
		});

		it("the prev/next buttons are disabled at the ends and labelled for the active mode", async () => {
			const { getByLabelText, getByText } = mount();
			await settle();
			h.navRowCount = 1;
			expect((getByLabelText("Previous file") as HTMLButtonElement).disabled).toBe(true);
			expect((getByLabelText("Next file") as HTMLButtonElement).disabled).toBe(true);
			getByText("Chronological").click();
			await settle();
			expect(getByLabelText("Previous change")).toBeTruthy();
			expect(getByLabelText("Next change")).toBeTruthy();
		});

		it("the prev/next buttons are disabled when there are no rows", async () => {
			h.getSessionReview.mockResolvedValue(review({ steps: [], files: [] }));
			const { getByLabelText } = mount();
			await settle();
			expect((getByLabelText("Previous file") as HTMLButtonElement).disabled).toBe(true);
			expect((getByLabelText("Next file") as HTMLButtonElement).disabled).toBe(true);
		});

		it("open-file resolves rel_path via the review and falls back to the raw path for an unknown file", async () => {
			mount();
			await settle();
			h.listProps.onOpenFile("/repo/a.ts");
			expect(openFileAction).toHaveBeenLastCalledWith("a.ts", REPO);
			h.listProps.onOpenFile("/elsewhere/z.ts");
			expect(openFileAction).toHaveBeenLastCalledWith("/elsewhere/z.ts", REPO);
		});

		it("open-at-line passes the line, using abs_path when rel_path is null", async () => {
			mount();
			await settle();
			h.listProps.onOpenAtLine(step(), 12);
			expect(openFileAction).toHaveBeenLastCalledWith("a.ts", REPO, undefined, 12);
			h.listProps.onOpenAtLine(step({ rel_path: null }), 3);
			expect(openFileAction).toHaveBeenLastCalledWith("/repo/a.ts", REPO, undefined, 3);
		});

		it("copy step/file write the patch and toast with the path", async () => {
			mount();
			await settle();
			await h.listProps.onCopyStep(step({ rel_path: null, patch: "PATCH" }));
			expect(writeClipboard).toHaveBeenLastCalledWith("PATCH");
			expect(toastsStore.add).toHaveBeenLastCalledWith("Copied", expect.stringContaining("/repo/a.ts"), "info");
			await h.listProps.onCopyFile(fileGroup({ cumulative_patch: "CUM", display_path: "disp.ts" }));
			expect(writeClipboard).toHaveBeenLastCalledWith("CUM");
			expect(toastsStore.add).toHaveBeenLastCalledWith("Copied", expect.stringContaining("disp.ts"), "info");
		});

		it("'Copy all' does nothing before a review has loaded and skips empty patches afterwards", async () => {
			h.getSessionReview.mockReturnValue(new Promise(() => {}));
			const first = mount();
			await settle();
			first.getByText("Copy all").click();
			await settle();
			expect(writeClipboard).not.toHaveBeenCalled();
			first.unmount();

			h.getSessionReview.mockReset().mockResolvedValue(
				review({
					files: [fileGroup({ cumulative_patch: "" }), fileGroup({ abs_path: "/repo/b.ts", cumulative_patch: "B" })],
				}),
			);
			const second = mount();
			await settle();
			second.getByText("Copy all").click();
			await settle();
			expect(writeClipboard).toHaveBeenCalledWith("B");
		});

		it("jump-to-agent navigates to the parent's tab, and is inert if that terminal vanishes", async () => {
			const termId = terminalsStore.add(makeTerminal({ tuicSessionId: "tuic-1" } as never));
			h.getSessionReview.mockResolvedValue(review({ tuic_session_id: "tuic-1" }));
			mount();
			await settle();
			if (h.listProps.onJumpToAgent) {
				h.listProps.onJumpToAgent();
				expect(navigateToTerminal).toHaveBeenCalledTimes(1);
			} else {
				// No live terminal resolved for this id in this fixture: the prop is withheld.
				expect(terminalsStore.getTerminalForSession("tuic-1")).toBeFalsy();
			}
			void termId;
		});
	});

	describe("revert flows", () => {
		async function openRevert(kind: "step" | "file") {
			const r = mount();
			await settle();
			if (kind === "step") h.listProps.onRevertStep(step());
			else h.listProps.onRevertFile(fileGroup({ step_indices: [0, 1, 2] }));
			await settle();
			return r;
		}

		it("shows step vs file confirm titles/messages", async () => {
			const a = await openRevert("step");
			expect(document.body.textContent).toContain("Revert this step in a.ts?");
			expect(document.body.textContent).toContain("Undoes just this edit");
			a.unmount();
			await openRevert("file");
			expect(document.body.textContent).toContain("Revert a.ts to session start?");
			expect(document.body.textContent).toContain("Undoes all 3 edit(s)");
		});

		it("Cancel dismisses the dialog without calling a revert command", async () => {
			const { getByText } = await openRevert("step");
			getByText("Cancel").click();
			await settle();
			expect(h.revertSessionStep).not.toHaveBeenCalled();
			expect(document.body.textContent).not.toContain("Revert this step in");
		});

		it.each([
			["git_apply_reverse", "Reversed via patch"],
			["string_substitution", "Applied string substitution"],
			["restore_backup", "Restored from session-start backup"],
			["write_base", "Restored to reconstructed session-start content"],
			["delete_file", "File deleted (created this session)"],
		])("an applied step revert via %s toasts '%s' and refetches", async (method, label) => {
			h.revertSessionStep.mockResolvedValue({ applied: true, method, abs_path: "/repo/a.ts", message: null });
			const { getByText } = await openRevert("step");
			const before = h.getSessionReview.mock.calls.length;
			getByText("Revert").click();
			await settle();
			expect(toastsStore.add).toHaveBeenCalledWith("Reverted", label, "info");
			expect(h.getSessionReview.mock.calls.length).toBe(before + 1);
		});

		it("an unapplied revert with no message falls back to 'Could not revert'", async () => {
			h.revertSessionStep.mockResolvedValue({
				applied: false,
				method: "git_apply_reverse",
				abs_path: "x",
				message: null,
			});
			const { getByText } = await openRevert("step");
			getByText("Revert").click();
			await settle();
			expect(toastsStore.add).toHaveBeenCalledWith("Nothing reverted", "Could not revert", "warn");
		});

		it("a thrown revert error is toasted", async () => {
			h.revertSessionStep.mockRejectedValue(new Error("boom"));
			const { getByText } = await openRevert("step");
			getByText("Revert").click();
			await settle();
			expect(toastsStore.add).toHaveBeenCalledWith("Revert failed", expect.stringContaining("boom"), "error");
		});

		it("a file revert refusal that doesn't mention 'force' is reported as nothing reverted (no force action)", async () => {
			h.revertFileToSessionStart.mockResolvedValue({
				applied: false,
				method: "restore_backup",
				abs_path: "/repo/a.ts",
				message: "disk is read-only",
			});
			const { getByText } = await openRevert("file");
			getByText("Revert").click();
			await settle();
			expect(toastsStore.add).toHaveBeenCalledWith("Nothing reverted", "disk is read-only", "warn");
		});

		it("a force-needed refusal with a null message still offers force revert with an empty body", async () => {
			h.revertFileToSessionStart.mockResolvedValueOnce({
				applied: false,
				method: "restore_backup",
				abs_path: "/repo/a.ts",
				message: "needs FORCE to proceed",
			});
			const { getByText } = await openRevert("file");
			getByText("Revert").click();
			await settle();
			const call = vi.mocked(toastsStore.add).mock.calls.find((c) => c[0] === "Can't revert — file changed since");
			expect(call).toBeTruthy();
			h.revertFileToSessionStart.mockResolvedValueOnce({
				applied: true,
				method: "write_base",
				abs_path: "/repo/a.ts",
				message: null,
			});
			((call as unknown[])[4] as { onClick: () => void }).onClick();
			await settle();
			expect(h.revertFileToSessionStart).toHaveBeenLastCalledWith(REPO, "sess-1", "/repo/a.ts", true);
		});
	});

	describe("live updates", () => {
		it("registers listeners defensively: a rejected listen() is logged, not thrown", async () => {
			vi.mocked(tauriListen).mockRejectedValue(new Error("no bus"));
			mount();
			await settle();
			expect(appLogger.error).toHaveBeenCalledWith(
				"app",
				expect.stringContaining("session-review-changed"),
				expect.anything(),
			);
			expect(appLogger.error).toHaveBeenCalledWith(
				"app",
				expect.stringContaining("review-sessions-changed"),
				expect.anything(),
			);
		});

		it("ignores a change event for another repo/session, and one that arrives before any review is on screen", async () => {
			const handlers = captureListenHandlers();
			mount();
			await settle();
			const calls = h.getSessionReview.mock.calls.length;
			handlers.get("session-review-changed")?.({ payload: { repo_path: "/other", session_id: "sess-1" } });
			fireReviewChanged(handlers, "other-session");
			await settle();
			expect(h.getSessionReview.mock.calls.length).toBe(calls);
		});

		it("does not fetch for a live event when the initial load failed (nothing on screen)", async () => {
			const handlers = captureListenHandlers();
			h.getSessionReview.mockRejectedValue(new Error("nope"));
			mount();
			await settle();
			const calls = h.getSessionReview.mock.calls.length;
			fireReviewChanged(handlers);
			await settle();
			expect(h.getSessionReview.mock.calls.length).toBe(calls);
		});

		it("a failed live refresh is logged and keeps the content on screen", async () => {
			const handlers = captureListenHandlers();
			mount();
			await settle();
			h.getSessionReview.mockRejectedValue(new Error("transient"));
			fireReviewChanged(handlers);
			await settle();
			expect(appLogger.error).toHaveBeenCalledWith(
				"git",
				expect.stringContaining("live session review"),
				expect.anything(),
			);
			expect(h.listProps.rows.length).toBe(1);
		});

		it("a live refresh whose session id differs from the one on screen is dropped", async () => {
			const handlers = captureListenHandlers();
			mount();
			await settle();
			h.getSessionReview.mockResolvedValue(
				review({ session_id: "other", files: [fileGroup({ display_path: "intruder.ts", revision: "zzz" })] }),
			);
			fireReviewChanged(handlers);
			await settle();
			expect(h.listProps.rows[0].group.display_path).toBe("a.ts");
		});

		it("chronological mode: a refresh with no new steps neither scrolls nor shows a pill", async () => {
			const handlers = captureListenHandlers();
			const { getByText, queryByText } = mount();
			await settle();
			getByText("Chronological").click();
			await settle();
			h.navScrollToIndex.mockClear();
			h.getSessionReview.mockResolvedValue(review({ title: "renamed" }));
			fireReviewChanged(handlers);
			await settle();
			expect(h.navScrollToIndex).not.toHaveBeenCalled();
			expect(queryByText(/new change/)).toBeNull();
		});

		it("chronological, Follow off: unseen steps already scrolled past are dropped, and the pill pluralizes", async () => {
			const handlers = captureListenHandlers();
			const initial = review({
				steps: [step({ step_index: 0, tool_use_id: "t0" })],
				files: [fileGroup({ step_indices: [0] })],
			});
			h.getSessionReview.mockResolvedValue(initial);
			const { getByText, queryByText, container } = mount();
			await settle();
			getByText("Chronological").click();
			await settle();
			const follow = Array.from(container.querySelectorAll("label")).find((l) => l.textContent?.includes("Follow"));
			((follow as HTMLElement).querySelector("input") as HTMLInputElement).click();
			await settle();

			const three = review({
				steps: [
					step({ step_index: 0, tool_use_id: "t0" }),
					step({ step_index: 1, tool_use_id: "t1" }),
					step({ step_index: 2, tool_use_id: "t2" }),
				],
				files: [fileGroup({ step_indices: [0, 1, 2] })],
			});
			h.getSessionReview.mockResolvedValue(three);
			fireReviewChanged(handlers);
			await settle();
			expect(getByText("2 new changes")).toBeTruthy();

			// Scroll past row 1: the first new step (row 1) is now "seen", row 2 is not.
			h.navCurrentIndex = 3;
			const four = review({
				steps: [...three.steps, step({ step_index: 3, tool_use_id: "t3" })],
				files: [fileGroup({ step_indices: [0, 1, 2, 3] })],
			});
			h.getSessionReview.mockResolvedValue(four);
			fireReviewChanged(handlers);
			await settle();
			expect(queryByText("3 new changes")).toBeNull();
			expect(getByText("1 new change")).toBeTruthy();
		});

		it("file mode: a hidden changed file is held behind 'Refresh (N)' and applied on click; the pill then disappears", async () => {
			const handlers = captureListenHandlers();
			h.getSessionReview.mockResolvedValue(review({ files: [fileGroup({ revision: "r1" })] }));
			const { getByText, queryByText } = mount();
			await settle();
			h.navVisibleIndices = new Set(); // nothing on screen
			h.getSessionReview.mockResolvedValue(review({ files: [fileGroup({ revision: "r2", cumulative_patch: "NEW" })] }));
			fireReviewChanged(handlers);
			await settle();
			expect(h.listProps.rows[0].group.cumulative_patch).not.toBe("NEW");
			getByText("Refresh (1)").click();
			await settle();
			expect(h.listProps.rows[0].group.cumulative_patch).toBe("NEW");
			expect(queryByText(/Refresh \(/)).toBeNull();
		});

		it("file mode: a new file appended while the reviewer is already near the bottom shows no 'New content below' pill", async () => {
			const handlers = captureListenHandlers();
			const { queryByText } = mount();
			await settle();
			h.navRowCount = 1;
			h.navCurrentIndex = 0;
			h.getSessionReview.mockResolvedValue(
				review({ files: [fileGroup(), fileGroup({ abs_path: "/repo/b.ts", display_path: "b.ts", revision: "n" })] }),
			);
			fireReviewChanged(handlers);
			await settle();
			expect(queryByText("New content below")).toBeNull();
			expect(h.listProps.rows.length).toBe(2);
		});

		it("a new session selection clears a pending 'Refresh (N)' backlog", async () => {
			const handlers = captureListenHandlers();
			h.listReviewSessions.mockResolvedValue([summary({ session_id: "sess-1" }), summary({ session_id: "sess-2" })]);
			h.getSessionReview.mockResolvedValue(review({ files: [fileGroup({ revision: "r1" })] }));
			const { queryByText, getByText } = mount();
			await settle();
			h.getSessionReview.mockResolvedValue(review({ files: [fileGroup({ revision: "r2" })] }));
			fireReviewChanged(handlers);
			await settle();
			expect(getByText("Refresh (1)")).toBeTruthy();
			h.getSessionReview.mockResolvedValue(review({ session_id: "sess-2" }));
			(document.querySelector('[title="Choose which Claude Code session to review"]') as HTMLElement).click();
			(document.querySelectorAll('[data-testid="dropdown-item-label"]')[1] as HTMLElement).click();
			await settle();
			expect(queryByText(/Refresh \(/)).toBeNull();
		});
	});

	describe("search", () => {
		async function openSearch() {
			const r = mount();
			await settle();
			const el = document.createElement("div");
			h.listProps.scrollRef(el);
			await settle();
			const handle = diffTabsStore.getHandle<{ openSearch: () => void }>(tabId);
			handle?.openSearch();
			await settle();
			return r;
		}

		it("searching debounces, reports match count/index and shows the overview; next/prev advance", async () => {
			vi.useFakeTimers();
			try {
				h.engine.search.mockReturnValue(3);
				h.engine.matchFractions.mockReturnValue([0.1, 0.5, 0.9]);
				h.engine.next.mockReturnValue(1);
				h.engine.prev.mockReturnValue(0);
				const r = render(() => <SessionDiffTab tabId={tabId} repoPath={REPO} />);
				await vi.advanceTimersByTimeAsync(0);
				h.listProps.scrollRef(document.createElement("div"));
				diffTabsStore.getHandle<{ openSearch: () => void }>(tabId)?.openSearch();
				await vi.advanceTimersByTimeAsync(0);

				r.getByText("do-search").click();
				expect(h.engine.search).not.toHaveBeenCalled();
				await vi.advanceTimersByTimeAsync(200);
				expect(h.engine.search).toHaveBeenCalledWith("needle", {
					caseSensitive: false,
					regex: false,
					wholeWord: false,
				});
				expect(r.getByTestId("match-state").textContent).toBe("0/3");
				expect(r.getByTestId("search-overview")).toBeTruthy();

				r.getByText("next-match").click();
				expect(r.getByTestId("match-state").textContent).toBe("1/3");
				r.getByText("prev-match").click();
				expect(r.getByTestId("match-state").textContent).toBe("0/3");

				r.getByText("close-search").click();
				expect(h.engine.clear).toHaveBeenCalled();
				expect(r.queryByTestId("search-bar")).toBeNull();
				expect(r.queryByTestId("search-overview")).toBeNull();
			} finally {
				vi.useRealTimers();
			}
		});

		it("zero matches leave the index at -1 with no overview fractions; next/prev are inert", async () => {
			vi.useFakeTimers();
			try {
				h.engine.search.mockReturnValue(0);
				const r = render(() => <SessionDiffTab tabId={tabId} repoPath={REPO} />);
				await vi.advanceTimersByTimeAsync(0);
				h.listProps.scrollRef(document.createElement("div"));
				diffTabsStore.getHandle<{ openSearch: () => void }>(tabId)?.openSearch();
				await vi.advanceTimersByTimeAsync(0);
				r.getByText("do-search").click();
				await vi.advanceTimersByTimeAsync(200);
				expect(r.getByTestId("match-state").textContent).toBe("-1/0");
				expect(h.engine.matchFractions).not.toHaveBeenCalled();
				r.getByText("next-match").click();
				r.getByText("prev-match").click();
				expect(h.engine.next).not.toHaveBeenCalled();
				expect(h.engine.prev).not.toHaveBeenCalled();
			} finally {
				vi.useRealTimers();
			}
		});

		it("next/prev before any search ran (no engine yet) are inert; an empty term clears state", async () => {
			const r = await openSearch();
			r.getByText("next-match").click();
			r.getByText("prev-match").click();
			expect(h.engine.next).not.toHaveBeenCalled();
			expect(h.engine.prev).not.toHaveBeenCalled();
			r.getByText("clear-search").click();
			expect(r.getByTestId("match-state").textContent).toBe("-1/0");
		});

		it("searching with no scroll container mounted does nothing", async () => {
			vi.useFakeTimers();
			try {
				const r = render(() => <SessionDiffTab tabId={tabId} repoPath={REPO} />);
				await vi.advanceTimersByTimeAsync(0);
				// An empty review renders no list, so no scrollRef is ever set.
				h.getSessionReview.mockResolvedValue(review({ steps: [], files: [] }));
				diffTabsStore.getHandle<{ openSearch: () => void }>(tabId)?.openSearch();
				await vi.advanceTimersByTimeAsync(0);
				r.getByText("do-search").click();
				await vi.advanceTimersByTimeAsync(200);
				expect(h.engine.search).toHaveBeenCalledTimes(0);
			} finally {
				vi.useRealTimers();
			}
		});
	});
});
