import "katex/dist/katex.min.css";
import React, { createContext, memo, useContext, useMemo, useState } from "react";
import ReactMarkdown, {
  defaultUrlTransform,
  type Components,
  type Options as ReactMarkdownOptions,
  type UrlTransform,
} from "react-markdown";
import rehypeKatex, { type Options as RehypeKatexOptions } from "rehype-katex";
import remarkGfm from "remark-gfm";
import remarkMath, { type Options as RemarkMathOptions } from "remark-math";
import { useHubActions } from "../store/hubStore";
import { buildFsRawUrl, parseFileLinkHref, resolveLocalImageSrc } from "../utils/fileLinks";
import { preprocessMarkdownMath } from "../utils/markdownMath";
import { isMermaidLanguage } from "../utils/mermaid";
import { IconCheck, IconCopy, IconFile } from "./Icons";
import { MermaidBlock } from "./MermaidBlock";

const REMARK_MATH_OPTIONS: RemarkMathOptions = {
  singleDollarTextMath: false,
};

const REHYPE_KATEX_OPTIONS: RehypeKatexOptions = {
  strict: "ignore",
  errorColor: "var(--danger-fg)",
};

const REMARK_PLUGINS: NonNullable<ReactMarkdownOptions["remarkPlugins"]> = [
  remarkGfm,
  [remarkMath, REMARK_MATH_OPTIONS],
];

const REHYPE_PLUGINS: NonNullable<ReactMarkdownOptions["rehypePlugins"]> = [
  [rehypeKatex, REHYPE_KATEX_OPTIONS],
];
const PreBlockContext = createContext(false);

/**
 * Custom `urlTransform` for `react-markdown` that preserves all safe web URLs
 * (via `defaultUrlTransform`) while also allowing local file links & images:
 * - `file://...` URIs (which `defaultUrlTransform` strips to `""` by default)
 * - Relative filenames with `:line` suffixes like `README.md:42`
 * - Windows drive paths like `C:/path/to/file.ts`
 * Unsafe schemes (`javascript:`, `vbscript:`, `data:`, etc.) remain blocked.
 */
const markdownUrlTransform: UrlTransform = (url) => {
  const trimmed = url.trim();
  if (/^file:\/\//i.test(trimmed)) {
    return trimmed;
  }
  if (/^[A-Za-z]:[\\/]/.test(trimmed)) {
    return trimmed;
  }
  if (/^[^:\s]+:\d+(?:-\d+|:\d+)?(?:#.*)?$/.test(trimmed)) {
    return trimmed;
  }
  return defaultUrlTransform(url);
};

interface MarkdownRenderContextValue {
  baseDir?: string | null;
  isStreaming?: boolean;
}

const MarkdownRenderContext = createContext<MarkdownRenderContextValue>({});

function extractCodeText(children: React.ReactNode): string {
  const text = Array.isArray(children)
    ? children.map((part) => (typeof part === "string" ? part : String(part ?? ""))).join("")
    : String(children ?? "");
  return text.replace(/\n$/, "");
}

const CodeBlockWithCopy: React.FC<{
  className?: string;
  children?: React.ReactNode;
}> = ({ className, children }) => {
  const [copied, setCopied] = useState(false);
  const rawText = extractCodeText(children);
  const match = /language-([\w+-]+)/.exec(className || "");
  const lang = match?.[1] ?? "code";

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(rawText);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      // ignore
    }
  };

  return (
    <div className="hmux-code-block my-2.5 overflow-hidden rounded-lg border border-[var(--border-default)] bg-[var(--bg-code)] text-slate-200">
      <div className="flex select-none items-center justify-between border-b border-slate-800 bg-slate-900/90 px-3 py-1 text-[11px] text-slate-400">
        <span className="font-mono uppercase">{lang}</span>
        <button
          type="button"
          onClick={() => void handleCopy()}
          className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] text-slate-300 hover:bg-slate-800 hover:text-white"
        >
          {copied ? (
            <>
              <IconCheck size={12} className="text-emerald-400" />
              <span className="text-emerald-400">已复制</span>
            </>
          ) : (
            <>
              <IconCopy size={12} />
              <span>复制代码</span>
            </>
          )}
        </button>
      </div>
      <pre className="!m-0 overflow-x-auto !border-0 !bg-transparent p-3 text-slate-100 select-text">
        <code className={className}>{rawText}</code>
      </pre>
    </div>
  );
};

const MarkdownPre: Components["pre"] = ({ children }) => (
  <PreBlockContext.Provider value={true}>{children}</PreBlockContext.Provider>
);

const MarkdownCode: Components["code"] = ({ className, children }) => {
  const inPre = useContext(PreBlockContext);
  const { isStreaming } = useContext(MarkdownRenderContext);
  if (inPre) {
    if (isMermaidLanguage(className)) {
      return <MermaidBlock code={extractCodeText(children)} isStreaming={isStreaming} />;
    }
    return <CodeBlockWithCopy className={className}>{children}</CodeBlockWithCopy>;
  }
  return <code className={className}>{children}</code>;
};

const MarkdownTable: Components["table"] = ({ children }) => (
  <div className="my-2.5 overflow-x-auto rounded-lg border border-[var(--border-default)]">
    <table className="!m-0 w-full border-collapse text-[13px]">{children}</table>
  </div>
);

const MarkdownAnchor: Components["a"] = ({ href, children, title }) => {
  const { baseDir } = useContext(MarkdownRenderContext);
  const { openFilePreview } = useHubActions();
  const fileTarget = useMemo(() => parseFileLinkHref(href, baseDir), [href, baseDir]);

  if (fileTarget) {
    const lineSuffix = fileTarget.line
      ? fileTarget.endLine && fileTarget.endLine > fileTarget.line
        ? `:${fileTarget.line}-${fileTarget.endLine}`
        : `:${fileTarget.line}`
      : "";
    const previewHref = buildFsRawUrl(fileTarget.path, fileTarget.baseDir);
    return (
      <a
        href={previewHref}
        title={title || `预览文件: ${fileTarget.path}${lineSuffix}`}
        onClick={(e) => {
          if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
          e.preventDefault();
          openFilePreview(fileTarget);
        }}
        className="hmux-file-link inline-flex items-baseline gap-1 cursor-pointer"
      >
        <IconFile size={12} className="inline shrink-0 self-center opacity-75" />
        <span>{children}</span>
      </a>
    );
  }

  return (
    <a href={href} title={title} target="_blank" rel="noopener noreferrer">
      {children}
    </a>
  );
};

const MarkdownImage: Components["img"] = ({ src, alt, title }) => {
  const { baseDir } = useContext(MarkdownRenderContext);
  const { openFilePreview } = useHubActions();
  const { resolvedSrc, target } = useMemo(
    () => resolveLocalImageSrc(src, baseDir),
    [src, baseDir]
  );

  if (!resolvedSrc) return null;

  if (target) {
    return (
      <button
        type="button"
        onClick={() => openFilePreview(target)}
        title={title || `点击放大预览: ${target.path}`}
        className="my-2 block max-w-full cursor-zoom-in overflow-hidden rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)]/40 text-left transition-colors hover:border-indigo-500/60"
      >
        <img
          src={resolvedSrc}
          alt={alt ?? target.label ?? ""}
          loading="lazy"
          className="block max-h-96 max-w-full object-contain"
        />
      </button>
    );
  }

  return (
    <img
      src={resolvedSrc}
      alt={alt ?? ""}
      title={title}
      loading="lazy"
      className="my-2 max-h-96 max-w-full rounded-lg border border-[var(--border-default)] object-contain"
    />
  );
};

/**
 * Module-scoped static component map so ReactMarkdown never sees recreated
 * component functions across re-renders (preventing DOM node unmount/remount
 * that would reset `window.getSelection()` during mouse selection & copy).
 */
const MARKDOWN_COMPONENTS: Components = {
  pre: MarkdownPre,
  code: MarkdownCode,
  table: MarkdownTable,
  a: MarkdownAnchor,
  img: MarkdownImage,
};

const MarkdownRenderer = memo(function MarkdownRenderer({
  content,
  baseDir,
  isStreaming = false,
}: {
  content: string;
  baseDir?: string | null;
  isStreaming?: boolean;
}) {
  const renderCtx = useMemo(() => ({ baseDir, isStreaming }), [baseDir, isStreaming]);
  const processedContent = useMemo(() => preprocessMarkdownMath(content), [content]);
  return (
    <MarkdownRenderContext.Provider value={renderCtx}>
      <ReactMarkdown
        remarkPlugins={REMARK_PLUGINS}
        rehypePlugins={REHYPE_PLUGINS}
        components={MARKDOWN_COMPONENTS}
        urlTransform={markdownUrlTransform}
      >
        {processedContent}
      </ReactMarkdown>
    </MarkdownRenderContext.Provider>
  );
});
MarkdownRenderer.displayName = "MarkdownRenderer";

export default MarkdownRenderer;
