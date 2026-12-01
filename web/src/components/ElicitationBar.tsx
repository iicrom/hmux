import React, { memo, useMemo, useState } from "react";
import { useHubActions, useHubSelector } from "../store/hubStore";
import type {
  ActiveUrlElicitation,
  ElicitationArrayProperty,
  ElicitationContentValue,
  ElicitationEnumOption,
  ElicitationNumberProperty,
  ElicitationPropertySchema,
  ElicitationRequestPayload,
  ElicitationStringProperty,
} from "../types/protocol";
import {
  IconCheck,
  IconClipboardList,
  IconCopy,
  IconExternalLink,
  IconX,
} from "./Icons";

function isKnownPropertyType(
  prop: ElicitationPropertySchema
): prop is
  | ElicitationStringProperty
  | ElicitationNumberProperty
  | { type: "boolean"; title?: string | null; description?: string | null; default?: boolean | null }
  | ElicitationArrayProperty {
  return (
    prop.type === "string" ||
    prop.type === "number" ||
    prop.type === "integer" ||
    prop.type === "boolean" ||
    prop.type === "array"
  );
}

function extractMultiSelectOptions(
  prop: ElicitationArrayProperty
): ElicitationEnumOption[] | null {
  const items = prop.items;
  if (!items || typeof items !== "object") return null;
  if ("anyOf" in items && Array.isArray(items.anyOf) && items.type === undefined) {
    return items.anyOf;
  }
  if (items.type === "string" && "enum" in items && Array.isArray(items.enum)) {
    return items.enum.map((val) => ({ const: String(val), title: String(val) }));
  }
  return null;
}

function toDatetimeLocalInput(iso: string): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(
    d.getHours()
  )}:${pad(d.getMinutes())}`;
}

function buildInitialDraft(
  properties: Record<string, ElicitationPropertySchema>
): Record<string, string | boolean | string[]> {
  const draft: Record<string, string | boolean | string[]> = {};
  for (const [key, prop] of Object.entries(properties)) {
    if (prop.type === "boolean") {
      draft[key] = Boolean(prop.default ?? false);
    } else if (prop.type === "array") {
      const arrProp = prop as ElicitationArrayProperty;
      draft[key] = Array.isArray(arrProp.default) ? [...arrProp.default] : [];
    } else if (prop.type === "number" || prop.type === "integer") {
      const numProp = prop as ElicitationNumberProperty;
      draft[key] =
        numProp.default !== undefined && numProp.default !== null
          ? String(numProp.default)
          : "";
    } else if (prop.type === "string") {
      const strProp = prop as ElicitationStringProperty;
      if (strProp.default !== undefined && strProp.default !== null) {
        draft[key] =
          strProp.format === "date-time"
            ? toDatetimeLocalInput(strProp.default)
            : strProp.default;
      } else {
        draft[key] = "";
      }
    }
  }
  return draft;
}

const EMPTY_ELICITATIONS: ElicitationRequestPayload[] = [];
const EMPTY_URL_ELICITATIONS: ActiveUrlElicitation[] = [];

export const ElicitationRequestCard = memo(function ElicitationRequestCard({
  tabId,
  request,
  queueIndex = 1,
  queueTotal = 1,
  compact = false,
}: {
  tabId: string;
  request: ElicitationRequestPayload;
  queueIndex?: number;
  queueTotal?: number;
  compact?: boolean;
}) {
  const resolveElicitation = useHubActions().resolveElicitation;

  const schema = request.requestedSchema;
  const properties = useMemo(
    () => (schema?.properties && typeof schema.properties === "object" ? schema.properties : {}),
    [schema]
  );
  const requiredSet = useMemo(
    () => new Set(Array.isArray(schema?.required) ? schema.required : []),
    [schema]
  );

  const [draft, setDraft] = useState<Record<string, string | boolean | string[]>>(() =>
    buildInitialDraft(properties)
  );
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [urlCopied, setUrlCopied] = useState(false);

  const unsupportedFields = useMemo(() => {
    if (request.mode !== "form") return [];
    const list: string[] = [];
    for (const [key, prop] of Object.entries(properties)) {
      if (!isKnownPropertyType(prop)) {
        list.push(`${key} (${prop.type || "unknown"})`);
      } else if (prop.type === "array") {
        if (!extractMultiSelectOptions(prop as ElicitationArrayProperty)) {
          list.push(`${key} (unsupported array items)`);
        }
      }
    }
    return list;
  }, [request.mode, properties]);

  const validateAndBuildContent = (): Record<string, ElicitationContentValue> | null => {
    const errors: Record<string, string> = {};
    const content: Record<string, ElicitationContentValue> = {};

    for (const [key, prop] of Object.entries(properties)) {
      const isReq = requiredSet.has(key);
      const rawVal = draft[key];

      if (prop.type === "boolean") {
        content[key] = Boolean(rawVal);
        continue;
      }

      if (prop.type === "array") {
        const arrProp = prop as ElicitationArrayProperty;
        const selected = Array.isArray(rawVal) ? rawVal : [];
        if (arrProp.minItems != null && selected.length < arrProp.minItems) {
          errors[key] = `至少需要选择 ${arrProp.minItems} 项`;
          continue;
        }
        if (arrProp.maxItems != null && selected.length > arrProp.maxItems) {
          errors[key] = `最多只能选择 ${arrProp.maxItems} 项`;
          continue;
        }
        if (isReq || selected.length > 0 || arrProp.default != null) {
          content[key] = selected;
        }
        continue;
      }

      if (prop.type === "number" || prop.type === "integer") {
        const numProp = prop as ElicitationNumberProperty;
        const str = typeof rawVal === "string" ? rawVal.trim() : "";
        if (!str) {
          if (isReq) {
            errors[key] = "此项为必填数值";
          }
          continue;
        }
        const parsed = Number(str);
        if (!Number.isFinite(parsed)) {
          errors[key] = "请输入有效的数字";
          continue;
        }
        if (prop.type === "integer" && !Number.isInteger(parsed)) {
          errors[key] = "请输入整数";
          continue;
        }
        if (numProp.minimum != null && parsed < numProp.minimum) {
          errors[key] = `数值不能小于 ${numProp.minimum}`;
          continue;
        }
        if (numProp.maximum != null && parsed > numProp.maximum) {
          errors[key] = `数值不能大于 ${numProp.maximum}`;
          continue;
        }
        content[key] = parsed;
        continue;
      }

      if (prop.type === "string") {
        const strProp = prop as ElicitationStringProperty;
        const val = typeof rawVal === "string" ? rawVal : "";
        const hasEnum =
          (Array.isArray(strProp.enum) && strProp.enum.length > 0) ||
          (Array.isArray(strProp.oneOf) && strProp.oneOf.length > 0);

        if (val.length === 0) {
          if (isReq && (hasEnum || strProp.format || strProp.default !== "")) {
            errors[key] = hasEnum ? "请选择一个选项" : "此项为必填内容";
            continue;
          }
          if (isReq) {
            content[key] = "";
          }
          continue;
        }

        if (strProp.minLength != null && val.length < strProp.minLength) {
          errors[key] = `长度不能少于 ${strProp.minLength} 个字符`;
          continue;
        }
        if (strProp.maxLength != null && val.length > strProp.maxLength) {
          errors[key] = `长度不能超过 ${strProp.maxLength} 个字符`;
          continue;
        }
        if (strProp.pattern) {
          try {
            const re = new RegExp(strProp.pattern);
            if (!re.test(val)) {
              errors[key] = `格式不符合要求 (${strProp.pattern})`;
              continue;
            }
          } catch {
            // ignore invalid agent regex
          }
        }

        let finalStr = val;
        if (strProp.format === "email") {
          if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(val.trim())) {
            errors[key] = "请输入有效的邮箱地址";
            continue;
          }
          finalStr = val.trim();
        } else if (strProp.format === "uri") {
          try {
            new URL(val.trim());
            finalStr = val.trim();
          } catch {
            errors[key] = "请输入有效的完整 URL (例如 https://...)";
            continue;
          }
        } else if (strProp.format === "date") {
          if (!/^\d{4}-\d{2}-\d{2}$/.test(val.trim())) {
            errors[key] = "请输入有效日期 (YYYY-MM-DD)";
            continue;
          }
          finalStr = val.trim();
        } else if (strProp.format === "date-time") {
          const d = new Date(val);
          if (Number.isNaN(d.getTime())) {
            errors[key] = "请输入有效的日期时间";
            continue;
          }
          // Preserve explicit ISO string if already formatted with Z/offset, else convert
          finalStr = /[zZ]|[+-]\d{2}:\d{2}$/.test(val.trim())
            ? val.trim()
            : d.toISOString();
        }

        content[key] = finalStr;
      }
    }

    setFieldErrors(errors);
    if (Object.keys(errors).length > 0) {
      return null;
    }
    return content;
  };

  const handleAcceptForm = async (e: React.FormEvent) => {
    e.preventDefault();
    if (unsupportedFields.length > 0) return;
    const content = validateAndBuildContent();
    if (!content) return;

    setSubmitting(true);
    setSubmitError(null);
    try {
      await resolveElicitation(
        request.request_id,
        { action: "accept", content },
        tabId,
        request
      );
    } catch (err) {
      setSubmitError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleAcceptUrl = async () => {
    if (request.url) {
      window.open(request.url, "_blank", "noopener,noreferrer");
    }
    setSubmitting(true);
    setSubmitError(null);
    try {
      await resolveElicitation(
        request.request_id,
        { action: "accept" },
        tabId,
        request
      );
    } catch (err) {
      setSubmitError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleDeclineOrCancel = async (action: "decline" | "cancel") => {
    setSubmitting(true);
    setSubmitError(null);
    try {
      await resolveElicitation(request.request_id, { action }, tabId, request);
    } catch (err) {
      setSubmitError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleCopyUrl = async () => {
    if (!request.url) return;
    try {
      await navigator.clipboard.writeText(request.url);
      setUrlCopied(true);
      setTimeout(() => setUrlCopied(false), 1500);
    } catch {
      // ignore
    }
  };

  const renderFormField = (key: string, prop: ElicitationPropertySchema) => {
    if (!isKnownPropertyType(prop)) return null;
    const isReq = requiredSet.has(key);
    const label = prop.title?.trim() || key;
    const err = fieldErrors[key];

    if (prop.type === "boolean") {
      const checked = Boolean(draft[key]);
      return (
        <div
          key={key}
          className="rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel)] px-3 py-2.5"
        >
          <label className="flex cursor-pointer items-start justify-between gap-3">
            <div className="min-w-0">
              <div className="text-xs font-semibold text-[var(--text-primary)]">
                {label}
                {isReq && <span className="ml-1 text-rose-500">*</span>}
              </div>
              {prop.description && (
                <p className="mt-0.5 text-[11px] leading-snug text-[var(--text-muted)]">
                  {prop.description}
                </p>
              )}
            </div>
            <input
              type="checkbox"
              checked={checked}
              onChange={(e) =>
                setDraft((prev) => ({ ...prev, [key]: e.target.checked }))
              }
              className="mt-0.5 h-4 w-4 shrink-0 cursor-pointer rounded border-[var(--border-strong)] accent-indigo-600"
            />
          </label>
        </div>
      );
    }

    if (prop.type === "array") {
      const arrProp = prop as ElicitationArrayProperty;
      const options = extractMultiSelectOptions(arrProp) ?? [];
      const selected = Array.isArray(draft[key]) ? (draft[key] as string[]) : [];

      const toggleOption = (val: string) => {
        setDraft((prev) => {
          const cur = Array.isArray(prev[key]) ? (prev[key] as string[]) : [];
          const next = cur.includes(val)
            ? cur.filter((x) => x !== val)
            : [...cur, val];
          return { ...prev, [key]: next };
        });
        setFieldErrors((prev) => {
          if (!prev[key]) return prev;
          const next = { ...prev };
          delete next[key];
          return next;
        });
      };

      return (
        <div key={key} className="space-y-1.5">
          <div className="flex items-center justify-between gap-2">
            <label className="text-xs font-semibold text-[var(--text-primary)]">
              {label}
              {isReq && <span className="ml-1 text-rose-500">*</span>}
            </label>
            {(arrProp.minItems != null || arrProp.maxItems != null) && (
              <span className="font-mono text-[10px] text-[var(--text-muted)]">
                已选 {selected.length}
                {arrProp.minItems != null ? ` · 最少 ${arrProp.minItems}` : ""}
                {arrProp.maxItems != null ? ` · 最多 ${arrProp.maxItems}` : ""}
              </span>
            )}
          </div>
          {arrProp.description && (
            <p className="text-[11px] leading-snug text-[var(--text-muted)]">
              {arrProp.description}
            </p>
          )}
          <div className="flex flex-wrap gap-1.5">
            {options.map((opt) => {
              const active = selected.includes(opt.const);
              return (
                <button
                  key={opt.const}
                  type="button"
                  onClick={() => toggleOption(opt.const)}
                  title={opt.description ?? opt.const}
                  className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-left text-xs transition-colors ${
                    active
                      ? "border-indigo-500 bg-indigo-500/15 font-medium text-indigo-600 dark:text-indigo-300"
                      : "border-[var(--border-default)] bg-[var(--bg-panel)] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
                  }`}
                >
                  <span
                    className={`flex h-3.5 w-3.5 shrink-0 items-center justify-center rounded border text-[10px] ${
                      active
                        ? "border-indigo-500 bg-indigo-600 text-white"
                        : "border-[var(--border-strong)]"
                    }`}
                  >
                    {active && "✓"}
                  </span>
                  <span>{opt.title}</span>
                </button>
              );
            })}
          </div>
          {err && <div className="text-[11px] text-rose-500">{err}</div>}
        </div>
      );
    }

    if (prop.type === "number" || prop.type === "integer") {
      const numProp = prop as ElicitationNumberProperty;
      const val = typeof draft[key] === "string" ? (draft[key] as string) : "";
      const rangeHints: string[] = [prop.type === "integer" ? "整数" : "数值"];
      if (numProp.minimum != null) rangeHints.push(`≥ ${numProp.minimum}`);
      if (numProp.maximum != null) rangeHints.push(`≤ ${numProp.maximum}`);

      return (
        <div key={key} className="space-y-1">
          <div className="flex items-center justify-between gap-2">
            <label className="text-xs font-semibold text-[var(--text-primary)]">
              {label}
              {isReq && <span className="ml-1 text-rose-500">*</span>}
            </label>
            <span className="font-mono text-[10px] text-[var(--text-muted)]">
              {rangeHints.join(" · ")}
            </span>
          </div>
          {numProp.description && (
            <p className="text-[11px] leading-snug text-[var(--text-muted)]">
              {numProp.description}
            </p>
          )}
          <input
            type="number"
            step={prop.type === "integer" ? 1 : "any"}
            min={numProp.minimum ?? undefined}
            max={numProp.maximum ?? undefined}
            value={val}
            onChange={(e) => {
              setDraft((prev) => ({ ...prev, [key]: e.target.value }));
              setFieldErrors((prev) => {
                if (!prev[key]) return prev;
                const next = { ...prev };
                delete next[key];
                return next;
              });
            }}
            placeholder={isReq ? "请输入数值..." : "可选数值..."}
            className="hmux-input w-full rounded-xl border px-3 py-1.5 font-mono text-xs"
          />
          {err && <div className="text-[11px] text-rose-500">{err}</div>}
        </div>
      );
    }

    // prop.type === "string"
    const strProp = prop as ElicitationStringProperty;
    const val = typeof draft[key] === "string" ? (draft[key] as string) : "";

    const singleSelectOptions: ElicitationEnumOption[] | null =
      Array.isArray(strProp.oneOf) && strProp.oneOf.length > 0
        ? strProp.oneOf
        : Array.isArray(strProp.enum) && strProp.enum.length > 0
          ? strProp.enum.map((v) => ({ const: v, title: v }))
          : null;

    if (singleSelectOptions) {
      const selectedOpt = singleSelectOptions.find((o) => o.const === val);
      return (
        <div key={key} className="space-y-1">
          <label className="block text-xs font-semibold text-[var(--text-primary)]">
            {label}
            {isReq && <span className="ml-1 text-rose-500">*</span>}
          </label>
          {strProp.description && (
            <p className="text-[11px] leading-snug text-[var(--text-muted)]">
              {strProp.description}
            </p>
          )}
          {singleSelectOptions.length <= 5 ? (
            <div className="flex flex-wrap gap-1.5">
              {singleSelectOptions.map((opt) => {
                const active = val === opt.const;
                return (
                  <button
                    key={opt.const}
                    type="button"
                    onClick={() => {
                      setDraft((prev) => ({
                        ...prev,
                        [key]: active && !isReq ? "" : opt.const,
                      }));
                      setFieldErrors((prev) => {
                        if (!prev[key]) return prev;
                        const next = { ...prev };
                        delete next[key];
                        return next;
                      });
                    }}
                    title={opt.description ?? opt.const}
                    className={`rounded-lg border px-3 py-1.5 text-left text-xs transition-colors ${
                      active
                        ? "border-indigo-500 bg-indigo-600 font-medium text-white shadow-2xs"
                        : "border-[var(--border-default)] bg-[var(--bg-panel)] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    {opt.title}
                  </button>
                );
              })}
            </div>
          ) : (
            <select
              value={val}
              onChange={(e) => {
                setDraft((prev) => ({ ...prev, [key]: e.target.value }));
                setFieldErrors((prev) => {
                  if (!prev[key]) return prev;
                  const next = { ...prev };
                  delete next[key];
                  return next;
                });
              }}
              className="hmux-input w-full rounded-xl border px-3 py-1.5 text-xs"
            >
              <option value="">{isReq ? "请选择..." : "(不选 / 留空)"}</option>
              {singleSelectOptions.map((opt) => (
                <option key={opt.const} value={opt.const}>
                  {opt.title}
                  {opt.title !== opt.const ? ` (${opt.const})` : ""}
                </option>
              ))}
            </select>
          )}
          {selectedOpt?.description && (
            <p className="text-[11px] text-indigo-600 dark:text-indigo-300">
              {selectedOpt.description}
            </p>
          )}
          {err && <div className="text-[11px] text-rose-500">{err}</div>}
        </div>
      );
    }

    const inputType =
      strProp.format === "email"
        ? "email"
        : strProp.format === "uri"
          ? "url"
          : strProp.format === "date"
            ? "date"
            : strProp.format === "date-time"
              ? "datetime-local"
              : "text";

    const placeholder =
      strProp.format === "email"
        ? "name@example.com"
        : strProp.format === "uri"
          ? "https://example.com"
          : isReq
            ? `请输入 ${label}...`
            : "可选...";

    return (
      <div key={key} className="space-y-1">
        <div className="flex items-center justify-between gap-2">
          <label className="text-xs font-semibold text-[var(--text-primary)]">
            {label}
            {isReq && <span className="ml-1 text-rose-500">*</span>}
          </label>
          {strProp.format && (
            <span className="font-mono text-[10px] text-[var(--text-muted)]">
              {strProp.format}
            </span>
          )}
        </div>
        {strProp.description && (
          <p className="text-[11px] leading-snug text-[var(--text-muted)]">
            {strProp.description}
          </p>
        )}
        <input
          type={inputType}
          value={val}
          minLength={strProp.minLength ?? undefined}
          maxLength={strProp.maxLength ?? undefined}
          onChange={(e) => {
            setDraft((prev) => ({ ...prev, [key]: e.target.value }));
            setFieldErrors((prev) => {
              if (!prev[key]) return prev;
              const next = { ...prev };
              delete next[key];
              return next;
            });
          }}
          placeholder={placeholder}
          className="hmux-input w-full rounded-xl border px-3 py-1.5 text-xs"
        />
        {err && <div className="text-[11px] text-rose-500">{err}</div>}
      </div>
    );
  };

  let parsedUrlHost: string | null = null;
  if (request.mode === "url" && request.url) {
    try {
      parsedUrlHost = new URL(request.url).host;
    } catch {
      parsedUrlHost = null;
    }
  }

  return (
    <div
      className={
        compact
          ? "space-y-3"
          : "mx-4 mb-2 shrink-0 rounded-2xl border border-violet-500/50 bg-violet-500/[0.08] px-4 py-3.5 shadow-md backdrop-blur-xs"
      }
    >
      {/* Header */}
      <div className="flex flex-wrap items-start justify-between gap-2 select-none">
        <div className="flex min-w-0 items-start gap-2.5">
          <span className="mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded-lg bg-violet-500/20 text-violet-600 dark:text-violet-300">
            {request.mode === "url" ? (
              <IconExternalLink size={14} />
            ) : (
              <IconClipboardList size={15} />
            )}
          </span>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="text-xs font-bold text-violet-700 dark:text-violet-300">
                {request.mode === "url"
                  ? "ACP 外部链接交互请求 (URL Elicitation)"
                  : request.mode === "form"
                    ? schema?.title?.trim() || "ACP 结构化信息采集 (Form Elicitation)"
                    : `ACP 交互请求 (${request.mode})`}
              </span>
              {queueTotal > 1 && (
                <span className="rounded-full bg-violet-500/25 px-1.5 py-0.2 text-[10px] font-bold text-violet-700 dark:text-violet-200">
                  队列 {queueIndex} / {queueTotal}
                </span>
              )}
              {request.is_read_only_subagent && (
                <span className="rounded border border-amber-500/40 bg-amber-500/15 px-1.5 py-0.2 text-[10px] font-semibold text-amber-600 dark:text-amber-300">
                  子代理请求输入
                </span>
              )}
              {request.toolCallId && (
                <span className="rounded border border-[var(--border-default)] bg-[var(--bg-panel)] px-1.5 py-0.2 font-mono text-[10px] text-[var(--text-muted)]">
                  tool: {request.toolCallId}
                </span>
              )}
            </div>
            <p className="mt-1 select-text text-xs leading-relaxed text-[var(--text-primary)]">
              {request.message}
            </p>
            {schema?.description && (
              <p className="mt-0.5 select-text text-[11px] text-[var(--text-muted)]">
                {schema.description}
              </p>
            )}
          </div>
        </div>
      </div>

      {/* Mode Body */}
      {request.mode === "form" ? (
        <form onSubmit={(e) => void handleAcceptForm(e)} className="mt-3 space-y-3">
          {unsupportedFields.length > 0 && (
            <div className="rounded-xl border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-700 dark:text-amber-300">
              该表单包含当前客户端未识别的自定义字段类型 ({unsupportedFields.join(", ")})。按 ACP 规范不渲染未知控件，您可以选择拒绝或取消。
            </div>
          )}

          {Object.keys(properties).length > 0 && (
            <div className="max-h-64 space-y-2.5 overflow-y-auto pr-1">
              {Object.entries(properties).map(([key, prop]) =>
                renderFormField(key, prop)
              )}
            </div>
          )}

          {submitError && (
            <div className="text-xs text-rose-500">{submitError}</div>
          )}

          <div className="flex flex-wrap items-center justify-end gap-2 pt-1 select-none">
            <button
              type="button"
              disabled={submitting}
              onClick={() => void handleDeclineOrCancel("cancel")}
              className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-surface)] disabled:opacity-50"
            >
              取消 (Cancel)
            </button>
            <button
              type="button"
              disabled={submitting}
              onClick={() => void handleDeclineOrCancel("decline")}
              className="rounded-lg bg-rose-600/85 px-3 py-1.5 text-xs font-medium text-white hover:bg-rose-500 disabled:opacity-50"
            >
              拒绝提供 (Decline)
            </button>
            <button
              type="submit"
              disabled={submitting || unsupportedFields.length > 0}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-semibold text-white shadow-xs hover:bg-indigo-500 disabled:cursor-not-allowed disabled:opacity-50"
            >
              <IconCheck size={13} />
              <span>{submitting ? "提交中..." : "确认提交 (Accept)"}</span>
            </button>
          </div>
        </form>
      ) : request.mode === "url" ? (
        <div className="mt-3 space-y-2.5">
          {request.url && (
            <div className="flex items-center justify-between gap-2 rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel)] px-3 py-2 text-xs">
              <div className="min-w-0 flex-1">
                {parsedUrlHost && (
                  <div className="mb-0.5 text-[10px] font-semibold text-indigo-600 dark:text-indigo-300">
                    目标域名: {parsedUrlHost}
                  </div>
                )}
                <div className="truncate select-text font-mono text-[11px] text-[var(--text-secondary)]">
                  {request.url}
                </div>
              </div>
              <button
                type="button"
                onClick={() => void handleCopyUrl()}
                className="inline-flex shrink-0 items-center gap-1 rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] select-none"
              >
                {urlCopied ? (
                  <>
                    <IconCheck size={11} className="text-emerald-500" />
                    <span>已复制</span>
                  </>
                ) : (
                  <>
                    <IconCopy size={11} />
                    <span>复制链接</span>
                  </>
                )}
              </button>
            </div>
          )}

          {submitError && (
            <div className="text-xs text-rose-500">{submitError}</div>
          )}

          <div className="flex flex-wrap items-center justify-end gap-2 select-none">
            <button
              type="button"
              disabled={submitting}
              onClick={() => void handleDeclineOrCancel("cancel")}
              className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-surface)] disabled:opacity-50"
            >
              取消
            </button>
            <button
              type="button"
              disabled={submitting}
              onClick={() => void handleDeclineOrCancel("decline")}
              className="rounded-lg bg-rose-600/85 px-3 py-1.5 text-xs font-medium text-white hover:bg-rose-500 disabled:opacity-50"
            >
              拒绝
            </button>
            <button
              type="button"
              disabled={submitting}
              onClick={() => void handleAcceptUrl()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-semibold text-white shadow-xs hover:bg-indigo-500 disabled:opacity-50"
            >
              <IconExternalLink size={13} />
              <span>打开链接并继续</span>
            </button>
          </div>
        </div>
      ) : (
        <div className="mt-3 space-y-2.5">
          <div className="rounded-xl border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-700 dark:text-amber-300">
            不支持的 Elicitation 模式: <code className="font-mono">{request.mode}</code>
          </div>
          {submitError && (
            <div className="text-xs text-rose-500">{submitError}</div>
          )}
          <div className="flex items-center justify-end gap-2 select-none">
            <button
              type="button"
              disabled={submitting}
              onClick={() => void handleDeclineOrCancel("cancel")}
              className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-surface)] disabled:opacity-50"
            >
              取消
            </button>
            <button
              type="button"
              disabled={submitting}
              onClick={() => void handleDeclineOrCancel("decline")}
              className="rounded-lg bg-rose-600/85 px-3 py-1.5 text-xs font-medium text-white hover:bg-rose-500 disabled:opacity-50"
            >
              拒绝
            </button>
          </div>
        </div>
      )}
    </div>
  );
});
ElicitationRequestCard.displayName = "ElicitationRequestCard";

export const ElicitationBar = memo(function ElicitationBar({ tabId }: { tabId: string }) {
  const dismissUrlElicitation = useHubActions().dismissUrlElicitation;
  const queue = useHubSelector((s) => s.pendingElicitations[tabId] ?? EMPTY_ELICITATIONS);
  const activeUrls = useHubSelector(
    (s) => s.activeUrlElicitations[tabId] ?? EMPTY_URL_ELICITATIONS
  );

  if (queue.length === 0 && activeUrls.length === 0) return null;

  const current = queue[0];

  return (
    <>
      {activeUrls.map((u) => (
        <div
          key={u.elicitationId}
          className="mx-4 mb-2 flex shrink-0 flex-wrap items-center justify-between gap-2 rounded-xl border border-indigo-500/40 bg-indigo-500/10 px-3.5 py-2 text-xs select-none"
        >
          <div className="flex min-w-0 items-center gap-2">
            <span className="h-2 w-2 shrink-0 animate-ping rounded-full bg-indigo-500" />
            <span className="truncate text-[var(--text-primary)]">
              正在等待外部浏览器流程完成:{" "}
              <span className="text-[var(--text-secondary)]">{u.message}</span>
            </span>
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            <a
              href={u.url}
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-1 rounded-lg border border-indigo-500/40 bg-[var(--bg-panel)] px-2 py-1 text-[11px] font-medium text-indigo-600 hover:bg-[var(--bg-surface)] dark:text-indigo-300"
            >
              <IconExternalLink size={11} />
              <span>重新打开链接</span>
            </a>
            <button
              type="button"
              onClick={() => dismissUrlElicitation(tabId, u.elicitationId)}
              className="rounded p-1 text-[var(--text-muted)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
              title="隐藏此提示"
            >
              <IconX size={13} />
            </button>
          </div>
        </div>
      ))}

      {current && (
        <ElicitationRequestCard
          key={current.request_id}
          tabId={tabId}
          request={current}
          queueIndex={1}
          queueTotal={queue.length}
        />
      )}
    </>
  );
});
ElicitationBar.displayName = "ElicitationBar";
