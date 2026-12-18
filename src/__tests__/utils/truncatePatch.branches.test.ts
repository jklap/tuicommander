import { describe, expect, it } from "vitest";
import { truncatePatch } from "../../utils/truncatePatch";

describe("truncatePatch edge shapes", () => {
	it("handles a patch that starts at a hunk header with no diff --git header", () => {
		const patch = ["@@ -1,3 +1,3 @@ fn", " a", "-b", "+c", "@@ -10,2 +10,2 @@", " x", " y"].join("\n");
		const result = truncatePatch(patch, 3);
		expect(result.hiddenLines).toBe(2);
		expect(result.patch.startsWith("@@ -1,3 +1,3 @@ fn")).toBe(true);
		expect(result.patch).not.toContain("@@ -10,2");
	});

	it("keeps a no-newline marker attached to the surviving line", () => {
		const patch = [
			"diff --git a/f b/f",
			"@@ -1,3 +1,3 @@",
			" a",
			"-b",
			"\\ No newline at end of file",
			"+c",
			" d",
		].join("\n");
		const result = truncatePatch(patch, 2);
		expect(result.patch).toContain("-b\n\\ No newline at end of file");
		expect(result.hiddenLines).toBe(2);
	});

	it("treats a no-newline marker before any hunk as header text", () => {
		const patch = ["\\ No newline at end of file", "@@ -1,2 +1,2 @@", " a", " b", " c"].join("\n");
		const result = truncatePatch(patch, 1);
		expect(result.patch.split("\n")[0]).toBe("\\ No newline at end of file");
		expect(result.hiddenLines).toBe(2);
	});

	it("treats a no-newline marker right after an empty hunk header as header text", () => {
		const patch = [
			"diff --git a/f b/f",
			"@@ -1,0 +1,0 @@",
			"\\ No newline at end of file",
			"@@ -5,2 +5,2 @@",
			" a",
			" b",
		].join("\n");
		const result = truncatePatch(patch, 1);
		expect(result.patch).toContain("\\ No newline at end of file");
		expect(result.hiddenLines).toBe(1);
	});

	it("rewrites counts for a hunk cut mid-way, counting context lines on both sides", () => {
		const patch = ["diff --git a/f b/f", "@@ -3,5 +3,5 @@ ctx", " a", "-b", "+c", " d", " e"].join("\n");
		const result = truncatePatch(patch, 3);
		expect(result.patch).toContain("@@ -3,2 +3,2 @@ ctx");
	});
});
