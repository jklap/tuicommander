import { cleanup, fireEvent, render } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
	convertForwardType,
	normalizeForwardForType,
	PortForwardsEditor,
} from "../../components/TunnelsPanel/PortForwardsEditor";
import type { ForwardSpec } from "../../stores/tunnels";

describe("normalizeForwardForType", () => {
	it("keeps a Remote forward's own local fields", () => {
		expect(
			normalizeForwardForType({ type: "Remote", bind_port: 1, local_host: "lh", local_port: 2, remote_host: "rh" }),
		).toEqual({ type: "Remote", bind_port: 1, local_host: "lh", local_port: 2 });
	});

	it("falls back to remote fields, then empty defaults, for a Remote forward", () => {
		expect(normalizeForwardForType({ type: "Remote", bind_port: 1, remote_host: "rh", remote_port: 9 })).toEqual({
			type: "Remote",
			bind_port: 1,
			local_host: "rh",
			local_port: 9,
		});
		expect(normalizeForwardForType({ type: "Remote", bind_port: 1 })).toEqual({
			type: "Remote",
			bind_port: 1,
			local_host: "",
			local_port: 0,
		});
	});

	it("falls back to local fields, then empty defaults, for a Local forward", () => {
		expect(normalizeForwardForType({ type: "Local", bind_port: 1, local_host: "lh", local_port: 7 })).toEqual({
			type: "Local",
			bind_port: 1,
			remote_host: "lh",
			remote_port: 7,
		});
		expect(normalizeForwardForType({ type: "Local", bind_port: 1 })).toEqual({
			type: "Local",
			bind_port: 1,
			remote_host: "",
			remote_port: 0,
		});
		expect(normalizeForwardForType({ type: "Local", bind_port: 1, remote_host: "r", remote_port: 3 })).toMatchObject({
			remote_host: "r",
			remote_port: 3,
		});
	});
});

describe("convertForwardType", () => {
	it("Remote keeps an existing local host/port", () => {
		expect(convertForwardType({ type: "Local", bind_port: 1, local_host: "lh", local_port: 5 }, "Remote")).toEqual({
			type: "Remote",
			bind_port: 1,
			local_host: "lh",
			local_port: 5,
		});
	});

	it("Remote with nothing set uses loopback and port 0", () => {
		expect(convertForwardType({ type: "Local", bind_port: 1 }, "Remote")).toMatchObject({
			local_host: "127.0.0.1",
			local_port: 0,
		});
	});

	it("Local keeps its remote host/port, else the default host and the local port", () => {
		expect(
			convertForwardType({ type: "Remote", bind_port: 1, remote_host: "r", remote_port: 4 }, "Local", "dflt"),
		).toMatchObject({ remote_host: "r", remote_port: 4 });
		expect(convertForwardType({ type: "Remote", bind_port: 1, local_port: 6 }, "Local", "dflt")).toMatchObject({
			remote_host: "dflt",
			remote_port: 6,
		});
		expect(convertForwardType({ type: "Remote", bind_port: 1 }, "Local")).toMatchObject({
			remote_host: "",
			remote_port: 0,
		});
	});
});

describe("PortForwardsEditor row editing", () => {
	afterEach(() => cleanup());

	const local: ForwardSpec = { type: "Local", bind_port: 8080, remote_host: "h", remote_port: 80 };
	const remote: ForwardSpec = { type: "Remote", bind_port: 2222, local_host: "lh", local_port: 22 };

	function inputs(container: HTMLElement) {
		return Array.from(container.querySelectorAll("input")) as HTMLInputElement[];
	}

	it("+ Add with no default host leaves remote_host undefined", () => {
		const onChange = vi.fn();
		const { getByText } = render(() => <PortForwardsEditor forwards={[]} onChange={onChange} defaultRemoteHost="" />);
		fireEvent.click(getByText("+ Add"));
		expect(onChange).toHaveBeenCalledWith([{ type: "Local", bind_port: 0, remote_host: undefined }]);
	});

	it("shows an empty bind box for port 0 and each type's own placeholder and values", () => {
		const { container } = render(() => (
			<PortForwardsEditor
				forwards={[{ type: "Local", bind_port: 0 }, remote]}
				onChange={vi.fn()}
				defaultRemoteHost=""
			/>
		));
		const boxes = inputs(container);
		expect(boxes[0].value).toBe("");
		expect(boxes[1].placeholder).toBe("remote host");
		expect(boxes[1].value).toBe("");
		expect(boxes[2].value).toBe("");
		expect(boxes[3].value).toBe("2222");
		expect(boxes[4].placeholder).toBe("local host");
		expect(boxes[4].value).toBe("lh");
		expect(boxes[5].value).toBe("22");
	});

	it("Remote rows fall back to remote_host/remote_port for display", () => {
		const { container } = render(() => (
			<PortForwardsEditor
				forwards={[{ type: "Remote", bind_port: 1, remote_host: "rh", remote_port: 9 }]}
				onChange={vi.fn()}
				defaultRemoteHost=""
			/>
		));
		const boxes = inputs(container);
		expect(boxes[1].value).toBe("rh");
		expect(boxes[2].value).toBe("9");
	});

	it("editing a Local row patches bind port, remote host and remote port", () => {
		const onChange = vi.fn();
		const { container } = render(() => (
			<PortForwardsEditor forwards={[local, remote]} onChange={onChange} defaultRemoteHost="" />
		));
		const boxes = inputs(container);
		fireEvent.input(boxes[0], { target: { value: "9000" } });
		expect(onChange).toHaveBeenLastCalledWith([{ ...local, bind_port: 9000 }, remote]);
		fireEvent.input(boxes[1], { target: { value: "new-host" } });
		expect(onChange).toHaveBeenLastCalledWith([{ ...local, remote_host: "new-host" }, remote]);
		fireEvent.input(boxes[2], { target: { value: "443" } });
		expect(onChange).toHaveBeenLastCalledWith([{ ...local, remote_port: 443 }, remote]);
	});

	it("editing a Remote row patches local host and local port; garbage parses to 0", () => {
		const onChange = vi.fn();
		const { container } = render(() => (
			<PortForwardsEditor forwards={[remote]} onChange={onChange} defaultRemoteHost="" />
		));
		const boxes = inputs(container);
		fireEvent.input(boxes[1], { target: { value: "other" } });
		expect(onChange).toHaveBeenLastCalledWith([{ ...remote, local_host: "other" }]);
		fireEvent.input(boxes[2], { target: { value: "abc" } });
		expect(onChange).toHaveBeenLastCalledWith([{ ...remote, local_port: 0 }]);
		fireEvent.input(boxes[0], { target: { value: "" } });
		expect(onChange).toHaveBeenLastCalledWith([{ ...remote, bind_port: 0 }]);
	});

	it("switching a Remote row back to Local uses the default remote host", () => {
		const onChange = vi.fn();
		const { container } = render(() => (
			<PortForwardsEditor forwards={[remote]} onChange={onChange} defaultRemoteHost="dflt" />
		));
		fireEvent.change(container.querySelector("select") as HTMLSelectElement, { target: { value: "Local" } });
		expect(onChange).toHaveBeenCalledWith([{ type: "Local", bind_port: 2222, remote_host: "dflt", remote_port: 22 }]);
	});
});
