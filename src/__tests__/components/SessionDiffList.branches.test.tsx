import { render } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installVirtualLayout, uninstallVirtualLayout } from "../helpers/virtualLayout";

vi.mock("../../components/ui/DiffViewer", () => ({
	DiffViewer: (props: { diff: string; emptyMessage?: string }) => (
		<div data-testid="diff-stub" data-empty={props.emptyMessage}>
			{props.diff}
		</div>
	),
}));

import type { SessionRow, StepRowData } from "../../components/SessionDiffTab/buildRows";
import { SessionDiffList, type SessionDiffListProps } from "../../components/SessionDiffTab/SessionDiffList";
import type { EditStep, FileReview } from "../../types/sessionDiff";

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
		step_indices: [],
		drifted_from_disk: false,
		backup_available: true,
		is_binary: false,
		revision: "rev1",
		...overrides,
	};
}

function editStep(overrides: Partial<EditStep> = {}): EditStep {
	return {
		step_index: 0,
		tool_use_id: "toolu_1",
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

function stepEntry(overrides: Partial<EditStep> = {}, entry: Partial<StepRowData> = {}): StepRowData {
	return {
		step: editStep(overrides),
		collapsed: false,
		prevSameFileStepIndex: null,
		nextSameFileStepIndex: null,
		...entry,
	};
}

function fileRow(
	overrides: Partial<FileReview> = {},
	row: Partial<{ expanded: boolean; stepsOpen: boolean; steps: StepRowData[] }> = {},
): SessionRow {
	return {
		kind: "file",
		group: fileGroup(overrides),
		steps: row.steps ?? [],
		expanded: row.expanded ?? true,
		stepsOpen: row.stepsOpen ?? false,
	};
}

const noop = () => {};
const baseProps: Omit<SessionDiffListProps, "rows"> = {
	mode: "unified",
	onOpenFile: noop,
	onOpenAtLine: noop,
	onRevertStep: noop,
	onRevertFile: noop,
	onCopyStep: noop,
	onCopyFile: noop,
	onToggleExpanded: noop,
	onToggleStepsOpen: noop,
	onToggleStepCollapsed: noop,
	onJumpToStep: noop,
};

describe("SessionDiffList branches", () => {
	beforeEach(() => installVirtualLayout());
	afterEach(() => uninstallVirtualLayout());

	it("step rows with no same-file neighbours render no jump buttons", () => {
		const rows: SessionRow[] = [{ kind: "step", ...stepEntry() }];
		const { queryByTitle } = render(() => <SessionDiffList rows={rows} {...baseProps} />);
		expect(queryByTitle("Jump to the earlier change to this file")).toBeNull();
		expect(queryByTitle("Jump to the later change to this file")).toBeNull();
	});

	it("a step with only a previous neighbour shows just the earlier-jump button", () => {
		const rows: SessionRow[] = [{ kind: "step", ...stepEntry({}, { prevSameFileStepIndex: 0 }) }];
		const { queryByTitle } = render(() => <SessionDiffList rows={rows} {...baseProps} />);
		expect(queryByTitle("Jump to the earlier change to this file")).not.toBeNull();
		expect(queryByTitle("Jump to the later change to this file")).toBeNull();
	});

	it("uses the 'unknown base' empty message for an unknown-base file and 'No net change' otherwise", () => {
		const rows = [
			fileRow({ abs_path: "/repo/u.ts", display_path: "u.ts", base_source: "unknown", cumulative_patch: "" }),
			fileRow({ abs_path: "/repo/n.ts", display_path: "n.ts", cumulative_patch: "" }),
		];
		const { getAllByTestId } = render(() => <SessionDiffList rows={rows} {...baseProps} />);
		const empties = getAllByTestId("diff-stub").map((e) => e.getAttribute("data-empty"));
		expect(empties).toEqual(["Can't compute a cumulative diff for this file", "No net change"]);
	});

	it("a collapsed file row renders no diff body", () => {
		const rows = [fileRow({}, { expanded: false })];
		const { queryByTestId } = render(() => <SessionDiffList rows={rows} {...baseProps} />);
		expect(queryByTestId("diff-stub")).toBeNull();
	});

	it("an expanded file with stepsOpen renders nested step cards whose collapse toggle reports the tool_use_id", () => {
		const onToggleStepCollapsed = vi.fn();
		const rows = [
			fileRow(
				{},
				{
					stepsOpen: true,
					steps: [stepEntry({ tool_use_id: "toolu_nested", step_index: 3 })],
				},
			),
		];
		const { container } = render(() => (
			<SessionDiffList rows={rows} {...baseProps} onToggleStepCollapsed={onToggleStepCollapsed} />
		));
		expect(container.textContent).toContain("edited");
		const headers = container.querySelectorAll('[role="button"][tabindex="0"]');
		// [0] is the file header, [1] the nested step header.
		(headers[1] as HTMLElement).click();
		expect(onToggleStepCollapsed).toHaveBeenCalledWith("toolu_nested");
	});

	it("flashKeys flashes only the matching file row; absent flashKeys flashes none", () => {
		const rows = [
			fileRow({ abs_path: "/repo/a.ts", display_path: "a.ts" }),
			fileRow({ abs_path: "/repo/b.ts", display_path: "b.ts" }),
		];
		const withKeys = render(() => <SessionDiffList rows={rows} {...baseProps} flashKeys={new Set(["/repo/a.ts"])} />);
		const classOf = (txt: string) =>
			((withKeys.getByText(txt).closest("[data-index]") as HTMLElement).firstElementChild as HTMLElement).className;
		const flashA = classOf("a.ts");
		expect(flashA).not.toBe(classOf("b.ts"));
		withKeys.unmount();

		const without = render(() => <SessionDiffList rows={rows} {...baseProps} />);
		const a = ((without.getByText("a.ts").closest("[data-index]") as HTMLElement).firstElementChild as HTMLElement)
			.className;
		expect(a).not.toBe(flashA);
	});

	it("passes the scroll container to scrollRef and the header slot renders above the rows", () => {
		const scrollRef = vi.fn();
		const rows = [fileRow()];
		const { getByTestId } = render(() => (
			<SessionDiffList rows={rows} {...baseProps} scrollRef={scrollRef} header={<div data-testid="hdr">H</div>} />
		));
		expect(scrollRef).toHaveBeenCalledTimes(1);
		expect(scrollRef.mock.calls[0][0]).toBe(getByTestId("hdr").parentElement);
	});
});
