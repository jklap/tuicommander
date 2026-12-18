import { fireEvent, render } from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { SmartPromptEditor } from "../../components/shared/SmartPromptEditor";
import { SMART_PROMPTS_BUILTIN } from "../../data/smartPromptsBuiltIn";
import type { SavedPrompt } from "../../stores/promptLibrary";

function makePrompt(over: Partial<SavedPrompt> = {}): SavedPrompt {
	return {
		id: "custom-1",
		name: "Mine",
		content: "hello",
		category: "custom",
		isFavorite: false,
		createdAt: 1,
		updatedAt: 1,
		...over,
	} as SavedPrompt;
}

function selectWith(container: HTMLElement, value: string): HTMLSelectElement {
	const found = Array.from(container.querySelectorAll("select")).find((s) =>
		Array.from(s.options).some((o) => o.value === value),
	);
	if (!found) throw new Error(`no select with option ${value}`);
	return found as HTMLSelectElement;
}

function mount(prompt: SavedPrompt, extra: Record<string, unknown> = {}) {
	const onChange = vi.fn();
	const view = render(() => (
		<SmartPromptEditor prompt={prompt} onChange={onChange} headlessAgents={["claude"]} {...extra} />
	));
	return { onChange, ...view };
}

describe("SmartPromptEditor branches", () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});
	afterEach(() => {
		vi.useRealTimers();
	});

	it("uses the default title and a custom title", () => {
		const a = mount(makePrompt());
		expect(a.container.textContent).toContain("Edit Mine");
		a.unmount();
		const b = mount(makePrompt(), { title: "Custom Title" });
		expect(b.container.textContent).toContain("Custom Title");
	});

	it("focuses the name field on mount only when autoFocusName is set", () => {
		const a = mount(makePrompt());
		vi.runAllTimers();
		expect(document.activeElement).not.toBe(a.container.querySelector('input[placeholder="My Prompt"]'));
		a.unmount();
		const b = mount(makePrompt(), { autoFocusName: true });
		vi.runAllTimers();
		expect(document.activeElement).toBe(b.container.querySelector('input[placeholder="My Prompt"]'));
	});

	it("disables name editing for built-in prompts and shows Reset only when overridden", () => {
		const builtIn = SMART_PROMPTS_BUILTIN[0];
		const name = () => `input[placeholder="My Prompt"]`;
		const untouched = mount(
			{ ...makePrompt({ id: builtIn.id, content: builtIn.content }), builtIn: true } as SavedPrompt,
			{
				onReset: vi.fn(),
			},
		);
		expect((untouched.container.querySelector(name()) as HTMLInputElement).disabled).toBe(true);
		fireEvent.input(untouched.container.querySelector(name()) as HTMLInputElement, { target: { value: "x" } });
		expect(untouched.onChange).not.toHaveBeenCalled();
		expect(untouched.container.textContent).not.toContain("Reset to Default");
		untouched.unmount();

		const onReset = vi.fn();
		const edited = mount({ ...makePrompt({ id: builtIn.id, content: "edited" }), builtIn: true } as SavedPrompt, {
			onReset,
		});
		fireEvent.click(
			Array.from(edited.container.querySelectorAll("button")).find(
				(b) => b.textContent === "Reset to Default",
			) as HTMLElement,
		);
		expect(onReset).toHaveBeenCalledOnce();
		edited.unmount();

		const noHandler = mount({ ...makePrompt({ id: builtIn.id, content: "edited" }), builtIn: true } as SavedPrompt);
		expect(noHandler.container.textContent).not.toContain("Reset to Default");
		noHandler.unmount();

		const customWithHandler = mount(makePrompt(), { onReset: vi.fn() });
		expect(customWithHandler.container.textContent).not.toContain("Reset to Default");
	});

	it("emits name, description, content and placement edits", () => {
		const { container, onChange } = mount(makePrompt({ placement: ["git-panel" as never] }));
		fireEvent.input(container.querySelector('input[placeholder="My Prompt"]') as HTMLInputElement, {
			target: { value: "New" },
		});
		expect(onChange).toHaveBeenLastCalledWith({ name: "New" });
		fireEvent.input(container.querySelector('input[placeholder^="Short description"]') as HTMLInputElement, {
			target: { value: "desc" },
		});
		expect(onChange).toHaveBeenLastCalledWith({ description: "desc" });
		fireEvent.input(container.querySelector("textarea") as HTMLTextAreaElement, { target: { value: "body" } });
		expect(onChange).toHaveBeenLastCalledWith({ content: "body" });

		const boxes = container.querySelectorAll<HTMLInputElement>('input[type="checkbox"]');
		fireEvent.click(boxes[0]);
		const first = onChange.mock.calls.at(-1)?.[0].placement as string[];
		expect(first).toContain("git-panel");
		expect(first.length).toBeGreaterThanOrEqual(1);
	});

	it("toggles a placement on and off", () => {
		const { container, onChange } = mount(makePrompt({ placement: undefined }));
		const box = container.querySelector<HTMLInputElement>('input[type="checkbox"]') as HTMLInputElement;
		fireEvent.click(box);
		const added = onChange.mock.calls.at(-1)?.[0].placement as string[];
		expect(added).toHaveLength(1);
		const removed = mount(makePrompt({ placement: added as never }));
		fireEvent.click(removed.container.querySelector<HTMLInputElement>('input[type="checkbox"]') as HTMLInputElement);
		expect(removed.onChange.mock.calls.at(-1)?.[0].placement).toEqual([]);
	});

	it("execution mode changes clear mode-specific fields", () => {
		const { container, onChange } = mount(
			makePrompt({ executionMode: "api", outputTarget: "toast", systemPrompt: "s" }),
		);
		const select = selectWith(container, "inject");
		fireEvent.change(select, { target: { value: "inject" } });
		expect(onChange).toHaveBeenLastCalledWith({
			executionMode: "inject",
			outputTarget: undefined,
			systemPrompt: undefined,
		});
		fireEvent.change(select, { target: { value: "shell" } });
		expect(onChange).toHaveBeenLastCalledWith({ executionMode: "shell", systemPrompt: undefined });
		fireEvent.change(select, { target: { value: "headless" } });
		expect(onChange).toHaveBeenLastCalledWith({ executionMode: "headless" });
	});

	it("inject mode shows target and send-immediately; compose target hides send-immediately", () => {
		const a = mount(makePrompt({ autoExecute: true }));
		expect(a.container.textContent).toContain("Send immediately");
		const target = selectWith(a.container, "compose");
		fireEvent.change(target, { target: { value: "compose" } });
		expect(a.onChange).toHaveBeenLastCalledWith({ injectTarget: "compose" });
		fireEvent.change(target, { target: { value: "bogus" } });
		expect(a.onChange).toHaveBeenCalledTimes(1);
		fireEvent.click(a.container.querySelector('[role="switch"]') as HTMLElement);
		expect(a.onChange).toHaveBeenLastCalledWith({ autoExecute: false });
		a.unmount();

		const b = mount(makePrompt({ injectTarget: "compose" }));
		expect(b.container.textContent).not.toContain("Send immediately");
		b.unmount();

		const c = mount(makePrompt({ executionMode: "shell" }));
		expect(c.container.textContent).not.toContain("Send immediately");
		expect(c.container.querySelector('option[value="compose"]')).toBeNull();
	});

	it("headless mode offers a preferred agent and validates the choice", () => {
		const { container, onChange } = mount(makePrompt({ executionMode: "headless", preferredAgent: "claude" as never }));
		const select = Array.from(container.querySelectorAll("select")).find((el) =>
			Array.from(el.options).some((o) => o.textContent === "Use global default"),
		) as HTMLSelectElement;
		expect(select.value).toBe("claude");
		fireEvent.change(select, { target: { value: "" } });
		expect(onChange).toHaveBeenLastCalledWith({ preferredAgent: undefined });
		fireEvent.change(select, { target: { value: "api" } });
		expect(onChange).toHaveBeenLastCalledWith({ preferredAgent: "api" });
		fireEvent.change(select, { target: { value: "claude" } });
		expect(onChange).toHaveBeenLastCalledWith({ preferredAgent: "claude" });
	});

	it("output target is hidden for inject, shown otherwise, and maps empty to undefined", () => {
		const inject = mount(makePrompt());
		expect(inject.container.textContent).not.toContain("Output Target");
		inject.unmount();
		const { container, onChange } = mount(makePrompt({ executionMode: "headless", outputTarget: "panel" }));
		const select = selectWith(container, "commit-message");
		expect(select.value).toBe("panel");
		fireEvent.change(select, { target: { value: "" } });
		expect(onChange).toHaveBeenLastCalledWith({ outputTarget: undefined });
		fireEvent.change(select, { target: { value: "clipboard" } });
		expect(onChange).toHaveBeenLastCalledWith({ outputTarget: "clipboard" });
	});

	it("api mode edits the system prompt, clearing it when emptied", () => {
		const { container, onChange } = mount(makePrompt({ executionMode: "api", systemPrompt: "be terse" }));
		const area = container.querySelector('textarea[placeholder^="Instructions"]') as HTMLTextAreaElement;
		expect(area.value).toBe("be terse");
		fireEvent.input(area, { target: { value: "new" } });
		expect(onChange).toHaveBeenLastCalledWith({ systemPrompt: "new" });
		fireEvent.input(area, { target: { value: "" } });
		expect(onChange).toHaveBeenLastCalledWith({ systemPrompt: undefined });
	});

	it("warns about repo-controlled variables only in shell mode", () => {
		const shell = mount(makePrompt({ executionMode: "shell", content: "echo {branch}" }));
		expect(shell.container.textContent).toContain("Shell mode substitutes repo-controlled variables");
		shell.unmount();
		const plain = mount(makePrompt({ executionMode: "shell", content: "echo hi" }));
		expect(plain.container.textContent).not.toContain("Shell mode substitutes");
		plain.unmount();
		const inject = mount(makePrompt({ content: "echo {branch}" }));
		expect(inject.container.textContent).not.toContain("Shell mode substitutes");
	});

	it("shows and uses the clear-shortcut button only when a shortcut is set", () => {
		const none = mount(makePrompt());
		expect(none.container.querySelector('[aria-label="Clear shortcut"]')).toBeNull();
		none.unmount();
		const set = mount(makePrompt({ shortcut: "Cmd+K" }));
		fireEvent.click(set.container.querySelector('[aria-label="Clear shortcut"]') as HTMLElement);
		expect(set.onChange).toHaveBeenLastCalledWith({ shortcut: "" });
	});

	it("inserts a variable at the cursor, restores the selection and closes the dropdown", () => {
		const raf = vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation((cb) => {
			cb(0);
			return 1;
		});
		const { container, onChange } = mount(makePrompt({ content: "ab" }));
		const area = container.querySelector("textarea") as HTMLTextAreaElement;
		area.setSelectionRange(1, 1);
		fireEvent.click(
			Array.from(container.querySelectorAll("button")).find((b) =>
				b.textContent?.includes("Insert variable"),
			) as HTMLElement,
		);
		const item = container.querySelector('button[data-control-layout="row"]') as HTMLElement;
		const name = item.querySelector("span")?.textContent as string;
		fireEvent.click(item);
		expect(onChange).toHaveBeenLastCalledWith({ content: `a${name}b` });
		expect(container.querySelector('button[data-control-layout="row"]')).toBeNull();
		raf.mockRestore();
	});

	it("reacts to prompt changes passed through a signal", () => {
		const [p, setP] = createSignal(makePrompt());
		const view = render(() => <SmartPromptEditor prompt={p()} onChange={vi.fn()} headlessAgents={[]} />);
		expect(view.container.textContent).toContain("Edit Mine");
		setP(makePrompt({ name: "Other", description: "d" }));
		expect(view.container.textContent).toContain("Edit Other");
	});
});
