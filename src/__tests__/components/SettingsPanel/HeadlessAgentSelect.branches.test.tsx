import { render } from "@solidjs/testing-library";
import { beforeEach, describe, expect, it, vi } from "vitest";

const store = vi.hoisted(() => ({
	getHeadlessAgent: vi.fn<() => string | null>(() => null),
	setHeadlessAgent: vi.fn(),
	getRunConfigs: vi.fn<(type: string) => unknown[]>(() => []),
}));
vi.mock("../../../stores/agentConfigs", () => ({ agentConfigsStore: store }));

import { HeadlessAgentSelect } from "../../../components/SettingsPanel/HeadlessAgentSelect";

describe("HeadlessAgentSelect branches", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		store.getHeadlessAgent.mockReturnValue(null);
		store.getRunConfigs.mockReturnValue([]);
	});

	it("falls back to the raw type string for an unknown agent without configs", () => {
		const { container } = render(() => <HeadlessAgentSelect agentTypes={["mystery" as never]} />);
		const opt = container.querySelector('option[value="mystery"]');
		expect(opt?.textContent).toBe("mystery");
	});

	it("falls back to the raw type for an unknown agent with configs and marks default configs", () => {
		store.getRunConfigs.mockReturnValue([
			{ name: "a", command: "x", args: [], env: {}, is_default: true },
			{ name: "b", command: "x", args: [], env: {}, is_default: false },
		]);
		const { container } = render(() => <HeadlessAgentSelect agentTypes={["mystery" as never]} />);
		expect(container.querySelector("optgroup")?.getAttribute("label")).toBe("mystery");
		expect(container.querySelector('option[value="mystery"]')?.textContent?.trim()).toBe("mystery (default)");
		expect(container.querySelector('option[value="mystery:a"]')?.textContent).toContain("(default)");
		expect(container.querySelector('option[value="mystery:b"]')?.textContent).not.toContain("(default)");
	});

	it("selects the API option when persisted", () => {
		store.getHeadlessAgent.mockReturnValue("api");
		const { container } = render(() => <HeadlessAgentSelect agentTypes={[]} />);
		expect((container.querySelector("select") as HTMLSelectElement).value).toBe("api");
	});
});
