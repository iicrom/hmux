import test from "node:test";
import assert from "node:assert/strict";
import { buildSplitDiffRows, parseUnifiedDiff } from "../src/utils/unifiedDiff.ts";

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
