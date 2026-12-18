import { fireEvent, render } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ContextMenu, type ContextMenuItem, createContextMenu } from "../../components/ContextMenu/ContextMenu";
import { testInScope } from "../helpers/store";

describe("ContextMenu branches", () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});
	afterEach(() => {
		vi.useRealTimers();
		vi.unstubAllGlobals();
	});

	const press = (init: KeyboardEventInit) => document.dispatchEvent(new KeyboardEvent("keydown", init));

	describe("keyboard shortcuts", () => {
		function mount(items: ContextMenuItem[]) {
			const onClose = vi.fn();
			render(() => <ContextMenu items={items} x={0} y={0} visible={true} onClose={onClose} />);
			return onClose;
		}

		it("matches a plain letter, case-insensitively, and runs the action after closing", () => {
			const action = vi.fn();
			const onClose = mount([{ label: "Rename", shortcut: "r", action }]);
			press({ key: "R" });
			expect(action).toHaveBeenCalledTimes(1);
			expect(onClose).toHaveBeenCalledTimes(1);
		});

		it("matches the return glyph and modifier glyphs", () => {
			const enter = vi.fn();
			const shifted = vi.fn();
			const ctrl = vi.fn();
			const alt = vi.fn();
			mount([
				{ label: "a", shortcut: "⏎", action: enter },
				{ label: "b", shortcut: "⇧M", action: shifted },
				{ label: "c", shortcut: "⌃K", action: ctrl },
				{ label: "d", shortcut: "⌥J", action: alt },
			]);
			press({ key: "Enter" });
			press({ key: "m", shiftKey: true });
			press({ key: "k", ctrlKey: true });
			press({ key: "j", altKey: true });
			expect(enter).toHaveBeenCalled();
			expect(shifted).toHaveBeenCalled();
			expect(ctrl).toHaveBeenCalled();
			expect(alt).toHaveBeenCalled();
		});

		it("does not match when modifiers differ or the shortcut is not a single key", () => {
			const a = vi.fn();
			const b = vi.fn();
			const onClose = mount([
				{ label: "a", shortcut: "⌘C", action: a },
				{ label: "b", shortcut: "F12", action: b },
			]);
			press({ key: "c" }); // missing meta
			press({ key: "F12" }); // multi-char key
			expect(a).not.toHaveBeenCalled();
			expect(b).not.toHaveBeenCalled();
			expect(onClose).toHaveBeenCalledTimes(2);
		});

		it("ignores header, disabled and separator items for shortcuts", () => {
			const hdr = vi.fn();
			const dis = vi.fn();
			const sep = vi.fn();
			const onClose = mount([
				{ label: "H", shortcut: "h", header: true, action: hdr },
				{ label: "D", shortcut: "d", disabled: true, action: dis },
				{ label: "S", shortcut: "s", separator: true, action: sep },
			]);
			press({ key: "h" });
			press({ key: "d" });
			press({ key: "s" });
			expect(hdr).not.toHaveBeenCalled();
			expect(dis).not.toHaveBeenCalled();
			expect(sep).not.toHaveBeenCalled();
			expect(onClose).toHaveBeenCalledTimes(3);
		});

		it("modifier-only keys leave the menu open and Escape closes it", () => {
			const onClose = mount([{ label: "x", action: vi.fn() }]);
			for (const key of ["Shift", "Control", "Alt", "Meta"]) press({ key });
			expect(onClose).not.toHaveBeenCalled();
			press({ key: "Escape" });
			expect(onClose).toHaveBeenCalledTimes(1);
		});
	});

	describe("outside interaction", () => {
		it("mousedown inside the menu does not close; outside does", () => {
			const onClose = vi.fn();
			const { container } = render(() => (
				<ContextMenu items={[{ label: "x", action: vi.fn() }]} x={0} y={0} visible={true} onClose={onClose} />
			));
			const menu = container.querySelector(".menu") as HTMLElement;
			fireEvent.mouseDown(menu);
			expect(onClose).not.toHaveBeenCalled();
			fireEvent.mouseDown(document.body);
			expect(onClose).toHaveBeenCalledTimes(1);
		});

		it("outside contextmenu closes only when closeOnOutsideContextMenu is set", () => {
			const closeA = vi.fn();
			const closeB = vi.fn();
			const a = render(() => (
				<ContextMenu items={[{ label: "x", action: vi.fn() }]} x={0} y={0} visible={true} onClose={closeA} />
			));
			fireEvent.contextMenu(document.body);
			expect(closeA).not.toHaveBeenCalled();
			a.unmount();
			render(() => (
				<ContextMenu
					items={[{ label: "x", action: vi.fn() }]}
					x={0}
					y={0}
					visible={true}
					closeOnOutsideContextMenu
					onClose={closeB}
				/>
			));
			fireEvent.contextMenu(document.body);
			expect(closeB).toHaveBeenCalled();
		});

		it("click inside the menu does not bubble", () => {
			const outer = vi.fn();
			const { container } = render(() => (
				<div onClick={outer}>
					<ContextMenu items={[{ label: "x", action: vi.fn() }]} x={0} y={0} visible={true} onClose={vi.fn()} />
				</div>
			));
			fireEvent.click(container.querySelector(".menu") as HTMLElement);
			expect(outer).not.toHaveBeenCalled();
		});
	});

	describe("items", () => {
		it("separator rules: pure divider, trailing modifier, suppressed on last item, header with separator", () => {
			const { container } = render(() => (
				<ContextMenu
					items={[
						{ label: "H", header: true, separator: true, action: vi.fn() },
						{ label: "One", separator: true, action: vi.fn() },
						{ label: "", separator: true, action: vi.fn() },
						{ label: "Two", action: vi.fn() },
						{ label: "", separator: true, action: vi.fn() },
					]}
					x={0}
					y={0}
					visible={true}
					onClose={vi.fn()}
				/>
			));
			expect(container.querySelectorAll(".separator").length).toBe(3);
			expect(container.querySelectorAll(".header").length).toBe(1);
		});

		it("last header with separator suppresses its divider; last real item's separator too", () => {
			const { container } = render(() => (
				<>
					<ContextMenu
						items={[{ label: "H", header: true, separator: true, action: vi.fn() }]}
						x={0}
						y={0}
						visible={true}
						onClose={vi.fn()}
					/>
					<ContextMenu
						items={[{ label: "Last", separator: true, action: vi.fn() }]}
						x={0}
						y={0}
						visible={true}
						onClose={vi.fn()}
					/>
				</>
			));
			expect(container.querySelectorAll(".separator").length).toBe(0);
		});

		it("renders icon, title, labelContent with aria-label, and a disabled item ignores clicks", () => {
			const action = vi.fn();
			const onClose = vi.fn();
			const { container } = render(() => (
				<ContextMenu
					items={[
						{
							label: "Copy Path",
							icon: <i data-testid="ico" />,
							labelContent: <b>rich</b>,
							title: "/a/b",
							action,
						},
						{ label: "Off", disabled: true, action },
					]}
					x={0}
					y={0}
					visible={true}
					onClose={onClose}
				/>
			));
			const buttons = container.querySelectorAll("button");
			expect(buttons[0].getAttribute("aria-label")).toBe("Copy Path");
			expect(buttons[0].getAttribute("title")).toBe("/a/b");
			expect(container.querySelector("[data-testid=ico]")).not.toBeNull();
			fireEvent.click(buttons[1]);
			expect(action).not.toHaveBeenCalled();
			fireEvent.click(buttons[0]);
			expect(action).toHaveBeenCalledTimes(1);
			expect(onClose).toHaveBeenCalledTimes(1);
		});

		it("opens a submenu on hover, toggles on click, closes on leave, and runs a child action", () => {
			vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
				cb(0);
				return 1;
			});
			const child = vi.fn();
			const onClose = vi.fn();
			const { container } = render(() => (
				<ContextMenu
					items={[
						{
							label: "More",
							action: vi.fn(),
							children: [
								{ label: "A", action: child },
								{ label: "B", action: vi.fn(), separator: true },
							],
						},
						{ label: "Disabled parent", disabled: true, action: vi.fn(), children: [{ label: "C", action: vi.fn() }] },
						{ label: "Plain", action: vi.fn() },
					]}
					x={0}
					y={0}
					visible={true}
					onClose={onClose}
				/>
			));
			const wraps = container.querySelectorAll(".itemWrap");
			fireEvent.mouseEnter(wraps[1]); // disabled parent: no submenu
			expect(container.querySelector(".submenu")).toBeNull();
			fireEvent.mouseEnter(wraps[2]); // no children: no submenu
			expect(container.querySelector(".submenu")).toBeNull();

			fireEvent.mouseEnter(wraps[0]);
			expect(container.querySelector(".submenu")).not.toBeNull();
			const parentBtn = wraps[0].querySelector("button") as HTMLElement;
			fireEvent.click(parentBtn); // open -> close
			expect(container.querySelector(".submenu")).toBeNull();
			fireEvent.click(parentBtn); // closed -> open
			expect(container.querySelector(".submenu")).not.toBeNull();
			fireEvent.click(container.querySelector(".submenu button") as HTMLElement);
			expect(child).toHaveBeenCalled();
			expect(onClose).toHaveBeenCalled();
			fireEvent.mouseLeave(wraps[0]);
			expect(container.querySelector(".submenu")).toBeNull();
		});

		it("clamps a submenu that would overflow the viewport (flips left, aligns up)", () => {
			vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
				cb(0);
				return 1;
			});
			vi.stubGlobal("innerWidth", 300);
			vi.stubGlobal("innerHeight", 200);
			const rect = (l: number, t: number, w: number, h: number) =>
				({ left: l, top: t, right: l + w, bottom: t + h, width: w, height: h }) as DOMRect;
			const spy = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (
				this: HTMLElement,
			) {
				return this.classList.contains("submenu") ? rect(0, 0, 200, 150) : rect(250, 180, 40, 20);
			});
			const { container } = render(() => (
				<ContextMenu
					items={[{ label: "More", action: vi.fn(), children: [{ label: "A", action: vi.fn() }] }]}
					x={0}
					y={0}
					visible={true}
					onClose={vi.fn()}
				/>
			));
			fireEvent.mouseEnter(container.querySelector(".itemWrap") as HTMLElement);
			const sub = container.querySelector(".submenu") as HTMLElement;
			expect(sub.style.left).toBe("50px");
			expect(sub.style.top).toBe("42px");
			spy.mockRestore();
		});
	});

	describe("positioning", () => {
		it("flips left/up when the menu would overflow the viewport and reveals it", () => {
			vi.stubGlobal("innerWidth", 400);
			vi.stubGlobal("innerHeight", 300);
			const { container } = render(() => (
				<ContextMenu items={[{ label: "x", action: vi.fn() }]} x={390} y={290} visible={true} onClose={vi.fn()} />
			));
			const menu = container.querySelector(".menu") as HTMLElement;
			Object.defineProperty(menu, "offsetWidth", { value: 100, configurable: true });
			Object.defineProperty(menu, "offsetHeight", { value: 80, configurable: true });
			vi.advanceTimersByTime(50);
			expect(menu.style.opacity).toBe("1");
			expect(menu.style.left).toBe("292px");
			expect(menu.style.top).toBe("210px");
		});

		it("applies the large size class", () => {
			const { container } = render(() => (
				<ContextMenu
					items={[{ label: "x", action: vi.fn() }]}
					size="large"
					x={0}
					y={0}
					visible={true}
					onClose={vi.fn()}
				/>
			));
			expect(container.querySelector(".menu.large")).not.toBeNull();
		});
	});

	describe("createContextMenu", () => {
		it("open prevents default, records position; close restores focus when nothing else claimed it", () => {
			testInScope(() => {
				const btn = document.createElement("button");
				document.body.appendChild(btn);
				btn.focus();
				const menu = createContextMenu();
				const ev = new MouseEvent("contextmenu", { clientX: 5, clientY: 6, cancelable: true });
				menu.open(ev);
				expect(ev.defaultPrevented).toBe(true);
				expect(menu.position()).toEqual({ x: 5, y: 6 });
				expect(menu.visible()).toBe(true);
				(document.activeElement as HTMLElement).blur();
				menu.close();
				vi.advanceTimersByTime(50);
				expect(document.activeElement).toBe(btn);
				btn.remove();
			});
		});

		it("close does not steal focus claimed elsewhere, and close without an opener is harmless", () => {
			testInScope(() => {
				const a = document.createElement("button");
				const b = document.createElement("input");
				document.body.append(a, b);
				a.focus();
				const menu = createContextMenu();
				menu.openAt(1, 2);
				expect(menu.position()).toEqual({ x: 1, y: 2 });
				b.focus();
				menu.close();
				vi.advanceTimersByTime(50);
				expect(document.activeElement).toBe(b);
				menu.close();
				a.remove();
				b.remove();
			});
		});
	});
});
