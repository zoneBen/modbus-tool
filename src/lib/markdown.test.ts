import { describe, expect, it } from "vitest";
import { renderMarkdown } from "./markdown";

describe("renderMarkdown", () => {
  it("renders headings, emphasis, tables and code fences", () => {
    const html = renderMarkdown(
      [
        "# 结论",
        "",
        "## 证据",
        "",
        "| 表 | 行数 | 说明 |",
        "| --- | ---: | --- |",
        "| `iom_node` | **306** | 采集节点 |",
        "",
        "```bash",
        "systemctl status nginx",
        "```",
      ].join("\n"),
    );
    expect(html).toContain("<h1>结论</h1>");
    expect(html).toContain("<h2>证据</h2>");
    expect(html).toContain('<div class="md-table-wrap"><table>');
    expect(html).toContain("<th>表</th>");
    expect(html).toContain("<strong>306</strong>");
    expect(html).toContain("<code>iom_node</code>");
    expect(html).toContain('<code class="language-bash">');
  });

  it("renders lists, blockquotes and line breaks", () => {
    const html = renderMarkdown("- 一\n- 二\n\n> 提示\n\n第一行\n第二行");
    expect(html).toContain("<ul>");
    expect(html).toContain("<li>一</li>");
    expect(html).toContain("<blockquote>");
    expect(html).toContain("<br>");
  });

  it("escapes raw HTML and blocks javascript links", () => {
    const html = renderMarkdown(
      '<script>alert("x")</script>\n\n<img src=x onerror="alert(1)">\n\n[点我](javascript:alert(1))',
    );
    expect(html).not.toContain("<script>");
    expect(html).not.toContain("<img");
    expect(html).toContain("&lt;script&gt;");
    expect(html).not.toContain('href="javascript:');
  });

  it("handles empty input safely", () => {
    expect(renderMarkdown("")).toBe("");
    expect(renderMarkdown("   ")).toBe("");
  });
});
