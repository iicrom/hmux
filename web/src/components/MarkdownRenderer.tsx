import React, { createContext, memo, useContext, useState } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { IconCheck, IconCopy } from "./Icons";

const REMARK_PLUGINS = [remarkGfm];
const PreBlockContext = createContext(false);

const CodeBlockWithCopy: React.FC<{
  className?: string;
  children?: React.ReactNode;
}> = ({ className, children }) => {
  const [copied, setCopied] = useState(false);
  const rawText = String(children ?? "").replace(/\n$/, "");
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
  if (inPre) {
    return <CodeBlockWithCopy className={className}>{children}</CodeBlockWithCopy>;
  }
  return <code className={className}>{children}</code>;
};

const MarkdownTable: Components["table"] = ({ children }) => (
  <div className="my-2.5 overflow-x-auto rounded-lg border border-[var(--border-default)]">
    <table className="!m-0 w-full border-collapse text-[13px]">{children}</table>
  </div>
);

const MarkdownAnchor: Components["a"] = ({ href, children }) => (
  <a href={href} target="_blank" rel="noopener noreferrer">
    {children}
  </a>
);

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
};

const MarkdownRenderer = memo(function MarkdownRenderer({
  content,
}: {
  content: string;
}) {
  return (
    <ReactMarkdown remarkPlugins={REMARK_PLUGINS} components={MARKDOWN_COMPONENTS}>
      {content}
    </ReactMarkdown>
  );
});
MarkdownRenderer.displayName = "MarkdownRenderer";

export default MarkdownRenderer;
