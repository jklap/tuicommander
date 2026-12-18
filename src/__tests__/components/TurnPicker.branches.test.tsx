import { render } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { TurnPicker } from "../../components/SessionDiffTab/TurnPicker";
import type { EditStep, TurnSummary } from "../../types/sessionDiff";

function turn(overrides: Partial<TurnSummary> = {}): TurnSummary {
	return {
		turn_index: 0,
		started_at: null,
		prompt_preview: "Fix the bug",
		step_indices: [0],
		additions: 1,
		deletions: 1,
		files: ["a.ts"],
		...overrides,
	};
}

function step(overrides: Partial<EditStep> = {}): EditStep {
	return {
		step_index: 0,
		tool_use_id: "toolu_1",
		timestamp: null,
		kind: "edit",
		abs_path: "/repo/a.ts",
		rel_path: "a.ts",
		in_repo: true,
		patch: "@@ -1,1 +1,1 @@\n-old\n+new\n",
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

describe("TurnPicker branches", () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});
	afterEach(() => {
		vi.useRealTimers();
	});

	it("shows an elapsed time when the turn has a started_at", () => {
		const started = new Date(Date.now() - 5 * 60_000).toISOString();
		const { getByText, getByTestId } = render(() => (
			<TurnPicker turns={[turn({ started_at: started })]} steps={[]} onSelect={() => {}} />
		));
		getByText("Turns (1)").click();
		const time = getByTestId("turn-picker-panel").querySelector("button span") as HTMLElement;
		expect(time.textContent).not.toBe("");
	});

	it("uses the placeholder tooltip when the turn has no step_indices at all", () => {
		const { getByText, getByTestId } = render(() => (
			<TurnPicker turns={[turn({ step_indices: [], prompt_preview: null })]} steps={[step()]} onSelect={() => {}} />
		));
		getByText("Turns (1)").click();
		expect((getByTestId("turn-picker-panel").querySelector("button") as HTMLButtonElement).title).toBe(
			"(no prompt text)",
		);
	});

	it("tooltip is just the snippet when the prompt preview is missing but the step resolves", () => {
		const { getByText, getByTestId } = render(() => (
			<TurnPicker turns={[turn({ prompt_preview: null })]} steps={[step()]} onSelect={() => {}} />
		));
		getByText("Turns (1)").click();
		const title = (getByTestId("turn-picker-panel").querySelector("button") as HTMLButtonElement).title;
		expect(title).toBe("-old\n+new");
	});

	it("closes on Escape", () => {
		const { getByText, queryByTestId } = render(() => <TurnPicker turns={[turn()]} steps={[]} onSelect={() => {}} />);
		getByText("Turns (1)").click();
		expect(queryByTestId("turn-picker-panel")).not.toBeNull();
		document.dispatchEvent(new KeyboardEvent("keydown", { key: "a" }));
		expect(queryByTestId("turn-picker-panel")).not.toBeNull();
		document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
		expect(queryByTestId("turn-picker-panel")).toBeNull();
	});

	it("closes on an outside click (after the rAF attach) but not on an inside click", async () => {
		const { getByText, getByTestId, queryByTestId } = render(() => (
			<TurnPicker turns={[turn()]} steps={[]} onSelect={() => {}} />
		));
		getByText("Turns (1)").click();
		await vi.advanceTimersByTimeAsync(50);
		getByTestId("turn-picker-panel").dispatchEvent(new MouseEvent("click", { bubbles: true }));
		expect(queryByTestId("turn-picker-panel")).not.toBeNull();
		document.body.dispatchEvent(new MouseEvent("click", { bubbles: true }));
		expect(queryByTestId("turn-picker-panel")).toBeNull();
	});

	it("an outside click before the rAF fires is ignored, and unmounting while open cleans up", () => {
		const { getByText, queryByTestId, unmount } = render(() => (
			<TurnPicker turns={[turn()]} steps={[]} onSelect={() => {}} />
		));
		getByText("Turns (1)").click();
		document.body.dispatchEvent(new MouseEvent("click", { bubbles: true }));
		expect(queryByTestId("turn-picker-panel")).not.toBeNull();
		unmount();
		document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
	});

	it("clicking the trigger a second time toggles the panel closed", () => {
		const { getByText, queryByTestId } = render(() => <TurnPicker turns={[turn()]} steps={[]} onSelect={() => {}} />);
		getByText("Turns (1)").click();
		getByText("Turns (1)").click();
		expect(queryByTestId("turn-picker-panel")).toBeNull();
	});
});
