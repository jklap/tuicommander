import { fireEvent, render } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({
	sendCommand: vi.fn(),
	executeSmartPrompt: vi.fn(),
	canExecute: vi.fn((): { ok: boolean; reason?: string } => ({ ok: true })),
	toastAdd: vi.fn(),
	focus: vi.fn(),
	openComposeWithText: vi.fn(),
	isComposeOpen: vi.fn(() => false),
	active: null as null | Record<string, unknown>,
}));

vi.mock("../../stores/toasts", () => ({
	toastsStore: { add: (...a: unknown[]) => h.toastAdd(...a) },
	setToastBellMirrorResolver: () => {},
}));
vi.mock("../../hooks/usePty", () => ({ usePty: () => ({ sendCommand: h.sendCommand }) }));
vi.mock("../../hooks/useSmartPrompts", async (importOriginal) => {
	const actual = await importOriginal<typeof import("../../hooks/useSmartPrompts")>();
	return {
		...actual,
		useSmartPrompts: () => ({
			executeSmartPrompt: h.executeSmartPrompt,
			canExecute: h.canExecute,
			resolveAllVariables: vi.fn().mockResolvedValue({}),
		}),
	};
});
vi.mock("../../stores/terminals", () => ({
	registerBlockFoldingGate: vi.fn(),
	terminalsStore: { getActive: () => h.active },
}));

import { PromptDrawer } from "../../components/PromptDrawer/PromptDrawer";
import { VARIABLE_DESCRIPTIONS } from "../../data/smartPromptsBuiltIn";
import { appLogger } from "../../stores/appLogger";
import { promptLibraryStore, type SavedPrompt } from "../../stores/promptLibrary";
import { registerTauriCommand } from "../mocks/tauri";

function btn(container: HTMLElement, text: string): HTMLButtonElement {
	const b = Array.from(container.querySelectorAll("button")).find((c) => c.textContent?.trim() === text);
	expect(b, `button "${text}" not found`).toBeTruthy();
	return b as HTMLButtonElement;
}
const titled = (container: HTMLElement, title: string) =>
	container.querySelector(`button[title="${title}"]`) as HTMLButtonElement;

function make(name: string, extra: Partial<SavedPrompt> = {}): SavedPrompt {
	return promptLibraryStore.createPrompt({
		name,
		content: `content of ${name}`,
		category: "custom",
		isFavorite: false,
		enabled: true,
		...extra,
	});
}
const rows = (c: HTMLElement) => Array.from(c.querySelectorAll(".promptItem")) as HTMLElement[];

beforeEach(async () => {
	vi.useFakeTimers();
	vi.clearAllMocks();
	h.sendCommand.mockReset().mockResolvedValue(undefined);
	h.executeSmartPrompt.mockReset().mockResolvedValue({ ok: true });
	h.canExecute.mockReset().mockReturnValue({ ok: true });
	h.isComposeOpen.mockReset().mockReturnValue(false);
	h.active = {
		id: "t1",
		sessionId: "s1",
		agentType: "codex",
		ref: { focus: h.focus, openComposeWithText: h.openComposeWithText, isComposeOpen: h.isComposeOpen },
	};
	registerTauriCommand("detect_all_agent_binaries", () => ({}));
	registerTauriCommand("load_prompt_library", () => ({ prompts: [] }));
	registerTauriCommand("extract_prompt_variables", (args) =>
		Array.from(String(args?.content ?? "").matchAll(/\{([^{}]+)\}/g), (m) => m[1]),
	);
	registerTauriCommand("process_prompt_content", (args) => {
		const vars = (args?.variables ?? {}) as Record<string, string>;
		return String(args?.content ?? "").replace(/\{([^{}]+)\}/g, (_m, n: string) => vars[n] ?? "");
	});
	await promptLibraryStore.hydrate();
	for (const p of promptLibraryStore.getAllPrompts()) {
		if (!p.builtIn) promptLibraryStore.deletePrompt(p.id);
	}
	promptLibraryStore._testCancelPendingSave();
	promptLibraryStore.setSelectedCategory("custom");
	promptLibraryStore.setSearchQuery("");
	promptLibraryStore.openDrawer();
});
afterEach(() => {
	promptLibraryStore.closeDrawer();
	promptLibraryStore.setSearchQuery("");
	promptLibraryStore._testCancelPendingSave();
	vi.useRealTimers();
});

describe("PromptDrawer branches: keyboard", () => {
	it("ArrowDown / ArrowUp move the selection and clamp at both ends", async () => {
		make("Aaa");
		make("Bbb");
		const { container } = render(() => <PromptDrawer />);
		await vi.advanceTimersByTimeAsync(0);
		fireEvent.keyDown(document, { key: "ArrowDown" });
		fireEvent.keyDown(document, { key: "ArrowDown" });
		expect(rows(container).findIndex((r) => r.classList.contains("selected"))).toBe(1);
		fireEvent.keyDown(document, { key: "ArrowUp" });
		fireEvent.keyDown(document, { key: "ArrowUp" });
		expect(rows(container).findIndex((r) => r.classList.contains("selected"))).toBe(0);
	});

	it("Enter injects the selected prompt; with an empty list it does nothing", async () => {
		const { container } = render(() => <PromptDrawer />);
		await vi.advanceTimersByTimeAsync(0);
		fireEvent.keyDown(document, { key: "Enter" });
		await vi.advanceTimersByTimeAsync(0);
		expect(h.sendCommand).not.toHaveBeenCalled();
		make("Run me");
		await vi.advanceTimersByTimeAsync(0);
		fireEvent.keyDown(document, { key: "Enter" });
		await vi.advanceTimersByTimeAsync(0);
		expect(h.sendCommand).toHaveBeenCalledWith("s1", "content of Run me", "codex", true);
		expect(container).toBeTruthy();
	});

	it("Ctrl+N opens the editor, Ctrl+E edits the selection, Ctrl+F toggles its favorite", async () => {
		const p = make("Keyed");
		const { container } = render(() => <PromptDrawer />);
		await vi.advanceTimersByTimeAsync(0);

		fireEvent.keyDown(document, { key: "f", ctrlKey: true });
		expect(promptLibraryStore.getPrompt(p.id)?.isFavorite).toBe(true);

		fireEvent.keyDown(document, { key: "e", metaKey: true });
		expect((container.querySelector('input[placeholder="My Prompt"]') as HTMLInputElement).value).toBe("Keyed");
		// While the editor covers the list, further shortcuts are inert.
		fireEvent.keyDown(document, { key: "f", ctrlKey: true });
		expect(promptLibraryStore.getPrompt(p.id)?.isFavorite).toBe(true);
		fireEvent.click(btn(container, "Cancel"));

		fireEvent.keyDown(document, { key: "n", ctrlKey: true });
		expect((container.querySelector('input[placeholder="My Prompt"]') as HTMLInputElement).value).toBe("");
	});

	it("plain n/e/f keys (no modifier) do nothing", async () => {
		const p = make("Plain");
		const { container } = render(() => <PromptDrawer />);
		await vi.advanceTimersByTimeAsync(0);
		for (const key of ["n", "e", "f"]) fireEvent.keyDown(document, { key });
		expect(container.querySelector('input[placeholder="My Prompt"]')).toBeNull();
		expect(promptLibraryStore.getPrompt(p.id)?.isFavorite).toBe(false);
	});

	it("Ctrl+E / Ctrl+F with an empty list are no-ops", async () => {
		const { container } = render(() => <PromptDrawer />);
		await vi.advanceTimersByTimeAsync(0);
		fireEvent.keyDown(document, { key: "e", ctrlKey: true });
		fireEvent.keyDown(document, { key: "f", ctrlKey: true });
		expect(container.querySelector('input[placeholder="My Prompt"]')).toBeNull();
	});

	it("unrelated keys are ignored", async () => {
		make("X");
		render(() => <PromptDrawer />);
		await vi.advanceTimersByTimeAsync(0);
		fireEvent.keyDown(document, { key: "q" });
		expect(h.sendCommand).not.toHaveBeenCalled();
	});
});

describe("PromptDrawer branches: injection", () => {
	async function clickRow(c: HTMLElement, i = 0) {
		fireEvent.click(rows(c)[i], { detail: 1 });
		await vi.advanceTimersByTimeAsync(250);
	}

	it("a disabled prompt is never injected and its toggle re-enables it", async () => {
		const p = make("Off", { enabled: false });
		const { container } = render(() => <PromptDrawer />);
		await clickRow(container);
		expect(h.sendCommand).not.toHaveBeenCalled();
		expect(titled(container, "Enable")).toBeTruthy();
		fireEvent.click(titled(container, "Enable"));
		expect(promptLibraryStore.getPrompt(p.id)?.enabled).toBe(true);
		fireEvent.click(titled(container, "Disable"));
		expect(promptLibraryStore.getPrompt(p.id)?.enabled).toBe(false);
	});

	it("does nothing when there is no active terminal, or it has no session", async () => {
		make("Nowhere");
		h.active = null;
		const { container } = render(() => <PromptDrawer />);
		await clickRow(container);
		expect(h.sendCommand).not.toHaveBeenCalled();
		h.active = { id: "t", sessionId: null };
		await clickRow(container);
		expect(h.sendCommand).not.toHaveBeenCalled();
	});

	it("toasts a generic reason when canExecute rejects without one", async () => {
		make("Blocked");
		h.canExecute.mockReturnValue({ ok: false });
		const warn = vi.spyOn(appLogger, "warn").mockImplementation(() => {});
		const { container } = render(() => <PromptDrawer />);
		await clickRow(container);
		expect(h.toastAdd).toHaveBeenCalledWith('"Blocked" failed', "Cannot execute prompt", "error");
		expect(warn).toHaveBeenCalled();
		expect(h.sendCommand).not.toHaveBeenCalled();
	});

	it("when Compose is open and the prompt does not auto-submit, the text goes to Compose", async () => {
		make("Composed");
		h.isComposeOpen.mockReturnValue(true);
		const { container } = render(() => <PromptDrawer />);
		await clickRow(container);
		expect(h.openComposeWithText).toHaveBeenCalledWith("content of Composed");
		expect(h.sendCommand).not.toHaveBeenCalled();
		expect(promptLibraryStore.state.drawerOpen).toBe(false);
	});

	it("a terminal without a ref falls back to sending the text to the PTY", async () => {
		make("NoRef");
		h.active = { id: "t", sessionId: "s1", agentType: null };
		const onClose = vi.fn();
		const { container } = render(() => <PromptDrawer onClose={onClose} />);
		await clickRow(container);
		expect(h.sendCommand).toHaveBeenCalledWith("s1", "content of NoRef", null, true);
		expect(onClose).toHaveBeenCalled();
	});

	it("a failing sendCommand is logged and keeps the drawer open", async () => {
		make("Fails");
		h.sendCommand.mockRejectedValue(new Error("pty closed"));
		const err = vi.spyOn(appLogger, "error").mockImplementation(() => {});
		const { container } = render(() => <PromptDrawer />);
		await clickRow(container);
		expect(err).toHaveBeenCalledWith("app", "Failed to inject prompt", expect.anything());
		expect(promptLibraryStore.state.drawerOpen).toBe(true);
	});

	it("a non-inject prompt that succeeds closes the drawer and calls onClose", async () => {
		make("Shell one", { executionMode: "shell" });
		const onClose = vi.fn();
		const { container } = render(() => <PromptDrawer onClose={onClose} />);
		await clickRow(container);
		expect(h.executeSmartPrompt).toHaveBeenCalled();
		expect(onClose).toHaveBeenCalled();
		expect(promptLibraryStore.state.drawerOpen).toBe(false);
	});

	it("a failing non-inject prompt toasts the friendly error", async () => {
		make("Shell bad", { executionMode: "shell" });
		h.executeSmartPrompt.mockResolvedValue({ ok: false, error: "boom", errorKind: "unknown" });
		const err = vi.spyOn(appLogger, "error").mockImplementation(() => {});
		const { container } = render(() => <PromptDrawer />);
		await clickRow(container);
		expect(h.toastAdd).toHaveBeenCalledWith('"Shell bad" failed', expect.any(String), "error");
		expect(err).toHaveBeenCalled();
		expect(promptLibraryStore.state.drawerOpen).toBe(true);
	});
});

describe("PromptDrawer branches: variable dialog", () => {
	const knownVar = Object.keys(VARIABLE_DESCRIPTIONS)[0];

	it("pre-fills defaults, shows descriptions for known variables, and Cancel dismisses", async () => {
		make("Vars", {
			content: `Use {${knownVar}} and {zz_custom}`,
			variables: [{ name: "zz_custom", defaultValue: "dflt", source: "user" } as never],
		});
		const { container } = render(() => <PromptDrawer />);
		fireEvent.click(rows(container)[0], { detail: 1 });
		await vi.advanceTimersByTimeAsync(250);
		expect(container.querySelector(`input[placeholder="${VARIABLE_DESCRIPTIONS[knownVar]}"]`)).toBeTruthy();
		const custom = container.querySelector('input[placeholder="zz_custom"]') as HTMLInputElement;
		expect(custom.value).toBe("dflt");
		expect(container.textContent).toContain(VARIABLE_DESCRIPTIONS[knownVar]);
		fireEvent.input(custom, { target: { value: "typed" } });
		expect(custom.value).toBe("typed");
		fireEvent.click(btn(container, "Cancel"));
		expect(container.querySelector('input[placeholder="zz_custom"]')).toBeNull();
	});

	it("clicking the overlay behind the dialog closes it; Insert submits without run", async () => {
		make("Vars2", { content: "Hello {zz_custom}" });
		const { container } = render(() => <PromptDrawer />);
		fireEvent.click(rows(container)[0], { detail: 1 });
		await vi.advanceTimersByTimeAsync(250);
		const overlay = container.querySelector('input[placeholder="zz_custom"]')?.closest("div")?.parentElement
			?.parentElement as HTMLElement;
		fireEvent.click(overlay);
		expect(container.querySelector('input[placeholder="zz_custom"]')).toBeNull();

		fireEvent.click(rows(container)[0], { detail: 1 });
		await vi.advanceTimersByTimeAsync(250);
		fireEvent.input(container.querySelector('input[placeholder="zz_custom"]') as HTMLInputElement, {
			target: { value: "world" },
		});
		fireEvent.click(btn(container, "Insert"));
		await vi.advanceTimersByTimeAsync(0);
		expect(h.sendCommand).toHaveBeenCalledWith("s1", "Hello world", "codex", false);
	});
});

describe("PromptDrawer branches: list rendering and actions", () => {
	it("renders favorite star, shortcut, description, placement and built-in badges", async () => {
		make("Decorated", {
			isFavorite: true,
			shortcut: "Cmd+Shift+9",
			description: "A described prompt",
			placement: ["toolbar"],
		});
		promptLibraryStore.setSelectedCategory("all");
		const { container } = render(() => <PromptDrawer />);
		const row = rows(container).find((r) => r.textContent?.includes("Decorated")) as HTMLElement;
		expect(row.querySelector("svg")).toBeTruthy();
		expect(row.textContent).toContain("Cmd+Shift+9");
		expect(row.textContent).toContain("A described prompt");
		expect(row.querySelector('[data-type="placement"]')).toBeTruthy();
		expect(titled(row, "Unfavorite")).toBeTruthy();
		const builtIn = rows(container).find((r) => r.querySelector('[data-type="builtin"]'));
		expect(builtIn).toBeTruthy();
		// Built-in prompts cannot be deleted from the drawer.
		expect(titled(builtIn as HTMLElement, "Delete")).toBeNull();
	});

	it("shows the empty state, and its button opens the editor", async () => {
		const { container } = render(() => <PromptDrawer />);
		expect(container.textContent).toContain("No prompts found");
		fireEvent.click(btn(container, "Create your first prompt"));
		expect(container.querySelector('input[placeholder="My Prompt"]')).toBeTruthy();
	});

	it("search input filters the list", async () => {
		make("Needle one");
		make("Other");
		const { container } = render(() => <PromptDrawer />);
		const input = container.querySelector(
			'input[placeholder="Search prompts... (type to filter)"]',
		) as HTMLInputElement;
		fireEvent.input(input, { target: { value: "needle" } });
		expect(rows(container).length).toBe(1);
	});

	it("favorite button toggles favorite without injecting", async () => {
		const p = make("Fav me");
		const { container } = render(() => <PromptDrawer />);
		fireEvent.click(titled(container, "Favorite"));
		expect(promptLibraryStore.getPrompt(p.id)?.isFavorite).toBe(true);
		expect(h.sendCommand).not.toHaveBeenCalled();
	});

	it("delete asks for confirmation: declining keeps the prompt, accepting removes it", async () => {
		const p = make("Doomed");
		const { container } = render(() => <PromptDrawer />);
		fireEvent.click(titled(container, "Delete"));
		await vi.advanceTimersByTimeAsync(0);
		expect(container.ownerDocument.body.textContent).toContain('Delete "Doomed"?');
		fireEvent.click(btn(container.ownerDocument.body, "Cancel"));
		await vi.advanceTimersByTimeAsync(0);
		expect(promptLibraryStore.getPrompt(p.id)).toBeTruthy();

		fireEvent.click(titled(container, "Delete"));
		await vi.advanceTimersByTimeAsync(0);
		fireEvent.click(btn(container.ownerDocument.body, "Delete"));
		await vi.advanceTimersByTimeAsync(0);
		expect(promptLibraryStore.getPrompt(p.id)).toBeUndefined();
	});

	it("overlay click closes the drawer, the Close button too, and clicks inside the drawer do not", async () => {
		const { container } = render(() => <PromptDrawer />);
		const drawer = container.querySelector(".drawer") as HTMLElement;
		fireEvent.click(drawer);
		expect(promptLibraryStore.state.drawerOpen).toBe(true);
		fireEvent.click(container.querySelector(".overlay") as HTMLElement);
		expect(promptLibraryStore.state.drawerOpen).toBe(false);
		promptLibraryStore.openDrawer();
		fireEvent.click(container.querySelector('button[aria-label="Close"]') as HTMLElement);
		expect(promptLibraryStore.state.drawerOpen).toBe(false);
	});

	it("Escape with nothing nested closes the whole drawer and calls onClose", async () => {
		const onClose = vi.fn();
		render(() => <PromptDrawer onClose={onClose} />);
		await vi.advanceTimersByTimeAsync(0);
		fireEvent.keyDown(document, { key: "Escape" });
		expect(promptLibraryStore.state.drawerOpen).toBe(false);
		expect(onClose).toHaveBeenCalled();
	});

	it("closing the drawer cancels a pending single-click injection", async () => {
		make("Pending");
		const { container } = render(() => <PromptDrawer />);
		fireEvent.click(rows(container)[0], { detail: 1 });
		promptLibraryStore.closeDrawer();
		await vi.advanceTimersByTimeAsync(300);
		expect(h.sendCommand).not.toHaveBeenCalled();
	});
});

describe("PromptDrawer branches: editor", () => {
	it("editing an existing prompt saves through updatePrompt, trimming optional fields", async () => {
		const p = make("Editable", { description: "old" });
		const { container } = render(() => <PromptDrawer />);
		fireEvent.click(titled(container, "Edit"));
		const name = container.querySelector('input[placeholder="My Prompt"]') as HTMLInputElement;
		fireEvent.input(name, { target: { value: "  Renamed  " } });
		fireEvent.click(btn(container, "Save"));
		expect(promptLibraryStore.getPrompt(p.id)?.name).toBe("Renamed");
		expect(container.querySelector('input[placeholder="My Prompt"]')).toBeNull();
	});

	it("saving with a blank name shows a validation error that clears on edit", async () => {
		const { container } = render(() => <PromptDrawer />);
		fireEvent.click(btn(container, "+ New Prompt"));
		fireEvent.click(btn(container, "Save"));
		expect(container.querySelector('[role="alert"]')?.textContent).toBe("Name and content are required");
		fireEvent.input(container.querySelector('input[placeholder="My Prompt"]') as HTMLInputElement, {
			target: { value: "n" },
		});
		expect(container.querySelector('[role="alert"]')).toBeNull();
	});

	it("clicking the editor backdrop cancels; clicking inside does not", async () => {
		const { container } = render(() => <PromptDrawer />);
		fireEvent.click(btn(container, "+ New Prompt"));
		fireEvent.click(container.querySelector('[role="dialog"]') as HTMLElement);
		expect(container.querySelector('input[placeholder="My Prompt"]')).toBeTruthy();
		fireEvent.click(container.querySelector(".editorOverlay") as HTMLElement);
		expect(container.querySelector('input[placeholder="My Prompt"]')).toBeNull();
	});

	it("a new prompt created through the editor is stored as a custom prompt", async () => {
		const { container } = render(() => <PromptDrawer />);
		fireEvent.click(btn(container, "+ New Prompt"));
		fireEvent.input(container.querySelector('input[placeholder="My Prompt"]') as HTMLInputElement, {
			target: { value: "Fresh" },
		});
		fireEvent.input(
			container.querySelector('textarea[placeholder="Enter your prompt text here..."]') as HTMLTextAreaElement,
			{
				target: { value: "body" },
			},
		);
		fireEvent.click(btn(container, "Save"));
		const created = promptLibraryStore.getAllPrompts().find((p) => p.name === "Fresh");
		expect(created?.category).toBe("custom");
		expect(created?.isFavorite).toBe(false);
	});

	it("an overridden built-in can be reset to its default from the editor", async () => {
		promptLibraryStore.setSelectedCategory("all");
		const builtIn = promptLibraryStore.getAllPrompts().find((p) => p.builtIn) as SavedPrompt;
		const originalContent = builtIn.content;
		promptLibraryStore.updatePrompt(builtIn.id, { content: "user override" });
		promptLibraryStore.setSearchQuery("user override");
		const { container } = render(() => <PromptDrawer />);
		fireEvent.click(titled(container, "Edit"));
		const textarea = container.querySelector("textarea") as HTMLTextAreaElement;
		expect(textarea.value).toBe("user override");
		fireEvent.click(btn(container, "Reset to Default"));
		expect(
			(container.querySelector('textarea[placeholder="Enter your prompt text here..."]') as HTMLTextAreaElement).value,
		).toBe(originalContent);
	});
});
