import React from "react";
import { useHubActions, useHubSelector } from "../store/hubStore";
import { SHORTCUT_GROUPS } from "../utils/shortcuts";
import { IconKeyboard } from "./Icons";
import { Modal } from "./Modal";

export const ShortcutsHelpModal: React.FC = () => {
  const open = useHubSelector((s) => s.shortcutsHelpOpen);
  const { setShortcutsHelpOpen } = useHubActions();

  if (!open) return null;

  return (
    <Modal
      onClose={() => setShortcutsHelpOpen(false)}
      title="键盘快捷键"
      description="按 ? 可随时打开或关闭本面板"
      icon={<IconKeyboard size={16} />}
      size="lg"
      mobileFullHeight={false}
    >
      <div className="grid gap-5 sm:grid-cols-2">
        {SHORTCUT_GROUPS.map((group) => (
          <section key={group.group}>
            <h3 className="mb-2 text-xs font-semibold text-[var(--text-muted)]">
              {group.group}
            </h3>
            <dl className="space-y-1.5">
              {group.items.map((item) => (
                <div
                  key={`${group.group}-${item.label}`}
                  className="flex items-baseline justify-between gap-3 text-xs"
                >
                  <dt className="min-w-0 text-[var(--text-primary)]">
                    {item.label}
                    {item.note && (
                      <span className="ml-1.5 text-[11px] text-[var(--text-muted)]">
                        {item.note}
                      </span>
                    )}
                  </dt>
                  <dd className="flex shrink-0 items-center gap-1">
                    {item.keys.map((key) => (
                      <kbd key={key} className="hmux-kbd">
                        {key}
                      </kbd>
                    ))}
                  </dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
      </div>
    </Modal>
  );
};
