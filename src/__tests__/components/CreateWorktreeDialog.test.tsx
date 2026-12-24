import { fireEvent, render, within } from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
	CreateWorktreeDialog,
	computeDropdownPlacement,
} from "../../components/CreateWorktreeDialog/CreateWorktreeDialog";
import { __resetModalStackForTest } from "../../stores/modalStack";

const defaultProps = {
	visible: true,
	suggestedName: "bold-nexus-042",
	existingBranches: ["main", "develop", "feature/auth", "fix/login-bug"],
	worktreeBranches: ["main"],
	worktreesDir: "/repos/myproject/.worktrees",
	onClose: () => {},
	onCreate: () => {},
	onGenerateName: vi.fn().mockResolvedValue("cool-ripley-007"),
};

const BASE_REFS = [
	{ name: "main", kind: "local", is_default: true },
	{ name: "develop", kind: "local", is_default: false },
	{ name: "origin/feature/x", kind: "remote", is_default: false },
];

describe("CreateWorktreeDialog", () => {
	beforeEach(() => {
		__resetModalStackForTest();
	});

	afterEach(() => {
		__resetModalStackForTest();
	});

	it("renders nothing when not visible", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} visible={false} />);
		expect(container.querySelector(".popover")).toBeNull();
	});

	// Catches: the Enter that commits an IME composition creating the worktree (review #98).
	it("does not create on Enter during an IME composition", () => {
		const onCreate = vi.fn();
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onCreate={onCreate} />);
		const input = container.querySelector("input[type='text']") as HTMLInputElement;
		fireEvent.input(input, { target: { value: "new-work" } });
		fireEvent.keyDown(input, { key: "Enter", isComposing: true });
		fireEvent.keyDown(input, { key: "Enter", keyCode: 229 });
		expect(onCreate).not.toHaveBeenCalled();
	});

	it("renders dialog with input and branch list when visible", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
		expect(container.querySelector(".popover")).not.toBeNull();
		expect(container.querySelector("h4")!.textContent).toBe("New Worktree");

		const input = container.querySelector("input[type='text']") as HTMLInputElement;
		expect(input).not.toBeNull();
	});

	it("starts with empty input and shows all non-worktree branches", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
		const input = container.querySelector("input[type='text']") as HTMLInputElement;
		expect(input.value).toBe("");

		// Branch list should show all branches
		const items = container.querySelectorAll("[class*='branchItem']");
		expect(items.length).toBe(4); // main, develop, feature/auth, fix/login-bug
	});

	it("shows worktree branches as disabled with suffix", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
		// "main" has a worktree — should have disabled styling and "(has worktree)" text
		const items = container.querySelectorAll("[class*='branchItem']");
		const mainItem = Array.from(items).find((el) => el.textContent?.includes("main"));
		expect(mainItem).toBeDefined();
		expect(mainItem!.textContent).toContain("has worktree");
		expect(mainItem!.classList.toString()).toContain("disabled");
	});

	it("filters branch list as user types", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
		const input = container.querySelector("input[type='text']") as HTMLInputElement;

		fireEvent.input(input, { target: { value: "feat" } });

		const items = container.querySelectorAll("[class*='branchItem']");
		// Only "feature/auth" should match
		expect(items.length).toBe(1);
		expect(items[0].textContent).toContain("feature/auth");
	});

	it("shows 'existing branch' status when input matches an existing branch", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
		const input = container.querySelector("input[type='text']") as HTMLInputElement;

		fireEvent.input(input, { target: { value: "develop" } });

		const status = container.querySelector("[class*='statusLine']");
		expect(status).not.toBeNull();
		expect(status!.textContent).toContain("existing branch");
	});

	it("shows 'new branch' status when input doesn't match any branch", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
		const input = container.querySelector("input[type='text']") as HTMLInputElement;

		fireEvent.input(input, { target: { value: "feature/new-thing" } });

		const status = container.querySelector("[class*='statusLine']");
		expect(status).not.toBeNull();
		expect(status!.textContent).toContain("new branch");
	});

	it("shows path preview with sanitized branch name", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
		const input = container.querySelector("input[type='text']") as HTMLInputElement;

		fireEvent.input(input, { target: { value: "feature/auth" } });

		const path = container.querySelector("[class*='pathPreview']");
		expect(path).not.toBeNull();
		// Slashes in branch names should be replaced in the directory name
		expect(path!.textContent).toContain("/repos/myproject/.worktrees/");
		expect(path!.textContent).toContain("feature");
	});

	it("truncates a long path preview at the start (character budget, not CSS text-overflow) without reordering digits", () => {
		// The path preview used to rely on the CSS `direction: rtl` start-ellipsis
		// trick, which risks the Unicode Bidi Algorithm visually reordering digit
		// runs in an otherwise strong-LTR path (e.g. a name ending in numbers).
		// Truncation now happens in JS on the actual string, so the DOM text is
		// always a plain, correctly-ordered substring — never CSS-reordered.
		const { container } = render(() => (
			<CreateWorktreeDialog
				{...defaultProps}
				worktreesDir="/Users/boss/very/deeply/nested/path/to/my/repositories/worktrees"
			/>
		));
		const input = container.querySelector("input[type='text']") as HTMLInputElement;
		fireEvent.input(input, { target: { value: "fix-issue-2026-08-28" } });

		const path = container.querySelector("[class*='pathPreview']")!;
		expect(path.textContent).toMatch(/^…/);
		expect(path.textContent).toContain("fix-issue-2026-08-28");
		expect(path.textContent!.length).toBeLessThan(50);
	});

	it("clicking a non-disabled branch populates input", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
		const items = container.querySelectorAll("[class*='branchItem']");
		const developItem = Array.from(items).find(
			(el) => el.textContent?.includes("develop") && !el.textContent?.includes("has worktree"),
		);
		expect(developItem).toBeDefined();

		fireEvent.click(developItem!);

		const input = container.querySelector("input[type='text']") as HTMLInputElement;
		expect(input.value).toBe("develop");
	});

	it("clicking a disabled (worktree) branch does NOT populate input", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
		const items = container.querySelectorAll("[class*='branchItem']");
		const mainItem = Array.from(items).find((el) => el.textContent?.includes("has worktree"));
		expect(mainItem).toBeDefined();

		fireEvent.click(mainItem!);

		const input = container.querySelector("input[type='text']") as HTMLInputElement;
		expect(input.value).toBe(""); // should remain empty
	});

	it("calls onCreate with createBranch=false for existing branch", () => {
		const handleCreate = vi.fn();
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onCreate={handleCreate} />);
		const input = container.querySelector("input[type='text']") as HTMLInputElement;

		fireEvent.input(input, { target: { value: "develop" } });

		const createBtn = within(container).getByRole("button", { name: "Create" });
		fireEvent.click(createBtn);

		expect(handleCreate).toHaveBeenCalledWith({
			branchName: "develop",
			createBranch: false,
			baseRef: "",
		});
	});

	it("calls onCreate with createBranch=true for new branch", () => {
		const handleCreate = vi.fn();
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onCreate={handleCreate} />);
		const input = container.querySelector("input[type='text']") as HTMLInputElement;

		fireEvent.input(input, { target: { value: "feature/new-thing" } });

		const createBtn = within(container).getByRole("button", { name: "Create" });
		fireEvent.click(createBtn);

		expect(handleCreate).toHaveBeenCalledWith({
			branchName: "feature/new-thing",
			createBranch: true,
			baseRef: "",
		});
	});

	it("disables Create button when input is empty", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
		const createBtn = within(container).getByRole("button", { name: "Create" }) as HTMLButtonElement;
		expect(createBtn.disabled).toBe(true);
	});

	it("shows validation error for invalid branch name on create", () => {
		const handleCreate = vi.fn();
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onCreate={handleCreate} />);
		const input = container.querySelector("input[type='text']") as HTMLInputElement;

		fireEvent.input(input, { target: { value: "bad name" } });

		const createBtn = within(container).getByRole("button", { name: "Create" });
		fireEvent.click(createBtn);

		// Should show error, not call onCreate
		const error = container.querySelector(".error");
		expect(error).not.toBeNull();
		expect(handleCreate).not.toHaveBeenCalled();
	});

	it("shows error when trying to create worktree for branch that already has one", () => {
		const handleCreate = vi.fn();
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onCreate={handleCreate} />);
		const input = container.querySelector("input[type='text']") as HTMLInputElement;

		// "main" already has a worktree
		fireEvent.input(input, { target: { value: "main" } });

		const createBtn = within(container).getByRole("button", { name: "Create" });
		fireEvent.click(createBtn);

		const error = container.querySelector(".error");
		expect(error).not.toBeNull();
		expect(error!.textContent).toContain("already has a worktree");
		expect(handleCreate).not.toHaveBeenCalled();
	});

	it("calls onClose when cancel button is clicked", () => {
		const handleClose = vi.fn();
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onClose={handleClose} />);
		const cancelBtn = within(container).getByRole("button", { name: "Cancel" });
		fireEvent.click(cancelBtn);
		expect(handleClose).toHaveBeenCalledOnce();
	});

	it("no status or path preview shown when input is empty", () => {
		const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
		const status = container.querySelector("[class*='statusLine']");
		const path = container.querySelector("[class*='pathPreview']");
		expect(status).toBeNull();
		expect(path).toBeNull();
	});

	describe("resize fix: status/path/error footer reserves height", () => {
		// Regression: the status line, path preview, and error message each
		// individually appear/disappear as the typed name changes, which used to
		// change the dialog's overall height per keystroke. They now live inside a
		// fixed-min-height wrapper (`.previewFooter`) — always present regardless
		// of which/how many of the three rows inside it are currently shown — so
		// the dialog's height stays constant even though the rows themselves keep
		// their original conditional-mount behavior.
		it("the wrapper is present even when input is empty and nothing inside it is shown", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
			expect(container.querySelector("[class*='previewFooter']")).not.toBeNull();
		});

		it("the wrapper is present across empty -> new-name -> existing-branch-match transitions", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			const footer = () => container.querySelector("[class*='previewFooter']");

			expect(footer()).not.toBeNull();

			fireEvent.input(input, { target: { value: "feature/new-thing" } });
			expect(footer()).not.toBeNull();

			fireEvent.input(input, { target: { value: "develop" } });
			expect(footer()).not.toBeNull();
		});

		it("the wrapper is present even while an error message is showing", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "bad name" } });
			fireEvent.click(container.querySelector("button.primary")!);

			expect(container.querySelector(".error")).not.toBeNull();
			expect(container.querySelector("[class*='previewFooter']")).not.toBeNull();
		});
	});

	describe("random name button", () => {
		it("renders a generate-name button", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
			const btn = container.querySelector("[class*='generateBtn']");
			expect(btn).not.toBeNull();
		});

		it("calls onGenerateName and populates input on click", async () => {
			const onGenerateName = vi.fn().mockResolvedValue("cool-ripley-007");
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onGenerateName={onGenerateName} />);
			const btn = container.querySelector("[class*='generateBtn']")!;
			fireEvent.click(btn);

			expect(onGenerateName).toHaveBeenCalledOnce();

			await vi.waitFor(() => {
				const input = container.querySelector("input[type='text']") as HTMLInputElement;
				expect(input.value).toBe("cool-ripley-007");
			});
		});

		it("clears error when generating a name", async () => {
			const onGenerateName = vi.fn().mockResolvedValue("fresh-name-001");
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onGenerateName={onGenerateName} />);

			// Trigger an error first
			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "bad name" } });
			const createBtn = within(container).getByRole("button", { name: "Create" });
			fireEvent.click(createBtn);
			expect(container.querySelector(".error")).not.toBeNull();

			// Click generate
			const btn = container.querySelector("[class*='generateBtn']")!;
			fireEvent.click(btn);

			await vi.waitFor(() => {
				expect(container.querySelector(".error")).toBeNull();
			});
		});
	});

	describe("base ref dropdown", () => {
		it("is hidden when there are fewer than 2 base refs", () => {
			const { container } = render(() => (
				<CreateWorktreeDialog {...defaultProps} baseRefs={[{ name: "main", kind: "local", is_default: true }]} />
			));
			expect(container.querySelector("[class*='dropdownTrigger']")).toBeNull();
		});

		it("disables (but keeps mounted) once the typed name matches an existing branch", () => {
			// Regression: this row used to unmount entirely on an exact existing-branch
			// match, which was one of the sources of the dialog visibly resizing while
			// typing (see CreateWorktreeDialog.module.css's .baseRefRow comment). It now
			// stays mounted and disables instead, so the dialog's height never changes.
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = () => container.querySelector("[class*='dropdownTrigger']") as HTMLButtonElement | null;
			expect(trigger()).not.toBeNull();
			expect(trigger()!.disabled).toBe(false);

			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "develop" } });

			expect(trigger()).not.toBeNull();
			expect(trigger()!.disabled).toBe(true);

			fireEvent.input(input, { target: { value: "develop-2" } });
			expect(trigger()!.disabled).toBe(false);
		});

		it("does not silently reopen once re-enabled after closing while disabled", () => {
			// Edge case: the dropdown list can be open (search box focused) at the
			// exact moment the name field's value crosses into an exact
			// existing-branch match. The `<Show>` guard alone hides the list from
			// the DOM while disabled, but without also resetting the internal
			// `open` signal, the list would silently reappear on its own the
			// instant the row re-enables (typing past the match) — with no new
			// click reopening it.
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);
			expect(container.querySelector("[class*='dropdownList']")).not.toBeNull();

			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "develop" } }); // exact match -> disables, list hidden
			expect(container.querySelector("[class*='dropdownList']")).toBeNull();

			fireEvent.input(input, { target: { value: "develop-2" } }); // re-enables
			expect(container.querySelector("[class*='dropdownList']")).toBeNull();
		});

		it("defaults the trigger to the first base ref and marks it as default", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			expect(trigger.textContent).toContain("main");

			fireEvent.click(trigger);
			const mainItem = Array.from(container.querySelectorAll("[class*='dropdownItem']")).find((el) =>
				el.textContent?.startsWith("main"),
			);
			expect(mainItem?.textContent).toContain("default");
			expect(mainItem?.classList.toString()).toContain("dropdownItemActive");
		});

		it("preselects defaultBaseRef instead of the backend default when provided", () => {
			const { container } = render(() => (
				<CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} defaultBaseRef="develop" />
			));
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			expect(trigger.textContent).toContain("develop");
		});

		it("preselects nothing and shows a placeholder when missingBaseBranch is set, even if defaultBaseRef is also given", () => {
			const { container } = render(() => (
				<CreateWorktreeDialog
					{...defaultProps}
					baseRefs={BASE_REFS}
					defaultBaseRef="main"
					missingBaseBranch="long-gone"
				/>
			));
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			expect(trigger.textContent).toContain("Select a branch");
			expect(trigger.textContent).not.toContain("main");
		});

		it("shows a non-blocking warning with the configured branch name when missingBaseBranch is set", () => {
			const { container, getByTestId } = render(() => (
				<CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} missingBaseBranch="long-gone" />
			));
			expect(getByTestId("base-ref-warning").textContent).toContain("long-gone");

			// Creation must not be blocked by the stale setting alone.
			fireEvent.input(container.querySelector("input[type='text']")!, { target: { value: "new-branch" } });
			const createBtn = Array.from(container.querySelectorAll("button")).find((b) => b.textContent === "Create");
			expect(createBtn?.disabled).toBe(false);
		});

		it("does not show a warning when missingBaseBranch is unset", () => {
			const { queryByTestId } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			expect(queryByTestId("base-ref-warning")).toBeNull();
		});

		it("clears the warning once the user picks a branch from the dropdown, and creates with that branch", () => {
			const onCreate = vi.fn();
			const { container, queryByTestId } = render(() => (
				<CreateWorktreeDialog
					{...defaultProps}
					baseRefs={BASE_REFS}
					missingBaseBranch="long-gone"
					onCreate={onCreate}
				/>
			));
			expect(queryByTestId("base-ref-warning")).toBeTruthy();

			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);
			const developItem = Array.from(container.querySelectorAll("[class*='dropdownItem']")).find(
				(el) => el.textContent?.trim() === "develop",
			);
			fireEvent.click(developItem!);

			expect(queryByTestId("base-ref-warning")).toBeNull();

			fireEvent.input(container.querySelector("input[type='text']")!, { target: { value: "new-branch" } });
			const createBtn = Array.from(container.querySelectorAll("button")).find((b) => b.textContent === "Create");
			fireEvent.click(createBtn!);
			expect(onCreate).toHaveBeenCalledWith(expect.objectContaining({ baseRef: "develop" }));
		});

		it("auto-resolves to the one real ref (and shows no warning) for a single-ref repo, instead of leaving nothing selectable", () => {
			const onCreate = vi.fn();
			const { container, queryByTestId } = render(() => (
				<CreateWorktreeDialog
					{...defaultProps}
					baseRefs={[{ name: "main", kind: "local", is_default: true }]}
					missingBaseBranch="long-gone"
					onCreate={onCreate}
				/>
			));
			// No dropdown to choose from — but the warning must not linger with nothing the
			// user can do about it; the one real ref is used instead of silently falling to HEAD.
			expect(container.querySelector("[class*='dropdownTrigger']")).toBeNull();
			expect(queryByTestId("base-ref-warning")).toBeNull();

			fireEvent.input(container.querySelector("input[type='text']")!, { target: { value: "new-branch" } });
			const createBtn = Array.from(container.querySelectorAll("button")).find((b) => b.textContent === "Create");
			fireEvent.click(createBtn!);
			expect(onCreate).toHaveBeenCalledWith(expect.objectContaining({ baseRef: "main" }));
		});

		it("groups refs under Local and Remote section headers", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);

			const headers = Array.from(container.querySelectorAll("[class*='dropdownSectionHeader']")).map(
				(el) => el.textContent,
			);
			expect(headers).toEqual(["Local", "Remote"]);

			const remoteItem = Array.from(container.querySelectorAll("[class*='dropdownItem']")).find((el) =>
				el.textContent?.includes("origin/feature/x"),
			);
			expect(remoteItem).toBeDefined();
		});

		it("clicking an item closes the list and updates the trigger", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);

			const developItem = Array.from(container.querySelectorAll("[class*='dropdownItem']")).find(
				(el) => el.textContent?.trim() === "develop",
			)!;
			fireEvent.click(developItem);

			expect(container.querySelector("[class*='dropdownList']")).toBeNull();
			expect(trigger.textContent).toContain("develop");
		});

		it("passes the selected base ref through to onCreate for a new branch", () => {
			const handleCreate = vi.fn();
			const { container } = render(() => (
				<CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} onCreate={handleCreate} />
			));

			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);
			const developItem = Array.from(container.querySelectorAll("[class*='dropdownItem']")).find(
				(el) => el.textContent?.trim() === "develop",
			)!;
			fireEvent.click(developItem);

			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "feature/new-thing" } });

			const createBtn = container.querySelector("button.primary")!;
			fireEvent.click(createBtn);

			expect(handleCreate).toHaveBeenCalledWith({
				branchName: "feature/new-thing",
				createBranch: true,
				baseRef: "develop",
			});
		});

		it("closes when clicking outside the dropdown", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);
			expect(container.querySelector("[class*='dropdownList']")).not.toBeNull();

			fireEvent.mouseDown(document.body);

			expect(container.querySelector("[class*='dropdownList']")).toBeNull();
		});

		it("autofocuses the search input on open", async () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			expect(search).not.toBeNull();
			await vi.waitFor(() => expect(document.activeElement).toBe(search));
		});

		it("filters refs by query across both Local and Remote groups", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			fireEvent.click(container.querySelector("[class*='dropdownTrigger']")!);

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			fireEvent.input(search, { target: { value: "feature" } });

			const items = container.querySelectorAll("[data-testid='base-ref-item']");
			expect(items.length).toBe(1);
			expect(items[0].textContent).toContain("origin/feature/x");
		});

		it("shows an empty state when the query matches nothing", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			fireEvent.click(container.querySelector("[class*='dropdownTrigger']")!);

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			fireEvent.input(search, { target: { value: "zzz-no-match" } });

			expect(container.querySelectorAll("[data-testid='base-ref-item']").length).toBe(0);
			expect(container.textContent).toContain("No refs match");
		});

		it("navigates with ArrowDown/ArrowUp and commits the highlighted ref on Enter", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			// BASE_REFS order: main (local), develop (local), origin/feature/x (remote).
			fireEvent.keyDown(search, { key: "ArrowDown" }); // -> main
			fireEvent.keyDown(search, { key: "ArrowDown" }); // -> develop
			fireEvent.keyDown(search, { key: "Enter" });

			expect(container.querySelector("[class*='dropdownList']")).toBeNull();
			expect(trigger.textContent).toContain("develop");
		});

		it("does not submit the dialog when Enter is used to commit a ref", () => {
			const handleCreate = vi.fn();
			const { container } = render(() => (
				<CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} onCreate={handleCreate} />
			));
			fireEvent.click(container.querySelector("[class*='dropdownTrigger']")!);

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			fireEvent.keyDown(search, { key: "ArrowDown" });
			fireEvent.keyDown(search, { key: "Enter" });

			// Enter inside the search box must not bubble to the dialog's own Enter
			// handler and submit the (currently name-less) form.
			expect(handleCreate).not.toHaveBeenCalled();
		});

		it("Enter (or Space) on the focused trigger does not submit the dialog", () => {
			const handleCreate = vi.fn();
			const { container } = render(() => (
				<CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} onCreate={handleCreate} />
			));
			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "feature/new-thing" } });

			fireEvent.keyDown(container.querySelector("[class*='dropdownTrigger']")!, { key: "Enter" });

			expect(handleCreate).not.toHaveBeenCalled();
		});

		it("first Escape closes only the dropdown; a second closes the dialog", () => {
			const handleClose = vi.fn();
			const { container } = render(() => (
				<CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} onClose={handleClose} />
			));
			fireEvent.click(container.querySelector("[class*='dropdownTrigger']")!);
			expect(container.querySelector("[class*='dropdownList']")).not.toBeNull();

			fireEvent.keyDown(document, { key: "Escape" });
			expect(container.querySelector("[class*='dropdownList']")).toBeNull();
			expect(handleClose).not.toHaveBeenCalled();

			fireEvent.keyDown(document, { key: "Escape" });
			expect(handleClose).toHaveBeenCalledOnce();
		});

		it("stays open when a mousedown lands inside the list (e.g. on the search box)", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			fireEvent.click(container.querySelector("[class*='dropdownTrigger']")!);

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			fireEvent.mouseDown(search);

			expect(container.querySelector("[class*='dropdownList']")).not.toBeNull();
		});

		it("navigates with ArrowUp back toward the top of the list", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			fireEvent.keyDown(search, { key: "ArrowDown" }); // -> main
			fireEvent.keyDown(search, { key: "ArrowDown" }); // -> develop
			fireEvent.keyDown(search, { key: "ArrowUp" }); // back to -> main
			fireEvent.keyDown(search, { key: "Enter" });

			expect(trigger.textContent).toContain("main");
		});

		it("Enter with no keyboard cursor moved is a no-op (does not close or change the value)", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			fireEvent.keyDown(search, { key: "Enter" });

			expect(container.querySelector("[class*='dropdownList']")).not.toBeNull();
			expect(trigger.textContent).toContain("main");
		});

		it("Enter on the Tab-focused trigger opens the list", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			expect(container.querySelector("[class*='dropdownList']")).toBeNull();

			fireEvent.keyDown(trigger, { key: "Enter" });

			expect(container.querySelector("[class*='dropdownList']")).not.toBeNull();
		});

		it("Space on the Tab-focused trigger opens the list", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;

			fireEvent.keyDown(trigger, { key: " " });

			expect(container.querySelector("[class*='dropdownList']")).not.toBeNull();
		});

		it("ArrowDown on the Tab-focused trigger opens the list", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;

			fireEvent.keyDown(trigger, { key: "ArrowDown" });

			expect(container.querySelector("[class*='dropdownList']")).not.toBeNull();
		});

		it("typing a printable character on the Tab-focused trigger opens the list and seeds the search query", () => {
			// Regression: previously the trigger had no onKeyDown at all, so a
			// printable key while it was focused did nothing locally — and before
			// the useKeyboardRedirect fix, leaked to the terminal underneath instead.
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']") as HTMLButtonElement;
			// A real browser guarantees the trigger is `document.activeElement`
			// whenever its own keydown handler fires; jsdom's fireEvent doesn't
			// move focus as a side effect of dispatching the event, so this has
			// to be explicit to match reality (the handler now checks
			// `activeElement` — see the race-window fix below).
			trigger.focus();

			fireEvent.keyDown(trigger, { key: "d" });

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			expect(search).not.toBeNull();
			expect(search.value).toBe("d");

			const items = container.querySelectorAll("[data-testid='base-ref-item']");
			expect(items.length).toBe(1);
			expect(items[0].textContent).toContain("develop");
		});

		it("does not open on a modifier-held key or on a key while already open", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;

			fireEvent.keyDown(trigger, { key: "d", ctrlKey: true });
			expect(container.querySelector("[class*='dropdownList']")).toBeNull();

			fireEvent.keyDown(trigger, { key: "d", metaKey: true });
			expect(container.querySelector("[class*='dropdownList']")).toBeNull();
		});

		it("keeps accumulating characters typed on the trigger before the search input's deferred focus lands", () => {
			// Regression: the search input only actually receives focus once the
			// "reset search on open" effect's setTimeout(0) fires — a fast second
			// keystroke landing on the trigger before that timer resolves used to
			// hit the (then-unconditional) `open()` guard and get silently
			// dropped instead of appended. Deliberately never advances timers, so
			// the trigger is still `document.activeElement` for both keystrokes,
			// reproducing the exact window the bug lived in.
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']") as HTMLButtonElement;
			trigger.focus();

			fireEvent.keyDown(trigger, { key: "d" });
			fireEvent.keyDown(trigger, { key: "e" });

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			expect(search.value).toBe("de");
		});

		it("suppresses Space's native keyup-triggered click, which would otherwise immediately re-close the list", () => {
			// Regression: a native <button> fires its Space activation click on
			// keyup (not keydown, unlike Enter), so without an onKeyUp handler
			// suppressing that click, the sequence is: keydown opens the list,
			// then the browser's own click on keyup fires the existing
			// onClick={() => setOpen(!open())} handler and immediately closes it
			// again. jsdom/fireEvent never synthesizes that click automatically,
			// so this can only be asserted via the keyup event's defaultPrevented
			// state, not by observing a full open/close cycle.
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;

			fireEvent.keyDown(trigger, { key: " " });
			expect(container.querySelector("[class*='dropdownList']")).not.toBeNull();

			// fireEvent returns false when preventDefault() was called during dispatch.
			const notPrevented = fireEvent.keyUp(trigger, { key: " " });
			expect(notPrevented).toBe(false);
		});

		it("Tab closes the list", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			fireEvent.click(container.querySelector("[class*='dropdownTrigger']")!);

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			fireEvent.keyDown(search, { key: "Tab" });

			expect(container.querySelector("[class*='dropdownList']")).toBeNull();
		});

		it("clicking an item after filtering selects it (index doesn't go stale when an earlier match drops out)", () => {
			// Regression test: filtering to "dev" removes "main" (index 0), shifting
			// "develop" from index 1 to index 0 within the filtered list. A click must
			// resolve against the option's live position, not a position captured when
			// the row was first rendered.
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			fireEvent.input(search, { target: { value: "dev" } });

			const developItem = Array.from(container.querySelectorAll("[class*='dropdownItem']")).find(
				(el) => el.textContent?.trim() === "develop",
			)!;
			fireEvent.click(developItem);

			expect(container.querySelector("[class*='dropdownList']")).toBeNull();
			expect(trigger.textContent).toContain("develop");
		});

		it("clicking a remote item survives all local matches being filtered out (index recomputed across the whole list, not just its own group)", () => {
			// Regression test: the remote group's index used to be computed once as
			// `filteredLocalRefs().length + i()` at render time. Filtering the local
			// group down to zero changes that offset without re-rendering the remote
			// row, so a stale offset must not cause the click to miss or select wrong.
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			fireEvent.input(search, { target: { value: "feature" } });

			const remoteItem = Array.from(container.querySelectorAll("[class*='dropdownItem']")).find((el) =>
				el.textContent?.includes("origin/feature/x"),
			)!;
			fireEvent.click(remoteItem);

			expect(container.querySelector("[class*='dropdownList']")).toBeNull();
			expect(trigger.textContent).toContain("origin/feature/x");
		});

		it("hovering an item after filtering moves the keyboard cursor to its live position, so Enter selects the hovered option", () => {
			// Regression test: onMouseEnter had the same stale-index bug as onClick —
			// covered separately since it drives a different code path (setSelectedIndex
			// feeding the keyboard Enter handler, not a direct onChange call).
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);

			const search = container.querySelector("[data-testid='base-ref-search']") as HTMLInputElement;
			fireEvent.input(search, { target: { value: "dev" } });

			const developItem = Array.from(container.querySelectorAll("[class*='dropdownItem']")).find(
				(el) => el.textContent?.trim() === "develop",
			)!;
			fireEvent.mouseEnter(developItem);
			fireEvent.keyDown(search, { key: "Enter" });

			expect(container.querySelector("[class*='dropdownList']")).toBeNull();
			expect(trigger.textContent).toContain("develop");
		});

		it("hovering an item moves the keyboard cursor onto it", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
			fireEvent.click(container.querySelector("[class*='dropdownTrigger']")!);

			const developItem = Array.from(container.querySelectorAll("[data-testid='base-ref-item']")).find(
				(el) => el.textContent?.trim() === "develop",
			)!;
			fireEvent.mouseEnter(developItem);

			expect(developItem.classList.toString()).toContain("dropdownItemSelected");
		});
	});

	describe("layout: branch suggestions sit directly under the name field", () => {
		it("renders the matching-branches list immediately after the name row, before the base-ref row", () => {
			// The branch list should read as directly related to the name field it
			// filters — not to the unrelated "Start from" row, which it used to
			// visually sit under.
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);

			const inputRow = container.querySelector("[class*='inputRow']")!;
			const branchList = container.querySelector("[class*='branchList']")!;
			const baseRefRow = container.querySelector("[class*='baseRefRow']")!;

			expect(inputRow).not.toBeNull();
			expect(branchList).not.toBeNull();
			expect(baseRefRow).not.toBeNull();

			// inputRow comes before branchList...
			expect(inputRow.compareDocumentPosition(branchList) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
			// ...and branchList comes before baseRefRow (i.e. baseRefRow follows it).
			expect(branchList.compareDocumentPosition(baseRefRow) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
		});
	});

	describe("computeDropdownPlacement() — pure placement decision", () => {
		it("opens downward when there is more room below than above", () => {
			const result = computeDropdownPlacement({ top: 50, bottom: 80 }, 600);
			expect(result.upward).toBe(false);
		});

		it("opens upward when there is more room above than below", () => {
			const result = computeDropdownPlacement({ top: 500, bottom: 530 }, 600);
			expect(result.upward).toBe(true);
		});

		it("caps maxHeight at 200px even when a huge amount of space is available", () => {
			const result = computeDropdownPlacement({ top: 900, bottom: 930 }, 2000);
			expect(result.maxHeight).toBe(200);
		});

		it("never returns a maxHeight below the 100px floor, even in a very short viewport", () => {
			const downward = computeDropdownPlacement({ top: 40, bottom: 50 }, 60);
			expect(downward.maxHeight).toBeGreaterThanOrEqual(100 - 8); // floor minus the edge margin
		});

		it("leaves an 8px margin below the available space rather than using all of it", () => {
			// spaceAbove = 130 (under the 200px cap, above the 100px floor), so the
			// result should track it directly minus the edge margin, not clamp to
			// either boundary — a case the cap/floor tests above don't exercise.
			const result = computeDropdownPlacement({ top: 130, bottom: 160 }, 200);
			expect(result.upward).toBe(true);
			expect(result.maxHeight).toBe(130 - 8);
		});
	});

	describe("dropdown direction responds to real viewport position", () => {
		function withTriggerRect(rect: { top: number; bottom: number }, run: () => void) {
			const original = HTMLElement.prototype.getBoundingClientRect;
			HTMLElement.prototype.getBoundingClientRect = function (this: HTMLElement) {
				if (this.matches("[data-testid='base-ref-trigger']")) {
					return { ...original.call(this), ...rect } as DOMRect;
				}
				return original.call(this);
			};
			try {
				run();
			} finally {
				HTMLElement.prototype.getBoundingClientRect = original;
			}
		}

		it("opens downward when the trigger sits near the top of a short window", () => {
			const originalHeight = window.innerHeight;
			Object.defineProperty(window, "innerHeight", { value: 300, configurable: true });
			try {
				withTriggerRect({ top: 20, bottom: 50 }, () => {
					const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
					fireEvent.click(container.querySelector("[class*='dropdownTrigger']")!);
					const list = container.querySelector("[class*='dropdownList']")!;
					expect(list.className).toContain("dropdownListDown");
					expect(list.className).not.toContain("dropdownListUp");
				});
			} finally {
				Object.defineProperty(window, "innerHeight", { value: originalHeight, configurable: true });
			}
		});

		it("opens upward when the trigger sits near the bottom of a short window", () => {
			const originalHeight = window.innerHeight;
			Object.defineProperty(window, "innerHeight", { value: 300, configurable: true });
			try {
				withTriggerRect({ top: 250, bottom: 280 }, () => {
					const { container } = render(() => <CreateWorktreeDialog {...defaultProps} baseRefs={BASE_REFS} />);
					fireEvent.click(container.querySelector("[class*='dropdownTrigger']")!);
					const list = container.querySelector("[class*='dropdownList']")!;
					expect(list.className).toContain("dropdownListUp");
					expect(list.className).not.toContain("dropdownListDown");
				});
			} finally {
				Object.defineProperty(window, "innerHeight", { value: originalHeight, configurable: true });
			}
		});
	});

	describe("keyboard submission", () => {
		it("creates via Enter on document, same as clicking Create", () => {
			const handleCreate = vi.fn();
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onCreate={handleCreate} />);
			const input = container.querySelector("input[type='text']") as HTMLInputElement;

			fireEvent.input(input, { target: { value: "feature/new-thing" } });
			fireEvent.keyDown(document, { key: "Enter" });

			expect(handleCreate).toHaveBeenCalledWith({
				branchName: "feature/new-thing",
				createBranch: true,
				baseRef: "",
			});
		});

		it("does not create on Enter when the input is empty", () => {
			const handleCreate = vi.fn();
			render(() => <CreateWorktreeDialog {...defaultProps} onCreate={handleCreate} />);

			fireEvent.keyDown(document, { key: "Enter" });

			expect(handleCreate).not.toHaveBeenCalled();
		});
	});

	describe("Escape handling", () => {
		it("closes the dialog via the shared modal stack", () => {
			const handleClose = vi.fn();
			render(() => <CreateWorktreeDialog {...defaultProps} onClose={handleClose} />);

			fireEvent.keyDown(document, { key: "Escape" });

			expect(handleClose).toHaveBeenCalledOnce();
		});

		it("stops handling Escape once the dialog is hidden (listener cleaned up)", () => {
			const handleClose = vi.fn();
			const [visible, setVisible] = createSignal(true);
			render(() => <CreateWorktreeDialog {...defaultProps} visible={visible()} onClose={handleClose} />);

			setVisible(false);
			fireEvent.keyDown(document, { key: "Escape" });

			expect(handleClose).not.toHaveBeenCalled();
		});
	});

	describe("re-entrancy while creating", () => {
		it("ignores a second Enter while onCreate is still pending, and disables the Create button", async () => {
			let resolveCreate: () => void = () => {};
			const handleCreate = vi.fn(
				() =>
					new Promise<void>((resolve) => {
						resolveCreate = resolve;
					}),
			);
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onCreate={handleCreate} />);
			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "feature/new-thing" } });

			fireEvent.keyDown(document, { key: "Enter" });
			expect(handleCreate).toHaveBeenCalledTimes(1);

			const createBtn = container.querySelector("button.primary") as HTMLButtonElement;
			await vi.waitFor(() => expect(createBtn.disabled).toBe(true));

			fireEvent.keyDown(document, { key: "Enter" });
			fireEvent.click(createBtn);
			expect(handleCreate).toHaveBeenCalledTimes(1);

			resolveCreate();
			await vi.waitFor(() => expect(createBtn.disabled).toBe(true)); // empty input still disables it
		});
	});

	describe("reset on open", () => {
		it("clears name, error and baseRef, and focuses the input when reopened", async () => {
			const [visible, setVisible] = createSignal(false);
			const { container } = render(() => (
				<CreateWorktreeDialog {...defaultProps} visible={visible()} baseRefs={BASE_REFS} />
			));

			setVisible(true);

			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			expect(input.value).toBe("");
			expect(container.querySelector(".error")).toBeNull();

			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			expect(trigger.textContent).toContain("main");

			await vi.waitFor(() => expect(document.activeElement).toBe(input));
		});

		it("resets state left over from a previous open (typed name, error, chosen baseRef)", async () => {
			const handleCreate = vi.fn();
			const [visible, setVisible] = createSignal(true);
			const { container } = render(() => (
				<CreateWorktreeDialog {...defaultProps} visible={visible()} baseRefs={BASE_REFS} onCreate={handleCreate} />
			));

			// Dirty the dialog: pick a non-default base ref, type an invalid name, trigger an error.
			const trigger = container.querySelector("[class*='dropdownTrigger']")!;
			fireEvent.click(trigger);
			const developItem = Array.from(container.querySelectorAll("[class*='dropdownItem']")).find(
				(el) => el.textContent?.trim() === "develop",
			)!;
			fireEvent.click(developItem);

			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "bad name" } });
			fireEvent.click(container.querySelector("button.primary")!);
			expect(container.querySelector(".error")).not.toBeNull();

			// Close, then reopen — everything should be back to defaults. The dialog's
			// <Show> unmounts/remounts the DOM on each toggle, so re-query rather than
			// reuse the pre-toggle `input` reference (it now points at a detached node).
			setVisible(false);
			setVisible(true);

			const reopenedInput = container.querySelector("input[type='text']") as HTMLInputElement;
			expect(reopenedInput.value).toBe("");
			expect(container.querySelector(".error")).toBeNull();
			expect(container.querySelector("[class*='dropdownTrigger']")!.textContent).toContain("main");
			// Autofocus-on-reopen itself is covered by the dedicated test above; the
			// reopen's setTimeout(0) is cleaned up via onCleanup on the next effect run
			// or on unmount, so this test doesn't need to wait it out.
		});
	});

	describe("async onCreate rejection", () => {
		it("shows the error, clears isCreating, and keeps the dialog open", async () => {
			const handleCreate = vi.fn().mockRejectedValue(new Error("branch already exists on remote"));
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onCreate={handleCreate} />);
			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "feature/new-thing" } });

			const createBtn = container.querySelector("button.primary") as HTMLButtonElement;
			fireEvent.click(createBtn);

			await vi.waitFor(() => {
				expect(container.querySelector(".error")?.textContent).toContain("branch already exists on remote");
			});
			// Dialog stayed open (it has no visibility of its own — verify via the popover still being present)
			expect(container.querySelector(".popover")).not.toBeNull();
			// isCreating cleared: button is enabled again given the input still has text
			expect(createBtn.disabled).toBe(false);
		});
	});

	describe("empty branch list", () => {
		it("renders no branch items when existingBranches is empty", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} existingBranches={[]} />);
			expect(container.querySelectorAll("[class*='branchItem']").length).toBe(0);
		});

		it("renders no branch items when the query matches nothing", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "zzz-no-match" } });
			expect(container.querySelectorAll("[class*='branchItem']").length).toBe(0);
		});

		it("shows an empty-state message instead of a bare void when typing a brand-new branch name", () => {
			// Regression test: the branch list box has a fixed height (so it doesn't
			// resize while filtering — see the base ref dropdown tests below for the
			// matching bug), which means a zero-match state must render *something*
			// in that space, not a blank tinted box, for the common "type a brand new
			// branch name" flow.
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "zzz-no-match" } });

			const branchList = container.querySelector("[class*='branchList']")!;
			expect(branchList.textContent).toContain("No existing branches match");
		});
	});

	describe("branch list keyboard navigation", () => {
		it("ArrowDown skips a disabled (has-worktree) row and highlights the next one", () => {
			// defaultProps order: main (disabled), develop, feature/auth, fix/login-bug
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
			fireEvent.keyDown(document, { key: "ArrowDown" });

			const items = container.querySelectorAll("[data-testid='worktree-branch-item']");
			const highlighted = Array.from(items).find((el) => el.classList.toString().includes("branchItemHighlighted"));
			expect(highlighted?.textContent).toContain("develop");
		});

		it("Enter with no keyboard cursor still creates using the typed text", () => {
			const handleCreate = vi.fn();
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onCreate={handleCreate} />);
			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "feature/new-thing" } });

			fireEvent.keyDown(document, { key: "Enter" });

			expect(handleCreate).toHaveBeenCalledWith({
				branchName: "feature/new-thing",
				createBranch: true,
				baseRef: "",
			});
		});

		it("Enter with a keyboard cursor accepts the highlighted branch instead of creating", () => {
			const handleCreate = vi.fn();
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onCreate={handleCreate} />);

			fireEvent.keyDown(document, { key: "ArrowDown" }); // skips "main", lands on "develop"
			fireEvent.keyDown(document, { key: "Enter" });

			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			expect(input.value).toBe("develop");
			expect(handleCreate).not.toHaveBeenCalled();

			// A second Enter now creates, same as the mouse-click flow.
			fireEvent.keyDown(document, { key: "Enter" });
			expect(handleCreate).toHaveBeenCalledWith({ branchName: "develop", createBranch: false, baseRef: "" });
		});

		it("typing resets the keyboard cursor", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
			fireEvent.keyDown(document, { key: "ArrowDown" });
			expect(
				Array.from(container.querySelectorAll("[data-testid='worktree-branch-item']")).some((el) =>
					el.classList.toString().includes("branchItemHighlighted"),
				),
			).toBe(true);

			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "d" } });

			expect(
				Array.from(container.querySelectorAll("[data-testid='worktree-branch-item']")).some((el) =>
					el.classList.toString().includes("branchItemHighlighted"),
				),
			).toBe(false);
		});

		it("wraps the matched substring of each branch in a <mark>", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "feat" } });

			const mark = container.querySelector("[data-testid='worktree-branch-item'] mark");
			expect(mark).not.toBeNull();
			expect(mark!.textContent?.toLowerCase()).toBe("feat");
		});

		it("ArrowUp moves the cursor back up, and clears it once past the top", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
			fireEvent.keyDown(document, { key: "ArrowDown" }); // skips "main", lands on "develop"
			fireEvent.keyDown(document, { key: "ArrowDown" }); // -> "feature/auth"
			fireEvent.keyDown(document, { key: "ArrowUp" }); // back to -> "develop"

			let highlighted = Array.from(container.querySelectorAll("[data-testid='worktree-branch-item']")).find((el) =>
				el.classList.toString().includes("branchItemHighlighted"),
			);
			expect(highlighted?.textContent).toContain("develop");

			fireEvent.keyDown(document, { key: "ArrowUp" }); // past the top ("main" is disabled) -> no cursor
			highlighted = Array.from(container.querySelectorAll("[data-testid='worktree-branch-item']")).find((el) =>
				el.classList.toString().includes("branchItemHighlighted"),
			);
			expect(highlighted).toBeUndefined();
		});

		it("ArrowDown is a no-op when every visible branch already has a worktree", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
			const input = container.querySelector("input[type='text']") as HTMLInputElement;
			fireEvent.input(input, { target: { value: "main" } }); // filters down to just the disabled "main" row

			fireEvent.keyDown(document, { key: "ArrowDown" });

			const highlighted = Array.from(container.querySelectorAll("[data-testid='worktree-branch-item']")).find((el) =>
				el.classList.toString().includes("branchItemHighlighted"),
			);
			expect(highlighted).toBeUndefined();
		});

		it("hovering a disabled row leaves the cursor alone; hovering an enabled row moves it", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
			const items = container.querySelectorAll("[data-testid='worktree-branch-item']");
			const mainItem = Array.from(items).find((el) => el.textContent?.includes("has worktree"))!;
			const developItem = Array.from(items).find((el) => el.textContent?.includes("develop"))!;

			fireEvent.mouseEnter(mainItem);
			expect(mainItem.classList.toString()).not.toContain("branchItemHighlighted");

			fireEvent.mouseEnter(developItem);
			expect(developItem.classList.toString()).toContain("branchItemHighlighted");
		});
	});

	describe("error dismissal outside the generate-name button", () => {
		it("clears the error when typing in the name input", () => {
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} />);
			const input = container.querySelector("input[type='text']") as HTMLInputElement;

			fireEvent.input(input, { target: { value: "bad name" } });
			fireEvent.click(container.querySelector("button.primary")!);
			expect(container.querySelector(".error")).not.toBeNull();

			fireEvent.input(input, { target: { value: "bad name2" } });
			expect(container.querySelector(".error")).toBeNull();
		});

		it("clears the error when clicking a branch in the list", async () => {
			// "main" (has-worktree) and invalid-name errors both filter the list down
			// to nothing else clickable, so exercise the async-rejection error path
			// instead — "dev" is a substring only of "develop", which stays visible.
			const handleCreate = vi.fn().mockRejectedValue(new Error("boom"));
			const { container } = render(() => <CreateWorktreeDialog {...defaultProps} onCreate={handleCreate} />);
			const input = container.querySelector("input[type='text']") as HTMLInputElement;

			fireEvent.input(input, { target: { value: "dev" } });
			fireEvent.click(container.querySelector("button.primary")!);
			await vi.waitFor(() => expect(container.querySelector(".error")).not.toBeNull());

			const developItem = container.querySelector("[data-testid='worktree-branch-item']")!;
			expect(developItem.textContent).toContain("develop");
			fireEvent.click(developItem);

			expect(container.querySelector(".error")).toBeNull();
		});
	});
});
