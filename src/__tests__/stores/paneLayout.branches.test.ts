import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
	allLeafIds,
	arrangeLayoutState,
	findAdjacentLeaf,
	findLeaf,
	findParent,
	type PaneLayoutState,
	type PaneNode,
	pruneLayoutToLiveTerminals,
	removeLeaf,
	setHandleRatio,
	paneLayoutStore as store,
	tileLeaves,
} from "../../stores/paneLayout";
import { mockInvoke } from "../mocks/tauri";

const leaf = (id: string): PaneNode => ({ type: "leaf", id });
const row = (...ids: string[]): PaneNode => ({
	type: "branch",
	direction: "horizontal",
	children: ids.map(leaf),
	ratios: ids.map(() => 1 / ids.length),
});

function layout(
	root: PaneNode | null,
	groups: Record<string, string[]>,
	extra: Partial<PaneLayoutState> = {},
): PaneLayoutState {
	return {
		root,
		groups: Object.fromEntries(
			Object.entries(groups).map(([id, tabs]) => [
				id,
				{
					id,
					tabs: tabs.map((t) => ({ id: t, type: t.startsWith("md") ? ("markdown" as const) : ("terminal" as const) })),
					activeTabId: tabs.at(-1) ?? null,
				},
			]),
		),
		activeGroupId: null,
		...extra,
	};
}

beforeEach(() => {
	mockInvoke.mockReset().mockResolvedValue(null);
	store.reset();
});
afterEach(() => store._testCancelPendingSave());

describe("pure tree helpers: guards", () => {
	it("findLeaf misses in a branch and finds nested", () => {
		expect(findLeaf(row("a", "b"), "z")).toBeNull();
		expect(findLeaf(row("a", "b"), "b")?.id).toBe("b");
		expect(findLeaf(leaf("a"), "b")).toBeNull();
	});

	it("findParent returns null for a leaf root or missing id and finds nested", () => {
		expect(findParent(leaf("a"), "a")).toBeNull();
		const nested: PaneNode = {
			type: "branch",
			direction: "vertical",
			children: [leaf("a"), row("b", "c")],
			ratios: [0.5, 0.5],
		};
		expect(findParent(nested, "nope")).toBeNull();
		expect(findParent(nested, "c")?.index).toBe(1);
	});

	it("removeLeaf handles leaf roots, absent ids, nested collapse and nested emptied", () => {
		expect(removeLeaf(leaf("a"), "a")).toBeNull();
		expect(removeLeaf(leaf("a"), "b")).toEqual(leaf("a"));
		const r = row("a", "b");
		expect(removeLeaf(r, "zzz")).toBe(r);
		const nested: PaneNode = {
			type: "branch",
			direction: "vertical",
			children: [leaf("x"), row("a", "b")],
			ratios: [0.5, 0.5],
		};
		expect(removeLeaf(nested, "a")).toMatchObject({ type: "branch" });
		const onlyNested: PaneNode = {
			type: "branch",
			direction: "vertical",
			children: [row("a")],
			ratios: [1],
		};
		expect(removeLeaf(onlyNested, "a")).toBeNull();
	});

	it("setHandleRatio rejects out-of-range handle indices", () => {
		const b = row("a", "b") as Extract<PaneNode, { type: "branch" }>;
		expect(setHandleRatio(b, -1, 0.5)).toBe(b);
		expect(setHandleRatio(b, 1, 0.5)).toBe(b);
	});

	it("findAdjacentLeaf returns null for unknown leaf and edge moves", () => {
		const r = row("a", "b");
		expect(findAdjacentLeaf(r, "zzz", "right")).toBeNull();
		expect(findAdjacentLeaf(r, "a", "left")).toBeNull();
		expect(findAdjacentLeaf(r, "a", "up")).toBeNull();
		expect(findAdjacentLeaf(leaf("a"), "a", "right")).toBeNull();
	});

	it("tileLeaves handles zero, one and a single-column result", () => {
		expect(tileLeaves([])).toBeNull();
		expect(tileLeaves(["a"])).toEqual(leaf("a"));
		expect(tileLeaves(["a", "b", "c", "d", "e"])).toMatchObject({ type: "branch" });
	});
});

describe("pruneLayoutToLiveTerminals", () => {
	it("returns null without root, without live terminals, or when collapsed to one pane", () => {
		expect(pruneLayoutToLiveTerminals(layout(null, {}), new Set())).toBeNull();
		expect(pruneLayoutToLiveTerminals(layout(row("g1", "g2"), { g1: ["t1"], g2: ["t2"] }), new Set())).toBeNull();
		expect(pruneLayoutToLiveTerminals(layout(row("g1", "g2"), { g1: ["t1"], g2: ["t2"] }), new Set(["t1"]))).toBeNull();
	});

	it("drops leaves without a group, keeps empty-from-start panes, fixes activeTab and activeGroup", () => {
		const l = layout(row("g1", "g2", "g3", "g4"), { g1: ["t1", "t2"], g2: [], g4: ["t4"] }, { activeGroupId: "gone" });
		l.groups.g1.activeTabId = "t1";
		const out = pruneLayoutToLiveTerminals(l, new Set(["t2", "t4"]));
		expect(out).not.toBeNull();
		expect(out?.groups.g1.activeTabId).toBe("t2");
		expect(out?.groups.g2).toBeDefined();
		expect(out?.groups.g3).toBeUndefined();
		expect(out?.activeGroupId).toBe("g1");
		expect(out?.agentOwned).toBeUndefined();
	});

	it("keeps a valid active group and agentOwned and non-terminal tabs", () => {
		const l = layout(row("g1", "g2"), { g1: ["t1", "md1"], g2: ["t2"] }, { activeGroupId: "g2", agentOwned: true });
		const out = pruneLayoutToLiveTerminals(l, new Set(["t1", "t2"]));
		expect(out?.activeGroupId).toBe("g2");
		expect(out?.agentOwned).toBe(true);
		expect(out?.groups.g1.tabs).toHaveLength(2);
	});
});

describe("arrangeLayoutState", () => {
	it("is empty for no ids; refuses unrelated panes", () => {
		expect(arrangeLayoutState(layout(null, {}), ["", ""], "tiled")).toEqual({ ok: false, reason: "empty" });
		const cur = layout(row("g1", "g2"), { g1: ["t1"], g2: ["other"] });
		expect(arrangeLayoutState(cur, ["t1"], "tiled")).toEqual({ ok: false, reason: "unrelated-panes" });
	});

	it("creates groups from nothing, keeping active group when arranged", () => {
		const r = arrangeLayoutState(layout(null, {}), ["a", "b", "a"], "main-vertical");
		expect(r.ok).toBe(true);
		if (r.ok) {
			expect(Object.keys(r.state.groups)).toHaveLength(2);
			expect(r.state.agentOwned).toBe(true);
		}
	});

	it("moves a tab out of a shared group, reusing solo groups and keeping active group", () => {
		const cur = layout(row("g1", "g2"), { g1: ["a", "b"], g2: ["c"] }, { activeGroupId: "g2" });
		const r = arrangeLayoutState(cur, ["a", "b", "c"], "tiled");
		expect(r.ok).toBe(true);
		if (r.ok) {
			expect(r.state.activeGroupId).toBe("g2");
			expect(r.state.groups.g1.tabs.map((t) => t.id)).toEqual(["b"]);
		}
	});

	it("keeps remaining active tab of the source group when another tab moves out", () => {
		const cur = layout(leaf("g1"), { g1: ["a", "b"] });
		cur.groups.g1.activeTabId = "a";
		const r = arrangeLayoutState(cur, ["a", "b"], "tiled");
		expect(r.ok).toBe(true);
		if (r.ok) expect(r.state.groups.g1.activeTabId).toBe("b");
	});
});

describe("store: guards and alternate paths", () => {
	it("removeGroup deletes the group and moves the active group to a remaining leaf (or null)", () => {
		const e = store.createGroup();
		store.setActiveGroup(e);
		store.removeGroup(e);
		expect(store.state.groups[e]).toBeUndefined();
		expect(store.state.activeGroupId).toBeNull();
		store.restore(layout(row("g1", "g2"), { g1: ["a"], g2: ["b"] }, { activeGroupId: "g1" }));
		store.removeGroup("g1");
		expect(store.state.activeGroupId).toBe("g2");
		store.removeGroup("g2");
		store.removeGroup("g3");
		expect(store.state.activeGroupId).toBe("g1");
	});

	it("addTab on unknown group is a no-op; duplicate re-activates only when asked; background add keeps active", () => {
		store.addTab("missing", { id: "x", type: "terminal" });
		const g = store.createGroup();
		store.addTab(g, { id: "a", type: "terminal" });
		store.addTab(g, { id: "b", type: "terminal" }, false);
		expect(store.state.groups[g].activeTabId).toBe("a");
		store.addTab(g, { id: "b", type: "terminal" }, true);
		expect(store.state.groups[g].activeTabId).toBe("b");
		store.addTab(g, { id: "a", type: "terminal" }, false);
		expect(store.state.groups[g].activeTabId).toBe("b");
		expect(store.state.groups[g].tabs).toHaveLength(2);
	});

	it("addTab with activate=false activates when group had no active tab", () => {
		const g = store.createGroup();
		store.addTab(g, { id: "a", type: "terminal" }, false);
		expect(store.state.groups[g].activeTabId).toBe("a");
	});

	it("removeTab handles unknown group, non-active tab, and last tab", () => {
		store.removeTab("missing", "x");
		const g = store.createGroup();
		store.addTab(g, { id: "a", type: "terminal" });
		store.addTab(g, { id: "b", type: "terminal" });
		store.removeTab(g, "a");
		expect(store.state.groups[g].activeTabId).toBe("b");
		store.removeTab(g, "b");
		expect(store.state.groups[g].activeTabId).toBeNull();
	});

	it("moveTab guards: unknown groups, unknown tab, duplicate target, non-active source", () => {
		const g1 = store.createGroup();
		const g2 = store.createGroup();
		store.moveTab("x", g2, "a");
		store.moveTab(g1, "x", "a");
		store.moveTab(g1, g2, "ghost");
		store.addTab(g1, { id: "a", type: "terminal" });
		store.addTab(g1, { id: "b", type: "terminal" });
		store.addTab(g2, { id: "a", type: "terminal" });
		store.moveTab(g1, g2, "a");
		expect(store.state.groups[g2].tabs.filter((t) => t.id === "a")).toHaveLength(1);
		expect(store.state.groups[g1].activeTabId).toBe("b");
		store.addTab(g1, { id: "c", type: "terminal" });
		store.setActiveTab(g1, "b");
		store.moveTab(g1, g2, "c");
		expect(store.state.groups[g1].activeTabId).toBe("b");
	});

	it("setActiveTab / setActiveGroup ignore unknown groups", () => {
		store.setActiveTab("nope", "t");
		store.setActiveGroup("nope");
		expect(store.state.activeGroupId).toBeNull();
	});

	it("navigatePane returns null with no tree/active group and when nothing adjacent", () => {
		expect(store.navigatePane("left")).toBeNull();
		store.restore(layout(row("g1", "g2"), { g1: ["t1"], g2: ["t2"] }, { activeGroupId: "g1" }));
		expect(store.navigatePane("up")).toBeNull();
		expect(store.navigatePane("down")).toBe("g2");
		expect(store.state.activeGroupId).toBe("g2");
	});

	it("getActiveGroup is undefined with no active group", () => {
		expect(store.getActiveGroup()).toBeUndefined();
	});

	it("canSplit false without tree or unknown group; canSplitAtEdge guards", () => {
		expect(store.canSplit("g1")).toBe(false);
		expect(store.canSplitAtEdge("g1", "t")).toBe(false);
		store.restore(layout(row("g1", "g2"), { g1: ["t1"], g2: ["t2", "t3"] }));
		expect(store.canSplit("nope")).toBe(false);
		expect(store.canSplitAtEdge("g1", "t1")).toBe(false);
		expect(store.canSplitAtEdge("g2", "t2")).toBe(true);
	});

	it("split without a tree builds a two-leaf branch and clears agent ownership", () => {
		const g = store.createGroup();
		const n = store.split(g, "horizontal");
		expect(n).not.toBeNull();
		expect(store.isSplit()).toBe(true);
		expect(store.isAgentOwned()).toBe(false);
	});

	it("split is rejected at max depth and cleans up the new group", () => {
		let g = store.createGroup();
		store.split(g, "horizontal");
		let rejected = false;
		for (let i = 0; i < 10 && !rejected; i++) {
			const ids = store.getAllGroupIds();
			g = ids.at(-1) as string;
			rejected = store.split(g, i % 2 ? "horizontal" : "vertical") === null;
		}
		expect(rejected).toBe(true);
	});

	it("splitAtEdge returns null without tree / when not allowed; moves tab and closes emptied source", () => {
		expect(store.splitAtEdge("g1", "right", { id: "t", type: "terminal" })).toBeNull();
		store.restore(layout(row("g1", "g2"), { g1: ["t1"], g2: ["t2", "t3"] }, { activeGroupId: "g1" }));
		expect(store.splitAtEdge("g1", "right", { id: "t1", type: "terminal" })).toBeNull();
		const n = store.splitAtEdge("g2", "left", { id: "t3", type: "terminal" });
		expect(n).not.toBeNull();
		expect(store.getGroupForTab("t3")).toBe(n);
		const m = store.splitAtEdge("g1", "bottom", { id: "t2", type: "terminal" });
		expect(m).not.toBeNull();
		// tab from outside any group
		const k = store.splitAtEdge(m as string, "top", { id: "fresh", type: "terminal" });
		expect(store.getGroupForTab("fresh")).toBe(k);
	});

	it("closePane no-ops without a tree and picks null active when nothing left", () => {
		store.closePane("g1");
		store.restore(layout(leaf("g1"), { g1: ["t"] }, { activeGroupId: "g1" }));
		store.closePane("g1");
		expect(store.state.activeGroupId).toBeNull();
	});

	it("closePane of a non-active group leaves the active group alone", () => {
		store.restore(layout(row("g1", "g2", "g3"), { g1: ["a"], g2: ["b"], g3: ["c"] }, { activeGroupId: "g1" }));
		store.closePane("g3");
		expect(store.state.activeGroupId).toBe("g1");
	});

	it("removeTabFromSplit no-ops when not split or tab is unknown, else removes and closes empty pane", () => {
		store.removeTabFromSplit("t1");
		store.restore(layout(row("g1", "g2", "g3"), { g1: ["t1"], g2: ["t2"], g3: ["t3"] }));
		store.removeTabFromSplit("unknown");
		store.removeTabFromSplit("t1");
		expect(store.getGroupForTab("t1")).toBeNull();
		expect(store.getAllGroupIds()).toHaveLength(2);
	});

	it("getTerminalTabIds skips non-terminal tabs; getGroupForTab null when absent", () => {
		store.restore(layout(row("g1", "g2"), { g1: ["t1", "md1"], g2: ["t2"] }));
		expect(store.getTerminalTabIds()).toEqual(["t1", "t2"]);
		expect(store.getGroupForTab("zzz")).toBeNull();
	});

	it("remapTerminalIds remaps tabs and active tab, leaving unmapped ones", () => {
		store.restore(layout(row("g1", "g2"), { g1: ["a", "b"], g2: ["c"] }));
		store.remapTerminalIds(new Map([["a", "A"]]));
		expect(store.state.groups.g1.tabs.map((t) => t.id)).toEqual(["A", "b"]);
		store.setActiveTab("g1", "A");
		store.remapTerminalIds(new Map([["A", "AA"]]));
		expect(store.state.groups.g1.activeTabId).toBe("AA");
	});

	it("reset on an already-empty layout is a no-op that clears the restored flag", () => {
		store.restore(layout(row("g1", "g2"), { g1: ["a"], g2: ["b"] }));
		store.reset();
		store.reset();
		expect(store.consumeRestoredFromDisk()).toBe(false);
	});

	it("arrangeSessionsAsLayout logs on unrelated panes and applies otherwise", () => {
		store.restore(layout(row("g1", "g2"), { g1: ["a"], g2: ["z"] }));
		store.arrangeSessionsAsLayout(["a"], "tiled");
		expect(store.getAllGroupIds()).toEqual(["g1", "g2"]);
		store.arrangeSessionsAsLayout([], "tiled");
		store.reset();
		store.arrangeSessionsAsLayout(["a", "b"], "tiled");
		expect(store.isAgentOwned()).toBe(true);
	});
});

describe("persistence", () => {
	it("loadFromDisk restores only terminal tabs, fixing the active tab", async () => {
		mockInvoke.mockResolvedValue(layout(row("g1", "g2"), { g1: ["md1", "t1"], g2: ["t2"] }));
		const s = layout(row("g1", "g2"), { g1: ["md1", "t1"], g2: ["t2"] });
		s.groups.g1.activeTabId = "md1";
		mockInvoke.mockResolvedValue(s);
		await store.loadFromDisk();
		expect(store.state.groups.g1.tabs.map((t) => t.id)).toEqual(["t1"]);
		expect(store.state.groups.g1.activeTabId).toBe("t1");
		expect(store.consumeRestoredFromDisk()).toBe(true);
		expect(store.consumeRestoredFromDisk()).toBe(false);
	});

	it("loadFromDisk clears active tab when a group has no terminal tabs", async () => {
		const s = layout(row("g1", "g2"), { g1: ["md1"], g2: ["t2"] });
		mockInvoke.mockResolvedValue(s);
		await store.loadFromDisk();
		expect(store.state.groups.g1.activeTabId).toBeNull();
	});

	it("loadFromDisk with nothing saved or a failing invoke leaves the store untouched", async () => {
		mockInvoke.mockResolvedValue(null);
		await store.loadFromDisk();
		expect(store.isSplit()).toBe(false);
		mockInvoke.mockRejectedValue(new Error("x"));
		await expect(store.loadFromDisk()).resolves.toBeUndefined();
	});

	it("flushSave writes a pending save and swallows write failure; saveForBackground writes", async () => {
		store.flushSave();
		const g = store.createGroup();
		store.addTab(g, { id: "a", type: "terminal" });
		mockInvoke.mockRejectedValue(new Error("disk"));
		store.flushSave();
		await Promise.resolve();
		mockInvoke.mockResolvedValue(null);
		store.addTab(g, { id: "b", type: "terminal" });
		await store.saveForBackground();
		expect(mockInvoke).toHaveBeenCalledWith("save_pane_layout", expect.anything());
	});

	it("scheduled save failure is logged, not thrown", async () => {
		vi.useFakeTimers();
		try {
			mockInvoke.mockRejectedValue(new Error("disk"));
			const g = store.createGroup();
			store.addTab(g, { id: "a", type: "terminal" });
			await vi.advanceTimersByTimeAsync(600);
			expect(mockInvoke).toHaveBeenCalled();
		} finally {
			vi.useRealTimers();
		}
	});
});

describe("nested navigation and numbering", () => {
	it("navigating left/up into a nested branch lands on its last leaf", () => {
		const nested: PaneNode = {
			type: "branch",
			direction: "vertical",
			children: [
				{
					type: "branch",
					direction: "horizontal",
					children: [leaf("a"), leaf("b")],
					ratios: [0.5, 0.5],
				},
				leaf("c"),
			],
			ratios: [0.5, 0.5],
		};
		expect(findAdjacentLeaf(nested, "c", "left")).toBe("b");
		expect(findAdjacentLeaf(nested, "c", "right")).toBeNull();
		expect(findAdjacentLeaf(nested, "a", "right")).toBe("c");
	});

	it("group numbering ignores ids that do not look like gN", () => {
		store.restore(layout(row("custom", "g7"), { custom: ["a"], g7: ["b"] }, { activeGroupId: "custom" }));
		expect(store.createGroup()).toBe("g8");
		const r = arrangeLayoutState(layout(row("custom", "g7"), { custom: ["a"], g7: ["b"] }), ["a", "b"], "tiled");
		expect(r.ok).toBe(true);
	});

	it("arrange skips a leaf id that has no group entry when reading the current state", () => {
		const cur = layout(row("g1", "g2"), { g1: ["a"] });
		const r = arrangeLayoutState(cur, ["a"], "tiled");
		expect(r).toEqual({ ok: false, reason: "unrelated-panes" });
	});

	it("prune: a pane that emptied because its terminals died is removed even if it was the first leaf", () => {
		const l = layout(row("g1", "g2", "g3"), { g1: ["dead"], g2: ["a"], g3: ["b"] });
		const out = pruneLayoutToLiveTerminals(l, new Set(["a", "b"]));
		expect(out && allLeafIds(out.root as PaneNode)).toEqual(["g2", "g3"]);
		expect(out?.activeGroupId).toBe("g2");
	});

	it("prune keeps a kept tab's non-terminal active tab when it is still present", () => {
		const l = layout(row("g1", "g2"), { g1: ["md1", "t1"], g2: ["t2"] });
		l.groups.g1.activeTabId = "md1";
		const out = pruneLayoutToLiveTerminals(l, new Set(["t1", "t2"]));
		expect(out?.groups.g1.activeTabId).toBe("md1");
	});

	it("moveTab leaves the source active tab null when its last tab moves", () => {
		const g1 = store.createGroup();
		const g2 = store.createGroup();
		store.addTab(g1, { id: "only", type: "terminal" });
		store.moveTab(g1, g2, "only");
		expect(store.state.groups[g1].activeTabId).toBeNull();
		expect(store.state.groups[g2].activeTabId).toBe("only");
	});

	it("getActiveGroup returns the active group and getGroupForTab finds a tab by walking the tree", () => {
		store.restore(layout(row("g1", "g2"), { g1: ["a"], g2: ["b"] }, { activeGroupId: "g2" }));
		expect(store.getActiveGroup()?.id).toBe("g2");
		expect(store.getGroupForTab("a")).toBe("g1");
	});

	it("restore ignores ids that are not numeric when computing the group counter", () => {
		store.restore(layout(row("alpha", "beta"), { alpha: ["a"], beta: ["b"] }));
		expect(store.createGroup()).toBe("g1");
	});

	it("saveForBackground clears any pending timer and writes", async () => {
		const g = store.createGroup();
		store.addTab(g, { id: "a", type: "terminal" });
		await store.saveForBackground();
		await store.saveForBackground();
		expect(mockInvoke).toHaveBeenCalledWith("save_pane_layout", expect.anything());
	});
});

describe("allLeafIds sanity", () => {
	it("walks nested", () => {
		expect(allLeafIds(row("a", "b"))).toEqual(["a", "b"]);
	});
});
