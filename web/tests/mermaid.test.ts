import assert from "node:assert/strict";
import test from "node:test";
import {
  preprocessMarkdownMath,
  splitMarkdownForStreaming,
} from "../src/utils/markdownMath.ts";
import {
  MermaidSvgCache,
  buildMermaidConfig,
  extractMermaidErrorMessage,
  isMermaidLanguage,
  normalizeMermaidCode,
  parseSvgDimensions,
  scopeMermaidSvgIds,
} from "../src/utils/mermaid.ts";

test("isMermaidLanguage detects mermaid code blocks case-insensitively without false positives", () => {
  assert.equal(isMermaidLanguage("language-mermaid"), true);
  assert.equal(isMermaidLanguage("language-MERMAID"), true);
  assert.equal(isMermaidLanguage("hljs language-mermaid extra"), true);
  assert.equal(isMermaidLanguage("language-mermaidjs"), false);
  assert.equal(isMermaidLanguage("language-ts"), false);
  assert.equal(isMermaidLanguage(undefined), false);
  assert.equal(isMermaidLanguage(""), false);
});

test("normalizeMermaidCode strips BOM, normalizes CRLF, and trims outer whitespace", () => {
  assert.equal(
    normalizeMermaidCode("\uFEFF\r\n  flowchart TD\r\n  A --> B\r\n  "),
    "flowchart TD\n  A --> B"
  );
  assert.equal(normalizeMermaidCode("   \n\t  "), "");
});

test("buildMermaidConfig enforces strict security, suppressed error DOM, and theme polarity", () => {
  const light = buildMermaidConfig("light");
  const dark = buildMermaidConfig("dark");

  assert.equal(light.startOnLoad, false);
  assert.equal(light.securityLevel, "strict");
  assert.equal(light.suppressErrorRendering, true);
  assert.equal(light.theme, "base");
  assert.equal(light.themeVariables?.darkMode, false);

  assert.equal(dark.startOnLoad, false);
  assert.equal(dark.securityLevel, "strict");
  assert.equal(dark.suppressErrorRendering, true);
  assert.equal(dark.theme, "base");
  assert.equal(dark.themeVariables?.darkMode, true);
  assert.notEqual(light.themeVariables?.background, dark.themeVariables?.background);
});

test("scopeMermaidSvgIds rewrites all occurrences of the root SVG id prefix", () => {
  const svg =
    '<svg id="hmux-mmd-1"><style>#hmux-mmd-1 .node{fill:#fff}</style><marker id="hmux-mmd-1_arrow" /><path marker-end="url(#hmux-mmd-1_arrow)" /></svg>';
  const scoped = scopeMermaidSvgIds(svg, "hmux-mmd-1", "hmux-mmd-42");

  assert.equal(scoped.includes("hmux-mmd-1"), false);
  assert.equal(scoped.includes('id="hmux-mmd-42"'), true);
  assert.equal(scoped.includes("#hmux-mmd-42 .node"), true);
  assert.equal(scoped.includes('url(#hmux-mmd-42_arrow)'), true);
});

test("extractMermaidErrorMessage formats Error, Mermaid object errors, and trims long traces", () => {
  assert.equal(extractMermaidErrorMessage(new Error("Parse error on line 2")), "Parse error on line 2");
  assert.equal(
    extractMermaidErrorMessage({ str: "Lexical error on line 1.\nUnrecognized text." }),
    "Lexical error on line 1.\nUnrecognized text."
  );
  const longErr = ["L1", "L2", "L3", "L4", "L5", "L6"].join("\n");
  assert.equal(extractMermaidErrorMessage(longErr), "L1\nL2\nL3\nL4");
  assert.equal(extractMermaidErrorMessage(null), "未知渲染错误");
});

test("MermaidSvgCache separates themes and evicts least-recently-used entries", () => {
  const cache = new MermaidSvgCache(2);
  cache.set("light", "graph TD; A-->B", { svg: "<svg>light-1</svg>", renderId: "id-1" });
  cache.set("dark", "graph TD; A-->B", { svg: "<svg>dark-1</svg>", renderId: "id-2" });

  assert.equal(cache.size, 2);
  assert.equal(cache.get("light", "graph TD; A-->B")?.svg, "<svg>light-1</svg>");

  // Touching `light` refreshed its recency, so adding a 3rd entry evicts `dark`.
  cache.set("light", "graph LR; C-->D", { svg: "<svg>light-2</svg>", renderId: "id-3" });
  assert.equal(cache.size, 2);
  assert.equal(cache.get("dark", "graph TD; A-->B"), undefined);
  assert.equal(cache.get("light", "graph TD; A-->B")?.svg, "<svg>light-1</svg>");
  assert.equal(cache.get("light", "graph LR; C-->D")?.svg, "<svg>light-2</svg>");
});

test("parseSvgDimensions reads viewBox first and falls back to width/height attributes", () => {
  assert.deepEqual(
    parseSvgDimensions('<svg viewBox="0 0 640 320.5" width="100%"></svg>'),
    { width: 640, height: 320.5 }
  );
  assert.deepEqual(
    parseSvgDimensions('<svg width="400px" height="240px"></svg>'),
    { width: 400, height: 240 }
  );
  assert.equal(parseSvgDimensions("<svg></svg>"), null);
});

test("preprocessMarkdownMath preserves mermaid code fences verbatim including dollar signs", () => {
  const md = [
    "Architecture:",
    "",
    "```mermaid",
    "flowchart LR",
    '  A["Cost $5"] --> B["Total $10"]',
    "```",
    "",
    "And inline math $x + y = z$.",
  ].join("\n");

  const processed = preprocessMarkdownMath(md);
  assert.equal(processed.includes('  A["Cost $5"] --> B["Total $10"]'), true);
  assert.equal(processed.includes("$$x + y = z$$"), true);
});

test("splitMarkdownForStreaming never splits inside an open or blank-line-containing mermaid fence", () => {
  const streaming = [
    "Intro paragraph.",
    "",
    "```mermaid",
    "sequenceDiagram",
    "  Alice->>Bob: Hello",
    "",
    "  Bob-->>Alice: Hi",
  ].join("\n");

  const split = splitMarkdownForStreaming(streaming);
  assert.equal(split.stable, "Intro paragraph.");
  assert.equal(split.tail.startsWith("```mermaid"), true);
  assert.equal(split.tail.includes("Bob-->>Alice: Hi"), true);

  const completed = `${streaming}\n\`\`\`\n\nSummary paragraph.`;
  const splitDone = splitMarkdownForStreaming(completed);
  assert.equal(splitDone.stable.includes("```mermaid"), true);
  assert.equal(splitDone.stable.endsWith("```"), true);
  assert.equal(splitDone.tail, "Summary paragraph.");
});
