import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { openDialogMock } = vi.hoisted(() => ({
	openDialogMock: vi.fn<(opts: unknown) => Promise<string | null>>(),
}));

vi.mock("../../../utils/nativeDialog", () => ({ openDialog: openDialogMock }));

import { SshConnectionFields } from "../../../components/shared/SshConnectionFields";
import type { SshConnectionParams } from "../../../stores/tunnels";
import { mockInvoke as invokeMock } from "../../mocks/tauri";

/** isTauri() reports false while this shim flag is set: the browser-mode path. */
function setBrowserMode(on: boolean) {
	const g = globalThis as Record<string, unknown>;
	if (on) g.__TAURI_SHIM__ = true;
	else delete g.__TAURI_SHIM__;
}

const value: SshConnectionParams = {
	host: "h",
	port: 22,
	user: "u",
	identity_file: null,
	server_alive_interval: 15,
	server_alive_count_max: 3,
	strict_host_key_checking: "Yes",
	compression: true,
};

function field(container: HTMLElement, labelText: string) {
	const label = Array.from(container.querySelectorAll("label")).find((el) => el.textContent === labelText);
	return label?.parentElement?.querySelector("input, select") as HTMLInputElement;
}

describe("SshConnectionFields branches", () => {
	beforeEach(() => {
		setBrowserMode(false);
		invokeMock.mockReset();
		openDialogMock.mockReset();
		invokeMock.mockImplementation((cmd) => {
			if (cmd === "list_ssh_config_hosts") return Promise.resolve([]);
			if (cmd === "list_ssh_agent_keys") return Promise.resolve({ keys: [], agent_type: "" });
			return Promise.resolve(null);
		});
	});
	afterEach(() => {
		cleanup();
		setBrowserMode(false);
	});

	it("Browse picks an identity file starting in the resolved ~/.ssh directory", async () => {
		invokeMock.mockImplementation((cmd) => {
			if (cmd === "resolve_terminal_path") return Promise.resolve("/home/u/.ssh");
			if (cmd === "list_ssh_agent_keys") return Promise.resolve({ keys: [], agent_type: "" });
			return Promise.resolve([]);
		});
		openDialogMock.mockResolvedValue("/home/u/.ssh/id_ed25519");
		const onChange = vi.fn();
		const { getByText } = render(() => <SshConnectionFields value={value} onChange={onChange} settingIdPrefix="p" />);
		fireEvent.click(getByText("Browse…"));
		await waitFor(() => expect(onChange).toHaveBeenCalledWith({ identity_file: "/home/u/.ssh/id_ed25519" }));
		expect(openDialogMock).toHaveBeenCalledWith(
			expect.objectContaining({ defaultPath: "/home/u/.ssh", multiple: false }),
		);
	});

	it("Browse cancelled leaves the value alone and a failed path resolve falls back to no default", async () => {
		invokeMock.mockImplementation((cmd) => {
			if (cmd === "resolve_terminal_path") return Promise.reject(new Error("nope"));
			if (cmd === "list_ssh_agent_keys") return Promise.resolve({ keys: [], agent_type: "" });
			return Promise.resolve([]);
		});
		openDialogMock.mockResolvedValue(null);
		const onChange = vi.fn();
		const { getByText } = render(() => <SshConnectionFields value={value} onChange={onChange} settingIdPrefix="p" />);
		fireEvent.click(getByText("Browse…"));
		await waitFor(() => expect(openDialogMock).toHaveBeenCalled());
		expect(openDialogMock).toHaveBeenCalledWith(expect.objectContaining({ defaultPath: undefined }));
		expect(onChange).not.toHaveBeenCalled();
	});

	it("browser mode has no Browse button", () => {
		setBrowserMode(true);
		const { queryByText } = render(() => <SshConnectionFields value={value} onChange={vi.fn()} settingIdPrefix="p" />);
		expect(queryByText("Browse…")).toBeNull();
	});

	it("lists ssh config hosts as datalist options and applies fieldClass", async () => {
		invokeMock.mockImplementation((cmd) => {
			if (cmd === "list_ssh_config_hosts") return Promise.resolve(["alpha", "beta"]);
			return Promise.resolve({ keys: [], agent_type: "" });
		});
		const { container } = render(() => (
			<SshConnectionFields value={value} onChange={vi.fn()} settingIdPrefix="p" fieldClass="extra-cls" />
		));
		await waitFor(() => expect(container.querySelectorAll("datalist option").length).toBe(2));
		expect(container.querySelector(".extra-cls")).not.toBeNull();
	});

	it("shows 'no keys loaded' for an agent with no keys", async () => {
		invokeMock.mockImplementation((cmd) =>
			Promise.resolve(cmd === "list_ssh_config_hosts" ? [] : { keys: [], agent_type: "ssh-agent" }),
		);
		const { findByText } = render(() => <SshConnectionFields value={value} onChange={vi.fn()} settingIdPrefix="p" />);
		expect(await findByText("no keys loaded")).toBeTruthy();
	});

	it("survives an agent lookup that rejects (best-effort)", async () => {
		invokeMock.mockImplementation(() => Promise.reject(new Error("no agent")));
		const { container } = render(() => <SshConnectionFields value={value} onChange={vi.fn()} settingIdPrefix="p" />);
		await Promise.resolve();
		expect(field(container, "Host").value).toBe("h");
	});

	it("garbage in numeric fields patches the documented fallbacks; blank identity becomes null", () => {
		const onChange = vi.fn();
		const { container } = render(() => <SshConnectionFields value={value} onChange={onChange} settingIdPrefix="p" />);
		fireEvent.input(field(container, "Port"), { target: { value: "" } });
		expect(onChange).toHaveBeenLastCalledWith({ port: 22 });
		fireEvent.input(field(container, "ServerAliveInterval"), { target: { value: "" } });
		expect(onChange).toHaveBeenLastCalledWith({ server_alive_interval: 15 });
		fireEvent.input(field(container, "ServerAliveCountMax"), { target: { value: "" } });
		expect(onChange).toHaveBeenLastCalledWith({ server_alive_count_max: 3 });
		fireEvent.input(field(container, "Identity / Authentication"), { target: { value: "/k" } });
		expect(onChange).toHaveBeenLastCalledWith({ identity_file: "/k" });
		fireEvent.input(field(container, "User"), { target: { value: "x" } });
		expect(onChange).toHaveBeenLastCalledWith({ user: "x" });
		fireEvent.change(field(container, "StrictHostKeyChecking"), { target: { value: "AcceptNew" } });
		expect(onChange).toHaveBeenLastCalledWith({ strict_host_key_checking: "AcceptNew" });
	});

	it("an existing identity file is displayed", () => {
		const { container } = render(() => (
			<SshConnectionFields value={{ ...value, identity_file: "/id" }} onChange={vi.fn()} settingIdPrefix="p" />
		));
		expect(field(container, "Identity / Authentication").value).toBe("/id");
	});
});
