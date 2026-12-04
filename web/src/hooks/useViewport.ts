import { useSyncExternalStore } from "react";

export type Breakpoint = "compact" | "medium" | "wide" | "ultrawide";

export interface Viewport {
  breakpoint: Breakpoint;
  /** Phone: sidebar becomes a drawer, split view collapses to one pane. */
  isCompact: boolean;
  /** Tablet: sidebar is a drawer, split view collapses to one pane. */
  isMedium: boolean;
  /** Desktop: docked sidebar, horizontal split. */
  isWide: boolean;
  /** 2560px and up. */
  isUltrawide: boolean;
  isTouch: boolean;
  reducedMotion: boolean;
  /** Sidebar renders as an overlay drawer instead of a docked column. */
  isDrawerLayout: boolean;
  /** Two panes can be shown side by side. */
  isSplitCapable: boolean;
}

const QUERIES = {
  isCompact: "(max-width: 767.98px)",
  isMedium: "(min-width: 768px) and (max-width: 1023.98px)",
  isWide: "(min-width: 1024px) and (max-width: 2559.98px)",
  isUltrawide: "(min-width: 2560px)",
  isTouch: "(pointer: coarse)",
  reducedMotion: "(prefers-reduced-motion: reduce)",
} as const;

type Flag = keyof typeof QUERIES;

function readFlags(): Record<Flag, boolean> {
  if (typeof window === "undefined" || !window.matchMedia) {
    return {
      isCompact: false,
      isMedium: false,
      isWide: true,
      isUltrawide: false,
      isTouch: false,
      reducedMotion: false,
    };
  }
  return {
    isCompact: window.matchMedia(QUERIES.isCompact).matches,
    isMedium: window.matchMedia(QUERIES.isMedium).matches,
    isWide: window.matchMedia(QUERIES.isWide).matches,
    isUltrawide: window.matchMedia(QUERIES.isUltrawide).matches,
    isTouch: window.matchMedia(QUERIES.isTouch).matches,
    reducedMotion: window.matchMedia(QUERIES.reducedMotion).matches,
  };
}

function build(flags: Record<Flag, boolean>): Viewport {
  const breakpoint: Breakpoint = flags.isCompact
    ? "compact"
    : flags.isMedium
      ? "medium"
      : flags.isUltrawide
        ? "ultrawide"
        : "wide";
  return {
    breakpoint,
    ...flags,
    isDrawerLayout: flags.isCompact || flags.isMedium,
    isSplitCapable: flags.isWide || flags.isUltrawide,
  };
}

const SERVER_SNAPSHOT: Viewport = Object.freeze({
  breakpoint: "wide",
  isCompact: false,
  isMedium: false,
  isWide: true,
  isUltrawide: false,
  isTouch: false,
  reducedMotion: false,
  isDrawerLayout: false,
  isSplitCapable: true,
});

// Module-level singleton: one set of MediaQueryList listeners for the whole app,
// and a snapshot object that is only replaced when a flag actually flips, so
// resizing inside a breakpoint causes zero re-renders.
let snapshot: Viewport | null = null;
let lists: MediaQueryList[] = [];
const listeners = new Set<() => void>();

function getSnapshot(): Viewport {
  if (snapshot === null) snapshot = build(readFlags());
  return snapshot;
}

function onChange() {
  const next = build(readFlags());
  const prev = snapshot;
  if (
    prev &&
    prev.isCompact === next.isCompact &&
    prev.isMedium === next.isMedium &&
    prev.isWide === next.isWide &&
    prev.isUltrawide === next.isUltrawide &&
    prev.isTouch === next.isTouch &&
    prev.reducedMotion === next.reducedMotion
  ) {
    return;
  }
  snapshot = next;
  listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  if (listeners.size === 1 && typeof window !== "undefined" && window.matchMedia) {
    lists = Object.values(QUERIES).map((query) => window.matchMedia(query));
    lists.forEach((list) => list.addEventListener("change", onChange));
  }
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) {
      lists.forEach((list) => list.removeEventListener("change", onChange));
      lists = [];
    }
  };
}

export function useViewport(): Viewport {
  return useSyncExternalStore(subscribe, getSnapshot, () => SERVER_SNAPSHOT);
}
