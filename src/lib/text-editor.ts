import hljs from "highlight.js/lib/core";
import bash from "highlight.js/lib/languages/bash";
import css from "highlight.js/lib/languages/css";
import dockerfile from "highlight.js/lib/languages/dockerfile";
import ini from "highlight.js/lib/languages/ini";
import javascript from "highlight.js/lib/languages/javascript";
import json from "highlight.js/lib/languages/json";
import markdown from "highlight.js/lib/languages/markdown";
import nginx from "highlight.js/lib/languages/nginx";
import properties from "highlight.js/lib/languages/properties";
import sql from "highlight.js/lib/languages/sql";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";
import yaml from "highlight.js/lib/languages/yaml";
import { parseAllDocuments } from "yaml";
import { formatSql } from "./sql-format";
import { formatText } from "./tool-formatter";

hljs.registerLanguage("bash", bash);
hljs.registerLanguage("css", css);
hljs.registerLanguage("dockerfile", dockerfile);
hljs.registerLanguage("ini", ini);
hljs.registerLanguage("javascript", javascript);
hljs.registerLanguage("json", json);
hljs.registerLanguage("markdown", markdown);
hljs.registerLanguage("nginx", nginx);
hljs.registerLanguage("properties", properties);
hljs.registerLanguage("sql", sql);
hljs.registerLanguage("typescript", typescript);
hljs.registerLanguage("xml", xml);
hljs.registerLanguage("yaml", yaml);

export type EditorLanguage =
  | "plaintext"
  | "json"
  | "yaml"
  | "xml"
  | "html"
  | "css"
  | "javascript"
  | "typescript"
  | "sql"
  | "shell"
  | "ini"
  | "properties"
  | "nginx"
  | "dockerfile"
  | "markdown";

export interface EditorLanguageOption {
  value: EditorLanguage;
  label: string;
}

export const EDITOR_LANGUAGES: readonly EditorLanguageOption[] = [
  { value: "plaintext", label: "Plain Text" },
  { value: "json", label: "JSON" },
  { value: "yaml", label: "YAML" },
  { value: "xml", label: "XML" },
  { value: "html", label: "HTML" },
  { value: "css", label: "CSS" },
  { value: "javascript", label: "JavaScript" },
  { value: "typescript", label: "TypeScript" },
  { value: "sql", label: "SQL" },
  { value: "shell", label: "Shell" },
  { value: "ini", label: "INI / TOML" },
  { value: "properties", label: "Properties / ENV" },
  { value: "nginx", label: "Nginx" },
  { value: "dockerfile", label: "Dockerfile" },
  { value: "markdown", label: "Markdown" },
];

const HLJS_LANGUAGE: Record<EditorLanguage, string | null> = {
  plaintext: null,
  json: "json",
  yaml: "yaml",
  xml: "xml",
  html: "xml",
  css: "css",
  javascript: "javascript",
  typescript: "typescript",
  sql: "sql",
  shell: "bash",
  ini: "ini",
  properties: "properties",
  nginx: "nginx",
  dockerfile: "dockerfile",
  markdown: "markdown",
};

const EXTENSION_LANGUAGE: Record<string, EditorLanguage> = {
  json: "json",
  jsonc: "json",
  json5: "json",
  yaml: "yaml",
  yml: "yaml",
  xml: "xml",
  svg: "xml",
  plist: "xml",
  csproj: "xml",
  xaml: "xml",
  html: "html",
  htm: "html",
  vue: "html",
  css: "css",
  scss: "css",
  less: "css",
  js: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  jsx: "javascript",
  ts: "typescript",
  tsx: "typescript",
  mts: "typescript",
  cts: "typescript",
  sql: "sql",
  sh: "shell",
  bash: "shell",
  zsh: "shell",
  ksh: "shell",
  ini: "ini",
  cfg: "ini",
  conf: "ini",
  toml: "ini",
  properties: "properties",
  env: "properties",
  md: "markdown",
  markdown: "markdown",
};

const MAX_HIGHLIGHT_LENGTH = 200_000;

export function isEditorLanguage(value: unknown): value is EditorLanguage {
  return typeof value === "string" && EDITOR_LANGUAGES.some((option) => option.value === value);
}

export function languageLabel(language: EditorLanguage): string {
  return EDITOR_LANGUAGES.find((option) => option.value === language)?.label ?? language;
}

export function escapeHtml(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function basename(fileName: string): string {
  const normalized = fileName.replaceAll("\\", "/");
  return normalized.slice(normalized.lastIndexOf("/") + 1).toLowerCase();
}

function sniffContent(text: string): EditorLanguage {
  const trimmed = text.trim();
  if (!trimmed) return "plaintext";
  const head = trimmed.slice(0, 400).toLowerCase();
  if (head.startsWith("<?xml")) return "xml";
  if (head.startsWith("<!doctype html") || head.startsWith("<html")) return "html";
  if (trimmed.startsWith("{") || trimmed.startsWith("[")) {
    try {
      JSON.parse(trimmed);
      return "json";
    } catch {
      // Not strict JSON; fall through to other heuristics.
    }
  }
  if (head.startsWith("#!")) {
    if (/(bash|sh|zsh|ksh)\b/.test(head.split("\n", 1)[0] ?? "")) return "shell";
  }
  if (/^<\?xml\b|^<[a-z][\w:-]*(\s|>|\/)/i.test(trimmed)) return "xml";
  if (
    /^from\s+\S+(\s+as\s+\S+)?$/im.test(trimmed) &&
    /\b(run|cmd|copy|entrypoint)\b/i.test(trimmed)
  ) {
    return "dockerfile";
  }
  if (
    /^\s*(server|upstream|http|location|events|stream)\s*\{/m.test(trimmed) ||
    /\b(proxy_pass|server_name|listen\s+\d+)\b/.test(trimmed)
  ) {
    return "nginx";
  }
  const lines = trimmed.split(/\r?\n/).slice(0, 40);
  if (/^---(\s|$)/m.test(trimmed) && /^[\w.-]+\s*:/m.test(trimmed)) return "yaml";
  const keyValueColon = lines.filter((line) => /^\s*[\w"'-][\w ."'-]*:\s+\S/.test(line));
  const keyValueEquals = lines.filter((line) => /^\s*[\w.-]+\s*=\s*\S/.test(line));
  if (keyValueColon.length >= 2 && keyValueColon.length >= keyValueEquals.length) return "yaml";
  if (keyValueEquals.length >= 2) {
    if (lines.some((line) => /^\s*\[[^\]]+\]\s*$/.test(line))) return "ini";
    return "properties";
  }
  const keyValueSpace = lines.filter(
    (line) => /^[A-Za-z][\w.-]*\s+\S/.test(line) && !/[.!?]$/.test(line),
  );
  if (keyValueSpace.length >= 2) return "properties";
  if (/^[[(]?\s*(select|insert|update|delete|create|alter|drop)\b/i.test(trimmed)) return "sql";
  return "plaintext";
}

/**
 * Guess the syntax language from the file name (extension or well-known file
 * names) and fall back to content sniffing so files without suffixes (e.g.
 * `/etc/ssh/sshd_config`, `mosquitto.conf`) still get highlighted.
 */
export function detectLanguage(fileName?: string | null, content?: string): EditorLanguage {
  const base = fileName ? basename(fileName) : "";
  if (base) {
    if (base === "dockerfile" || base.startsWith("dockerfile.") || base.endsWith(".dockerfile")) {
      return "dockerfile";
    }
    if (base.includes("nginx") && (base.endsWith(".conf") || base === "nginx.conf")) {
      return "nginx";
    }
    if (
      base === ".bashrc" ||
      base === ".bash_profile" ||
      base === ".zshrc" ||
      base === ".profile"
    ) {
      return "shell";
    }
    if (base === ".env" || base.startsWith(".env.")) return "properties";
    if (base.endsWith("known_hosts") || base === "authorized_keys") return "plaintext";
    const dot = base.lastIndexOf(".");
    if (dot > 0) {
      const extension = base.slice(dot + 1);
      const mapped = EXTENSION_LANGUAGE[extension];
      if (mapped) {
        if (
          mapped === "ini" &&
          /\b(server|upstream|location|proxy_pass)\s*[{=]/.test(content ?? "")
        ) {
          return "nginx";
        }
        return mapped;
      }
    }
    if (
      base.endsWith(".conf") &&
      /\b(server|upstream|location|proxy_pass)\s*[{=]/.test(content ?? "")
    ) {
      return "nginx";
    }
  }
  return content ? sniffContent(content) : "plaintext";
}

export function highlightCode(text: string, language: EditorLanguage): string {
  const hljsName = HLJS_LANGUAGE[language];
  if (!hljsName || text.length > MAX_HIGHLIGHT_LENGTH) return escapeHtml(text);
  try {
    return hljs.highlight(text, { language: hljsName, ignoreIllegals: true }).value;
  } catch {
    return escapeHtml(text);
  }
}

const BEAUTIFIABLE: ReadonlySet<EditorLanguage> = new Set([
  "json",
  "yaml",
  "xml",
  "html",
  "css",
  "javascript",
  "typescript",
  "sql",
]);

export function canBeautify(language: EditorLanguage): boolean {
  return BEAUTIFIABLE.has(language);
}

/** Pretty-print a document for the supported common formats. */
export async function beautifyText(
  text: string,
  language: EditorLanguage,
  indent: 2 | 4 = 2,
): Promise<string> {
  if (!text.trim()) return text;
  switch (language) {
    case "json": {
      return `${JSON.stringify(JSON.parse(text), null, indent)}\n`;
    }
    case "yaml": {
      const documents = parseAllDocuments(text, { prettyErrors: true });
      const firstError = documents.flatMap((document) => document.errors)[0];
      if (firstError) throw new Error(firstError.message);
      if (!documents.length) return text;
      const formatted = documents
        .map((document) => document.toString({ indent, lineWidth: 0 }).trimEnd())
        .join("\n---\n");
      return `${formatted}\n`;
    }
    case "xml":
    case "html":
    case "css":
    case "javascript":
    case "typescript": {
      const formatted = await formatText(text, language, indent);
      return formatted.endsWith("\n") ? formatted : `${formatted}\n`;
    }
    case "sql": {
      return `${formatSql(text, indent)}\n`;
    }
    default:
      throw new Error(`Unsupported beautify language: ${language}`);
  }
}

// ---------------------------------------------------------------------------
// Find & replace

export interface FindOptions {
  regex: boolean;
  caseSensitive: boolean;
}

export interface FindMatch {
  start: number;
  end: number;
  text: string;
  captures: Array<string | undefined>;
  groups?: Record<string, string | undefined>;
}

export interface FindResult {
  matches: FindMatch[];
  error: string | null;
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function buildSearchRegex(
  query: string,
  options: FindOptions,
): { regex: RegExp | null; error: string | null } {
  if (!query) return { regex: null, error: null };
  const source = options.regex ? query : escapeRegExp(query);
  const flags = options.caseSensitive ? "g" : "gi";
  try {
    return { regex: new RegExp(source, flags), error: null };
  } catch (cause: unknown) {
    return { regex: null, error: cause instanceof Error ? cause.message : String(cause) };
  }
}

export function findMatches(text: string, query: string, options: FindOptions): FindResult {
  const { regex, error } = buildSearchRegex(query, options);
  if (!regex) return { matches: [], error };
  const matches: FindMatch[] = [];
  let match: RegExpExecArray | null;
  let guard = 0;
  while ((match = regex.exec(text)) !== null) {
    if (match[0].length === 0) {
      regex.lastIndex += 1;
      if (regex.lastIndex > text.length) break;
      continue;
    }
    matches.push({
      start: match.index,
      end: match.index + match[0].length,
      text: match[0],
      captures: match.slice(1),
      groups: match.groups ? { ...match.groups } : undefined,
    });
    if (++guard > 200_000) break;
  }
  return { matches, error: null };
}

/** Expand `$&`, `$$`, `$1..$99` and `$<name>` for regex replacements. */
export function expandReplacement(
  replacement: string,
  match: FindMatch,
  regexMode: boolean,
): string {
  if (!regexMode) return replacement;
  return replacement.replace(/\$(\$|&|\d{1,2}|<[^>]+>)/g, (token: string, key: string) => {
    if (key === "$") return "$";
    if (key === "&") return match.text;
    if (key.startsWith("<") && key.endsWith(">")) {
      return match.groups?.[key.slice(1, -1)] ?? "";
    }
    const index = Number.parseInt(key, 10);
    return index > 0 ? (match.captures[index - 1] ?? "") : token;
  });
}

export function replaceMatchAt(
  text: string,
  query: string,
  options: FindOptions,
  matchIndex: number,
  replacement: string,
): string | null {
  const { matches } = findMatches(text, query, options);
  const match = matches[matchIndex];
  if (!match) return null;
  return (
    text.slice(0, match.start) +
    expandReplacement(replacement, match, options.regex) +
    text.slice(match.end)
  );
}

export function replaceAllMatches(
  text: string,
  query: string,
  options: FindOptions,
  replacement: string,
): string {
  const { matches } = findMatches(text, query, options);
  if (!matches.length) return text;
  let output = "";
  let cursor = 0;
  for (const match of matches) {
    output += text.slice(cursor, match.start);
    output += expandReplacement(replacement, match, options.regex);
    cursor = match.end;
  }
  output += text.slice(cursor);
  return output;
}
