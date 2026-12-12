import test from "node:test";
import assert from "node:assert/strict";
import { buildSplitDiffRows, computeLineDiff, parseUnifiedDiff } from "../src/utils/unifiedDiff.ts";

test("parseUnifiedDiff parses hunks and tracks old/new line numbers", () => {
  const raw = [
    "diff --git a/src/a.ts b/src/a.ts",
    "index 1111111..2222222 100644",
    "--- a/src/a.ts",
    "+++ b/src/a.ts",
    "@@ -10,4 +10,5 @@ function demo() {",
    " const a = 1;",
    "-const b = 2;",
    "+const b = 3;",
    "+const c = 4;",
    " return a + b;",
  ].join("\n");

  const parsed = parseUnifiedDiff(raw);
  assert.equal(parsed.length, 6);
  assert.equal(parsed[0].kind, "hunk");
  assert.deepEqual(parsed[1], { kind: "context", oldLine: 10, newLine: 10, text: "const a = 1;" });
  assert.deepEqual(parsed[2], { kind: "del", oldLine: 11, newLine: null, text: "const b = 2;" });
  assert.deepEqual(parsed[3], { kind: "add", oldLine: null, newLine: 11, text: "const b = 3;" });
  assert.deepEqual(parsed[4], { kind: "add", oldLine: null, newLine: 12, text: "const c = 4;" });
  assert.deepEqual(parsed[5], { kind: "context", oldLine: 12, newLine: 13, text: "return a + b;" });

  const split = buildSplitDiffRows(parsed);
  assert.equal(split.length, 5);
  assert.equal(split[0].type, "hunk");
  assert.equal(split[2].left?.kind, "del");
  assert.equal(split[2].right?.kind, "add");
  assert.equal(split[3].left?.kind, "empty");
  assert.equal(split[3].right?.kind, "add");
});

test("computeLineDiff only marks edited lines in a large file (not the entire file)", () => {
  const oldLines = Array.from({ length: 500 }, (_, i) => `line ${i + 1}`);
  const newLines = [...oldLines];
  newLines[249] = "line 250 UPDATED";
  newLines.splice(250, 0, "line 250.5 INSERTED");

  const diff = computeLineDiff(`${oldLines.join("\n")}\n`, `${newLines.join("\n")}\n`, 3);
  assert.equal(diff.isNewFile, false);
  assert.equal(diff.additions, 2);
  assert.equal(diff.deletions, 1);
  // 1 hunk header + 3 context before + 1 del + 2 add + 3 context after = 10 lines
  assert.equal(diff.lines.length, 10);
  assert.equal(diff.lines[0].kind, "hunk");
  assert.equal(diff.lines[0].text, "@@ -247,7 +247,8 @@");
  assert.deepEqual(diff.lines[1], { kind: "context", oldLine: 247, newLine: 247, text: "line 247" });
  assert.deepEqual(diff.lines[4], { kind: "del", oldLine: 250, newLine: null, text: "line 250" });
  assert.deepEqual(diff.lines[5], { kind: "add", oldLine: null, newLine: 250, text: "line 250 UPDATED" });
  assert.deepEqual(diff.lines[6], { kind: "add", oldLine: null, newLine: 251, text: "line 250.5 INSERTED" });
  assert.deepEqual(diff.lines[7], { kind: "context", oldLine: 251, newLine: 252, text: "line 251" });

  const split = buildSplitDiffRows(diff.lines);
  assert.equal(split[0].type, "hunk");
  assert.equal(split[1].left?.kind, "context");
  assert.equal(split[1].right?.kind, "context");
  assert.equal(split[4].left?.kind, "del");
  assert.equal(split[4].right?.kind, "add");
  assert.equal(split[5].left?.kind, "empty");
  assert.equal(split[5].right?.kind, "add");
});

test("computeLineDiff produces separate hunks for distant edits in a 1500-line file", () => {
  const oldLines = Array.from({ length: 1500 }, (_, i) => `row_${i + 1}`);
  const newLines = [...oldLines];
  newLines[19] = "row_20_edited";
  newLines[1449] = "row_1450_edited";

  const diff = computeLineDiff(oldLines.join("\n"), newLines.join("\n"), 3);
  assert.equal(diff.additions, 2);
  assert.equal(diff.deletions, 2);

  const hunks = diff.lines.filter((l) => l.kind === "hunk");
  assert.equal(hunks.length, 2);
  assert.equal(hunks[0].text, "@@ -17,7 +17,7 @@");
  assert.equal(hunks[1].text, "@@ -1447,7 +1447,7 @@");
});

test("computeLineDiff handles new file, deleted file, and CRLF-only changes", () => {
  const created = computeLineDiff(null, "alpha\nbeta\n");
  assert.equal(created.isNewFile, true);
  assert.equal(created.additions, 2);
  assert.equal(created.deletions, 0);
  assert.equal(created.lines[0].text, "@@ -0,0 +1,2 @@");

  const emptied = computeLineDiff("alpha\nbeta\n", "");
  assert.equal(emptied.isNewFile, false);
  assert.equal(emptied.additions, 0);
  assert.equal(emptied.deletions, 2);
  assert.equal(emptied.lines[0].text, "@@ -1,2 +0,0 @@");

  const crlfOnly = computeLineDiff("a\r\nb\r\n", "a\nb\n");
  assert.equal(crlfOnly.additions, 0);
  assert.equal(crlfOnly.deletions, 0);
  assert.equal(crlfOnly.lines.length, 0);
  assert.equal(crlfOnly.hasLineEndingOnlyChange, true);

  const crlfEdit = computeLineDiff("a\r\nb\r\nc\r\n", "a\nB\nc\n");
  assert.equal(crlfEdit.additions, 1);
  assert.equal(crlfEdit.deletions, 1);
});
