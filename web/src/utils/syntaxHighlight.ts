import hljs from "highlight.js/lib/core";
import bash from "highlight.js/lib/languages/bash";
import c from "highlight.js/lib/languages/c";
import cpp from "highlight.js/lib/languages/cpp";
import csharp from "highlight.js/lib/languages/csharp";
import css from "highlight.js/lib/languages/css";
import diff from "highlight.js/lib/languages/diff";
import dockerfile from "highlight.js/lib/languages/dockerfile";
import go from "highlight.js/lib/languages/go";
import graphql from "highlight.js/lib/languages/graphql";
import ini from "highlight.js/lib/languages/ini";
import java from "highlight.js/lib/languages/java";
import javascript from "highlight.js/lib/languages/javascript";
import json from "highlight.js/lib/languages/json";
import kotlin from "highlight.js/lib/languages/kotlin";
import less from "highlight.js/lib/languages/less";
import lua from "highlight.js/lib/languages/lua";
import makefile from "highlight.js/lib/languages/makefile";
import markdown from "highlight.js/lib/languages/markdown";
import php from "highlight.js/lib/languages/php";
import plaintext from "highlight.js/lib/languages/plaintext";
import powershell from "highlight.js/lib/languages/powershell";
import python from "highlight.js/lib/languages/python";
import ruby from "highlight.js/lib/languages/ruby";
import rust from "highlight.js/lib/languages/rust";
import scss from "highlight.js/lib/languages/scss";
import sql from "highlight.js/lib/languages/sql";
import swift from "highlight.js/lib/languages/swift";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";
import yaml from "highlight.js/lib/languages/yaml";

let registered = false;

function ensureRegistered() {
  if (registered) return;
  registered = true;
  hljs.registerLanguage("bash", bash);
  hljs.registerLanguage("sh", bash);
  hljs.registerLanguage("shell", bash);
  hljs.registerLanguage("zsh", bash);
  hljs.registerLanguage("c", c);
  hljs.registerLanguage("cpp", cpp);
  hljs.registerLanguage("csharp", csharp);
  hljs.registerLanguage("css", css);
  hljs.registerLanguage("diff", diff);
  hljs.registerLanguage("dockerfile", dockerfile);
  hljs.registerLanguage("go", go);
  hljs.registerLanguage("graphql", graphql);
  hljs.registerLanguage("ini", ini);
  hljs.registerLanguage("toml", ini);
  hljs.registerLanguage("java", java);
  hljs.registerLanguage("javascript", javascript);
  hljs.registerLanguage("js", javascript);
  hljs.registerLanguage("jsx", javascript);
  hljs.registerLanguage("json", json);
  hljs.registerLanguage("kotlin", kotlin);
  hljs.registerLanguage("less", less);
  hljs.registerLanguage("lua", lua);
  hljs.registerLanguage("makefile", makefile);
  hljs.registerLanguage("markdown", markdown);
  hljs.registerLanguage("md", markdown);
  hljs.registerLanguage("php", php);
  hljs.registerLanguage("plaintext", plaintext);
  hljs.registerLanguage("powershell", powershell);
  hljs.registerLanguage("python", python);
  hljs.registerLanguage("py", python);
  hljs.registerLanguage("ruby", ruby);
  hljs.registerLanguage("rust", rust);
  hljs.registerLanguage("rs", rust);
  hljs.registerLanguage("scss", scss);
  hljs.registerLanguage("sql", sql);
  hljs.registerLanguage("swift", swift);
  hljs.registerLanguage("typescript", typescript);
  hljs.registerLanguage("ts", typescript);
  hljs.registerLanguage("tsx", typescript);
  hljs.registerLanguage("xml", xml);
  hljs.registerLanguage("html", xml);
  hljs.registerLanguage("svg", xml);
  hljs.registerLanguage("yaml", yaml);
  hljs.registerLanguage("yml", yaml);
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

/**
 * Split highlight.js HTML output into per-line HTML strings while properly
 * closing and reopening any `<span ...>` elements that span multiple lines
 * (such as block comments or template literals).
 */
function splitHighlightedHtmlIntoLines(html: string): string[] {
  const rawLines = html.split("\n");
  const result: string[] = [];
  const openTags: string[] = [];

  for (const rawLine of rawLines) {
    let prefix = "";
    for (const tag of openTags) {
      prefix += tag;
    }

    // Track tag stack across this line
    const tagRegex = /<\/?span(?:\s+[^>]*)?>/g;
    let match: RegExpExecArray | null;
    while ((match = tagRegex.exec(rawLine)) !== null) {
      const token = match[0];
      if (token.startsWith("</")) {
        openTags.pop();
      } else {
        openTags.push(token);
      }
    }

    let suffix = "";
    for (let i = 0; i < openTags.length; i += 1) {
      suffix += "</span>";
    }

    result.push(`${prefix}${rawLine}${suffix}`);
  }

  return result;
}

/** Max size to run full syntax highlighting on (keeps large files snappy). */
const MAX_HIGHLIGHT_CHARS = 350_000;

export function highlightCodeLines(code: string, language?: string | null): string[] {
  ensureRegistered();
  const normalized = code.replace(/\r\n/g, "\n");
  if (normalized.length === 0) return [""];

  if (normalized.length > MAX_HIGHLIGHT_CHARS) {
    return normalized.split("\n").map(escapeHtml);
  }

  const lang = language?.trim().toLowerCase();
  if (!lang || lang === "plaintext" || lang === "text" || !hljs.getLanguage(lang)) {
    return normalized.split("\n").map(escapeHtml);
  }

  try {
    const highlighted = hljs.highlight(normalized, {
      language: lang,
      ignoreIllegals: true,
    }).value;
    return splitHighlightedHtmlIntoLines(highlighted);
  } catch {
    return normalized.split("\n").map(escapeHtml);
  }
}
