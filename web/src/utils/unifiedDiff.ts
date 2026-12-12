export type DiffLineKind = "context" | "add" | "del" | "hunk" | "meta";

export interface ParsedDiffLine {
  kind: DiffLineKind;
  oldLine: number | null;
  newLine: number | null;
  text: string;
}

export interface SplitDiffCell {
  kind: "context" | "add" | "del" | "empty";
  lineNumber: number | null;
  text: string;
}

export interface SplitDiffRow {
  type: "hunk" | "pair";
  hunkHeader?: string;
  left?: SplitDiffCell;
  right?: SplitDiffCell;
}

export interface ComputedTextDiff {
  lines: ParsedDiffLine[];
  additions: number;
  deletions: number;
  isNewFile: boolean;
  hasLineEndingOnlyChange: boolean;
}

const HUNK_HEADER_RE = /^@@\s+-(\d+)(?:,(\d+))?\s+\+(\d+)(?:,(\d+))?\s+@@(.*)$/;
const MAX_MYERS_D = 2000;

interface DiffOp {
  tag: " " | "-" | "+";
  text: string;
}

function splitDiffLines(text: string): string[] {
  if (!text) return [];
  const normalized = text.replace(/\r\n/g, "\n");
  const lines = normalized.split("\n");
  // Drop the single trailing empty entry produced by a final newline
  if (lines.length > 0 && lines[lines.length - 1] === "") {
    lines.pop();
  }
  return lines;
}

/**
 * Compute minimal line-level edit operations between `a` and `b` using
 * Myers O(ND) diff algorithm. Falls back to replace-block if edit distance
 * exceeds MAX_MYERS_D.
 */
function myersDiffLines(a: string[], b: string[]): DiffOp[] {
  const n = a.length;
  const m = b.length;
  if (n === 0 && m === 0) return [];
  if (n === 0) return b.map((text) => ({ tag: "+", text }));
  if (m === 0) return a.map((text) => ({ tag: "-", text }));

  const maxD = Math.min(n + m, MAX_MYERS_D);
  const offset = maxD;
  const v = new Int32Array(2 * maxD + 1);
  const trace: Int32Array[] = [];
  let foundD = -1;

  outer: for (let d = 0; d <= maxD; d += 1) {
    for (let k = -d; k <= d; k += 2) {
      let x: number;
      if (k === -d || (k !== d && v[offset + k - 1] < v[offset + k + 1])) {
        x = v[offset + k + 1];
      } else {
        x = v[offset + k - 1] + 1;
      }
      let y = x - k;
      while (x < n && y < m && a[x] === b[y]) {
        x += 1;
        y += 1;
      }
      v[offset + k] = x;
      if (x === n && y === m) {
        foundD = d;
        break outer;
      }
    }
    // Store only active diagonals [-d..d] (length 2*d + 1)
    const snap = new Int32Array(2 * d + 1);
    for (let k = -d; k <= d; k += 2) {
      snap[k + d] = v[offset + k];
    }
    trace.push(snap);
  }

  if (foundD < 0) {
    // Edit distance exceeded MAX_MYERS_D — fall back to replacing the trimmed region
    const fallback: DiffOp[] = [];
    for (const text of a) fallback.push({ tag: "-", text });
    for (const text of b) fallback.push({ tag: "+", text });
    return fallback;
  }

  const revOps: DiffOp[] = [];
  let x = n;
  let y = m;

  for (let d = foundD; d > 0; d -= 1) {
    const prev = trace[d - 1];
    const prevOffset = d - 1;
    const k = x - y;

    const prevK =
      k === -d || (k !== d && prev[k - 1 + prevOffset] < prev[k + 1 + prevOffset])
        ? k + 1
        : k - 1;
    const prevX = prev[prevK + prevOffset];
    const prevY = prevX - prevK;

    while (x > prevX && y > prevY) {
      revOps.push({ tag: " ", text: a[x - 1] });
      x -= 1;
      y -= 1;
    }

    if (x === prevX) {
      revOps.push({ tag: "+", text: b[y - 1] });
      y -= 1;
    } else {
      revOps.push({ tag: "-", text: a[x - 1] });
      x -= 1;
    }
  }

  while (x > 0 && y > 0) {
    revOps.push({ tag: " ", text: a[x - 1] });
    x -= 1;
    y -= 1;
  }

  revOps.reverse();
  return revOps;
}

/**
 * Compute a real line-level diff with unified hunk grouping from raw `oldText`
 * and `newText` (as sent by ACP tool_call diff blocks).
 */
export function computeLineDiff(
  oldText: string | null | undefined,
  newText: string,
  contextLines = 3
): ComputedTextDiff {
  const isNewFile = oldText === null || oldText === undefined;
  const oldLines = isNewFile ? [] : splitDiffLines(oldText);
  const newLines = splitDiffLines(newText);

  if (oldLines.length === 0 && newLines.length === 0) {
    return {
      lines: [],
      additions: 0,
      deletions: 0,
      isNewFile,
      hasLineEndingOnlyChange: !isNewFile && oldText !== newText,
    };
  }

  if (oldLines.length === 0) {
    const lines: ParsedDiffLine[] = [
      {
        kind: "hunk",
        oldLine: null,
        newLine: null,
        text: `@@ -0,0 +1,${newLines.length} @@`,
      },
      ...newLines.map(
        (text, idx): ParsedDiffLine => ({
          kind: "add",
          oldLine: null,
          newLine: idx + 1,
          text,
        })
      ),
    ];
    return {
      lines,
      additions: newLines.length,
      deletions: 0,
      isNewFile,
      hasLineEndingOnlyChange: false,
    };
  }

  if (newLines.length === 0) {
    const lines: ParsedDiffLine[] = [
      {
        kind: "hunk",
        oldLine: null,
        newLine: null,
        text: `@@ -1,${oldLines.length} +0,0 @@`,
      },
      ...oldLines.map(
        (text, idx): ParsedDiffLine => ({
          kind: "del",
          oldLine: idx + 1,
          newLine: null,
          text,
        })
      ),
    ];
    return {
      lines,
      additions: 0,
      deletions: oldLines.length,
      isNewFile: false,
      hasLineEndingOnlyChange: false,
    };
  }

  // Trim identical leading and trailing lines first for O(1)-ish single-region edits
  let prefix = 0;
  const minLen = Math.min(oldLines.length, newLines.length);
  while (prefix < minLen && oldLines[prefix] === newLines[prefix]) {
    prefix += 1;
  }

  let suffix = 0;
  while (
    suffix < oldLines.length - prefix &&
    suffix < newLines.length - prefix &&
    oldLines[oldLines.length - 1 - suffix] === newLines[newLines.length - 1 - suffix]
  ) {
    suffix += 1;
  }

  if (prefix + suffix === oldLines.length && prefix + suffix === newLines.length) {
    return {
      lines: [],
      additions: 0,
      deletions: 0,
      isNewFile: false,
      hasLineEndingOnlyChange: oldText !== newText,
    };
  }

  const midOld = oldLines.slice(prefix, oldLines.length - suffix);
  const midNew = newLines.slice(prefix, newLines.length - suffix);
  const midOps = myersDiffLines(midOld, midNew);

  const preKeep = Math.min(prefix, contextLines);
  const sufKeep = Math.min(suffix, contextLines);

  const compactOps: DiffOp[] = [];
  for (let i = prefix - preKeep; i < prefix; i += 1) {
    compactOps.push({ tag: " ", text: oldLines[i] });
  }
  for (const op of midOps) {
    compactOps.push(op);
  }
  const sufStart = oldLines.length - suffix;
  for (let i = 0; i < sufKeep; i += 1) {
    compactOps.push({ tag: " ", text: oldLines[sufStart + i] });
  }

  let additions = 0;
  let deletions = 0;
  const changedIndices: number[] = [];
  for (let i = 0; i < compactOps.length; i += 1) {
    const tag = compactOps[i].tag;
    if (tag === "+") {
      additions += 1;
      changedIndices.push(i);
    } else if (tag === "-") {
      deletions += 1;
      changedIndices.push(i);
    }
  }

  if (changedIndices.length === 0) {
    return {
      lines: [],
      additions: 0,
      deletions: 0,
      isNewFile: false,
      hasLineEndingOnlyChange: oldText !== newText,
    };
  }

  // Group changed indices into hunks with `contextLines` of surrounding context
  const hunks: Array<[number, number]> = [];
  for (const idx of changedIndices) {
    const start = Math.max(0, idx - contextLines);
    const end = Math.min(compactOps.length, idx + contextLines + 1);
    const prev = hunks[hunks.length - 1];
    if (prev && start <= prev[1]) {
      prev[1] = Math.max(prev[1], end);
    } else {
      hunks.push([start, end]);
    }
  }

  // Precompute 1-based line numbers at each op position
  const baseLine = prefix - preKeep + 1;
  const oldPos = new Int32Array(compactOps.length + 1);
  const newPos = new Int32Array(compactOps.length + 1);
  let curOld = baseLine;
  let curNew = baseLine;
  for (let i = 0; i < compactOps.length; i += 1) {
    oldPos[i] = curOld;
    newPos[i] = curNew;
    const tag = compactOps[i].tag;
    if (tag === " ") {
      curOld += 1;
      curNew += 1;
    } else if (tag === "-") {
      curOld += 1;
    } else {
      curNew += 1;
    }
  }
  oldPos[compactOps.length] = curOld;
  newPos[compactOps.length] = curNew;

  const lines: ParsedDiffLine[] = [];
  for (const [start, end] of hunks) {
    const oStart = oldPos[start];
    const nStart = newPos[start];
    const oCount = oldPos[end] - oStart;
    const nCount = newPos[end] - nStart;
    lines.push({
      kind: "hunk",
      oldLine: null,
      newLine: null,
      text: `@@ -${oStart},${oCount} +${nStart},${nCount} @@`,
    });

    let oLine = oStart;
    let nLine = nStart;
    for (let i = start; i < end; i += 1) {
      const op = compactOps[i];
      if (op.tag === " ") {
        lines.push({ kind: "context", oldLine: oLine, newLine: nLine, text: op.text });
        oLine += 1;
        nLine += 1;
      } else if (op.tag === "-") {
        lines.push({ kind: "del", oldLine: oLine, newLine: null, text: op.text });
        oLine += 1;
      } else {
        lines.push({ kind: "add", oldLine: null, newLine: nLine, text: op.text });
        nLine += 1;
      }
    }
  }

  return {
    lines,
    additions,
    deletions,
    isNewFile: false,
    hasLineEndingOnlyChange: false,
  };
}

/**
 * Parse standard git unified diff text into structured lines with accurate
 * old/new line numbers, stripping noisy file headers while keeping hunk markers.
 */
export function parseUnifiedDiff(unifiedDiff: string): ParsedDiffLine[] {
  if (!unifiedDiff) return [];
  const rawLines = unifiedDiff.replace(/\r\n/g, "\n").split("\n");
  // Drop trailing empty string after final newline
  if (rawLines.length > 0 && rawLines[rawLines.length - 1] === "") {
    rawLines.pop();
  }

  const out: ParsedDiffLine[] = [];
  let oldLine = 0;
  let newLine = 0;
  let inHunk = false;

  for (const line of rawLines) {
    const hunkMatch = HUNK_HEADER_RE.exec(line);
    if (hunkMatch) {
      inHunk = true;
      oldLine = Number.parseInt(hunkMatch[1], 10);
      newLine = Number.parseInt(hunkMatch[3], 10);
      out.push({
        kind: "hunk",
        oldLine: null,
        newLine: null,
        text: line,
      });
      continue;
    }

    if (!inHunk) {
      // Skip git header lines (diff --git, index, ---, +++, new file mode, etc.)
      if (
        line.startsWith("diff --git ") ||
        line.startsWith("index ") ||
        line.startsWith("--- ") ||
        line.startsWith("+++ ") ||
        line.startsWith("new file mode ") ||
        line.startsWith("deleted file mode ") ||
        line.startsWith("old mode ") ||
        line.startsWith("new mode ") ||
        line.startsWith("similarity index ") ||
        line.startsWith("rename from ") ||
        line.startsWith("rename to ")
      ) {
        continue;
      }
      continue;
    }

    if (line.startsWith("\\ No newline at end of file")) {
      out.push({
        kind: "meta",
        oldLine: null,
        newLine: null,
        text: line,
      });
      continue;
    }

    if (line.startsWith("+")) {
      out.push({
        kind: "add",
        oldLine: null,
        newLine,
        text: line.slice(1),
      });
      newLine += 1;
    } else if (line.startsWith("-")) {
      out.push({
        kind: "del",
        oldLine,
        newLine: null,
        text: line.slice(1),
      });
      oldLine += 1;
    } else if (line.startsWith(" ")) {
      out.push({
        kind: "context",
        oldLine,
        newLine,
        text: line.slice(1),
      });
      oldLine += 1;
      newLine += 1;
    } else {
      out.push({
        kind: "context",
        oldLine,
        newLine,
        text: line,
      });
      oldLine += 1;
      newLine += 1;
    }
  }

  return out;
}

/**
 * Pair consecutive deletion and addition blocks side-by-side for Split Diff view.
 */
export function buildSplitDiffRows(lines: ParsedDiffLine[]): SplitDiffRow[] {
  const rows: SplitDiffRow[] = [];
  let i = 0;

  while (i < lines.length) {
    const cur = lines[i];
    if (cur.kind === "hunk") {
      rows.push({ type: "hunk", hunkHeader: cur.text });
      i += 1;
      continue;
    }
    if (cur.kind === "meta") {
      i += 1;
      continue;
    }
    if (cur.kind === "context") {
      rows.push({
        type: "pair",
        left: { kind: "context", lineNumber: cur.oldLine, text: cur.text },
        right: { kind: "context", lineNumber: cur.newLine, text: cur.text },
      });
      i += 1;
      continue;
    }

    // Collect contiguous block of dels followed by adds
    const dels: ParsedDiffLine[] = [];
    const adds: ParsedDiffLine[] = [];
    while (i < lines.length && lines[i].kind === "del") {
      dels.push(lines[i]);
      i += 1;
    }
    while (i < lines.length && lines[i].kind === "add") {
      adds.push(lines[i]);
      i += 1;
    }

    const maxLen = Math.max(dels.length, adds.length);
    for (let k = 0; k < maxLen; k += 1) {
      const d = dels[k];
      const a = adds[k];
      rows.push({
        type: "pair",
        left: d
          ? { kind: "del", lineNumber: d.oldLine, text: d.text }
          : { kind: "empty", lineNumber: null, text: "" },
        right: a
          ? { kind: "add", lineNumber: a.newLine, text: a.text }
          : { kind: "empty", lineNumber: null, text: "" },
      });
    }
  }

  return rows;
}
