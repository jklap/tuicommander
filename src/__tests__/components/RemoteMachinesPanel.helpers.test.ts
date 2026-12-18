import { describe, expect, it } from "vitest";
import {
	discoveredHostAuth,
	transportBadgeLabel,
	transportSummary,
	visibleDiscoveredHosts,
	withStatus,
} from "../../components/SettingsPanel/tabs/services/RemoteMachinesPanel";
import type { DiscoveredSshHost, RemoteTransport, SshHostStatus } from "../../stores/remoteConnections";

const host = (target: string, port: number | null = null): DiscoveredSshHost => ({
	host: target,
	target,
	user: null,
	port,
	source: "config",
});

const status = (target: string, port: number | null, auth: SshHostStatus["auth"]): SshHostStatus => ({
	host: target,
	target,
	port,
	auth,
});

describe("RemoteMachinesPanel pure helpers", () => {
	it("summarises every transport kind, including the local fallbacks", () => {
		expect(
			transportSummary({ type: "Ssh", ssh: { user: "me", host: "box", port: 22 } } as unknown as RemoteTransport),
		).toBe("me@box:22");
		expect(transportSummary({ type: "Local", instance_id: "dev" } as unknown as RemoteTransport)).toBe("local: dev");
		expect(transportSummary({ type: "Local", instance_id: null, port: 9876 } as unknown as RemoteTransport)).toBe(
			"local: 127.0.0.1:9876",
		);
		expect(transportSummary({ type: "Local", instance_id: null, port: null } as unknown as RemoteTransport)).toBe(
			"local: 127.0.0.1:?",
		);
		expect(transportSummary({ type: "Relay" } as unknown as RemoteTransport)).toBe("via relay");
		expect(transportSummary({ type: "Direct", url: "http://h:1" } as unknown as RemoteTransport)).toBe("http://h:1");
	});

	it("labels transport badges", () => {
		expect(transportBadgeLabel({ type: "Ssh" } as unknown as RemoteTransport)).toBe("SSH");
		expect(transportBadgeLabel({ type: "Local" } as unknown as RemoteTransport)).toBe("LOCAL");
		expect(transportBadgeLabel({ type: "Relay" } as unknown as RemoteTransport)).toBe("RELAY");
		expect(transportBadgeLabel({ type: "Direct" } as unknown as RemoteTransport)).toBe("DIRECT");
	});

	it("matches probe status by target and port, never by display name", () => {
		const statuses = [status("a", 22, "shell"), status("a", 2222, "auth_failed")];
		expect(discoveredHostAuth(host("a", 22), statuses)).toBe("shell");
		expect(discoveredHostAuth(host("a", 2222), statuses)).toBe("auth_failed");
		expect(discoveredHostAuth(host("a", 1), statuses)).toBeNull();
		expect(discoveredHostAuth(host("b", 22), statuses)).toBeNull();
	});

	it("withStatus replaces only the same target and port", () => {
		const base = [status("a", 22, "shell"), status("a", 2222, "shell"), status("b", 22, "shell")];
		const next = withStatus(base, status("a", 22, "unreachable"));
		expect(next).toHaveLength(3);
		expect(next.filter((st) => st.target === "a" && st.port === 22)).toEqual([status("a", 22, "unreachable")]);
		expect(next.find((st) => st.port === 2222)?.auth).toBe("shell");
		expect(next.find((st) => st.target === "b")?.auth).toBe("shell");
		expect(withStatus([], status("z", null, "no_shell"))).toEqual([status("z", null, "no_shell")]);
	});

	it("visibleDiscoveredHosts filters by target, else caps until expanded", () => {
		const hosts = Array.from({ length: 8 }, (_, i) => host(`Host${i}`));
		expect(visibleDiscoveredHosts(hosts, "", false)).toHaveLength(5);
		expect(visibleDiscoveredHosts(hosts, "", true)).toHaveLength(8);
		expect(visibleDiscoveredHosts(hosts, "  host7 ", false).map((h) => h.target)).toEqual(["Host7"]);
		expect(visibleDiscoveredHosts(hosts, "nomatch", true)).toEqual([]);
	});
});
