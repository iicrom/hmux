import React, { useEffect, useRef, useState } from "react";
import { IconMoreHorizontal } from "./Icons";

export interface OverflowMenuItem {
  id: string;
  label: string;
  shortcut?: string;
  icon?: React.ReactNode;
  onSelect: () => void;
  active?: boolean;
  badge?: React.ReactNode;
  /** Draws a separator above this item. */
  separated?: boolean;
}

/**
 * Icon-triggered dropdown used wherever a surface has more actions than it can
 * show inline. Closes on outside pointerdown and on Escape.
 */
export const OverflowMenu: React.FC<{
  items: OverflowMenuItem[];
  className?: string;
  align?: "left" | "right";
  label?: string;
  iconSize?: number;
}> = ({ items, className = "", align = "right", label = "更多操作", iconSize = 16 }) => {
  const [open, setOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: PointerEvent) => {
      if (!containerRef.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  return (
    <div ref={containerRef} className={`relative ${className}`}>
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={label}
        title={label}
        className="hmux-btn hmux-btn-icon hmux-btn-secondary"
      >
        <IconMoreHorizontal size={iconSize} />
      </button>

      {open && (
        <div
          role="menu"
          className={`hmux-float absolute top-full z-[var(--z-popover)] mt-1.5 max-h-[calc(100dvh-4rem)] w-60 max-w-[calc(100vw-1.5rem)] overflow-y-auto rounded-xl border py-1 ${
            align === "right" ? "right-0" : "left-0"
          }`}
        >
          {items.map((item) => (
            <React.Fragment key={item.id}>
              {item.separated && (
                <div className="my-1 border-t border-[var(--border-subtle)]" />
              )}
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  setOpen(false);
                  item.onSelect();
                }}
                className={`flex w-full items-center gap-2.5 px-3 py-2 text-left text-xs transition-colors hover:bg-[var(--bg-surface-hover)] ${
                  item.active ? "text-indigo-500" : "text-[var(--text-secondary)]"
                }`}
              >
                {item.icon && <span className="shrink-0">{item.icon}</span>}
                <span className="min-w-0 flex-1 truncate">{item.label}</span>
                {item.badge}
                {item.shortcut && <kbd className="hmux-kbd shrink-0">{item.shortcut}</kbd>}
              </button>
            </React.Fragment>
          ))}
        </div>
      )}
    </div>
  );
};
