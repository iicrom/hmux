/**
 * Full Emacs / GNU Readline keyboard editing engine for HTML <textarea> and text <input>.
 *
 * Supported bindings:
 * - Movement: C-a, C-e, C-f, C-b, C-p, C-n, M-f, M-b, M-<, M->
 * - Killing & Kill-Ring: C-d, C-h, C-k, C-u, C-w, M-d, M-Backspace (C-M-h), M-\
 * - Yank & Cycle: C-y (yank), M-y (yank-pop)
 * - Transpose & Case: C-t (transpose-chars), M-t (transpose-words), M-u, M-l, M-c
 * - Line & Mark & Undo: C-o (open-line), C-j (newline), C-Space (set-mark), C-g (quit mark), C-_ / C-/ (undo)
 */

const TEXT_EDITABLE_INPUT_TYPES = new Set([
  "",
  "text",
  "search",
  "url",
  "tel",
  "password",
]);

const WORD_CHAR_RE = /[\p{L}\p{N}_]/u;
const MAX_KILL_RING = 32;
const MAX_UNDO_STACK = 100;

interface UndoSnapshot {
  value: string;
  selectionStart: number;
  selectionEnd: number;
}

interface YankRecord {
  start: number;
  end: number;
  ringIndex: number;
}

interface ElementReadlineState {
  mark: number | null;
  lastOp: "kill" | "yank" | "other";
  lastYank: YankRecord | null;
  preferredCol: number | null;
  undoStack: UndoSnapshot[];
}

export interface PureReadlineState {
  value: string;
  selectionStart: number;
  selectionEnd: number;
  selectionDirection: "forward" | "backward" | "none";
  mark: number | null;
  lastOp: "kill" | "yank" | "other";
  lastYank: { start: number; end: number; ringIndex: number } | null;
  preferredCol: number | null;
}

const elementStates = new WeakMap<
  HTMLInputElement | HTMLTextAreaElement,
  ElementReadlineState
>();
const sharedKillRing: string[] = [];

function getElementState(
  el: HTMLInputElement | HTMLTextAreaElement
): ElementReadlineState {
  let st = elementStates.get(el);
  if (!st) {
    st = {
      mark: null,
      lastOp: "other",
      lastYank: null,
      preferredCol: null,
      undoStack: [],
    };
    elementStates.set(el, st);
  }
  return st;
}

export function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  const tag = target.tagName;
  if (tag === "TEXTAREA" || tag === "INPUT" || tag === "SELECT") return true;
  return Boolean(
    target.closest('input, textarea, select, [contenteditable="true"], [contenteditable=""]')
  );
}

export function isReadlineTextControl(
  target: EventTarget | null
): target is HTMLInputElement | HTMLTextAreaElement {
  if (target instanceof HTMLTextAreaElement) {
    return !target.disabled && !target.readOnly;
  }
  if (target instanceof HTMLInputElement) {
    if (target.disabled || target.readOnly) return false;
    const t = (target.type || "text").toLowerCase();
    return TEXT_EDITABLE_INPUT_TYPES.has(t);
  }
  return false;
}

function nextCodePointIndex(str: string, index: number): number {
  if (index >= str.length) return str.length;
  const code = str.codePointAt(index);
  return code !== undefined && code > 0xffff ? index + 2 : index + 1;
}

function prevCodePointIndex(str: string, index: number): number {
  if (index <= 0) return 0;
  if (index >= 2) {
    const high = str.charCodeAt(index - 2);
    const low = str.charCodeAt(index - 1);
    if (high >= 0xd800 && high <= 0xdbff && low >= 0xdc00 && low <= 0xdfff) {
      return index - 2;
    }
  }
  return index - 1;
}

function isWordCharAt(str: string, index: number): boolean {
  const cp = str.codePointAt(index);
  if (cp === undefined) return false;
  return WORD_CHAR_RE.test(String.fromCodePoint(cp));
}

export function forwardWordIndex(str: string, from: number): number {
  let i = from;
  while (i < str.length && !isWordCharAt(str, i)) {
    i = nextCodePointIndex(str, i);
  }
  while (i < str.length && isWordCharAt(str, i)) {
    i = nextCodePointIndex(str, i);
  }
  return i;
}

export function backwardWordIndex(str: string, from: number): number {
  let i = from;
  while (i > 0) {
    const prev = prevCodePointIndex(str, i);
    if (isWordCharAt(str, prev)) break;
    i = prev;
  }
  while (i > 0) {
    const prev = prevCodePointIndex(str, i);
    if (!isWordCharAt(str, prev)) break;
    i = prev;
  }
  return i;
}

export function unixWordRuboutIndex(str: string, from: number): number {
  let i = from;
  while (i > 0 && /[ \t]/.test(str[i - 1])) {
    i -= 1;
  }
  if (i > 0 && str[i - 1] === "\n") {
    return i - 1;
  }
  while (i > 0 && !/[ \t\n]/.test(str[i - 1])) {
    i = prevCodePointIndex(str, i);
  }
  return i;
}

function lineBoundsAt(str: string, pos: number): { start: number; end: number } {
  const start = pos === 0 ? 0 : str.lastIndexOf("\n", pos - 1) + 1;
  const nl = str.indexOf("\n", pos);
  const end = nl === -1 ? str.length : nl;
  return { start, end };
}

function pushToKillRing(
  ring: string[],
  text: string,
  mode: "append" | "prepend",
  mergeWithTop: boolean
) {
  if (!text) return;
  if (mergeWithTop && ring.length > 0) {
    ring[0] = mode === "append" ? ring[0] + text : text + ring[0];
    return;
  }
  ring.unshift(text);
  if (ring.length > MAX_KILL_RING) {
    ring.length = MAX_KILL_RING;
  }
}

function setElementValueAndSelection(
  el: HTMLInputElement | HTMLTextAreaElement,
  nextValue: string,
  selStart: number,
  selEnd: number,
  direction: "forward" | "backward" | "none" = "none"
) {
  const valueChanged = el.value !== nextValue;
  if (valueChanged) {
    const proto =
      el instanceof HTMLTextAreaElement
        ? HTMLTextAreaElement.prototype
        : HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, "value")?.set;
    if (setter) {
      setter.call(el, nextValue);
    } else {
      el.value = nextValue;
    }
    el.setSelectionRange(selStart, selEnd, direction);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    queueMicrotask(() => {
      if (
        document.activeElement === el &&
        el.value === nextValue &&
        (el.selectionStart !== selStart || el.selectionEnd !== selEnd)
      ) {
        try {
          el.setSelectionRange(selStart, selEnd, direction);
        } catch {
          // ignore
        }
      }
    });
  } else {
    el.setSelectionRange(selStart, selEnd, direction);
  }
}

function recordUndo(
  st: ElementReadlineState,
  value: string,
  selectionStart: number,
  selectionEnd: number
) {
  const top = st.undoStack[st.undoStack.length - 1];
  if (top && top.value === value) return;
  st.undoStack.push({ value, selectionStart, selectionEnd });
  if (st.undoStack.length > MAX_UNDO_STACK) {
    st.undoStack.shift();
  }
}

function getActiveCursor(
  selStart: number,
  selEnd: number,
  selDir: string | null,
  mark: number | null
): number {
  if (mark !== null) {
    return selStart === mark ? selEnd : selStart;
  }
  return selDir === "backward" ? selStart : selEnd;
}

function movePointWithOptionalMark(
  targetPos: number,
  mark: number | null
): { start: number; end: number; dir: "forward" | "backward" | "none" } {
  if (mark === null) {
    return { start: targetPos, end: targetPos, dir: "none" };
  }
  if (targetPos >= mark) {
    return { start: mark, end: targetPos, dir: "forward" };
  }
  return { start: targetPos, end: mark, dir: "backward" };
}

export interface KeyDescriptor {
  key: string;
  code: string;
  ctrlKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  isMultiline: boolean;
}

/**
 * Global keydown listener that executes Emacs / GNU Readline commands on any
 * focused text <input> or <textarea>.
 */
export function handleEmacsReadlineKeyDown(e: KeyboardEvent): boolean {
  if (e.defaultPrevented || e.isComposing || e.keyCode === 229) {
    return false;
  }
  if (!isReadlineTextControl(e.target)) {
    return false;
  }

  const el = e.target;
  const st = getElementState(el);
  const val = el.value;
  const selStart = el.selectionStart ?? val.length;
  const selEnd = el.selectionEnd ?? val.length;
  const selDir = el.selectionDirection;
  const pos = getActiveCursor(selStart, selEnd, selDir, st.mark);
  const isMultiline = el instanceof HTMLTextAreaElement;

  const keyLower = e.key.toLowerCase();
  const code = e.code;

  const applyMove = (nextPos: number, keepPreferredCol = false) => {
    e.preventDefault();
    const clamped = Math.max(0, Math.min(val.length, nextPos));
    const range = movePointWithOptionalMark(clamped, st.mark);
    st.lastOp = "other";
    st.lastYank = null;
    if (!keepPreferredCol) {
      st.preferredCol = null;
    }
    setElementValueAndSelection(el, val, range.start, range.end, range.dir);
    return true;
  };

  const applyEdit = (
    nextValue: string,
    nextCursor: number,
    opKind: "kill" | "yank" | "other" = "other",
    yankMeta: YankRecord | null = null
  ) => {
    e.preventDefault();
    recordUndo(st, val, selStart, selEnd);
    st.mark = null;
    st.lastOp = opKind;
    st.lastYank = yankMeta;
    st.preferredCol = null;
    const clamped = Math.max(0, Math.min(nextValue.length, nextCursor));
    setElementValueAndSelection(el, nextValue, clamped, clamped, "none");
    return true;
  };

  // ---- 1. Ctrl + Alt + H (backward-kill-word) ----
  if (e.ctrlKey && e.altKey && !e.metaKey && !e.shiftKey && code === "KeyH") {
    const start = backwardWordIndex(val, pos);
    const killed = val.slice(start, pos);
    pushToKillRing(sharedKillRing, killed, "prepend", st.lastOp === "kill");
    return applyEdit(val.slice(0, start) + val.slice(pos), start, "kill");
  }

  // ---- 2. Ctrl + <key> (without Alt / Meta) ----
  if (e.ctrlKey && !e.altKey && !e.metaKey) {
    // Undo: C-_ or C-/
    if (
      e.key === "_" ||
      (e.shiftKey && code === "Minus") ||
      (!e.shiftKey && (e.key === "/" || code === "Slash"))
    ) {
      e.preventDefault();
      const snap = st.undoStack.pop();
      st.mark = null;
      st.lastOp = "other";
      st.lastYank = null;
      st.preferredCol = null;
      if (snap) {
        setElementValueAndSelection(
          el,
          snap.value,
          snap.selectionStart,
          snap.selectionEnd,
          "none"
        );
      }
      return true;
    }

    if (e.shiftKey) {
      return false;
    }

    // C-Space: set-mark-command
    if (e.key === " " || code === "Space") {
      e.preventDefault();
      st.mark = st.mark === pos ? null : pos;
      st.lastOp = "other";
      st.lastYank = null;
      setElementValueAndSelection(el, val, pos, pos, "none");
      return true;
    }

    switch (code || keyLower) {
      case "KeyA":
      case "a": {
        const { start } = lineBoundsAt(val, pos);
        return applyMove(start);
      }
      case "KeyE":
      case "e": {
        const { end } = lineBoundsAt(val, pos);
        return applyMove(end);
      }
      case "KeyF":
      case "f": {
        if (st.mark === null && selStart !== selEnd) {
          return applyMove(selEnd);
        }
        return applyMove(nextCodePointIndex(val, pos));
      }
      case "KeyB":
      case "b": {
        if (st.mark === null && selStart !== selEnd) {
          return applyMove(selStart);
        }
        return applyMove(prevCodePointIndex(val, pos));
      }
      case "KeyP":
      case "p": {
        if (!isMultiline) return false;
        const curLine = lineBoundsAt(val, pos);
        if (curLine.start === 0) {
          return applyMove(0, true);
        }
        const col = st.preferredCol ?? pos - curLine.start;
        st.preferredCol = col;
        const prevLineEnd = curLine.start - 1;
        const prevLineStart =
          prevLineEnd === 0 ? 0 : val.lastIndexOf("\n", prevLineEnd - 1) + 1;
        const target = Math.min(prevLineStart + col, prevLineEnd);
        return applyMove(target, true);
      }
      case "KeyN":
      case "n": {
        if (!isMultiline) return false;
        const curLine = lineBoundsAt(val, pos);
        if (curLine.end >= val.length) {
          return applyMove(val.length, true);
        }
        const col = st.preferredCol ?? pos - curLine.start;
        st.preferredCol = col;
        const nextLineStart = curLine.end + 1;
        const nextNl = val.indexOf("\n", nextLineStart);
        const nextLineEnd = nextNl === -1 ? val.length : nextNl;
        const target = Math.min(nextLineStart + col, nextLineEnd);
        return applyMove(target, true);
      }
      case "KeyD":
      case "d": {
        if (st.mark === null && selStart !== selEnd) {
          return applyEdit(val.slice(0, selStart) + val.slice(selEnd), selStart);
        }
        if (pos >= val.length) {
          e.preventDefault();
          return true;
        }
        const next = nextCodePointIndex(val, pos);
        return applyEdit(val.slice(0, pos) + val.slice(next), pos);
      }
      case "KeyH":
      case "h": {
        if (st.mark === null && selStart !== selEnd) {
          return applyEdit(val.slice(0, selStart) + val.slice(selEnd), selStart);
        }
        if (pos <= 0) {
          e.preventDefault();
          return true;
        }
        const prev = prevCodePointIndex(val, pos);
        return applyEdit(val.slice(0, prev) + val.slice(pos), prev);
      }
      case "KeyK":
      case "k": {
        const nl = val.indexOf("\n", pos);
        let killEnd: number;
        if (nl === pos) {
          killEnd = pos + 1;
        } else if (nl === -1) {
          killEnd = val.length;
        } else {
          killEnd = nl;
        }
        const killed = val.slice(pos, killEnd);
        pushToKillRing(sharedKillRing, killed, "append", st.lastOp === "kill");
        return applyEdit(val.slice(0, pos) + val.slice(killEnd), pos, "kill");
      }
      case "KeyU":
      case "u": {
        const { start } = lineBoundsAt(val, pos);
        const killStart = pos > start ? start : pos > 0 && val[pos - 1] === "\n" ? pos - 1 : pos;
        const killed = val.slice(killStart, pos);
        pushToKillRing(sharedKillRing, killed, "prepend", st.lastOp === "kill");
        return applyEdit(val.slice(0, killStart) + val.slice(pos), killStart, "kill");
      }
      case "KeyW":
      case "w": {
        if (selStart !== selEnd) {
          const killed = val.slice(selStart, selEnd);
          pushToKillRing(sharedKillRing, killed, "prepend", st.lastOp === "kill");
          return applyEdit(val.slice(0, selStart) + val.slice(selEnd), selStart, "kill");
        }
        const killStart = unixWordRuboutIndex(val, pos);
        const killed = val.slice(killStart, pos);
        pushToKillRing(sharedKillRing, killed, "prepend", st.lastOp === "kill");
        return applyEdit(val.slice(0, killStart) + val.slice(pos), killStart, "kill");
      }
      case "KeyY":
      case "y": {
        if (sharedKillRing.length === 0) {
          e.preventDefault();
          return true;
        }
        const yanked = sharedKillRing[0];
        const insertStart = st.mark === null && selStart !== selEnd ? selStart : pos;
        const deleteEnd = st.mark === null && selStart !== selEnd ? selEnd : pos;
        const nextVal = val.slice(0, insertStart) + yanked + val.slice(deleteEnd);
        const endPos = insertStart + yanked.length;
        return applyEdit(nextVal, endPos, "yank", {
          start: insertStart,
          end: endPos,
          ringIndex: 0,
        });
      }
      case "KeyT":
      case "t": {
        const { start, end } = lineBoundsAt(val, pos);
        const cps = Array.from(val.slice(start, end));
        if (cps.length < 2) {
          e.preventDefault();
          return true;
        }
        // Compute code-point index inside line
        const cpBeforeCursor = Array.from(val.slice(start, pos)).length;
        let idx = cpBeforeCursor;
        if (idx >= cps.length) {
          idx = cps.length - 1;
        } else if (idx === 0) {
          idx = 1;
        }
        const tmp = cps[idx - 1];
        cps[idx - 1] = cps[idx];
        cps[idx] = tmp;
        const replacedLine = cps.join("");
        const nextVal = val.slice(0, start) + replacedLine + val.slice(end);
        const nextPos = start + cps.slice(0, idx + 1).join("").length;
        return applyEdit(nextVal, nextPos);
      }
      case "KeyO":
      case "o": {
        if (!isMultiline) return false;
        const nextVal = val.slice(0, pos) + "\n" + val.slice(pos);
        return applyEdit(nextVal, pos);
      }
      case "KeyJ":
      case "j": {
        if (!isMultiline) return false;
        const insertStart = st.mark === null && selStart !== selEnd ? selStart : pos;
        const deleteEnd = st.mark === null && selStart !== selEnd ? selEnd : pos;
        const nextVal = val.slice(0, insertStart) + "\n" + val.slice(deleteEnd);
        return applyEdit(nextVal, insertStart + 1);
      }
      case "KeyG":
      case "g": {
        if (st.mark !== null || selStart !== selEnd) {
          e.preventDefault();
          st.mark = null;
          st.lastOp = "other";
          st.lastYank = null;
          setElementValueAndSelection(el, val, pos, pos, "none");
          return true;
        }
        return false;
      }
      default:
        return false;
    }
  }

  // ---- 3. Meta / Alt + <key> (without Ctrl / Cmd) ----
  if (e.altKey && !e.ctrlKey && !e.metaKey) {
    // M-< (beginning-of-buffer) & M-> (end-of-buffer)
    if ((e.shiftKey && code === "Comma") || e.key === "<") {
      return applyMove(0);
    }
    if ((e.shiftKey && code === "Period") || e.key === ">") {
      return applyMove(val.length);
    }

    if (e.shiftKey) {
      return false;
    }

    if (code === "Backspace" || e.key === "Backspace") {
      const start = backwardWordIndex(val, pos);
      const killed = val.slice(start, pos);
      pushToKillRing(sharedKillRing, killed, "prepend", st.lastOp === "kill");
      return applyEdit(val.slice(0, start) + val.slice(pos), start, "kill");
    }

    switch (code) {
      case "KeyF":
        return applyMove(forwardWordIndex(val, pos));
      case "KeyB":
        return applyMove(backwardWordIndex(val, pos));
      case "KeyD": {
        const end = forwardWordIndex(val, pos);
        const killed = val.slice(pos, end);
        pushToKillRing(sharedKillRing, killed, "append", st.lastOp === "kill");
        return applyEdit(val.slice(0, pos) + val.slice(end), pos, "kill");
      }
      case "KeyY": {
        if (
          st.lastOp !== "yank" ||
          !st.lastYank ||
          sharedKillRing.length === 0
        ) {
          e.preventDefault();
          return true;
        }
        const nextRingIdx = (st.lastYank.ringIndex + 1) % sharedKillRing.length;
        const replacement = sharedKillRing[nextRingIdx];
        const { start } = st.lastYank;
        const nextVal =
          val.slice(0, start) + replacement + val.slice(st.lastYank.end);
        const nextEnd = start + replacement.length;
        return applyEdit(nextVal, nextEnd, "yank", {
          start,
          end: nextEnd,
          ringIndex: nextRingIdx,
        });
      }
      case "KeyU": {
        const end = forwardWordIndex(val, pos);
        const transformed = val.slice(pos, end).toUpperCase();
        return applyEdit(
          val.slice(0, pos) + transformed + val.slice(end),
          pos + transformed.length
        );
      }
      case "KeyL": {
        const end = forwardWordIndex(val, pos);
        const transformed = val.slice(pos, end).toLowerCase();
        return applyEdit(
          val.slice(0, pos) + transformed + val.slice(end),
          pos + transformed.length
        );
      }
      case "KeyC": {
        const end = forwardWordIndex(val, pos);
        const segment = val.slice(pos, end);
        let seenWordChar = false;
        let transformed = "";
        for (const ch of segment) {
          if (!seenWordChar && WORD_CHAR_RE.test(ch)) {
            transformed += ch.toUpperCase();
            seenWordChar = true;
          } else {
            transformed += ch.toLowerCase();
          }
        }
        return applyEdit(
          val.slice(0, pos) + transformed + val.slice(end),
          pos + transformed.length
        );
      }
      case "KeyT": {
        // transpose-words: swap previous/current word with next word
        const w2End = forwardWordIndex(val, pos);
        const w2Start = backwardWordIndex(val, w2End);
        const w1Start = backwardWordIndex(val, w2Start);
        const w1End = forwardWordIndex(val, w1Start);
        if (w1Start < w1End && w1End <= w2Start && w2Start < w2End) {
          const w1 = val.slice(w1Start, w1End);
          const sep = val.slice(w1End, w2Start);
          const w2 = val.slice(w2Start, w2End);
          const nextVal =
            val.slice(0, w1Start) + w2 + sep + w1 + val.slice(w2End);
          const nextPos = w1Start + w2.length + sep.length + w1.length;
          return applyEdit(nextVal, nextPos);
        }
        e.preventDefault();
        return true;
      }
      case "Backslash": {
        let start = pos;
        let end = pos;
        while (start > 0 && (val[start - 1] === " " || val[start - 1] === "\t")) {
          start -= 1;
        }
        while (end < val.length && (val[end] === " " || val[end] === "\t")) {
          end += 1;
        }
        return applyEdit(val.slice(0, start) + val.slice(end), start);
      }
      default:
        return false;
    }
  }

  return false;
}

export function __getKillRingForTesting(): string[] {
  return [...sharedKillRing];
}

export function __clearKillRingForTesting(): void {
  sharedKillRing.length = 0;
}
