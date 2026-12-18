import { fireEvent, render } from "@solidjs/testing-library";
import { describe, expect, it, vi } from "vitest";
import { CommentBox } from "../../components/DiffTab/CommentBox";

function setup(over: Partial<Parameters<typeof CommentBox>[0]> = {}) {
	const props = {
		value: "hello",
		error: null as string | null,
		onInput: vi.fn(),
		onSend: vi.fn(),
		onCancel: vi.fn(),
		...over,
	};
	const r = render(() => <CommentBox {...props} />);
	return { ...r, props, ta: r.container.querySelector("textarea") as HTMLTextAreaElement };
}

describe("CommentBox branches", () => {
	it("Ctrl+Enter sends", () => {
		const { ta, props } = setup();
		fireEvent.keyDown(ta, { key: "Enter", ctrlKey: true });
		expect(props.onSend).toHaveBeenCalledTimes(1);
	});

	it("Meta+Enter sends", () => {
		const { ta, props } = setup();
		fireEvent.keyDown(ta, { key: "Enter", metaKey: true });
		expect(props.onSend).toHaveBeenCalledTimes(1);
	});

	it("plain Enter neither sends nor cancels", () => {
		const { ta, props } = setup();
		fireEvent.keyDown(ta, { key: "Enter" });
		expect(props.onSend).not.toHaveBeenCalled();
		expect(props.onCancel).not.toHaveBeenCalled();
	});

	it("Escape cancels", () => {
		const { ta, props } = setup();
		fireEvent.keyDown(ta, { key: "Escape" });
		expect(props.onCancel).toHaveBeenCalledTimes(1);
	});

	it("other keys do nothing", () => {
		const { ta, props } = setup();
		fireEvent.keyDown(ta, { key: "a" });
		expect(props.onSend).not.toHaveBeenCalled();
		expect(props.onCancel).not.toHaveBeenCalled();
	});

	it("shows the error message only when an error is set", () => {
		const a = setup({ error: "boom" });
		expect(a.queryByText("boom")).not.toBeNull();
		a.unmount();
		const b = setup({ error: null });
		expect(b.queryByText("boom")).toBeNull();
	});

	it("Send is disabled for whitespace-only values and enabled otherwise", () => {
		const a = setup({ value: "   " });
		expect((a.getByText("Send") as HTMLButtonElement).disabled).toBe(true);
		a.unmount();
		const b = setup({ value: "text" });
		expect((b.getByText("Send") as HTMLButtonElement).disabled).toBe(false);
	});

	it("typing forwards the value and the textarea ref callback receives the element", () => {
		const setTextareaRef = vi.fn();
		const { ta, props } = setup({ setTextareaRef });
		fireEvent.input(ta, { target: { value: "new" } });
		expect(props.onInput).toHaveBeenCalledWith("new");
		expect(setTextareaRef).toHaveBeenCalledWith(ta);
	});

	it("Cancel and Send buttons invoke their callbacks", () => {
		const { getByText, props } = setup();
		fireEvent.click(getByText("Cancel"));
		fireEvent.click(getByText("Send"));
		expect(props.onCancel).toHaveBeenCalledTimes(1);
		expect(props.onSend).toHaveBeenCalledTimes(1);
	});
});
