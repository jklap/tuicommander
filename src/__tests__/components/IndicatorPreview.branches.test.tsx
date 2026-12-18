import { render } from "@solidjs/testing-library";
import { describe, expect, it } from "vitest";
import { IndicatorPreview } from "../../indicators/IndicatorPreview";
import type { IndicatorDef } from "../../indicators/registry";

function def(over: Partial<IndicatorDef>): IndicatorDef {
	return {
		id: "x.y",
		group: "terminal",
		label: "L",
		description: "D",
		capabilities: [],
		preview: "dot",
		...over,
	} as IndicatorDef;
}

describe("IndicatorPreview branches", () => {
	it("renders a diffStat glyph for additions and deletions", () => {
		const a = render(() => (
			<IndicatorPreview entry={def({ group: "diffStat", id: "diffStat.additions", colorVar: "--c" })} />
		));
		expect(a.container.textContent).toBe("+N");
		const d = render(() => <IndicatorPreview entry={def({ group: "diffStat", id: "diffStat.deletions" })} />);
		expect(d.container.textContent).toBe("-N");
	});

	it("renders a bar, badge and dot for non-icon entries", () => {
		const bar = render(() => <IndicatorPreview entry={def({ preview: "bar", colorVar: "--c" })} />);
		expect(bar.container.querySelector("span")?.getAttribute("style")).toContain("var(--c)");
		const badge = render(() => <IndicatorPreview entry={def({ preview: "badge", colorVar: "--c", animVar: "--a" })} />);
		expect(badge.container.querySelector("span")?.getAttribute("style")).toContain("var(--a)");
		const dot = render(() => <IndicatorPreview entry={def({ preview: "dot" })} />);
		const style = dot.container.querySelector("span")?.getAttribute("style") ?? "";
		expect(style).not.toContain("var(--");
	});

	it("wraps tabType colors in rgb() and prefers markColorVar", () => {
		const tab = render(() => (
			<IndicatorPreview entry={def({ group: "tabType", preview: "bar", colorVar: "--t-rgb" })} />
		));
		expect(tab.container.querySelector("span")?.getAttribute("style")).toContain("rgb(var(--t-rgb))");
		const mark = render(() => (
			<IndicatorPreview entry={def({ preview: "bar", colorVar: "--pill", markColorVar: "--mark" })} />
		));
		const style = mark.container.querySelector("span")?.getAttribute("style") ?? "";
		expect(style).toContain("var(--mark)");
		expect(style).not.toContain("--pill");
	});

	it("renders the override-aware icon for icon-capable entries", () => {
		const r = render(() => (
			<IndicatorPreview entry={def({ capabilities: ["icon"], defaultIconId: "dot", colorVar: "--c" } as never)} />
		));
		expect(r.container.querySelector("svg")).not.toBeNull();
	});
});
