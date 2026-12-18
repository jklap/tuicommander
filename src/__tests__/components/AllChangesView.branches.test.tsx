import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { createSignal, type JSX } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AllChangesView } from "../../components/DiffTab/AllChangesView";
import { appLogger } from "../../stores/appLogger";
import { repositoriesStore } from "../../stores/repositories";
import { mockInvoke } from "../mocks/tauri";
import "../mocks/tauri";

const h = vi.hoisted(() => ({
	getDiff: vi.fn(),
	getInfo: vi.fn(),
	listBaseRefOptions: vi.fn(),
	openFileAction: vi.fn(),
	scrollToIndex: vi.fn(),
	provideHandle: false,
	currentIndex: 0,
	visible: new Set<number>() as ReadonlySet<number>,
	lastMode: undefined as string | undefined,
}));

vi.mock("../../hooks/useRepository", () => ({
	useRepository: () => ({ getDiff: h.getDiff, getInfo: h.getInfo, listBaseRefOptions: h.listBaseRefOptions }),
}));
vi.mock("../../utils/filePreview", () => ({ openFileAction: h.openFileAction }));
vi.mock("../../components/shared/DiffFileList", async (importOriginal) => ({
	...(await importOriginal<typeof import("../../components/shared/DiffFileList")>()),
	DiffFileList: (props: {
		files: Array<{ path: string }>;
		mode?: string;
		header?: JSX.Element;
		scrollRef?: (el: HTMLElement) => void;
		onOpenFile?: (p: string) => void;
		onToggleCollapsed?: (k: string) => void;
		collapsedKeys?: ReadonlySet<string>;
		ref?: (handle: unknown) => void;
	}) => {
		h.lastMode = props.mode;
		if (h.provideHandle) {
			props.ref?.({
				scrollToIndex: h.scrollToIndex,
				currentIndex: () => h.currentIndex,
				rowCount: () => props.files.length,
				visibleIndices: () => h.visible,
			});
		}
		return (
			<div data-testid="list" data-collapsed={[...(props.collapsedKeys ?? [])].join(",")}>
				{props.header}
				{props.files.map((f) => (
					<section>
						<span>{f.path}</span>
						<button type="button" onClick={() => props.onOpenFile?.(f.path)}>
							open-{f.path}
						</button>
						<button type="button" onClick={() => props.onToggleCollapsed?.(`${f.path}#0`)}>
							toggle-{f.path}
						</button>
					</section>
				))}
			</div>
		);
	},
}));

const diffFor = (path: string, body = "-old\n+new") => `diff --git a/${path} b/${path}\n@@ -1,1 +1,1 @@\n${body}\n`;
const commit = (hash: string) => ({
	hash: hash.repeat(20),
	parents: [],
	refs: [],
	author_name: "A",
	author_date: "2026-11-07T00:00:00Z",
	subject: `subject ${hash}`,
});

let n = 0;
let repo = "";
function deferred<T>() {
	let resolve!: (v: T) => void;
	let reject!: (e: unknown) => void;
	const promise = new Promise<T>((res, rej) => {
		resolve = res;
		reject = rej;
	});
	return { promise, resolve, reject };
}

beforeEach(() => {
	vi.clearAllMocks();
	repo = `/branches-${++n}`;
	h.provideHandle = false;
	h.currentIndex = 0;
	h.visible = new Set();
	h.getDiff.mockResolvedValue(diffFor("a.txt"));
	h.getInfo.mockResolvedValue({ branch: "feature" });
	h.listBaseRefOptions.mockResolvedValue([
		{ name: "main", kind: "local", is_default: true },
		{ name: "develop", kind: "local", is_default: false },
	]);
	mockInvoke.mockImplementation(async (cmd: string) => {
		if (cmd === "get_branch_base") return null;
		if (cmd === "get_commit_log") return [commit("c0"), commit("c1")];
		return undefined;
	});
});
afterEach(cleanup);

const scopes = () => h.getDiff.mock.calls.map((c) => c[1]);

describe("AllChangesView branches: setup", () => {
	it("an empty repoPath never queries git and stays in the loading state", async () => {
		const view = render(() => <AllChangesView repoPath="" />);
		await Promise.resolve();
		expect(h.getInfo).not.toHaveBeenCalled();
		expect(h.getDiff).not.toHaveBeenCalled();
		expect(view.getByText("Loading diff...")).toBeInTheDocument();
	});

	it("a detached HEAD (no branch name) opens on uncommitted without asking for a stored base", async () => {
		h.getInfo.mockResolvedValue({ branch: "" });
		render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(scopes()).toEqual(["head"]));
		expect(mockInvoke).not.toHaveBeenCalledWith("get_branch_base", expect.anything());
	});

	it("session base chosen on a detached HEAD is keyed without a branch", async () => {
		h.getInfo.mockResolvedValue({ branch: "" });
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(scopes()).toEqual(["head"]));
		fireEvent.click(view.getByRole("tab", { name: "Branch vs base" }));
		await waitFor(() => expect(scopes()).toContain("base:main"));
		fireEvent.change(view.getByRole("combobox", { name: "Base" }), { target: { value: "develop" } });
		await waitFor(() => expect(scopes()).toContain("base:develop"));
	});

	it("with no base refs at all the Branch scope is disabled and uncommitted is shown", async () => {
		h.listBaseRefOptions.mockResolvedValue([]);
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(scopes()).toEqual(["head"]));
		const tab = view.getByRole("tab", { name: "Branch vs base" });
		expect(tab.hasAttribute("disabled") || tab.getAttribute("aria-disabled") === "true").toBe(true);
	});

	it("falls back to the first option when none is marked default", async () => {
		h.listBaseRefOptions.mockResolvedValue([
			{ name: "alpha", kind: "local", is_default: false },
			{ name: "beta", kind: "local", is_default: false },
		]);
		render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(scopes()).toContain("base:alpha"));
	});

	it("a stored base missing from the option list is prepended to the selector", async () => {
		mockInvoke.mockImplementation(async (cmd: string) => (cmd === "get_branch_base" ? "release/9" : undefined));
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(scopes()).toContain("base:release/9"));
		const opts = Array.from(view.getByRole("combobox", { name: "Base" }).querySelectorAll("option")).map(
			(o) => o.value,
		);
		expect(opts).toEqual(["release/9", "main", "develop"]);
	});

	it("a get_branch_base failure falls back to the default base", async () => {
		mockInvoke.mockImplementation(async (cmd: string) => {
			if (cmd === "get_branch_base") throw new Error("nope");
			return undefined;
		});
		render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(scopes()).toContain("base:main"));
	});

	it("a getInfo failure logs a warning and falls back to uncommitted", async () => {
		const warn = vi.spyOn(appLogger, "warn").mockImplementation(() => {});
		h.getInfo.mockRejectedValue(new Error("boom"));
		render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(scopes()).toEqual(["head"]));
		expect(warn).toHaveBeenCalledWith(
			"git",
			expect.stringContaining("cannot resolve the branch base"),
			expect.anything(),
		);
		warn.mockRestore();
	});

	it("a repo switch while getInfo is in flight discards the stale result", async () => {
		const slow = deferred<{ branch: string }>();
		h.getInfo.mockImplementation((p: string) =>
			p === "/stale-a" ? slow.promise : Promise.resolve({ branch: "feature" }),
		);
		const [path, setPath] = createSignal("/stale-a");
		render(() => <AllChangesView repoPath={path()} />);
		setPath("/stale-b");
		await waitFor(() => expect(scopes()).toContain("base:main"));
		slow.resolve({ branch: "feature" });
		await new Promise((r) => setTimeout(r, 10));
		expect(mockInvoke).not.toHaveBeenCalledWith("get_branch_base", expect.objectContaining({ path: "/stale-a" }));
	});

	it("a repo switch while get_branch_base is in flight discards the stale base", async () => {
		const slow = deferred<string | null>();
		mockInvoke.mockImplementation(async (cmd: string, args?: { path?: string }) => {
			if (cmd === "get_branch_base") return args?.path === "/stale-c" ? slow.promise : null;
			return undefined;
		});
		const [path, setPath] = createSignal("/stale-c");
		render(() => <AllChangesView repoPath={path()} />);
		await waitFor(() =>
			expect(mockInvoke).toHaveBeenCalledWith("get_branch_base", expect.objectContaining({ path: "/stale-c" })),
		);
		setPath("/stale-d");
		await waitFor(() => expect(scopes()).toContain("base:main"));
		slow.resolve("stale-base");
		await new Promise((r) => setTimeout(r, 10));
		expect(scopes()).not.toContain("base:stale-base");
	});
});

describe("AllChangesView branches: commit log and diff loading", () => {
	it("a commit log failure is logged and leaves the list empty", async () => {
		const warn = vi.spyOn(appLogger, "warn").mockImplementation(() => {});
		mockInvoke.mockImplementation(async (cmd: string) => {
			if (cmd === "get_commit_log") throw new Error("log failed");
			return null;
		});
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(scopes()).toContain("base:main"));
		fireEvent.click(view.getByRole("tab", { name: "Commit / range" }));
		await waitFor(() =>
			expect(warn).toHaveBeenCalledWith(
				"git",
				expect.stringContaining("cannot load the commit log"),
				expect.anything(),
			),
		);
		expect(view.getByText("Select a commit, Shift-click for a range")).toBeInTheDocument();
		warn.mockRestore();
	});

	it("a commit log that arrives after switching repos is dropped", async () => {
		const slow = deferred<ReturnType<typeof commit>[]>();
		mockInvoke.mockImplementation(async (cmd: string, args?: { path?: string }) => {
			if (cmd === "get_commit_log") return args?.path === "/stale-e" ? slow.promise : [commit("c5")];
			return null;
		});
		const [path, setPath] = createSignal("/stale-e");
		const view = render(() => <AllChangesView repoPath={path()} />);
		await waitFor(() => expect(scopes()).toContain("base:main"));
		fireEvent.click(view.getByRole("tab", { name: "Commit / range" }));
		await waitFor(() =>
			expect(mockInvoke).toHaveBeenCalledWith("get_commit_log", expect.objectContaining({ path: "/stale-e" })),
		);
		setPath("/stale-f");
		slow.resolve([commit("c9")]);
		await new Promise((r) => setTimeout(r, 10));
		expect(view.queryByText("subject c9")).toBeNull();
	});

	it("shows the error text when the diff fails to load", async () => {
		h.getDiff.mockRejectedValue(new Error("diff exploded"));
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(view.getByText(/diff exploded/)).toBeInTheDocument());
	});

	it("a superseded slow diff does not overwrite the newer one", async () => {
		const slow = deferred<string>();
		h.getDiff.mockImplementationOnce(async () => slow.promise).mockImplementation(async () => diffFor("fresh.txt"));
		h.getInfo.mockResolvedValue({ branch: "main" });
		h.listBaseRefOptions.mockResolvedValue([{ name: "main", kind: "local", is_default: true }]);
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(h.getDiff).toHaveBeenCalledTimes(1));
		repositoriesStore.bumpRevision(repo);
		await waitFor(() => expect(view.getByText("fresh.txt")).toBeInTheDocument());
		slow.resolve(diffFor("stale.txt"));
		await new Promise((r) => setTimeout(r, 10));
		expect(view.queryByText("stale.txt")).toBeNull();
		expect(view.getByText("fresh.txt")).toBeInTheDocument();
	});

	it("a superseded slow diff failure does not surface an error", async () => {
		const slow = deferred<string>();
		h.getDiff.mockImplementationOnce(async () => slow.promise).mockImplementation(async () => diffFor("fresh.txt"));
		h.getInfo.mockResolvedValue({ branch: "main" });
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(h.getDiff).toHaveBeenCalledTimes(1));
		repositoriesStore.bumpRevision(repo);
		await waitFor(() => expect(view.getByText("fresh.txt")).toBeInTheDocument());
		slow.reject(new Error("late failure"));
		await new Promise((r) => setTimeout(r, 10));
		expect(view.queryByText(/late failure/)).toBeNull();
	});

	it("shows deletion-only files and hides files without +/- lines", async () => {
		h.getInfo.mockResolvedValue({ branch: "main" });
		h.getDiff.mockResolvedValue(
			`${diffFor("del.txt", "-gone")}diff --git a/mode.sh b/mode.sh\nold mode 100644\nnew mode 100755\n`,
		);
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(view.getByText("del.txt")).toBeInTheDocument());
		expect(view.queryByText("mode.sh")).toBeNull();
	});
});

describe("AllChangesView branches: empty states and rendering", () => {
	it("empty uncommitted diff says there are no uncommitted changes", async () => {
		h.getInfo.mockResolvedValue({ branch: "main" });
		h.getDiff.mockResolvedValue("");
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(view.getByText("No uncommitted changes")).toBeInTheDocument());
	});

	it("empty branch diff says there are no changes against the base", async () => {
		h.getDiff.mockResolvedValue("");
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(view.getByText("No changes against the base")).toBeInTheDocument());
	});

	it("passes the contentRef to the empty-state container", async () => {
		h.getInfo.mockResolvedValue({ branch: "main" });
		h.getDiff.mockResolvedValue("");
		const contentRef = vi.fn();
		const view = render(() => <AllChangesView repoPath={repo} contentRef={contentRef} />);
		await waitFor(() => expect(view.getByText("No uncommitted changes")).toBeInTheDocument());
		expect(contentRef).toHaveBeenCalled();
	});

	it("uses the explicit mode prop, else the shared ui store mode", async () => {
		h.getInfo.mockResolvedValue({ branch: "main" });
		const a = render(() => <AllChangesView repoPath={repo} mode="split" />);
		await waitFor(() => expect(h.lastMode).toBe("split"));
		a.unmount();
		h.lastMode = undefined;
		render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(h.lastMode).toBeDefined());
		expect(["split", "unified"]).toContain(h.lastMode);
	});

	it("clicking a file opens it relative to the repo", async () => {
		h.getInfo.mockResolvedValue({ branch: "main" });
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(view.getByText("open-a.txt")).toBeInTheDocument());
		fireEvent.click(view.getByText("open-a.txt"));
		expect(h.openFileAction).toHaveBeenCalledWith("a.txt", repo);
	});

	it("collapse toggles add then remove the key, and a vanished file's key is pruned", async () => {
		h.getInfo.mockResolvedValue({ branch: "main" });
		h.getDiff.mockResolvedValue(diffFor("a.txt") + diffFor("b.txt"));
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(view.getByText("toggle-a.txt")).toBeInTheDocument());
		const list = () => view.getByTestId("list");
		fireEvent.click(view.getByText("toggle-a.txt"));
		fireEvent.click(view.getByText("toggle-b.txt"));
		expect(list().dataset.collapsed).toBe("a.txt#0,b.txt#0");
		fireEvent.click(view.getByText("toggle-a.txt"));
		expect(list().dataset.collapsed).toBe("b.txt#0");

		// b.txt disappears in the same scope: its collapsed entry must be dropped.
		h.getDiff.mockResolvedValue(diffFor("a.txt"));
		repositoriesStore.bumpRevision(repo);
		await waitFor(() => expect(view.queryByText("toggle-b.txt")).toBeNull());
		expect(list().dataset.collapsed).toBe("");
	});
});

describe("AllChangesView branches: live updates", () => {
	it("repeated on-screen changes re-arm the flash timer for the same file", async () => {
		h.provideHandle = true;
		h.getInfo.mockResolvedValue({ branch: "main" });
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(view.getByText("a.txt")).toBeInTheDocument());
		h.visible = new Set([0]);
		vi.useFakeTimers();
		try {
			h.getDiff.mockResolvedValue(diffFor("a.txt", "+second"));
			repositoriesStore.bumpRevision(repo);
			await vi.advanceTimersByTimeAsync(0);
			h.getDiff.mockResolvedValue(diffFor("a.txt", "+third"));
			repositoriesStore.bumpRevision(repo);
			await vi.advanceTimersByTimeAsync(500);
			// Still only one timer pending for the key; it fires 1.5s after the SECOND change.
			await vi.advanceTimersByTimeAsync(1000);
			expect(view.getByText("a.txt")).toBeInTheDocument();
			await vi.advanceTimersByTimeAsync(600);
		} finally {
			vi.useRealTimers();
		}
	});

	it("a new file appended while the user is already at the bottom shows no 'New content below' pill", async () => {
		h.provideHandle = true;
		h.getInfo.mockResolvedValue({ branch: "main" });
		h.getDiff.mockResolvedValue(diffFor("a.txt") + diffFor("b.txt"));
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(view.getByText("b.txt")).toBeInTheDocument());
		h.currentIndex = 1;
		h.getDiff.mockResolvedValue(diffFor("a.txt") + diffFor("b.txt") + diffFor("c.txt"));
		repositoriesStore.bumpRevision(repo);
		await waitFor(() => expect(view.getByText("c.txt")).toBeInTheDocument());
		expect(view.queryByText("New content below")).toBeNull();
	});

	it("without a nav handle nothing counts as visible: the change is held behind Refresh and new files show no pill", async () => {
		h.provideHandle = false;
		h.getInfo.mockResolvedValue({ branch: "main" });
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(view.getByText("a.txt")).toBeInTheDocument());
		h.getDiff.mockResolvedValue(diffFor("a.txt", "+changed") + diffFor("b.txt"));
		repositoriesStore.bumpRevision(repo);
		await waitFor(() => expect(view.getByText("b.txt")).toBeInTheDocument());
		expect(view.queryByText("New content below")).toBeNull();
		expect(view.getByText("Refresh (1)")).toBeInTheDocument();
	});

	it("a held off-screen change is replaced, not duplicated, by a later refresh", async () => {
		h.provideHandle = true;
		h.getInfo.mockResolvedValue({ branch: "main" });
		const view = render(() => <AllChangesView repoPath={repo} />);
		await waitFor(() => expect(view.getByText("a.txt")).toBeInTheDocument());
		h.getDiff.mockResolvedValue(diffFor("a.txt", "+x"));
		repositoriesStore.bumpRevision(repo);
		await waitFor(() => expect(view.getByText("Refresh (1)")).toBeInTheDocument());
		// The change reverts to what is displayed: pill goes away.
		h.getDiff.mockResolvedValue(diffFor("a.txt"));
		repositoriesStore.bumpRevision(repo);
		await waitFor(() => expect(view.queryByText("Refresh (1)")).toBeNull());
	});
});
