import assert from "node:assert/strict";
import test from "node:test";
import rehypeKatex from "rehype-katex";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";
import remarkParse from "remark-parse";
import remarkRehype from "remark-rehype";
import { unified } from "unified";
import {
  preprocessMarkdownMath,
  splitMarkdownForStreaming,
} from "../src/utils/markdownMath.ts";

interface HastElement {
  type: string;
  tagName?: string;
  properties?: { className?: string[] | string; [key: string]: unknown };
  children?: HastElement[];
  value?: string;
}

async function renderMathPipeline(markdown: string): Promise<{
  inlineCount: number;
  displayCount: number;
  errorCount: number;
  text: string;
  tree: HastElement;
}> {
  const processed = preprocessMarkdownMath(markdown);
  const processor = unified()
    .use(remarkParse)
    .use(remarkGfm)
    .use(remarkMath, { singleDollarTextMath: false })
    .use(remarkRehype)
    .use(rehypeKatex, { strict: "ignore", errorColor: "var(--danger-fg)" });

  const tree = (await processor.run(processor.parse(processed))) as unknown as HastElement;

  let inlineCount = 0;
  let displayCount = 0;
  let errorCount = 0;
  let text = "";

  function walk(node: HastElement, insideDisplay: boolean): void {
    if (node.type === "text" && typeof node.value === "string") {
      text += node.value;
    }
    const classes = Array.isArray(node.properties?.className)
      ? node.properties.className
      : typeof node.properties?.className === "string"
        ? node.properties.className.split(/\s+/)
        : [];

    const isDisplay = classes.includes("katex-display");
    if (isDisplay) {
      displayCount += 1;
    } else if (classes.includes("katex") && !insideDisplay) {
      inlineCount += 1;
    }
    if (classes.includes("katex-error")) {
      errorCount += 1;
    }

    if (node.children) {
      for (const child of node.children) {
        walk(child, insideDisplay || isDisplay);
      }
    }
  }

  walk(tree, false);
  return { inlineCount, displayCount, errorCount, text, tree };
}

test("inline single-dollar math renders cleanly", async () => {
  const res = await renderMathPipeline("质能方程 $E = mc^2$ 和复杂度 $O(n \\log n)$。");
  assert.equal(res.inlineCount, 2);
  assert.equal(res.displayCount, 0);
  assert.equal(res.errorCount, 0);
});

test("inline LaTeX \\(...\\) delimiters render cleanly", async () => {
  const res = await renderMathPipeline("We know \\(\\alpha + \\beta = \\gamma\\) holds.");
  assert.equal(res.inlineCount, 1);
  assert.equal(res.displayCount, 0);
  assert.equal(res.errorCount, 0);
});

test("standalone single-line $$...$$ renders as display math", async () => {
  const res = await renderMathPipeline("Formula:\n\n$$E = mc^2$$");
  assert.equal(res.displayCount, 1);
  assert.equal(res.inlineCount, 0);
  assert.equal(res.errorCount, 0);
});

test("multi-line $$...$$ (including content on opening/closing lines) renders as display math", async () => {
  const md = [
    "$$ \\begin{aligned}",
    "a &= b + c \\\\",
    "d &= e + f",
    "\\end{aligned} $$",
  ].join("\n");
  const res = await renderMathPipeline(md);
  assert.equal(res.displayCount, 1);
  assert.equal(res.inlineCount, 0);
  assert.equal(res.errorCount, 0);
});

test("block \\[...\\] single-line, multi-line, and mid-line render as display math", async () => {
  const single = await renderMathPipeline("\\[ \\int_0^\\infty e^{-x^2}\\,dx = \\frac{\\sqrt{\\pi}}{2} \\]");
  assert.equal(single.displayCount, 1);
  assert.equal(single.errorCount, 0);

  const multi = await renderMathPipeline(
    ["\\[", "A = \\begin{pmatrix}", "1 & 2 \\\\[4pt]", "3 & 4", "\\end{pmatrix}", "\\]"].join("\n")
  );
  assert.equal(multi.displayCount, 1);
  assert.equal(multi.errorCount, 0);

  const midLine = await renderMathPipeline("Therefore \\[a^2 + b^2 = c^2\\] completes the proof.");
  assert.equal(midLine.displayCount, 1);
  assert.equal(midLine.errorCount, 0);
});

test("fenced math code block renders as display math while latex code block stays code", async () => {
  const mathFence = await renderMathPipeline("```math\n\\sum_{i=1}^n i = \\frac{n(n+1)}{2}\n```");
  assert.equal(mathFence.displayCount, 1);
  assert.equal(mathFence.errorCount, 0);

  const latexFence = await renderMathPipeline("```latex\n$E = mc^2$\n\\[a+b\\]\n```");
  assert.equal(latexFence.displayCount, 0);
  assert.equal(latexFence.inlineCount, 0);
});

test("currency amounts, shell variables, URLs, and inline code are not misparsed as math", async () => {
  const currency = await renderMathPipeline("Costs $5 to $10, or $10-$20, and $50 (about $45).");
  assert.equal(currency.inlineCount, 0);
  assert.equal(currency.displayCount, 0);

  const mixed = await renderMathPipeline("Prices are $5, $10, and formula $x = 1$.");
  assert.equal(mixed.inlineCount, 1);
  assert.equal(mixed.displayCount, 0);

  const shellVars = await renderMathPipeline("Set $HOME and $PATH before running $O(n)$ check.");
  assert.equal(shellVars.inlineCount, 1);

  const inlineCode = await renderMathPipeline("Use `$x^2$` or `\\(a+b\\)` and price $5 with `foo($a)`.");
  assert.equal(inlineCode.inlineCount, 0);
  assert.equal(inlineCode.displayCount, 0);

  const url = await renderMathPipeline("See https://example.com/$a/$b for details.");
  assert.equal(url.inlineCount, 0);
});

test("escaped dollar inside math and Chinese text in \\text{} render cleanly", async () => {
  const escapedDollar = await renderMathPipeline("Amount $x = \\$5$ and trailing $y = \\$$.");
  assert.equal(escapedDollar.inlineCount, 2);
  assert.equal(escapedDollar.errorCount, 0);

  const cjk = await renderMathPipeline("$\\text{速度} = \\frac{\\text{距离}}{\\text{时间}}$");
  assert.equal(cjk.inlineCount, 1);
  assert.equal(cjk.errorCount, 0);
});

test("math inside GFM tables and blockquotes renders cleanly", async () => {
  const table = await renderMathPipeline(
    "| Expr | Form |\n| --- | --- |\n| $x^2$ | \\(y^2\\) |"
  );
  assert.equal(table.inlineCount, 2);
  assert.equal(table.errorCount, 0);

  const quote = await renderMathPipeline("> Euler:\n>\n> \\[e^{i\\pi} + 1 = 0\\]");
  assert.equal(quote.displayCount, 1);
  assert.equal(quote.errorCount, 0);
});

test("broken or streaming unclosed math fails gracefully without throwing", async () => {
  const broken = await renderMathPipeline("$\\frac{1}{$");
  assert.equal(broken.errorCount, 1);

  const unclosedBracket = "Streaming:\n\\[\n\\frac{a}{b";
  assert.equal(preprocessMarkdownMath(unclosedBracket), unclosedBracket);
});

test("splitMarkdownForStreaming does not split inside display math blocks or code fences", () => {
  const withDollarMath = [
    "Intro paragraph.",
    "",
    "$$",
    "a = 1",
    "",
    "b = 2",
    "$$",
  ].join("\n");
  const split1 = splitMarkdownForStreaming(withDollarMath);
  assert.equal(split1.stable, "Intro paragraph.");
  assert.equal(split1.tail, "$$\na = 1\n\nb = 2\n$$");

  const withBracketMath = [
    "Intro paragraph.",
    "",
    "\\[",
    "a = 1",
    "",
    "b = 2",
    "\\]",
  ].join("\n");
  const split2 = splitMarkdownForStreaming(withBracketMath);
  assert.equal(split2.stable, "Intro paragraph.");
  assert.equal(split2.tail, "\\[\na = 1\n\nb = 2\n\\]");

  const afterClosedMath = [
    "$$",
    "a = 1",
    "",
    "b = 2",
    "$$",
    "",
    "Next paragraph",
  ].join("\n");
  const split3 = splitMarkdownForStreaming(afterClosedMath);
  assert.equal(split3.stable, "$$\na = 1\n\nb = 2\n$$");
  assert.equal(split3.tail, "Next paragraph");
});
