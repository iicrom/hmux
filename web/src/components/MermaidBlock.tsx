import React, { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useHubSelector } from "../store/hubStore";
import {
  allocateMermaidInstanceId,
  extractMermaidErrorMessage,
  getCachedMermaidSvg,
  normalizeMermaidCode,
  parseSvgDimensions,
  renderMermaidSvg,
  scopeMermaidSvgIds,
} from "../utils/mermaid";
import {
  IconAlertTriangle,
  IconCheck,
  IconCode,
  IconCopy,
  IconDownload,
  IconEye,
  IconLoader,
  IconMaximize,
  IconZoomIn,
  IconZoomOut,
} from "./Icons";
import { Modal } from "./Modal";

const STREAMING_DEBOUNCE_MS = 350;
const MIN_ZOOM = 0.25;
const MAX_ZOOM = 4;

type ZoomMode = "fit" | number;

function downloadSvgFile(svg: string, filename = "mermaid-diagram.svg"): void {
  const blob = new Blob([svg], { type: "image/svg+xml;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = filename;
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

interface MermaidZoomModalProps {
  svg: string;
  sourceInstanceId: string;
  rawCode: string;
  onClose: () => void;
}

const MermaidZoomModal: React.FC<MermaidZoomModalProps> = ({
  svg,
  sourceInstanceId,
  rawCode,
  onClose,
}) => {
  const modalInstanceIdRef = useRef<string | null>(null);
  if (modalInstanceIdRef.current === null) {
    modalInstanceIdRef.current = allocateMermaidInstanceId();
  }
  const modalSvg = useMemo(
    () => scopeMermaidSvgIds(svg, sourceInstanceId, modalInstanceIdRef.current!),
    [svg, sourceInstanceId]
  );
  const naturalDims = useMemo(() => parseSvgDimensions(modalSvg), [modalSvg]);

  const [zoom, setZoom] = useState<ZoomMode>("fit");
  const [copied, setCopied] = useState(false);

  const viewportRef = useRef<HTMLDivElement | null>(null);
  const dragStateRef = useRef<{
    active: boolean;
    startX: number;
    startY: number;
    scrollLeft: number;
    scrollTop: number;
  }>({ active: false, startX: 0, startY: 0, scrollLeft: 0, scrollTop: 0 });
  const [dragging, setDragging] = useState(false);

  const zoomStep = useCallback((delta: number) => {
    setZoom((prev) => {
      const base = prev === "fit" ? 1 : prev;
      const next = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Math.round((base + delta) * 100) / 100));
      return next;
    });
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA")) return;
      if (e.key === "+" || e.key === "=") {
        e.preventDefault();
        zoomStep(0.25);
      } else if (e.key === "-") {
        e.preventDefault();
        zoomStep(-0.25);
      } else if (e.key === "0") {
        e.preventDefault();
        setZoom("fit");
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [zoomStep]);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(rawCode);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      // ignore
    }
  };

  const handleMouseDown = (e: React.MouseEvent<HTMLDivElement>) => {
    if (e.button !== 0 || zoom === "fit") return;
    const el = viewportRef.current;
    if (!el) return;
    dragStateRef.current = {
      active: true,
      startX: e.clientX,
      startY: e.clientY,
      scrollLeft: el.scrollLeft,
      scrollTop: el.scrollTop,
    };
    setDragging(true);
  };

  const handleMouseMove = (e: React.MouseEvent<HTMLDivElement>) => {
    const state = dragStateRef.current;
    if (!state.active) return;
    const el = viewportRef.current;
    if (!el) return;
    el.scrollLeft = state.scrollLeft - (e.clientX - state.startX);
    el.scrollTop = state.scrollTop - (e.clientY - state.startY);
  };

  const handleMouseUp = () => {
    if (dragStateRef.current.active) {
      dragStateRef.current.active = false;
      setDragging(false);
    }
  };

  useEffect(() => {
    const el = viewportRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      zoomStep(e.deltaY < 0 ? 0.15 : -0.15);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [zoomStep]);

  const canvasStyle: React.CSSProperties | undefined =
    zoom === "fit"
      ? undefined
      : naturalDims
        ? {
            width: `${Math.round(naturalDims.width * zoom)}px`,
            minWidth: `${Math.round(naturalDims.width * zoom)}px`,
          }
        : {
            transform: `scale(${zoom})`,
            transformOrigin: "center top",
          };

  return (
    <Modal
      onClose={onClose}
      title="Mermaid 图表预览"
      description={
        naturalDims
          ? `${Math.round(naturalDims.width)} × ${Math.round(naturalDims.height)} px · 快捷键 +/- 缩放，0 适应窗口`
          : "快捷键 +/- 缩放，0 适应窗口"
      }
      size="xl"
      zIndex="nested"
      className="sm:!max-w-[min(92vw,76rem)] sm:!h-[86dvh]"
      bodyClassName="!p-0 flex flex-col overflow-hidden"
      headerActions={
        <div className="flex items-center gap-1 select-none">
          <button
            type="button"
            onClick={() => zoomStep(-0.25)}
            className="hmux-btn hmux-btn-sm hmux-btn-ghost px-1.5"
            title="缩小 (-)"
            aria-label="缩小"
          >
            <IconZoomOut size={13} />
          </button>
          <button
            type="button"
            onClick={() => setZoom("fit")}
            className={`rounded px-1.5 py-1 text-[11px] font-medium transition-colors ${
              zoom === "fit"
                ? "bg-indigo-500/20 text-indigo-500"
                : "text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]"
            }`}
            title="适应窗口 (0)"
          >
            适应
          </button>
          <button
            type="button"
            onClick={() => setZoom(1)}
            className={`rounded px-1.5 py-1 font-mono text-[11px] font-medium transition-colors ${
              zoom === 1
                ? "bg-indigo-500/20 text-indigo-500"
                : "text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]"
            }`}
            title="原始尺寸 (100%)"
          >
            {zoom === "fit" ? "100%" : `${Math.round(zoom * 100)}%`}
          </button>
          <button
            type="button"
            onClick={() => zoomStep(0.25)}
            className="hmux-btn hmux-btn-sm hmux-btn-ghost px-1.5"
            title="放大 (+)"
            aria-label="放大"
          >
            <IconZoomIn size={13} />
          </button>
          <span className="mx-1 h-4 w-px bg-[var(--border-subtle)]" />
          <button
            type="button"
            onClick={() => downloadSvgFile(modalSvg)}
            className="hmux-btn hmux-btn-sm hmux-btn-ghost"
            title="下载 SVG"
          >
            <IconDownload size={13} />
            <span className="hidden sm:inline">下载 SVG</span>
          </button>
          <button
            type="button"
            onClick={() => void handleCopy()}
            className="hmux-btn hmux-btn-sm hmux-btn-ghost"
            title="复制 Mermaid 源码"
          >
            {copied ? (
              <>
                <IconCheck size={13} className="text-emerald-500" />
                <span className="hidden text-emerald-500 sm:inline">已复制</span>
              </>
            ) : (
              <>
                <IconCopy size={13} />
                <span className="hidden sm:inline">复制源码</span>
              </>
            )}
          </button>
        </div>
      }
    >
      <div
        ref={viewportRef}
        onMouseDown={handleMouseDown}
        onMouseMove={handleMouseMove}
        onMouseUp={handleMouseUp}
        onMouseLeave={handleMouseUp}
        className={`flex min-h-0 flex-1 overflow-auto bg-[var(--bg-panel)] p-6 ${
          zoom === "fit"
            ? "items-center justify-center"
            : dragging
              ? "cursor-grabbing select-none"
              : "cursor-grab"
        }`}
      >
        <div
          style={canvasStyle}
          className={`hmux-mermaid-svg ${
            zoom === "fit" ? "hmux-mermaid-svg-fit flex h-full w-full items-center justify-center" : "hmux-mermaid-svg-zoomed m-auto"
          }`}
          dangerouslySetInnerHTML={{ __html: modalSvg }}
        />
      </div>
    </Modal>
  );
};

export interface MermaidBlockProps {
  code: string;
  isStreaming?: boolean;
}

export const MermaidBlock: React.FC<MermaidBlockProps> = memo(function MermaidBlock({
  code,
  isStreaming = false,
}) {
  const resolvedTheme = useHubSelector((s) => s.resolvedTheme);
  const normalizedCode = useMemo(() => normalizeMermaidCode(code), [code]);

  const instanceIdRef = useRef<string | null>(null);
  if (instanceIdRef.current === null) {
    instanceIdRef.current = allocateMermaidInstanceId();
  }
  const instanceId = instanceIdRef.current;

  const [svg, setSvg] = useState<string | null>(() =>
    getCachedMermaidSvg(normalizedCode, resolvedTheme, instanceId)
  );
  const [rendering, setRendering] = useState<boolean>(() => !svg && normalizedCode.length > 0);
  const [error, setError] = useState<string | null>(null);
  const [viewMode, setViewMode] = useState<"diagram" | "source">("diagram");
  const [copied, setCopied] = useState(false);
  const [zoomOpen, setZoomOpen] = useState(false);

  useEffect(() => {
    if (!normalizedCode) {
      setSvg(null);
      setError(null);
      setRendering(false);
      return;
    }

    const cached = getCachedMermaidSvg(normalizedCode, resolvedTheme, instanceId);
    if (cached) {
      setSvg(cached);
      setError(null);
      setRendering(false);
      return;
    }

    let cancelled = false;
    setRendering(true);

    const runRender = async () => {
      try {
        const rendered = await renderMermaidSvg(normalizedCode, resolvedTheme, instanceId);
        if (cancelled) return;
        setSvg(rendered);
        setError(null);
        setRendering(false);
      } catch (err) {
        if (cancelled) return;
        setRendering(false);
        if (!isStreaming) {
          setSvg(null);
          setError(extractMermaidErrorMessage(err));
        }
      }
    };

    if (isStreaming) {
      const timer = setTimeout(() => {
        void runRender();
      }, STREAMING_DEBOUNCE_MS);
      return () => {
        cancelled = true;
        clearTimeout(timer);
      };
    }

    void runRender();
    return () => {
      cancelled = true;
    };
  }, [normalizedCode, resolvedTheme, instanceId, isStreaming]);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      // ignore
    }
  };

  const showSource = viewMode === "source" || (!svg && (Boolean(error) || isStreaming));

  return (
    <div className="hmux-mermaid-block my-2.5 overflow-hidden rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)]">
      <div className="flex select-none flex-wrap items-center justify-between gap-1.5 border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] px-3 py-1.5 text-[11px] text-[var(--text-muted)]">
        <div className="flex items-center gap-2">
          <span className="font-mono font-medium uppercase tracking-wide text-[var(--text-secondary)]">
            MERMAID
          </span>
          {(rendering || (isStreaming && !svg)) && (
            <span className="inline-flex items-center gap-1 text-[10px] text-[var(--text-muted)]">
              <IconLoader size={11} className="animate-spin" />
              <span>{isStreaming ? "生成中…" : "渲染中…"}</span>
            </span>
          )}
          {!isStreaming && error && (
            <span className="inline-flex items-center gap-1 text-[10px] text-[var(--warning-fg)]">
              <IconAlertTriangle size={11} />
              <span>语法解析失败</span>
            </span>
          )}
        </div>

        <div className="flex items-center gap-1">
          {svg && (
            <button
              type="button"
              onClick={() => setViewMode((v) => (v === "diagram" ? "source" : "diagram"))}
              className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)] transition-colors hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
              title={viewMode === "diagram" ? "查看 Mermaid 源码" : "查看渲染图表"}
            >
              {viewMode === "diagram" ? (
                <>
                  <IconCode size={12} />
                  <span>源码</span>
                </>
              ) : (
                <>
                  <IconEye size={12} />
                  <span>图表</span>
                </>
              )}
            </button>
          )}

          {svg && (
            <button
              type="button"
              onClick={() => setZoomOpen(true)}
              className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)] transition-colors hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
              title="放大预览图表"
            >
              <IconMaximize size={12} />
              <span className="hidden xs:inline">放大</span>
            </button>
          )}

          {svg && (
            <button
              type="button"
              onClick={() => downloadSvgFile(svg)}
              className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)] transition-colors hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
              title="下载 SVG"
            >
              <IconDownload size={12} />
              <span className="hidden sm:inline">SVG</span>
            </button>
          )}

          <button
            type="button"
            onClick={() => void handleCopy()}
            className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)] transition-colors hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
            title="复制 Mermaid 源码"
          >
            {copied ? (
              <>
                <IconCheck size={12} className="text-emerald-500" />
                <span className="text-emerald-500">已复制</span>
              </>
            ) : (
              <>
                <IconCopy size={12} />
                <span>复制源码</span>
              </>
            )}
          </button>
        </div>
      </div>

      {!isStreaming && error && (
        <div className="flex items-start gap-2 border-b border-[var(--warning-border)] bg-[var(--warning-bg)] px-3 py-2 text-xs text-[var(--warning-fg)]">
          <IconAlertTriangle size={14} className="mt-0.5 shrink-0" />
          <div className="min-w-0 flex-1">
            <div className="font-medium">Mermaid 图表渲染失败，已回退显示源码</div>
            <pre className="mt-1 whitespace-pre-wrap break-words font-mono text-[11px] opacity-90">
              {error}
            </pre>
          </div>
        </div>
      )}

      {showSource ? (
        <div className="hmux-code-block bg-[var(--bg-code)] text-slate-200">
          <pre className="!m-0 overflow-x-auto !border-0 !bg-transparent p-3 text-slate-100 select-text">
            <code className="language-mermaid">{code}</code>
          </pre>
        </div>
      ) : svg ? (
        <div
          onDoubleClick={() => setZoomOpen(true)}
          title="双击放大预览"
          className="hmux-mermaid-canvas overflow-x-auto px-4 py-4"
        >
          <div
            className="hmux-mermaid-svg flex justify-center"
            dangerouslySetInnerHTML={{ __html: svg }}
          />
        </div>
      ) : (
        <div className="flex items-center justify-center gap-2 px-4 py-8 text-xs text-[var(--text-muted)]">
          <IconLoader size={14} className="animate-spin" />
          <span>正在加载 Mermaid 图表…</span>
        </div>
      )}

      {zoomOpen && svg && (
        <MermaidZoomModal
          svg={svg}
          sourceInstanceId={instanceId}
          rawCode={code}
          onClose={() => setZoomOpen(false)}
        />
      )}
    </div>
  );
});
MermaidBlock.displayName = "MermaidBlock";
