import { fireEvent, render } from "@solidjs/testing-library";
import { describe, expect, it, vi } from "vitest";
import { DiffOptionsMenu } from "../../components/shared/DiffOptionsMenu";

const { settingsState, uiState } = vi.hoisted(() => ({
	settingsState: {
		diffIgnoreLeadingWhitespace: false,
		diffIgnoreTrailingWhitespace: false,
		diffIgnoreWhitespaceAmount: false,
		diffIgnoreCase: false,
	},
	uiState: { diffSoftWrap: false },
}));

vi.mock("../../stores/settings", () => ({
	settingsStore: {
		get state() {
			return settingsState;
		},
		setDiffIgnoreLeadingWhitespace: vi.fn(),
		setDiffIgnoreTrailingWhitespace: vi.fn(),
		setDiffIgnoreWhitespaceAmount: vi.fn(),
		setDiffIgnoreCase: vi.fn(),
	},
}));
vi.mock("../../stores/ui", () => ({
	uiStore: {
		get state() {
			return uiState;
		},
		setDiffSoftWrap: vi.fn(),
	},
}));

describe("DiffOptionsMenu branches", () => {
	it("non-Escape keys leave the panel open", () => {
		const { getByTestId, queryByTestId } = render(() => <DiffOptionsMenu />);
		fireEvent.click(getByTestId("diff-options-trigger"));
		fireEvent.keyDown(document, { key: "a" });
		expect(queryByTestId("diff-options-panel")).not.toBeNull();
	});

	it("a click inside the menu keeps it open", async () => {
		const { getByTestId, queryByTestId } = render(() => <DiffOptionsMenu />);
		fireEvent.click(getByTestId("diff-options-trigger"));
		// Wait until the click-outside listener is attached (next animation frame).
		await new Promise((r) => requestAnimationFrame(() => r(null)));
		fireEvent.click(getByTestId("diff-options-panel"));
		expect(queryByTestId("diff-options-panel")).not.toBeNull();
	});

	it("closing before the click-outside listener attached cleans up without error", () => {
		const { getByTestId, queryByTestId } = render(() => <DiffOptionsMenu />);
		const trigger = getByTestId("diff-options-trigger");
		fireEvent.click(trigger);
		fireEvent.click(trigger);
		expect(queryByTestId("diff-options-panel")).toBeNull();
	});

	it("soft wrap alone marks the trigger active", () => {
		uiState.diffSoftWrap = true;
		const { getByTestId } = render(() => <DiffOptionsMenu class="extra" />);
		expect(getByTestId("diff-options-trigger").className).toContain("triggerActive");
		uiState.diffSoftWrap = false;
	});
});
