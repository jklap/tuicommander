import { beforeEach, describe, expect, it, vi } from "vitest";
import "../../mocks/tauri";
import { fireEvent, render } from "@solidjs/testing-library";

const m = vi.hoisted(() => ({
	setSplitTabMode: vi.fn(),
	setTabOrderingMode: vi.fn(),
	setBellStyle: vi.fn(),
	renameGroup: vi.fn(),
}));

vi.mock("../../../stores/settings", () => ({
	settingsStore: {
		state: {
			theme: "vscode-dark",
			splitTabMode: "separate",
			tabOrderingMode: "grouped-by-type",
			tabCyclingAllTypes: false,
			tabTreeEnabled: true,
			maxTabNameLength: 30,
			bellStyle: "visual",
			indicatorOverrides: [],
		},
		setSplitTabMode: m.setSplitTabMode,
		setTabOrderingMode: m.setTabOrderingMode,
		setBellStyle: m.setBellStyle,
		setTabCyclingAllTypes: vi.fn(),
		setTabTreeEnabled: vi.fn(),
		setMaxTabNameLength: vi.fn(),
		setTheme: vi.fn(),
		setIndicatorColor: vi.fn(),
		clearIndicatorOverride: vi.fn(),
		resetAllIndicators: vi.fn(),
	},
}));
vi.mock("../../../stores/ui", () => ({ uiStore: { resetLayout: vi.fn() } }));
vi.mock("../../../stores/repositories", () => ({
	repositoriesStore: {
		state: { groupOrder: ["g1"], groups: { g1: { id: "g1", name: "Backend", color: "#58a6ff" } } },
		renameGroup: m.renameGroup,
		deleteGroup: vi.fn(),
		setGroupColor: vi.fn(),
		createGroup: vi.fn(),
	},
}));
vi.mock("../../../themes", () => ({ getThemeNames: () => ({ "vscode-dark": "VS Code Dark" }) }));

import { AppearanceTab } from "../../../components/SettingsPanel/tabs/AppearanceTab";
import { settingControl } from "../../helpers/settingControl";

function startRename(container: HTMLElement, getByText: (t: string) => HTMLElement) {
	fireEvent.dblClick(getByText("Backend"));
	return container.querySelector('input[aria-label="Group name: Backend"]') as HTMLInputElement;
}

describe("AppearanceTab branches", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		m.renameGroup.mockReturnValue(true);
	});

	it("ignores select values that are not valid options", () => {
		const { container } = render(() => <AppearanceTab />);
		for (const id of ["app.split_tab_mode", "app.tab_ordering_mode", "app.bell_style"]) {
			const select = settingControl<HTMLSelectElement>(container, id);
			select.selectedIndex = -1;
			fireEvent.change(select);
		}
		expect(m.setSplitTabMode).not.toHaveBeenCalled();
		expect(m.setTabOrderingMode).not.toHaveBeenCalled();
		expect(m.setBellStyle).not.toHaveBeenCalled();
	});

	it("rejects an empty group name with an error and keeps editing", () => {
		const { container, getByText } = render(() => <AppearanceTab />);
		const input = startRename(container, getByText);
		fireEvent.input(input, { target: { value: "   " } });
		fireEvent.keyDown(input, { key: "Enter" });
		expect(container.textContent).toContain("Name cannot be empty");
		expect(m.renameGroup).not.toHaveBeenCalled();
		expect(input.getAttribute("aria-invalid")).toBe("true");
		fireEvent.input(input, { target: { value: "x" } });
		expect(container.textContent).not.toContain("Name cannot be empty");
	});

	it("shows a duplicate-name error when the store refuses the rename", () => {
		m.renameGroup.mockReturnValue(false);
		const { container, getByText } = render(() => <AppearanceTab />);
		const input = startRename(container, getByText);
		fireEvent.input(input, { target: { value: "Frontend" } });
		fireEvent.keyDown(input, { key: "Enter" });
		expect(m.renameGroup).toHaveBeenCalledWith("g1", "Frontend");
		expect(container.textContent).toContain("A group with this name already exists");
	});

	it("commits a valid rename and Escape cancels an edit", () => {
		const { container, getByText } = render(() => <AppearanceTab />);
		let input = startRename(container, getByText);
		fireEvent.input(input, { target: { value: "  Core " } });
		fireEvent.keyDown(input, { key: "Enter" });
		expect(m.renameGroup).toHaveBeenCalledWith("g1", "Core");
		expect(Array.from(container.querySelectorAll("input")).some((el) => el.value === "Core")).toBe(false);

		input = startRename(container, getByText);
		fireEvent.input(input, { target: { value: "Other" } });
		fireEvent.keyDown(input, { key: "Escape" });
		expect(getByText("Backend")).toBeTruthy();
		expect(m.renameGroup).toHaveBeenCalledTimes(1);
	});
});
