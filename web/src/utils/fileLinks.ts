import type { FilePreviewTarget, ToolCallData } from "../types/protocol";

const EXTERNAL_SCHEMES = new Set([
  "http",
  "https",
  "mailto",
  "tel",
  "data",
  "blob",
  "javascript",
  "about",
  "ftp",
  "ws",
  "wss",
  "conversation",
  "sidecar",
]);

function safeDecodeURIComponent(str: string): string {
  try {
    return decodeURIComponent(str);
  } catch {
    return str;
  }
}

export function getBasename(path: string): string {
  const cleaned = path.replace(/[\\/]+$/, "");
  if (!cleaned) return "/";
  const idx = Math.max(cleaned.lastIndexOf("/"), cleaned.lastIndexOf("\\"));
  return idx >= 0 ? cleaned.slice(idx + 1) || cleaned : cleaned;
}

export function getDirname(path: string): string | null {
  const cleaned = path.replace(/[\\/]+$/, "");
  if (!cleaned) return null;
  const idx = Math.max(cleaned.lastIndexOf("/"), cleaned.lastIndexOf("\\"));
  if (idx < 0) return null;
  if (idx === 0) return "/";
  return cleaned.slice(0, idx);
}

export function formatFileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function formatRelativePath(fullPath: string, baseDir?: string | null): string {
  if (!baseDir) return fullPath;
  const normBase = baseDir.replace(/\/+$/, "");
  if (!normBase) return fullPath;
  if (fullPath === normBase) return ".";
  if (fullPath.startsWith(`${normBase}/`)) {
    return fullPath.slice(normBase.length + 1);
  }
  return fullPath;
}

export interface ParsedLineRange {
  path: string;
  line?: number;
  endLine?: number;
}

/**
 * Strip `#L10-L20`, `#L10-20`, `#10`, `:10`, `:10-20`, or `:10:5` suffixes
 * from a file path or URI fragment.
 */
export function splitPathAndLineRange(raw: string): ParsedLineRange {
  let working = raw.trim();
  let line: number | undefined;
  let endLine: number | undefined;

  // 1. Check URL hash fragment first: #L10-L20, #L10-20, #L10, #10-20, #10
  const hashIdx = working.indexOf("#");
  if (hashIdx >= 0) {
    const fragment = working.slice(hashIdx + 1).trim();
    const base = working.slice(0, hashIdx);
    const rangeMatch = /^[Ll]?(\d+)(?:\s*[-–]\s*[Ll]?(\d+))?(?:C\d+)?$/i.exec(fragment);
    if (rangeMatch) {
      const start = Number.parseInt(rangeMatch[1], 10);
      const end = rangeMatch[2] ? Number.parseInt(rangeMatch[2], 10) : undefined;
      if (Number.isFinite(start) && start > 0) {
        line = start;
        if (end !== undefined && Number.isFinite(end) && end >= start) {
          endLine = end;
        }
      }
      working = base;
    } else if (/^line=(\d+)(?:-(\d+))?$/i.test(fragment)) {
      const m = /^line=(\d+)(?:-(\d+))?$/i.exec(fragment)!;
      const start = Number.parseInt(m[1], 10);
      const end = m[2] ? Number.parseInt(m[2], 10) : undefined;
      if (Number.isFinite(start) && start > 0) {
        line = start;
        if (end !== undefined && Number.isFinite(end) && end >= start) {
          endLine = end;
        }
      }
      working = base;
    } else {
      // Non-line anchor (e.g. heading anchor on a local .md link) — still strip fragment for file lookup
      working = base;
    }
  }

  // Strip query string if present (except windows drive letters)
  const queryIdx = working.indexOf("?");
  if (queryIdx >= 0) {
    working = working.slice(0, queryIdx);
  }

  // 2. Check `:line-endLine` or `:line:col` or `:line` suffix when no hash line was found
  if (line === undefined) {
    // Avoid matching Windows drive prefix like C:\foo
    const colonRange = /^(.*?):(\d+)(?:-(\d+)|:(\d+))?$/.exec(working);
    if (colonRange && colonRange[1].length > 1) {
      const start = Number.parseInt(colonRange[2], 10);
      const end = colonRange[3] ? Number.parseInt(colonRange[3], 10) : undefined;
      if (Number.isFinite(start) && start > 0) {
        working = colonRange[1];
        line = start;
        if (end !== undefined && Number.isFinite(end) && end >= start) {
          endLine = end;
        }
      }
    }
  }

  return { path: working, line, endLine };
}

function stripFileScheme(raw: string): string {
  let rest = raw.slice("file://".length);
  if (rest.toLowerCase().startsWith("localhost/")) {
    rest = rest.slice("localhost".length);
  }
  const decoded = safeDecodeURIComponent(rest);
  // Handle Windows file:///C:/...
  if (/^\/[A-Za-z]:\//.test(decoded)) {
    return decoded.slice(1);
  }
  return decoded;
}

/**
 * Parse a Markdown link `href` (or `file://` URI / relative path) into a
 * `FilePreviewTarget` if it points to a local file/directory.
 * Returns `null` for external URLs (`http(s)`, `mailto`, pure `#anchor`, etc.).
 */
export function parseFileLinkHref(
  href: string | undefined | null,
  baseDir?: string | null
): FilePreviewTarget | null {
  if (!href) return null;
  const trimmed = href.trim();
  if (!trimmed || trimmed.startsWith("#")) return null;

  // Scheme detection (excluding Windows drive letters like C:\foo)
  const schemeMatch = /^([a-zA-Z][a-zA-Z0-9+.-]*):/.exec(trimmed);
  if (schemeMatch) {
    const scheme = schemeMatch[1].toLowerCase();
    if (scheme === "file") {
      if (!trimmed.toLowerCase().startsWith("file://")) return null;
      const { path: rawUriPath, line, endLine } = splitPathAndLineRange(trimmed);
      const fsPath = stripFileScheme(rawUriPath);
      if (!fsPath) return null;
      return {
        path: fsPath,
        baseDir: baseDir ?? null,
        line: line ?? null,
        endLine: endLine ?? null,
        label: getBasename(fsPath),
      };
    }
    if (EXTERNAL_SCHEMES.has(scheme)) {
      return null;
    }
    // Could be a relative path with a `:line` suffix (e.g. `README.md:12`) or unknown scheme.
    // Only treat as path if it does NOT contain `://` and matches `something:digits`.
    if (trimmed.includes("://")) return null;
  }

  const { path: stripped, line, endLine } = splitPathAndLineRange(trimmed);
  const decoded = safeDecodeURIComponent(stripped).trim();
  if (!decoded) return null;

  // Reject bare protocol-like strings or obvious non-path values
  if (decoded.startsWith("//")) return null;

  const isAbsolute =
    decoded.startsWith("/") ||
    decoded.startsWith("~/") ||
    decoded === "~" ||
    /^[A-Za-z]:[\\/]/.test(decoded);

  if (!isAbsolute && !baseDir) {
    return null;
  }

  return {
    path: decoded,
    baseDir: isAbsolute ? null : (baseDir ?? null),
    line: line ?? null,
    endLine: endLine ?? null,
    label: getBasename(decoded),
  };
}

export function buildFsPreviewUrl(
  path: string,
  baseDir?: string | null,
  showHidden?: boolean
): string {
  const params = new URLSearchParams();
  params.set("path", path);
  if (baseDir) params.set("base_dir", baseDir);
  if (showHidden) params.set("show_hidden", "true");
  return `/api/fs/preview?${params.toString()}`;
}

export function buildFsRawUrl(
  path: string,
  baseDir?: string | null,
  download?: boolean,
  cacheBust?: number
): string {
  const params = new URLSearchParams();
  params.set("path", path);
  if (baseDir) params.set("base_dir", baseDir);
  if (download) params.set("download", "true");
  if (cacheBust !== undefined) params.set("_r", String(cacheBust));
  return `/api/fs/raw?${params.toString()}`;
}

/**
 * Resolve a Markdown `<img src="...">` attribute. If it points to a local file
 * (via `file://`, absolute path, `~/...`, or relative path with `baseDir`),
 * returns the `/api/fs/raw` URL plus the `FilePreviewTarget` so clicking the
 * image opens the full previewer.
 */
export function resolveLocalImageSrc(
  src: string | undefined | null,
  baseDir?: string | null
): { resolvedSrc: string; target: FilePreviewTarget | null } {
  if (!src) return { resolvedSrc: "", target: null };
  const trimmed = src.trim();
  if (
    !trimmed ||
    trimmed.startsWith("/api/") ||
    trimmed.startsWith("data:") ||
    trimmed.startsWith("blob:") ||
    /^https?:\/\//i.test(trimmed)
  ) {
    return { resolvedSrc: trimmed, target: null };
  }

  const parsed = parseFileLinkHref(trimmed, baseDir);
  if (!parsed) return { resolvedSrc: trimmed, target: null };

  return {
    resolvedSrc: buildFsRawUrl(parsed.path, parsed.baseDir),
    target: parsed,
  };
}

export interface ExtractedToolFileTarget extends FilePreviewTarget {
  source: "location" | "diff" | "input" | "resource";
}

const INPUT_PATH_KEYS = [
  "path",
  "file_path",
  "filePath",
  "target_file",
  "targetFile",
  "Path",
  "TargetFile",
  "AbsolutePath",
  "file",
  "filename",
  "file_name",
  "uri",
  "directory",
  "dir_path",
  "DirectoryPath",
  "SearchPath",
] as const;

const INPUT_LINE_KEYS = ["line", "start_line", "StartLine", "line_number", "offset"] as const;
const INPUT_END_LINE_KEYS = ["end_line", "EndLine"] as const;

function looksLikePathString(val: unknown): val is string {
  if (typeof val !== "string") return false;
  const s = val.trim();
  if (!s || s.length > 1024 || s.includes("\n") || s.includes("\r")) return false;
  if (/^(https?|mailto|data|blob|javascript):/i.test(s)) return false;
  // Must look like a file:// URI, path with separator, ~/, or filename with extension
  return (
    s.toLowerCase().startsWith("file://") ||
    s.startsWith("/") ||
    s.startsWith("~/") ||
    s.startsWith("./") ||
    s.startsWith("../") ||
    s.includes("/") ||
    s.includes("\\") ||
    /^[^/\s]+\.[A-Za-z0-9]{1,10}(?::\d+(?:-\d+)?)?$/.test(s)
  );
}

function normalizeTargetPath(raw: string, baseDir?: string | null): FilePreviewTarget | null {
  const parsed = parseFileLinkHref(raw, baseDir);
  if (parsed) return parsed;
  const { path, line, endLine } = splitPathAndLineRange(raw);
  const trimmed = path.trim();
  if (!trimmed) return null;
  const isAbs =
    trimmed.startsWith("/") ||
    trimmed.startsWith("~/") ||
    trimmed === "~" ||
    /^[A-Za-z]:[\\/]/.test(trimmed);
  if (!isAbs && !baseDir) return null;
  return {
    path: trimmed,
    baseDir: isAbs ? null : (baseDir ?? null),
    line: line ?? null,
    endLine: endLine ?? null,
    label: getBasename(trimmed),
  };
}

function extractNumericLine(obj: Record<string, unknown>, keys: readonly string[]): number | null {
  for (const key of keys) {
    const v = obj[key];
    if (typeof v === "number" && Number.isFinite(v) && v > 0) {
      return Math.floor(v);
    }
  }
  return null;
}

/**
 * Extract deduplicated previewable file targets from an ACP ToolCall object
 * (`locations`, `diff` blocks, `resource`/`resource_link` content blocks, and
 * common `rawInput` file path fields).
 */
export function extractToolFileTargets(
  tool: Partial<ToolCallData> | undefined | null,
  baseDir?: string | null
): ExtractedToolFileTarget[] {
  if (!tool) return [];
  const results: ExtractedToolFileTarget[] = [];
  const seen = new Set<string>();

  const pushTarget = (
    target: FilePreviewTarget | null,
    source: ExtractedToolFileTarget["source"]
  ) => {
    if (!target || !target.path) return;
    const key = `${target.baseDir ?? ""}::${target.path}::${target.line ?? ""}`;
    if (seen.has(key)) return;
    // Also deduplicate if the exact same path already exists without line info when adding one without line
    const pathKey = `${target.baseDir ?? ""}::${target.path}`;
    if (!target.line && seen.has(pathKey)) return;
    seen.add(key);
    seen.add(pathKey);
    results.push({ ...target, source });
  };

  // 1. Explicit ACP locations
  if (Array.isArray(tool.locations)) {
    for (const loc of tool.locations) {
      if (!loc || typeof loc.path !== "string" || !loc.path.trim()) continue;
      const t = normalizeTargetPath(loc.path, baseDir);
      if (t) {
        pushTarget(
          {
            ...t,
            line: loc.line && loc.line > 0 ? loc.line : t.line,
          },
          "location"
        );
      }
    }
  }

  // 2. Content items (diff + resource / resource_link)
  if (Array.isArray(tool.content)) {
    for (const item of tool.content) {
      if (!item || typeof item !== "object") continue;
      if (item.type === "diff" && typeof item.path === "string" && item.path.trim()) {
        pushTarget(normalizeTargetPath(item.path, baseDir), "diff");
      } else if (item.type === "content" && item.content && typeof item.content === "object") {
        const block = item.content as {
          type?: string;
          uri?: unknown;
          name?: unknown;
          resource?: { uri?: unknown; name?: unknown };
        };
        const uriCandidate =
          typeof block.uri === "string"
            ? block.uri
            : typeof block.resource?.uri === "string"
              ? block.resource.uri
              : null;
        if (uriCandidate && looksLikePathString(uriCandidate)) {
          const t = normalizeTargetPath(uriCandidate, baseDir);
          if (t) {
            const label =
              typeof block.name === "string" && block.name.trim()
                ? block.name.trim()
                : t.label;
            pushTarget({ ...t, label }, "resource");
          }
        }
      }
    }
  }

  // 3. Fallback: inspect common rawInput fields
  if (tool.rawInput && typeof tool.rawInput === "object" && !Array.isArray(tool.rawInput)) {
    const inp = tool.rawInput as Record<string, unknown>;
    const startLine = extractNumericLine(inp, INPUT_LINE_KEYS);
    const endLine = extractNumericLine(inp, INPUT_END_LINE_KEYS);

    for (const key of INPUT_PATH_KEYS) {
      const val = inp[key];
      if (looksLikePathString(val)) {
        const t = normalizeTargetPath(val, baseDir);
        if (t) {
          pushTarget(
            {
              ...t,
              line: t.line ?? startLine,
              endLine: t.endLine ?? (endLine && startLine && endLine >= startLine ? endLine : null),
            },
            "input"
          );
        }
      }
    }

    for (const arrayKey of ["paths", "files", "file_paths", "AbsolutePaths"]) {
      const arr = inp[arrayKey];
      if (Array.isArray(arr)) {
        for (const entry of arr) {
          if (looksLikePathString(entry)) {
            pushTarget(normalizeTargetPath(entry, baseDir), "input");
          }
        }
      }
    }
  }

  return results;
}

export function normalizePreviewTabId(path: string, baseDir?: string | null): string {
  const cleanPath = path.trim();
  const isAbs =
    cleanPath.startsWith("/") ||
    cleanPath.startsWith("~/") ||
    cleanPath === "~" ||
    /^[A-Za-z]:[\\/]/.test(cleanPath);
  if (isAbs || !baseDir) return cleanPath;
  const cleanBase = baseDir.replace(/\/+$/, "");
  return `${cleanBase}/${cleanPath.replace(/^\.\//, "")}`;
}
