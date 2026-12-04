import React, { useEffect, useRef } from "react";
import { IconX } from "./Icons";

export type ModalSize = "sm" | "md" | "lg" | "xl";

const SIZE_CLASS: Record<ModalSize, string> = {
  sm: "sm:max-w-[28rem]",
  md: "sm:max-w-[36rem]",
  lg: "sm:max-w-[42rem]",
  xl: "sm:max-w-[56rem]",
};

// Kept as literal class names so Tailwind's scanner can see them.
const Z_CLASS: Record<NonNullable<ModalProps["zIndex"]>, string> = {
  modal: "z-[var(--z-modal)]",
  nested: "z-[var(--z-modal-nested)]",
};

// Nested overlays (e.g. the directory picker above the new-session dialog) must
// not both react to a single Escape press, so only the topmost one closes.
const openStack: symbol[] = [];

export interface ModalProps {
  onClose: () => void;
  title: React.ReactNode;
  description?: React.ReactNode;
  icon?: React.ReactNode;
  size?: ModalSize;
  headerActions?: React.ReactNode;
  footer?: React.ReactNode;
  children: React.ReactNode;
  bodyClassName?: string;
  className?: string;
  closeOnBackdrop?: boolean;
  /** Full-height sheet on phones; false keeps a compact bottom sheet. */
  mobileFullHeight?: boolean;
  zIndex?: "modal" | "nested";
}

export const Modal: React.FC<ModalProps> = ({
  onClose,
  title,
  description,
  icon,
  size = "md",
  headerActions,
  footer,
  children,
  bodyClassName = "",
  className = "",
  closeOnBackdrop = true,
  mobileFullHeight = true,
  zIndex = "modal",
}) => {
  const tokenRef = useRef<symbol | null>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    const token = Symbol("modal");
    tokenRef.current = token;
    openStack.push(token);

    const previouslyFocused = document.activeElement as HTMLElement | null;

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      if (openStack[openStack.length - 1] !== token) return;
      e.preventDefault();
      onCloseRef.current();
    };
    window.addEventListener("keydown", onKeyDown);

    return () => {
      window.removeEventListener("keydown", onKeyDown);
      const index = openStack.lastIndexOf(token);
      if (index !== -1) openStack.splice(index, 1);
      if (previouslyFocused && document.contains(previouslyFocused)) {
        previouslyFocused.focus();
      }
    };
  }, []);

  return (
    <div
      onClick={closeOnBackdrop ? onClose : undefined}
      className={`fixed inset-0 ${Z_CLASS[zIndex]} flex items-end justify-center bg-[var(--bg-backdrop)] backdrop-blur-xs max-sm:backdrop-blur-none sm:items-center sm:p-4`}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={typeof title === "string" ? title : undefined}
        onClick={(e) => e.stopPropagation()}
        className={`hmux-modal flex w-full flex-col overflow-hidden border rounded-t-2xl sm:rounded-2xl ${
          mobileFullHeight
            ? "h-[100dvh] sm:h-auto sm:max-h-[88dvh]"
            : "max-h-[92dvh] sm:max-h-[88dvh]"
        } ${SIZE_CLASS[size]} ${className}`}
      >
        <header className="flex shrink-0 items-start justify-between gap-3 border-b border-[var(--border-subtle)] px-4 py-3 sm:px-5 sm:py-4">
          <div className="flex min-w-0 items-start gap-3">
            {icon && (
              <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-indigo-500/15 text-indigo-500">
                {icon}
              </div>
            )}
            <div className="min-w-0">
              <h2 className="truncate text-sm font-semibold text-[var(--text-primary)] sm:text-base">
                {title}
              </h2>
              {description && (
                <p className="mt-0.5 text-xs leading-relaxed text-[var(--text-muted)]">
                  {description}
                </p>
              )}
            </div>
          </div>

          <div className="flex shrink-0 items-center gap-1">
            {headerActions}
            <button
              type="button"
              onClick={onClose}
              className="hmux-btn hmux-btn-icon hmux-btn-ghost"
              aria-label="关闭"
              title="关闭 (Esc)"
            >
              <IconX size={16} />
            </button>
          </div>
        </header>

        <div
          className={`min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 py-3 sm:px-5 sm:py-4 ${bodyClassName}`}
        >
          {children}
        </div>

        {footer && (
          <footer className="shrink-0 border-t border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] px-4 py-3 pb-[max(0.75rem,var(--safe-bottom))] sm:px-5">
            {footer}
          </footer>
        )}
      </div>
    </div>
  );
};
