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

const HUNK_HEADER_RE = /^@@\s+-(\d+)(?:,(\d+))?\s+\+(\d+)(?:,(\d+))?\s+@@(.*)$/;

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
