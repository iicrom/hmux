import type { Mermaid, MermaidConfig } from "mermaid";

export type MermaidThemeMode = "light" | "dark";

export interface MermaidRenderOutput {
  svg: string;
  renderId: string;
}

const MERMAID_FONT_FAMILY =
  '"Inter", -apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", ui-sans-serif, system-ui, sans-serif';

const MAX_CACHE_ENTRIES = 64;

/**
 * Detects whether a markdown code-block `className` specifies Mermaid.
 * Matches `language-mermaid` (case-insensitive) even when additional classes
 * are present.
 */
export function isMermaidLanguage(className?: string): boolean {
  if (!className) return false;
  return /(?:^|\s)language-mermaid(?:\s|$)/i.test(className);
}

/**
 * Normalizes raw Mermaid source code extracted from a markdown code block.
 */
export function normalizeMermaidCode(raw: string): string {
  return raw.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n").trim();
}

/**
 * Builds a Mermaid configuration aligned with Hmux's light and dark themes.
 */
export function buildMermaidConfig(theme: MermaidThemeMode): MermaidConfig {
  const isDark = theme === "dark";
  return {
    startOnLoad: false,
    securityLevel: "strict",
    suppressErrorRendering: true,
    fontFamily: MERMAID_FONT_FAMILY,
    theme: "base",
    themeVariables: isDark
      ? {
          darkMode: true,
          background: "#0d1322",
          fontFamily: MERMAID_FONT_FAMILY,
          fontSize: "14px",
          primaryColor: "#1e294b",
          primaryTextColor: "#f8fafc",
          primaryBorderColor: "#818cf8",
          secondaryColor: "#1d2942",
          secondaryTextColor: "#e2e8f0",
          secondaryBorderColor: "#4a6291",
          tertiaryColor: "#161f33",
          tertiaryTextColor: "#e2e8f0",
          tertiaryBorderColor: "#334569",
          lineColor: "#94a3b8",
          textColor: "#f8fafc",
          mainBkg: "#1e294b",
          nodeBorder: "#818cf8",
          clusterBkg: "#121a2d",
          clusterBorder: "#334569",
          edgeLabelBackground: "#0d1322",
          noteBkgColor: "#1d2942",
          noteBorderColor: "#6366f1",
          noteTextColor: "#f8fafc",
          actorBkg: "#1e294b",
          actorBorder: "#818cf8",
          actorTextColor: "#f8fafc",
          actorLineColor: "#64748b",
          signalColor: "#cbd5e1",
          signalTextColor: "#f8fafc",
        }
      : {
          darkMode: false,
          background: "#ffffff",
          fontFamily: MERMAID_FONT_FAMILY,
          fontSize: "14px",
          primaryColor: "#eef2ff",
          primaryTextColor: "#0f172a",
          primaryBorderColor: "#6366f1",
          secondaryColor: "#f1f5f9",
          secondaryTextColor: "#1e293b",
          secondaryBorderColor: "#94a3b8",
          tertiaryColor: "#f8fafc",
          tertiaryTextColor: "#1e293b",
          tertiaryBorderColor: "#cbd5e1",
          lineColor: "#64748b",
          textColor: "#0f172a",
          mainBkg: "#eef2ff",
          nodeBorder: "#6366f1",
          clusterBkg: "#f8fafc",
          clusterBorder: "#cbd5e1",
          edgeLabelBackground: "#ffffff",
          noteBkgColor: "#fefce8",
          noteBorderColor: "#eab308",
          noteTextColor: "#0f172a",
          actorBkg: "#eef2ff",
          actorBorder: "#6366f1",
          actorTextColor: "#0f172a",
          actorLineColor: "#94a3b8",
          signalColor: "#334155",
          signalTextColor: "#0f172a",
        },
  };
}

/**
 * Rewrites Mermaid's generated SVG root ID prefix so multiple mounted copies
 * of the same cached diagram never collide on `<defs>` / `<marker>` IDs.
 */
export function scopeMermaidSvgIds(svg: string, fromId: string, toId: string): string {
  if (!fromId || !toId || fromId === toId) return svg;
  return svg.split(fromId).join(toId);
}

/**
 * Extracts a concise, user-readable message from Mermaid parse/render errors.
 */
export function extractMermaidErrorMessage(err: unknown): string {
  if (!err) return "未知渲染错误";
  let raw = "";
  if (typeof err === "string") {
    raw = err;
  } else if (err instanceof Error) {
    raw = err.message || err.name;
  } else if (typeof err === "object") {
    const obj = err as { str?: unknown; message?: unknown };
    if (typeof obj.str === "string" && obj.str.trim()) {
      raw = obj.str;
    } else if (typeof obj.message === "string" && obj.message.trim()) {
      raw = obj.message;
    } else {
      raw = String(err);
    }
  } else {
    raw = String(err);
  }
  const cleaned = raw.trim();
  if (!cleaned) return "未知渲染错误";
  // Keep at most the first 4 non-empty lines so syntax errors stay compact.
  const lines = cleaned
    .split(/\r?\n/)
    .map((line) => line.trimEnd())
    .filter((line) => line.trim().length > 0);
  return lines.slice(0, 4).join("\n");
}

/**
 * Bounded LRU cache storing rendered Mermaid SVGs keyed by `(theme, code)`.
 */
export class MermaidSvgCache {
  private readonly maxEntries: number;
  private readonly entries = new Map<string, MermaidRenderOutput>();

  constructor(maxEntries = MAX_CACHE_ENTRIES) {
    this.maxEntries = Math.max(1, maxEntries);
  }

  private key(theme: MermaidThemeMode, normalizedCode: string): string {
    return `${theme}\0${normalizedCode}`;
  }

  get(theme: MermaidThemeMode, normalizedCode: string): MermaidRenderOutput | undefined {
    const k = this.key(theme, normalizedCode);
    const hit = this.entries.get(k);
    if (!hit) return undefined;
    // Refresh recency for LRU eviction.
    this.entries.delete(k);
    this.entries.set(k, hit);
    return hit;
  }

  set(theme: MermaidThemeMode, normalizedCode: string, value: MermaidRenderOutput): void {
    const k = this.key(theme, normalizedCode);
    if (this.entries.has(k)) {
      this.entries.delete(k);
    }
    this.entries.set(k, value);
    while (this.entries.size > this.maxEntries) {
      const oldestKey = this.entries.keys().next().value;
      if (oldestKey === undefined) break;
      this.entries.delete(oldestKey);
    }
  }

  clear(): void {
    this.entries.clear();
  }

  get size(): number {
    return this.entries.size;
  }
}

const svgCache = new MermaidSvgCache(MAX_CACHE_ENTRIES);

let mermaidLoaderPromise: Promise<Mermaid> | null = null;
let lastInitializedTheme: MermaidThemeMode | null = null;
let renderQueue: Promise<void> = Promise.resolve();
let uniqueIdCounter = 0;

export function allocateMermaidInstanceId(): string {
  uniqueIdCounter += 1;
  return `hmux-mmd-${uniqueIdCounter}`;
}

async function loadMermaid(): Promise<Mermaid> {
  if (!mermaidLoaderPromise) {
    mermaidLoaderPromise = import("mermaid").then((mod) => mod.default);
  }
  return mermaidLoaderPromise;
}

function cleanupStrayMermaidElements(renderId: string): void {
  if (typeof document === "undefined") return;
  for (const id of [renderId, `d${renderId}`]) {
    const el = document.getElementById(id);
    if (el && el.parentNode === document.body) {
      el.remove();
    }
  }
}

/**
 * Synchronously looks up a cached Mermaid SVG and scopes its IDs for `instanceId`.
 * Returns `null` on cache miss.
 */
export function getCachedMermaidSvg(
  rawCode: string,
  theme: MermaidThemeMode,
  instanceId: string
): string | null {
  const normalized = normalizeMermaidCode(rawCode);
  if (!normalized) return null;
  const cached = svgCache.get(theme, normalized);
  if (!cached) return null;
  return scopeMermaidSvgIds(cached.svg, cached.renderId, instanceId);
}

/**
 * Lazily loads Mermaid, serializes initialization + rendering to avoid global
 * config races across concurrent blocks, caches the rendered SVG, and returns
 * an instance-scoped SVG string.
 */
export async function renderMermaidSvg(
  rawCode: string,
  theme: MermaidThemeMode,
  instanceId: string
): Promise<string> {
  const normalized = normalizeMermaidCode(rawCode);
  if (!normalized) {
    throw new Error("Mermaid 代码为空");
  }

  const cached = svgCache.get(theme, normalized);
  if (cached) {
    return scopeMermaidSvgIds(cached.svg, cached.renderId, instanceId);
  }

  const task = renderQueue.then(async () => {
    // Re-check cache in case an earlier queued task rendered the exact same block.
    const rechecked = svgCache.get(theme, normalized);
    if (rechecked) {
      return scopeMermaidSvgIds(rechecked.svg, rechecked.renderId, instanceId);
    }

    const mermaid = await loadMermaid();
    if (lastInitializedTheme !== theme) {
      mermaid.initialize(buildMermaidConfig(theme));
      lastInitializedTheme = theme;
    }

    const renderId = allocateMermaidInstanceId();
    try {
      const result = await mermaid.render(renderId, normalized);
      const output: MermaidRenderOutput = { svg: result.svg, renderId };
      svgCache.set(theme, normalized, output);
      return scopeMermaidSvgIds(output.svg, output.renderId, instanceId);
    } finally {
      cleanupStrayMermaidElements(renderId);
    }
  });

  // Keep the queue alive even if one diagram has a syntax error.
  renderQueue = task.then(
    () => undefined,
    () => undefined
  );

  return task;
}

/**
 * Parses natural width/height from a rendered Mermaid SVG string so the zoom
 * modal can scale diagrams predictably.
 */
export function parseSvgDimensions(svg: string): { width: number; height: number } | null {
  const tagMatch = /<svg\b[^>]*>/i.exec(svg);
  if (!tagMatch) return null;
  const openTag = tagMatch[0];

  const viewBoxMatch = /\bviewBox\s*=\s*["']([^"']+)["']/i.exec(openTag);
  if (viewBoxMatch) {
    const parts = viewBoxMatch[1].trim().split(/[\s,]+/).map(Number);
    if (parts.length === 4 && Number.isFinite(parts[2]) && Number.isFinite(parts[3]) && parts[2] > 0 && parts[3] > 0) {
      return { width: parts[2], height: parts[3] };
    }
  }

  const widthMatch = /\bwidth\s*=\s*["']([0-9.]+)(?:px)?["']/i.exec(openTag);
  const heightMatch = /\bheight\s*=\s*["']([0-9.]+)(?:px)?["']/i.exec(openTag);
  if (widthMatch && heightMatch) {
    const w = Number(widthMatch[1]);
    const h = Number(heightMatch[1]);
    if (Number.isFinite(w) && Number.isFinite(h) && w > 0 && h > 0) {
      return { width: w, height: h };
    }
  }

  return null;
}
