import React, { memo, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useHubActions } from "../store/hubStore";
import type {
  SessionConfigOption,
  SessionConfigSelectGroup,
  SessionConfigSelectOption,
  SessionSnapshot,
} from "../types/protocol";
import {
  IconBrain,
  IconCheck,
  IconChevronDown,
  IconCpu,
  IconSearch,
  IconSliders,
} from "./Icons";
import {
  canMutateSessionConfig,
  getConfigMutationDisabledReason,
} from "../utils/inSessionOps";

type SelectConfigOption = Extract<SessionConfigOption, { type: "select" }>;

export function isGroupedOptions(
  options: SessionConfigSelectOption[] | SessionConfigSelectGroup[]
): options is SessionConfigSelectGroup[] {
  return (
    options.length > 0 &&
    "options" in options[0] &&
    Array.isArray(options[0].options)
  );
}

export function flattenSelectOptions(
  options: SessionConfigSelectOption[] | SessionConfigSelectGroup[]
): SessionConfigSelectOption[] {
  if (isGroupedOptions(options)) {
    return options.flatMap((g) => g.options);
  }
  return options;
}

export function findModelOption(
  options: SessionConfigOption[] | undefined
): SelectConfigOption | undefined {
  if (!options) return undefined;
  return options.find(
    (o): o is SelectConfigOption =>
      o.type === "select" && (o.category === "model" || o.id === "model")
  );
}

export function findEffortOption(
  options: SessionConfigOption[] | undefined
): SelectConfigOption | undefined {
  if (!options) return undefined;
  return options.find(
    (o): o is SelectConfigOption =>
      o.type === "select" &&
      (o.category === "thought_level" ||
        o.id === "effort" ||
        o.id === "thought_level" ||
        o.id === "reasoning_effort")
  );
}

export function findOptionDisplayName(
  option: SelectConfigOption | undefined
): string | null {
  if (!option) return null;
  const flat = flattenSelectOptions(option.options);
  const found = flat.find((item) => item.value === option.currentValue);
  return found?.name ?? option.currentValue;
}

interface SelectPopoverProps {
  option: SelectConfigOption;
  icon: React.ReactNode;
  disabled: boolean;
  disabledReason?: string;
  updating: boolean;
  searchable?: boolean;
  align?: "left" | "right";
  onSelect: (value: string) => void;
}

const SelectPopover: React.FC<SelectPopoverProps> = ({
  option,
  icon,
  disabled,
  disabledReason,
  updating,
  searchable = false,
  align = "left",
  onSelect,
}) => {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [maxHeight, setMaxHeight] = useState<number | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  const flat = useMemo(
    () => flattenSelectOptions(option.options),
    [option.options]
  );
  const activeItem = useMemo(
    () => flat.find((item) => item.value === option.currentValue),
    [flat, option.currentValue]
  );

  const showSearch = searchable || flat.length > 6;

  useEffect(() => {
    if (disabled && open) {
      setOpen(false);
    }
  }, [disabled, open]);

  useEffect(() => {
    if (!open) return;
    setQuery("");
    const timer = setTimeout(() => {
      searchInputRef.current?.focus();
    }, 0);

    const onPointerDown = (e: PointerEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpen(false);
      }
    };

    document.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  // The popover opens upward from the composer; cap its height so a long option
  // list can never run off the top of the viewport (or behind the mobile keyboard).
  useLayoutEffect(() => {
    if (!open) {
      setMaxHeight(null);
      return;
    }
    const el = popoverRef.current;
    if (!el) return;
    const available = el.getBoundingClientRect().bottom - 12;
    setMaxHeight(Math.max(180, Math.floor(available)));
  }, [open]);

  const normalizedQuery = query.trim().toLowerCase();

  const matchesQuery = (item: SessionConfigSelectOption) => {
    if (!normalizedQuery) return true;
    return (
      item.name.toLowerCase().includes(normalizedQuery) ||
      item.value.toLowerCase().includes(normalizedQuery) ||
      (item.description?.toLowerCase().includes(normalizedQuery) ?? false)
    );
  };

  const filteredFlat = useMemo(
    () => flat.filter(matchesQuery),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [flat, normalizedQuery]
  );

  const filteredGroups = useMemo(() => {
    if (!isGroupedOptions(option.options)) return null;
    return option.options
      .map((g) => ({
        ...g,
        options: g.options.filter(matchesQuery),
      }))
      .filter((g) => g.options.length > 0);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [option.options, normalizedQuery]);

  const handleChoose = (val: string) => {
    setOpen(false);
    if (val !== option.currentValue) {
      onSelect(val);
    }
  };

  const renderOptionRow = (item: SessionConfigSelectOption) => {
    const selected = item.value === option.currentValue;
    return (
      <button
        key={item.value}
        type="button"
        onClick={() => handleChoose(item.value)}
        className={`flex w-full items-start justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs transition-colors ${
          selected
            ? "bg-indigo-500/15 text-[var(--text-primary)]"
            : "text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
        }`}
      >
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5">
            <span className={`truncate ${selected ? "font-semibold" : "font-medium"}`}>
              {item.name}
            </span>
          </div>
          {item.value !== item.name && (
            <div className="truncate font-mono text-[10px] text-[var(--text-muted)]">
              {item.value}
            </div>
          )}
          {item.description && (
            <div className="mt-0.5 line-clamp-2 text-[10px] leading-snug text-[var(--text-muted)]">
              {item.description}
            </div>
          )}
        </div>
        {selected && (
          <IconCheck size={13} className="mt-0.5 shrink-0 text-indigo-500" />
        )}
      </button>
    );
  };

  const displayLabel = activeItem?.name ?? option.currentValue;

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        disabled={disabled || updating}
        onClick={() => setOpen((prev) => !prev)}
        title={
          disabled && disabledReason
            ? disabledReason
            : `${option.name}: ${displayLabel} (${option.currentValue})${
                option.description ? ` — ${option.description}` : ""
              }`
        }
        className={`inline-flex max-w-[230px] items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs transition-colors disabled:cursor-not-allowed disabled:opacity-55 ${
          open
            ? "border-indigo-500 bg-indigo-500/10 text-[var(--text-primary)]"
            : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-primary)] hover:border-indigo-500/50 hover:bg-[var(--bg-surface-hover)]"
        }`}
      >
        <span className="shrink-0">{icon}</span>
        <span className="truncate font-medium">{displayLabel}</span>
        {updating ? (
          <span className="h-3 w-3 shrink-0 animate-spin rounded-full border-2 border-indigo-500 border-t-transparent" />
        ) : (
          <IconChevronDown
            size={12}
            className={`shrink-0 text-[var(--text-muted)] transition-transform ${
              open ? "rotate-180" : ""
            }`}
          />
        )}
      </button>

      {open && (
        <div
          ref={popoverRef}
          style={maxHeight ? { maxHeight } : undefined}
          className={`hmux-float absolute bottom-full z-[var(--z-popover)] mb-1.5 flex w-80 max-w-[calc(100vw-2rem)] flex-col overflow-hidden rounded-xl border ${
            align === "right" ? "right-0" : "left-0"
          }`}
        >
          <div className="shrink-0 border-b border-[var(--border-subtle)] px-3 py-2">
            <div className="flex items-center justify-between text-[11px] font-semibold text-[var(--text-secondary)]">
              <span>{option.name}</span>
              <span className="font-mono text-[10px] font-normal text-[var(--text-muted)]">
                {flat.length} 项可选
              </span>
            </div>
            {showSearch && (
              <div className="relative mt-1.5">
                <IconSearch
                  size={12}
                  className="pointer-events-none absolute top-2 left-2.5 text-[var(--text-muted)]"
                />
                <input
                  ref={searchInputRef}
                  type="text"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && filteredFlat.length > 0) {
                      e.preventDefault();
                      handleChoose(filteredFlat[0].value);
                    }
                  }}
                  placeholder={`搜索 ${option.name} 名称或 ID...`}
                  className="hmux-input w-full rounded-lg border py-1 pr-2.5 pl-7 text-xs placeholder-[var(--text-muted)]"
                />
              </div>
            )}
          </div>

          <div className="max-h-64 space-y-0.5 overflow-y-auto p-1.5">
            {filteredGroups ? (
              filteredGroups.length === 0 ? (
                <div className="py-6 text-center text-xs text-[var(--text-muted)]">
                  没有匹配的选项
                </div>
              ) : (
                filteredGroups.map((group) => (
                  <div key={group.group} className="mb-1.5 last:mb-0">
                    <div className="px-2 py-1 text-[10px] font-bold tracking-wider text-[var(--text-muted)] uppercase">
                      {group.name}
                    </div>
                    <div className="space-y-0.5">
                      {group.options.map(renderOptionRow)}
                    </div>
                  </div>
                ))
              )
            ) : filteredFlat.length === 0 ? (
              <div className="py-6 text-center text-xs text-[var(--text-muted)]">
                没有匹配的选项
              </div>
            ) : (
              filteredFlat.map(renderOptionRow)
            )}
          </div>
        </div>
      )}
    </div>
  );
};

export const SessionConfigBar = memo(function SessionConfigBar({
  session,
  onError,
}: {
  session: SessionSnapshot;
  onError: (msg: string | null) => void;
}) {
  const { setConfigOption, setSessionMode } = useHubActions();
  const [updatingKey, setUpdatingKey] = useState<string | null>(null);

  const options = session.config_options ?? [];
  const modelOption = useMemo(() => findModelOption(options), [options]);
  const effortOption = useMemo(() => findEffortOption(options), [options]);
  const nativeModeOption = useMemo<SelectConfigOption | null>(() => {
    const modes = session.session_modes;
    if (!modes || !modes.available_modes || modes.available_modes.length === 0) {
      return null;
    }
    return {
      id: "__session_mode__",
      name: "Mode",
      description: "ACP 会话模式 (session/set_mode)",
      category: "mode",
      type: "select",
      currentValue: modes.current_mode_id,
      options: modes.available_modes.map((m) => ({
        value: m.id,
        name: m.name,
        description: m.description,
      })),
    };
  }, [session.session_modes]);
  const extraOptions = useMemo(
    () =>
      options.filter(
        (o) =>
          o !== modelOption &&
          o !== effortOption &&
          !(nativeModeOption && (o.category === "mode" || o.id === "mode"))
      ),
    [options, modelOption, effortOption, nativeModeOption]
  );

  if (options.length === 0 && !nativeModeOption) {
    if (session.status === "starting") {
      return (
        <div className="mb-2 flex items-center gap-1.5 text-[11px] text-[var(--text-muted)]">
          <span className="h-2.5 w-2.5 animate-spin rounded-full border-2 border-indigo-500 border-t-transparent" />
          <span>正在获取 Agent 模型列表与 Effort 选项...</span>
        </div>
      );
    }
    return null;
  }

  const canMutateConfig = canMutateSessionConfig(session.status);
  const disabledReason = getConfigMutationDisabledReason(session.status);

  const handleUpdate = async (configId: string, value: string | boolean) => {
    onError(null);
    const key = `${configId}:${String(value)}`;
    setUpdatingKey(key);
    try {
      await setConfigOption(session.tab_id, configId, value);
    } catch (err) {
      onError(err instanceof Error ? err.message : String(err));
    } finally {
      setUpdatingKey(null);
    }
  };

  const handleSessionModeChange = async (modeId: string) => {
    onError(null);
    const key = `__session_mode__:${modeId}`;
    setUpdatingKey(key);
    try {
      await setSessionMode(session.tab_id, modeId);
    } catch (err) {
      onError(err instanceof Error ? err.message : String(err));
    } finally {
      setUpdatingKey(null);
    }
  };

  const renderEffortControl = (opt: SelectConfigOption) => {
    if (!isGroupedOptions(opt.options) && opt.options.length <= 5) {
      return (
        <div
          className="hmux-scroll-x inline-flex max-w-full items-center gap-1 rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] p-0.5"
          title={disabledReason ?? opt.description ?? opt.name}
        >
          <span className="inline-flex shrink-0 items-center gap-1 px-1.5 text-[11px] font-medium text-[var(--text-muted)]">
            <IconBrain size={12} className="text-indigo-500" />
            <span className="hidden sm:inline">{opt.name}</span>
          </span>
          {opt.options.map((choice) => {
            const active = choice.value === opt.currentValue;
            const pendingThis = updatingKey === `${opt.id}:${choice.value}`;
            return (
              <button
                key={choice.value}
                type="button"
                disabled={!canMutateConfig || updatingKey !== null}
                onClick={() => {
                  if (!active) {
                    void handleUpdate(opt.id, choice.value);
                  }
                }}
                title={choice.description ?? choice.value}
                className={`inline-flex shrink-0 items-center gap-1 rounded-md px-2 py-0.5 text-[11px] font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-55 ${
                  active
                    ? "bg-indigo-600 text-white shadow-xs"
                    : "text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
                }`}
              >
                {pendingThis && (
                  <span className="h-2.5 w-2.5 animate-spin rounded-full border-2 border-current border-t-transparent" />
                )}
                <span>{choice.name}</span>
              </button>
            );
          })}
        </div>
      );
    }

    return (
      <SelectPopover
        option={opt}
        icon={<IconBrain size={12} className="text-indigo-500" />}
        disabled={!canMutateConfig || updatingKey !== null}
        disabledReason={disabledReason}
        updating={updatingKey?.startsWith(`${opt.id}:`) ?? false}
        onSelect={(val) => void handleUpdate(opt.id, val)}
      />
    );
  };

  return (
    <div className="mb-2 flex flex-wrap items-center gap-2">
      {modelOption && (
        <SelectPopover
          option={modelOption}
          icon={<IconCpu size={12} className="text-indigo-500" />}
          disabled={!canMutateConfig || updatingKey !== null}
          disabledReason={disabledReason}
          updating={updatingKey?.startsWith(`${modelOption.id}:`) ?? false}
          searchable
          onSelect={(val) => void handleUpdate(modelOption.id, val)}
        />
      )}

      {effortOption && renderEffortControl(effortOption)}

      {(nativeModeOption || extraOptions.length > 0) && (
        <div className="flex flex-wrap items-center gap-1.5 sm:ml-auto">
          {nativeModeOption && (
            <SelectPopover
              option={nativeModeOption}
              icon={<IconSliders size={11} className="text-amber-500" />}
              disabled={!canMutateConfig || updatingKey !== null}
              disabledReason={disabledReason}
              updating={updatingKey?.startsWith("__session_mode__:") ?? false}
              align="right"
              onSelect={(val) => void handleSessionModeChange(val)}
            />
          )}
          {extraOptions.map((opt) => {
            if (opt.type === "select") {
              return (
                <SelectPopover
                  key={opt.id}
                  option={opt}
                  icon={<IconSliders size={11} className="text-[var(--text-muted)]" />}
                  disabled={!canMutateConfig || updatingKey !== null}
                  disabledReason={disabledReason}
                  updating={updatingKey?.startsWith(`${opt.id}:`) ?? false}
                  align="right"
                  onSelect={(val) => void handleUpdate(opt.id, val)}
                />
              );
            }

            const nextBool = !opt.currentValue;
            const pendingThis = updatingKey === `${opt.id}:${String(nextBool)}`;
            return (
              <button
                key={opt.id}
                type="button"
                disabled={!canMutateConfig || updatingKey !== null}
                onClick={() => void handleUpdate(opt.id, nextBool)}
                title={disabledReason ?? opt.description ?? opt.name}
                className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-55 ${
                  opt.currentValue
                    ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
                    : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
                }`}
              >
                {pendingThis && (
                  <span className="h-2.5 w-2.5 animate-spin rounded-full border-2 border-current border-t-transparent" />
                )}
                <span>{opt.name}</span>
                <span className="font-mono text-[10px]">
                  {opt.currentValue ? "ON" : "OFF"}
                </span>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
});
SessionConfigBar.displayName = "SessionConfigBar";
