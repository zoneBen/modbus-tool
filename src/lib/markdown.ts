import MarkdownIt from "markdown-it";

const md = new MarkdownIt({
  html: false,
  linkify: true,
  breaks: true,
  typographer: false,
});

// Wrap tables in a scroll container and style headings via component CSS.
md.renderer.rules.table_open = () => '<div class="md-table-wrap"><table>\n';
md.renderer.rules.table_close = () => "</table></div>\n";

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/**
 * Render Markdown to HTML for assistant messages and diagnosis reports.
 * Raw HTML is disabled and link protocols are validated by markdown-it, so
 * model output cannot inject executable markup into the webview.
 */
export function renderMarkdown(source: string): string {
  const text = typeof source === "string" ? source : "";
  if (!text.trim()) return "";
  try {
    return md.render(text);
  } catch {
    return `<p>${escapeHtml(text)}</p>`;
  }
}
