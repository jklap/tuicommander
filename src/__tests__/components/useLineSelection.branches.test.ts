import { createRoot } from "solid-js";
import { describe, expect, it, vi } from "vitest";
import { createLineSelection } from "../../components/DiffTab/useLineSelection";

const SELECTED = "line-selected";

function buildTable(hunks: Array<Array<"add" | "del" | "context">>) {
	const container = document.createElement("div");
	const tbody = document.createElement("tbody");
	const rows: HTMLTableRowElement[][] = [];
	for (const hunk of hunks) {
		const header = document.createElement("tr");
		const marker = document.createElement("td");
		marker.className = "diff-line-hunk-content";
		header.appendChild(marker);
		tbody.appendChild(header);
		const hr: HTMLTableRowElement[] = [];
		for (const kind of hunk) {
			const row = document.createElement("tr");
			const cell = document.createElement("td");
			if (kind !== "del") cell.setAttribute("data-line-new-num", "1");
			if (kind !== "add") cell.setAttribute("data-line-old-num", "1");
			row.appendChild(cell);
			tbody.appendChild(row);
			hr.push(row);
		}
		rows.push(hr);
	}
	const table = document.createElement("table");
	table.appendChild(tbody);
	container.appendChild(table);
	document.body.appendChild(container);
	return { container, rows };
}

function ev(target: Element, button = 0): MouseEvent {
	return { target, button, preventDefault: vi.fn() } as unknown as MouseEvent;
}

function withSel<T>(
	opts: Partial<Parameters<typeof createLineSelection>[0]>,
	fn: (sel: ReturnType<typeof createLineSelection>) => T,
): T {
	return createRoot((dispose) => {
		const sel = createLineSelection({ hunks: () => [], selectedClass: SELECTED, ...opts });
		try {
			return fn(sel);
		} finally {
			dispose();
		}
	});
}

describe("createLineSelection branches", () => {
	it("mousedown on an element that is not inside a table row selects nothing", () => {
		const { container } = buildTable([["add"]]);
		const stray = document.createElement("div");
		document.body.appendChild(stray);
		withSel({ hunks: () => ["@@ -1 +1 @@\n+a"] }, (sel) => {
			sel.setContentRef(container);
			sel.handlers.onMouseDown(ev(stray));
			expect(sel.selectedHunkIdx()).toBeNull();
		});
		stray.remove();
		container.remove();
	});

	it("non-primary mouse buttons never start a selection", () => {
		const { container, rows } = buildTable([["add"]]);
		withSel({ hunks: () => ["@@ -1 +1 @@\n+a"] }, (sel) => {
			sel.setContentRef(container);
			const e = ev(rows[0][0].firstElementChild as Element, 2);
			sel.handlers.onMouseDown(e);
			expect(e.preventDefault).not.toHaveBeenCalled();
			expect(sel.selectedLines().size).toBe(0);
		});
		container.remove();
	});

	it("ignoreSelector suppresses the drag start", () => {
		const { container, rows } = buildTable([["add"]]);
		const cell = rows[0][0].firstElementChild as HTMLElement;
		cell.classList.add("revert-btn");
		withSel({ hunks: () => ["@@ -1 +1 @@\n+a"], ignoreSelector: ".revert-btn" }, (sel) => {
			sel.setContentRef(container);
			sel.handlers.onMouseDown(ev(cell));
			expect(sel.selectedHunkIdx()).toBeNull();
		});
		container.remove();
	});

	it("mousemove without a prior mousedown is ignored", () => {
		const { container, rows } = buildTable([["add", "add"]]);
		withSel({ hunks: () => ["@@ -1 +1 @@\n+a\n+b"] }, (sel) => {
			sel.setContentRef(container);
			sel.handlers.onMouseMove(ev(rows[0][1].firstElementChild as Element));
			expect(sel.selectedLines().size).toBe(0);
		});
		container.remove();
	});

	it("mouseup stops the drag so later moves do not extend the selection", () => {
		const { container, rows } = buildTable([["add", "add"]]);
		withSel({ hunks: () => ["@@ -1 +1 @@\n+a\n+b"] }, (sel) => {
			sel.setContentRef(container);
			sel.handlers.onMouseDown(ev(rows[0][0].firstElementChild as Element));
			sel.handlers.onMouseUp();
			sel.handlers.onMouseMove(ev(rows[0][1].firstElementChild as Element));
			expect(sel.selectedLines()).toEqual(new Set([0]));
		});
		container.remove();
	});

	it("mousedown without a content ref selects nothing", () => {
		const { container, rows } = buildTable([["add"]]);
		withSel({ hunks: () => ["@@ -1 +1 @@\n+a"] }, (sel) => {
			sel.handlers.onMouseDown(ev(rows[0][0].firstElementChild as Element));
			expect(sel.selectedHunkIdx()).toBeNull();
		});
		container.remove();
	});

	it("starting a new drag in another hunk resets the previous hunk's selection", () => {
		const { container, rows } = buildTable([["add"], ["del"]]);
		withSel({ hunks: () => ["@@ -1 +1 @@\n+a", "@@ -5 +5 @@\n-b"] }, (sel) => {
			sel.setContentRef(container);
			sel.handlers.onMouseDown(ev(rows[0][0].firstElementChild as Element));
			sel.handlers.onMouseUp();
			expect(sel.selectedHunkIdx()).toBe(0);
			sel.handlers.onMouseDown(ev(rows[1][0].firstElementChild as Element));
			expect(sel.selectedHunkIdx()).toBe(1);
			expect(sel.selectedLines()).toEqual(new Set([0]));
		});
		container.remove();
	});

	it("drag only keeps +/- body lines and skips context and out-of-range indices", () => {
		const { container, rows } = buildTable([["add", "context", "add"]]);
		// The hunk text has only 2 body lines, while the DOM has 3 rows.
		withSel({ hunks: () => ["@@ -1 +1 @@\n+a\n ctx"] }, (sel) => {
			sel.setContentRef(container);
			sel.handlers.onMouseDown(ev(rows[0][0].firstElementChild as Element));
			sel.handlers.onMouseMove(ev(rows[0][2].firstElementChild as Element));
			expect(sel.selectedLines()).toEqual(new Set([0]));
		});
		container.remove();
	});

	it("drag selects nothing when the hunk index has no matching hunk text", () => {
		const { container, rows } = buildTable([["add", "add"]]);
		withSel({ hunks: () => [] }, (sel) => {
			sel.setContentRef(container);
			sel.handlers.onMouseDown(ev(rows[0][0].firstElementChild as Element));
			sel.handlers.onMouseMove(ev(rows[0][1].firstElementChild as Element));
			expect(sel.selectedHunkIdx()).toBe(0);
			expect(sel.selectedLines().size).toBe(0);
		});
		container.remove();
	});

	it("drag selects nothing when the hunk text lacks an @@ header", () => {
		const { container, rows } = buildTable([["add", "add"]]);
		withSel({ hunks: () => ["+a\n+b"] }, (sel) => {
			sel.setContentRef(container);
			sel.handlers.onMouseDown(ev(rows[0][0].firstElementChild as Element));
			sel.handlers.onMouseMove(ev(rows[0][1].firstElementChild as Element));
			expect(sel.selectedLines().size).toBe(0);
		});
		container.remove();
	});

	it("rows before any hunk header have no hunk index and cannot be selected", () => {
		const container = document.createElement("div");
		container.innerHTML = '<table><tbody><tr><td data-line-new-num="1">x</td></tr></tbody></table>';
		document.body.appendChild(container);
		withSel({ hunks: () => ["@@ -1 +1 @@\n+x"] }, (sel) => {
			sel.setContentRef(container);
			sel.handlers.onMouseDown(ev(container.querySelector("td") as Element));
			expect(sel.selectedHunkIdx()).toBeNull();
		});
		container.remove();
	});

	it("invalidate() forces the row cache to be rebuilt from the new DOM", () => {
		const first = buildTable([["add"]]);
		withSel({ hunks: () => ["@@ -1 +1 @@\n+a"] }, (sel) => {
			sel.setContentRef(first.container);
			sel.handlers.onMouseDown(ev(first.rows[0][0].firstElementChild as Element));
			sel.handlers.onMouseUp();
			const second = buildTable([["context", "add"]]);
			sel.setContentRef(second.container);
			sel.invalidate();
			sel.clear();
			sel.handlers.onMouseDown(ev(second.rows[0][1].firstElementChild as Element));
			expect(sel.selectedLines()).toEqual(new Set([1]));
			second.container.remove();
		});
		first.container.remove();
	});

	it("clear() works without a content ref", () => {
		withSel({}, (sel) => {
			sel.clear();
			expect(sel.selectedHunkIdx()).toBeNull();
		});
	});
});
