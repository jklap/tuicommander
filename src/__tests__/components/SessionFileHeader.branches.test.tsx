import { fireEvent, render } from "@solidjs/testing-library";
import { describe, expect, it, vi } from "vitest";
import { SessionFileHeader } from "../../components/SessionDiffTab/SessionFileHeader";
import type { FileReview } from "../../types/sessionDiff";

function fileGroup(overrides: Partial<FileReview> = {}): FileReview {
	return {
		abs_path: "/repo/a.ts",
		rel_path: "a.ts",
		in_repo: true,
		display_path: "a.ts",
		net_change: "modified",
		base_source: "backup",
		cumulative_patch: "",
		additions: 0,
		deletions: 0,
		step_indices: [0],
		drifted_from_disk: false,
		backup_available: true,
		is_binary: false,
		revision: "rev1",
		...overrides,
	};
}

function renderHeader(props: { expanded: boolean; stepsOpen: boolean; stepCount: number }, group = fileGroup()) {
	const onToggleExpanded = vi.fn();
	const r = render(() => (
		<SessionFileHeader
			group={group}
			{...props}
			onToggleExpanded={onToggleExpanded}
			onToggleStepsOpen={() => {}}
			onOpenFile={() => {}}
			onRevertFile={() => {}}
			onCopyFile={() => {}}
		/>
	));
	return { ...r, onToggleExpanded };
}

describe("SessionFileHeader branches", () => {
	it("labels the chevron 'Expand file' when collapsed", () => {
		const { getByLabelText } = renderHeader({ expanded: false, stepsOpen: false, stepCount: 1 });
		const btn = getByLabelText("Expand file");
		expect(btn.getAttribute("aria-expanded")).toBe("false");
	});

	it("pressing Enter on the chevron button toggles exactly once (no bubble to the row)", () => {
		const { getByLabelText, onToggleExpanded } = renderHeader({ expanded: true, stepsOpen: false, stepCount: 1 });
		fireEvent.keyDown(getByLabelText("Collapse file"), { key: "Enter" });
		expect(onToggleExpanded).toHaveBeenCalledTimes(1);
	});

	it("shows 'Hide N edits' when steps are open", () => {
		const { getByText } = renderHeader({ expanded: true, stepsOpen: true, stepCount: 3 });
		expect(getByText(/Hide 3 edits/)).toBeTruthy();
	});

	it("hides revert for an unknown base and the edits toggle for a single step; no stat spans for zero counts", () => {
		const { queryByLabelText, queryByText, container } = renderHeader(
			{ expanded: true, stepsOpen: false, stepCount: 1 },
			fileGroup({ base_source: "unknown" }),
		);
		expect(queryByLabelText("Revert this file to its session-start content")).toBeNull();
		expect(queryByText(/edits/)).toBeNull();
		expect(container.textContent).not.toMatch(/[+-]\d/);
	});
});
