/**
 * Markdown LaTeX math preprocessing & streaming-split helpers.
 *
 * `remark-math` (configured with `singleDollarTextMath: false`) natively parses:
 * - Multi-line display math blocks (`$$\n...\n$$`)
 * - Inline double-dollar math (`$$...$$`)
 * - Fenced ` ```math ` code blocks (via `rehype-katex`)
 *
 * `preprocessMarkdownMath` normalizes additional LaTeX forms emitted by users
 * and LLMs while strictly preserving fenced code blocks, inline code spans,
 * URLs, and currency/shell-variable dollar signs (e.g. `$5 and $10`, `$HOME`):
 * - Block `\[ ... \]` (single-line or multi-line) -> `$$\n...\n$$`
 * - Standalone single-line `$$ ... $$` -> `$$\n...\n$$` (display mode)
 * - Multi-line `$$ <expr> ... <expr> $$` -> `$$\n<expr> ... <expr>\n$$`
 * - Inline `\( ... \)` -> `$$...$$`
 * - Inline `$ ... $` (Pandoc currency-safe rules) -> `$$...$$`
 */

function countPrecedingBackslashes(text: string, index: number): number {
  let count = 0;
  for (let i = index - 1; i >= 0 && text[i] === "\\"; i -= 1) {
    count += 1;
  }
  return count;
}

function isEscaped(text: string, index: number): boolean {
  return countPrecedingBackslashes(text, index) % 2 === 1;
}

function wrapInlineMath(expr: string): string {
  const prefix = expr.startsWith("$") ? " " : "";
  const suffix = expr.endsWith("$") ? " " : "";
  return `$$${prefix}${expr}${suffix}$$`;
}

/**
 * Find the matching closing run of `tickLen` backticks starting from `from`.
 * Returns the start index of the closing run, or -1 if unclosed.
 */
function findClosingBackticks(text: string, from: number, tickLen: number): number {
  let i = from;
  while (i < text.length) {
    if (text[i] === "`") {
      let run = 0;
      while (i + run < text.length && text[i + run] === "`") {
        run += 1;
      }
      if (run === tickLen) {
        return i;
      }
      i += run;
    } else {
      i += 1;
    }
  }
  return -1;
}

/**
 * Find the next unescaped `\]` (backslash not itself escaped) at or after `from`.
 * Returns the index of the backslash, or -1 if not found.
 */
function findUnescapedBracketClose(text: string, from: number): number {
  for (let i = from; i < text.length - 1; i += 1) {
    if (text[i] === "\\" && text[i + 1] === "]" && !isEscaped(text, i)) {
      return i;
    }
  }
  return -1;
}

/**
 * Find the next unescaped `\)` at or after `from`.
 * Returns the index of the backslash, or -1 if not found.
 */
function findUnescapedParenClose(text: string, from: number): number {
  for (let i = from; i < text.length - 1; i += 1) {
    if (text[i] === "\\" && text[i + 1] === ")" && !isEscaped(text, i)) {
      return i;
    }
  }
  return -1;
}

/**
 * Find the next unescaped `$$` at or after `from`.
 * Returns the index of the first `$`, or -1 if not found.
 */
function findUnescapedDoubleDollar(text: string, from: number): number {
  for (let i = from; i < text.length - 1; i += 1) {
    if (text[i] === "$" && text[i + 1] === "$" && !isEscaped(text, i)) {
      return i;
    }
  }
  return -1;
}

/**
 * Extract leading blockquote markers (`> `) and indentation from a line.
 */
function splitLinePrefix(line: string): { prefix: string; rest: string } {
  const match = /^((?:[ \t]*>[ \t]?)*[ \t]*)/.exec(line);
  const prefix = match ? match[1] : "";
  return { prefix, rest: line.slice(prefix.length) };
}

/**
 * Check whether `rest` (with prefix already stripped) opens a fenced code block.
 */
function parseFenceOpen(rest: string): { char: string; len: number } | null {
  const match = /^(`{3,}|~{3,})/.exec(rest);
  if (!match) return null;
  const char = match[1][0];
  const len = match[1].length;
  // CommonMark: backtick info strings cannot contain backticks.
  if (char === "`" && rest.slice(len).includes("`")) {
    return null;
  }
  return { char, len };
}

function isFenceClose(rest: string, fenceChar: string, fenceLen: number): boolean {
  const match = /^(`{3,}|~{3,})[ \t]*$/.exec(rest);
  return Boolean(match && match[1][0] === fenceChar && match[1].length >= fenceLen);
}

/**
 * Check if a line inside an open `$$` display math block closes it.
 * Returns the index of the closing `$$` in `rest`, or -1 if not closed on this line.
 */
function findClosingDisplayDollarOnLine(rest: string): number {
  const trimmedEnd = rest.trimEnd();
  if (trimmedEnd.length < 2) return -1;
  const candidate = trimmedEnd.length - 2;
  if (
    trimmedEnd[candidate] === "$" &&
    trimmedEnd[candidate + 1] === "$" &&
    !isEscaped(trimmedEnd, candidate)
  ) {
    return candidate;
  }
  return -1;
}

/**
 * Scan ahead from `startIdx` to see if there is a closing `$$` line (not inside a code fence).
 */
function hasClosingDisplayDollarAhead(lines: string[], startIdx: number): boolean {
  for (let i = startIdx; i < lines.length; i += 1) {
    const { rest } = splitLinePrefix(lines[i]);
    if (findClosingDisplayDollarOnLine(rest) !== -1) {
      return true;
    }
  }
  return false;
}

/**
 * Scan ahead from `startIdx` to see if there is a closing `\]` before any fenced code block.
 */
function hasClosingBracketAhead(lines: string[], startIdx: number): boolean {
  for (let i = startIdx; i < lines.length; i += 1) {
    const { rest } = splitLinePrefix(lines[i]);
    if (parseFenceOpen(rest)) {
      return false;
    }
    if (findUnescapedBracketClose(rest, 0) !== -1) {
      return true;
    }
  }
  return false;
}

/**
 * Find the index of an unclosed `\[` on a single line (skipping inline code spans & URLs).
 * Returns -1 if there is no unclosed `\[` on this line.
 */
function findUnclosedBracketOpenOnLine(rest: string): number {
  let i = 0;
  while (i < rest.length) {
    if (rest[i] === "`" && !isEscaped(rest, i)) {
      let run = 0;
      while (i + run < rest.length && rest[i + run] === "`") run += 1;
      const close = findClosingBackticks(rest, i + run, run);
      i = close !== -1 ? close + run : i + run;
      continue;
    }
    if (rest.startsWith("http://", i) || rest.startsWith("https://", i)) {
      while (i < rest.length && !/[\s)>\]"']/.test(rest[i])) i += 1;
      continue;
    }
    if (rest[i] === "\\" && rest[i + 1] === "[" && !isEscaped(rest, i)) {
      const close = findUnescapedBracketClose(rest, i + 2);
      if (close === -1) {
        return i;
      }
      i = close + 2;
      continue;
    }
    i += 1;
  }
  return -1;
}

/**
 * Transform inline math delimiters (`$...$`, `\(...\)`, and same-line `\[...\]`)
 * on a non-code, non-display-block line while preserving inline code spans,
 * URLs, and currency/shell-variable dollar signs.
 */
function transformInlineMath(text: string, linePrefix: string): string {
  let out = "";
  let i = 0;

  while (i < text.length) {
    // 1. Preserve inline code spans verbatim
    if (text[i] === "`" && !isEscaped(text, i)) {
      let tickLen = 0;
      while (i + tickLen < text.length && text[i + tickLen] === "`") {
        tickLen += 1;
      }
      const closeIdx = findClosingBackticks(text, i + tickLen, tickLen);
      if (closeIdx !== -1) {
        out += text.slice(i, closeIdx + tickLen);
        i = closeIdx + tickLen;
      } else {
        out += text.slice(i, i + tickLen);
        i += tickLen;
      }
      continue;
    }

    // 2. Preserve http(s) URLs verbatim (avoids matching `$` inside URLs)
    if (text.startsWith("http://", i) || text.startsWith("https://", i)) {
      let j = i;
      while (j < text.length && !/[\s)>\]"']/.test(text[j])) {
        j += 1;
      }
      out += text.slice(i, j);
      i = j;
      continue;
    }

    // 3. Same-line display math `\[ ... \]`
    if (text[i] === "\\" && text[i + 1] === "[" && !isEscaped(text, i)) {
      const closeIdx = findUnescapedBracketClose(text, i + 2);
      if (closeIdx !== -1) {
        const inner = text.slice(i + 2, closeIdx).trim();
        if (inner.length > 0) {
          const hasBefore = out.trim().length > 0;
          if (hasBefore) {
            out = `${out.trimEnd()}\n${linePrefix}`;
          }
          out += `$$\n${linePrefix}${inner}\n${linePrefix}$$`;
          const restAfter = text.slice(closeIdx + 2);
          if (restAfter.trim().length > 0) {
            out += `\n${linePrefix}`;
            i = closeIdx + 2;
            while (i < text.length && (text[i] === " " || text[i] === "\t")) {
              i += 1;
            }
          } else {
            i = text.length;
          }
          continue;
        }
      }
    }

    // 4. Inline LaTeX math `\( ... \)`
    if (text[i] === "\\" && text[i + 1] === "(" && !isEscaped(text, i)) {
      const closeIdx = findUnescapedParenClose(text, i + 2);
      if (closeIdx !== -1) {
        const inner = text.slice(i + 2, closeIdx).trim();
        if (inner.length > 0) {
          out += wrapInlineMath(inner);
          i = closeIdx + 2;
          continue;
        }
      }
    }

    // 5. Existing inline `$$ ... $$` — keep verbatim
    if (text[i] === "$" && text[i + 1] === "$" && !isEscaped(text, i)) {
      const closeIdx = findUnescapedDoubleDollar(text, i + 2);
      if (closeIdx !== -1) {
        out += text.slice(i, closeIdx + 2);
        i = closeIdx + 2;
      } else {
        out += "$$";
        i += 2;
      }
      continue;
    }

    // 6. Single-dollar inline math `$ ... $` (Pandoc currency-safe rules)
    if (text[i] === "$" && text[i + 1] !== "$" && !isEscaped(text, i)) {
      if (i + 1 < text.length && !/\s/.test(text[i + 1])) {
        let j = i + 1;
        let matchedEnd = -1;
        while (j < text.length) {
          if (text[j] === "\\") {
            j += 2;
            continue;
          }
          if (text[j] === "`") {
            // Do not cross an unescaped backtick (protects inline code spans)
            break;
          }
          if (text[j] === "$") {
            if (text[j + 1] === "$") {
              break;
            }
            const charBefore = text[j - 1];
            const charAfter = j + 1 < text.length ? text[j + 1] : "";
            if (j > i + 1 && !/\s/.test(charBefore) && !/[0-9]/.test(charAfter)) {
              matchedEnd = j;
            }
            // Bail out on the first unescaped `$` whether valid or invalid so
            // currency pairs like `$5, $10, and $x$` do not merge into one span.
            break;
          }
          j += 1;
        }

        if (matchedEnd !== -1) {
          const inner = text.slice(i + 1, matchedEnd);
          out += wrapInlineMath(inner);
          i = matchedEnd + 1;
          continue;
        }
      }
    }

    out += text[i];
    i += 1;
  }

  return out;
}

/**
 * Preprocess Markdown content so that all standard LaTeX math delimiters
 * (`$...$`, `$$...$$`, `\(...\)`, `\[...\]`) render accurately via
 * `remark-math` (`singleDollarTextMath: false`) + `rehype-katex`.
 */
export function preprocessMarkdownMath(markdown: string): string {
  if (
    !markdown ||
    (!markdown.includes("$") && !markdown.includes("\\(") && !markdown.includes("\\["))
  ) {
    return markdown;
  }

  const normalized = markdown.includes("\r") ? markdown.replace(/\r\n?/g, "\n") : markdown;
  const lines = normalized.split("\n");
  const output: string[] = [];

  let inFence: { char: string; len: number } | null = null;
  let inDisplayDollar: { prefix: string } | null = null;
  let inDisplayBracket: { prefix: string } | null = null;

  for (let idx = 0; idx < lines.length; idx += 1) {
    const line = lines[idx];
    const { prefix, rest } = splitLinePrefix(line);

    // 1. Inside fenced code block
    if (inFence) {
      output.push(line);
      if (isFenceClose(rest, inFence.char, inFence.len)) {
        inFence = null;
      }
      continue;
    }

    // 2. Inside multi-line `$$ ... $$` display math block
    if (inDisplayDollar) {
      const closeIdx = findClosingDisplayDollarOnLine(rest);
      if (closeIdx !== -1) {
        const before = rest.slice(0, closeIdx).trimEnd();
        if (before.length > 0) {
          output.push(`${prefix}${before}`);
        }
        output.push(`${inDisplayDollar.prefix}$$`);
        inDisplayDollar = null;
      } else {
        output.push(line);
      }
      continue;
    }

    // 3. Inside multi-line `\[ ... \]` display math block
    if (inDisplayBracket) {
      const closeIdx = findUnescapedBracketClose(rest, 0);
      if (closeIdx !== -1) {
        const before = rest.slice(0, closeIdx).trimEnd();
        const after = rest.slice(closeIdx + 2).trimStart();
        if (before.length > 0) {
          output.push(`${prefix}${before}`);
        }
        output.push(`${inDisplayBracket.prefix}$$`);
        const savedPrefix = inDisplayBracket.prefix;
        inDisplayBracket = null;
        if (after.length > 0) {
          output.push(`${savedPrefix}${transformInlineMath(after, savedPrefix)}`);
        }
      } else {
        output.push(line);
      }
      continue;
    }

    // 4. Opening a fenced code block
    const fence = parseFenceOpen(rest);
    if (fence) {
      inFence = fence;
      output.push(line);
      continue;
    }

    // 5. Display math starting with `$$` at start of line
    if (rest.startsWith("$$")) {
      const trimmedEnd = rest.trimEnd();
      if (trimmedEnd === "$$") {
        // Pure opening `$$` on its own line
        inDisplayDollar = { prefix };
        output.push(line);
        continue;
      }
      const closeIdx = findUnescapedDoubleDollar(trimmedEnd, 2);
      if (closeIdx !== -1 && closeIdx === trimmedEnd.length - 2) {
        // Standalone single-line `$$ <expr> $$` -> multi-line display math
        const inner = trimmedEnd.slice(2, closeIdx).trim();
        if (inner.length > 0) {
          output.push(`${prefix}$$`);
          output.push(`${prefix}${inner}`);
          output.push(`${prefix}$$`);
          continue;
        }
      } else if (closeIdx === -1 && hasClosingDisplayDollarAhead(lines, idx + 1)) {
        // Multi-line `$$ <expr>\n...\n$$`
        inDisplayDollar = { prefix };
        output.push(`${prefix}$$`);
        output.push(`${prefix}${rest.slice(2).trimStart()}`);
        continue;
      }
    }

    // 6. Multi-line `\[ ... \]` (either at start of line or trailing after text)
    const unclosedBracketIdx = findUnclosedBracketOpenOnLine(rest);
    if (unclosedBracketIdx !== -1 && hasClosingBracketAhead(lines, idx + 1)) {
      const before = rest.slice(0, unclosedBracketIdx).trimEnd();
      const after = rest.slice(unclosedBracketIdx + 2).trimStart();
      if (before.length > 0) {
        output.push(`${prefix}${transformInlineMath(before, prefix)}`);
      }
      inDisplayBracket = { prefix };
      output.push(`${prefix}$$`);
      if (after.length > 0) {
        output.push(`${prefix}${after}`);
      }
      continue;
    }

    // 7. Regular line: transform inline math delimiters
    output.push(`${prefix}${transformInlineMath(rest, prefix)}`);
  }

  return output.join("\n");
}

/**
 * Split streaming markdown into an already-complete `stable` region and the
 * in-progress `tail`. The split happens at the LAST blank-line (`\n\n`) that is
 * NOT inside an unclosed fenced code block (``` / ~~~) or display math block
 * (`$$ ... $$` / `\[ ... \]`), so re-parsing the (short) tail every chunk
 * avoids O(N^2) full-document re-parsing without breaking multi-line blocks.
 */
export function splitMarkdownForStreaming(text: string): { stable: string; tail: string } {
  const lines = text.split("\n");
  let inFence: { char: string; len: number } | null = null;
  let inDisplayDollar = false;
  let inDisplayBracket = false;
  let boundary = -1;

  for (let idx = 0; idx < lines.length; idx += 1) {
    const raw = lines[idx];
    const { rest } = splitLinePrefix(raw);

    if (inFence) {
      if (isFenceClose(rest, inFence.char, inFence.len)) {
        inFence = null;
      }
      continue;
    }

    if (inDisplayDollar) {
      if (findClosingDisplayDollarOnLine(rest) !== -1) {
        inDisplayDollar = false;
      }
      continue;
    }

    if (inDisplayBracket) {
      if (findUnescapedBracketClose(rest, 0) !== -1) {
        inDisplayBracket = false;
      }
      continue;
    }

    const fence = parseFenceOpen(rest);
    if (fence) {
      inFence = fence;
      continue;
    }

    if (rest.startsWith("$$")) {
      const trimmedEnd = rest.trimEnd();
      if (trimmedEnd === "$$" || findUnescapedDoubleDollar(trimmedEnd, 2) === -1) {
        inDisplayDollar = true;
        continue;
      }
    }

    if (findUnclosedBracketOpenOnLine(rest) !== -1) {
      inDisplayBracket = true;
      continue;
    }

    if (idx > 0 && raw.trim() === "") {
      boundary = idx;
    }
  }

  if (boundary > 0 && boundary < lines.length) {
    return {
      stable: lines.slice(0, boundary).join("\n"),
      tail: lines.slice(boundary + 1).join("\n"),
    };
  }
  return { stable: "", tail: text };
}
