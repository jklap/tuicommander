import { describe, expect, it } from "vitest";
import type { SmartSelectionRule } from "../../components/Terminal/smartSelectionTypes";
import {
	buildRulesExportFile,
	parseRulesExportFile,
	RULES_EXPORT_KIND,
	RULES_EXPORT_SCHEMA_VERSION,
	ruleRunsCode,
} from "../../utils/smartSelectionExport";

function file(rules: unknown[]) {
	return JSON.stringify({ kind: RULES_EXPORT_KIND, schemaVersion: RULES_EXPORT_SCHEMA_VERSION, rules });
}

describe("smartSelectionExport branches", () => {
	it("coerces non-object action entries and non-string action fields to empty strings with a warning", () => {
		const { rules, warnings } = parseRulesExportFile(
			file([
				{
					id: "r1",
					name: "R",
					regex: "x",
					actions: [null, { kind: 5, title: 7, parameter: 9 }, { kind: "copy", title: "t", parameter: "\\0" }],
				},
			]),
		);
		expect(rules).toHaveLength(1);
		expect(rules[0].actions[0].kind).toBe("copy");
		expect(rules[0].actions[0].title).toBe("");
		expect(rules[0].actions[1].parameter).toBe("");
		expect(warnings.filter((w) => w.includes("a missing action kind"))).toHaveLength(2);
	});

	it("accepts camelCase and snake_case option spellings for send_return and run_in", () => {
		const { rules } = parseRulesExportFile(
			file([
				{
					id: "r1",
					name: "R",
					regex: "x",
					actions: [
						{ kind: "send_text", title: "a", parameter: "p", sendReturn: "when_safe", runIn: "new_terminal" },
						{ kind: "send_text", title: "b", parameter: "p", send_return: "when_safe", run_in: "new_terminal" },
					],
				},
			]),
		);
		expect(rules[0].actions[0].sendReturn).toBe(rules[0].actions[1].sendReturn);
		expect(rules[0].actions[0].runIn).toBe(rules[0].actions[1].runIn);
	});

	it("reads isDefault from either spelling and flags a non-boolean value", () => {
		const { rules, warnings } = parseRulesExportFile(
			file([
				{
					id: "r1",
					name: "R",
					regex: "x",
					actions: [
						{ kind: "copy", title: "a", parameter: "p", is_default: true },
						{ kind: "copy", title: "b", parameter: "p", isDefault: "yes" },
					],
				},
			]),
		);
		expect(rules[0].actions[0].isDefault).toBe(true);
		expect(rules[0].actions[1].isDefault).toBe(false);
		expect(warnings.some((w) => w.includes("isDefault"))).toBe(true);
	});

	it("a rule with no actions array imports with a warning and an enabled-default of true", () => {
		const { rules, warnings } = parseRulesExportFile(file([{ id: "r1", name: "R", regex: "x" }]));
		expect(rules[0].enabled).toBe(true);
		expect(warnings).toContain('Rule "R" has no actions');
	});

	it("tolerates rules whose actions field is absent when building and classifying", () => {
		const bare = {
			id: "r",
			name: "n",
			regex: "x",
			precision: "normal",
			enabled: true,
		} as unknown as SmartSelectionRule;
		expect(ruleRunsCode(bare)).toBe(false);
		const out = buildRulesExportFile([bare], "all");
		expect(out.schemaVersion).toBeLessThanOrEqual(RULES_EXPORT_SCHEMA_VERSION);
	});

	it("rejects a non-object top level, a wrong kind, and a missing rules array", () => {
		expect(parseRulesExportFile("null").error).toMatch(/does not contain/);
		expect(parseRulesExportFile("3").error).toMatch(/does not contain/);
		expect(parseRulesExportFile(JSON.stringify({ kind: "nope" })).error).toMatch(/not a Smart Selection/);
		expect(parseRulesExportFile(JSON.stringify({ kind: RULES_EXPORT_KIND, schemaVersion: 1 })).error).toMatch(
			/does not contain any rules/,
		);
	});
});
