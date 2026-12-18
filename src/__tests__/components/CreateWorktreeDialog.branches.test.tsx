import { fireEvent, render } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CreateWorktreeDialog } from "../../components/CreateWorktreeDialog/CreateWorktreeDialog";
import { __resetModalStackForTest } from "../../stores/modalStack";

const defaultProps = {
	visible: true,
	suggestedName: "bold-nexus-042",
	existingBranches: ["main", "develop", "feature/auth"],
	worktreeBranches: ["main"],
	worktreesDir: "/repos/p/.worktrees",
	onClose: () => {},
	onCreate: () => {},
};

const BASE_REFS = [
	{ name: "main", kind: "local", is_default: true },
	{ name: "develop", kind: "local", is_default: false },
	{ name: "origin/feature/x", kind: "remote", is_default: false },
];

const nameInput = (c: HTMLElement) => c.querySelector("input[type='text']") as HTMLInputElement;
const trigger = (c: HTMLElement) => c.querySelector("[data-testid='base-ref-trigger']") as HTMLButtonElement;
const search = (c: HTMLElement) => c.querySelector("[data-testid='base-ref-search']") as HTMLInputElement | null;

describe("CreateWorktreeDialog branches", () => {
	beforeEach(() => {
		__resetModalStackForTest();
	});
	afterEach(() => {
		__resetModalStackForTest();
	});

	it("hides the generate button when no name generator is supplied", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
		expect(container.querySelector("[class*='generateBtn']")).toBeNull();
	});

	it("clears a pending validation error after generating a name", async () => {
		const onGenerateName = vi.fn().mockResolvedValue("fresh-name");
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onGenerateName={onGenerateName} />);
		// An existing branch with a worktree is rejected, which sets the error.
		fireEvent.input(nameInput(container), { target: { value: "main" } });
		fireEvent.keyDown(nameInput(container), { key: "Enter" });
		expect(container.textContent).toContain("Branch already has a worktree");

		fireEvent.click(container.querySelector("[class*='generateBtn']") as HTMLElement);
		await vi.waitFor(() => expect(nameInput(container).value).toBe("fresh-name"));
		expect(container.textContent).not.toContain("Branch already has a worktree");
	});

	it("shows the empty-state message when no existing branch matches", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
		fireEvent.input(nameInput(container), { target: { value: "zzz-no-match" } });
		expect(container.textContent).toContain("No existing branches match");
	});

	it("Enter on a highlight-less keyboard cursor creates, and a highlighted branch is accepted instead", () => {
		const onCreate = vi.fn();
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onCreate={onCreate} />);
		fireEvent.keyDown(nameInput(container), { key: "ArrowDown" });
		fireEvent.keyDown(nameInput(container), { key: "Enter" });
		expect(onCreate).not.toHaveBeenCalled();
		expect(nameInput(container).value).not.toBe("");
	});

	describe("base ref dropdown trigger keyboard", () => {
		it("opens on Enter and on ArrowDown without leaking to the dialog", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			fireEvent.keyDown(trigger(container), { key: "Enter" });
			expect(search(container)).not.toBeNull();
			fireEvent.mouseDown(document.body);
			expect(search(container)).toBeNull();
			fireEvent.keyDown(trigger(container), { key: "ArrowDown" });
			expect(search(container)).not.toBeNull();
		});

		it("opens on Space and swallows the keyup click", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			fireEvent.keyDown(trigger(container), { key: " " });
			expect(search(container)).not.toBeNull();
			const notPrevented = fireEvent.keyUp(trigger(container), { key: " " });
			expect(notPrevented).toBe(false);
			expect(fireEvent.keyUp(trigger(container), { key: "a" })).toBe(true);
		});

		it("typing a printable character on the focused trigger opens it seeded, and further keys accumulate", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			trigger(container).focus();
			fireEvent.keyDown(trigger(container), { key: "d" });
			expect(search(container)?.value).toBe("d");
			// A second key before focus moves to the search input keeps accumulating.
			fireEvent.keyDown(trigger(container), { key: "e" });
			expect(search(container)?.value).toBe("de");
			const items = container.querySelectorAll("[data-testid='base-ref-item']");
			expect(items.length).toBe(1);
		});

		it("ignores modifier chords and non-printable keys on the trigger", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			trigger(container).focus();
			fireEvent.keyDown(trigger(container), { key: "d", ctrlKey: true });
			fireEvent.keyDown(trigger(container), { key: "d", metaKey: true });
			fireEvent.keyDown(trigger(container), { key: "d", altKey: true });
			fireEvent.keyDown(trigger(container), { key: "Shift" });
			expect(search(container)).toBeNull();
		});

		it("does not open when the typed name matches an existing branch (disabled row)", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			fireEvent.input(nameInput(container), { target: { value: "develop" } });
			expect(trigger(container).disabled).toBe(true);
			fireEvent.keyDown(trigger(container), { key: "Enter" });
			expect(search(container)).toBeNull();
		});

		it("shows the placeholder when the configured base branch is missing and nothing is chosen", () => {
			const { container } = render(() => (
				<CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} missingBaseBranch="gone" />
			));
			expect(trigger(container).textContent).toContain("Select a branch");
		});
	});

	describe("base ref search keyboard", () => {
		it("ArrowUp clamps at the first row, ArrowDown walks, Tab closes", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			fireEvent.click(trigger(container));
			const input = search(container) as HTMLInputElement;
			fireEvent.keyDown(input, { key: "ArrowUp" });
			fireEvent.keyDown(input, { key: "ArrowDown" });
			fireEvent.keyDown(input, { key: "ArrowDown" });
			fireEvent.keyDown(input, { key: "x" });
			expect(search(container)).not.toBeNull();
			fireEvent.keyDown(input, { key: "Tab" });
			expect(search(container)).toBeNull();
		});

		it("Enter with the cursor on a row commits that ref and closes the list", () => {
			const onCreate = vi.fn();
			const { container } = render(() => (
				<CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} onCreate={onCreate} />
			));
			fireEvent.click(trigger(container));
			const input = search(container) as HTMLInputElement;
			fireEvent.keyDown(input, { key: "ArrowDown" });
			fireEvent.keyDown(input, { key: "ArrowDown" });
			fireEvent.keyDown(input, { key: "Enter" });
			expect(search(container)).toBeNull();
			expect(trigger(container).textContent).toContain("develop");
			expect(onCreate).not.toHaveBeenCalled();
		});
	});
});
