//! Built-in print styles for the Markdown to PDF renderer.

const BASE: &str = r#"
* { box-sizing: border-box; }
html { -webkit-print-color-adjust: exact; print-color-adjust: exact; }
body {
  margin: 0;
  font-family: var(--font-body);
  font-size: var(--size);
  line-height: var(--line);
  color: var(--ink);
  background: #ffffff;
  text-align: justify;
  text-justify: inter-ideograph;
  -webkit-font-smoothing: antialiased;
}
p { margin: 0 0 0.55em; orphans: 2; widows: 2; }
a { color: var(--accent); text-decoration: none; }
strong { color: var(--heading); font-weight: 700; }
em { font-style: italic; }
del { color: var(--muted); }
img { max-width: 100%; height: auto; break-inside: avoid; }
hr { display: none; }

.cover {
  break-after: page;
  page-break-after: always;
  min-height: 80vh;
  display: flex;
  flex-direction: column;
  padding-top: 22mm;
  position: relative;
}
.cover-bar {
  width: 22mm;
  height: 3.2mm;
  background: linear-gradient(90deg, var(--accent), var(--accent-2));
  border-radius: 2mm;
  margin-bottom: 9mm;
}
.cover-kicker {
  font-size: 10pt;
  letter-spacing: 0.42em;
  color: var(--muted);
  text-transform: uppercase;
  margin-bottom: 7mm;
}
.cover-title {
  font-family: var(--font-heading);
  font-size: 30pt;
  line-height: 1.3;
  font-weight: 700;
  color: var(--heading);
  margin: 0 0 6mm;
  letter-spacing: 0.5pt;
}
.cover-sub {
  font-size: 12.5pt;
  color: var(--muted-strong);
  margin: 0 0 10mm;
  letter-spacing: 1pt;
}
.cover-rule { height: 1px; background: var(--rule); margin-bottom: 10mm; }
.cover-meta { margin: 0; padding: 0; display: block; }
.cover-meta .row {
  display: flex;
  padding: 2.6mm 0;
  border-bottom: 1px dashed var(--rule-soft);
  font-size: 10pt;
}
.cover-meta .row:last-child { border-bottom: 0; }
.cover-meta dt { width: 30mm; color: var(--muted); letter-spacing: 0.6pt; flex: none; }
.cover-meta dd { margin: 0; color: var(--heading-2); }
.cover-foot {
  margin-top: auto;
  padding-top: 8mm;
  font-size: 8.5pt;
  color: var(--muted);
  border-top: 1px solid var(--rule-soft);
  display: flex;
  justify-content: space-between;
}

.toc { break-after: page; page-break-after: always; }
.toc-title {
  font-family: var(--font-heading);
  font-size: 17pt;
  color: var(--heading);
  margin: 0 0 7mm;
  padding-bottom: 3mm;
  border-bottom: 1.6pt solid var(--accent);
  letter-spacing: 2pt;
}
#TOC ul { list-style: none; margin: 0; padding: 0; }
#TOC > ul > li { margin: 0 0 1.6mm; }
#TOC > ul > li > a {
  display: block;
  font-size: 11pt;
  font-weight: 700;
  color: var(--heading);
  padding: 2.1mm 0 1.6mm;
  border-bottom: 1px solid var(--rule-soft);
}
#TOC ul ul { margin: 1mm 0 2.6mm 0; padding-left: 6mm; border-left: 2px solid var(--rule-soft); }
#TOC ul ul li { margin: 0.7mm 0; }
#TOC ul ul a { color: var(--muted-strong); font-size: 9.8pt; display: block; padding: 1.1mm 0; }

.doc h1 {
  font-family: var(--font-heading);
  font-size: 22pt;
  color: var(--heading);
  margin: 10mm 0 5mm;
  padding-bottom: 2.6mm;
  border-bottom: 2pt solid var(--accent);
  letter-spacing: 0.6pt;
  break-after: avoid;
  page-break-after: avoid;
}
.doc h2 {
  font-family: var(--font-heading);
  font-size: 16.5pt;
  color: var(--heading);
  margin: 9mm 0 4mm;
  padding: 0 0 2.4mm;
  border-bottom: 1.4pt solid var(--accent);
  letter-spacing: 0.8pt;
  break-after: avoid;
  page-break-after: avoid;
}
.doc h3 {
  font-size: 12.8pt;
  color: var(--heading-2);
  margin: 6.5mm 0 2.8mm;
  padding-left: 3.2mm;
  border-left: 3.4pt solid var(--accent-2);
  line-height: 1.45;
  break-after: avoid;
  page-break-after: avoid;
}
.doc h4 {
  font-size: 11pt;
  color: var(--heading);
  margin: 5mm 0 2mm;
  break-after: avoid;
  page-break-after: avoid;
}
.doc > h1:first-child,
.doc > h2:first-child { break-before: auto; page-break-before: auto; margin-top: 0; }
.doc h1.page,
.doc h2.sec,
.doc h2.page {
  break-before: page;
  page-break-before: always;
  margin-top: 0;
}

ul, ol { margin: 0 0 0.75em; padding-left: 6.2mm; }
li { margin: 0.28em 0; orphans: 2; widows: 2; }
li > p { margin: 0 0 0.3em; }
li > ul, li > ol { margin-top: 0.3em; }
input[type="checkbox"] { margin-right: 1.6mm; }

blockquote {
  margin: 2.5mm 0 3mm;
  padding: 2.4mm 3.4mm;
  background: var(--quote-bg);
  border-left: 3pt solid var(--quote-border);
  color: var(--muted-strong);
  font-size: 9.8pt;
}
blockquote p:last-child { margin-bottom: 0; }

code {
  font-family: var(--font-mono);
  font-size: 0.9em;
  background: var(--inline-code-bg);
  color: var(--inline-code-ink);
  padding: 0.06em 0.32em;
  border-radius: 2.5pt;
  word-break: break-word;
}
pre {
  margin: 2.2mm 0 3mm;
  padding: 3mm 3.6mm;
  background: var(--code-bg);
  border: 1px solid var(--code-border);
  border-left: 3pt solid var(--accent);
  border-radius: 3pt;
  font-size: 8.8pt;
  line-height: 1.5;
  white-space: pre-wrap;
  word-break: break-all;
  break-inside: avoid;
  page-break-inside: avoid;
  color: var(--code-ink);
}
pre code {
  background: none;
  color: inherit;
  padding: 0;
  font-size: 1em;
  border-radius: 0;
}

table {
  width: 100%;
  border-collapse: collapse;
  margin: 2.2mm 0 3.6mm;
  font-size: 9.3pt;
  line-height: 1.5;
  break-inside: auto;
  page-break-inside: auto;
}
thead { display: table-header-group; background: var(--table-head); }
th {
  text-align: left;
  font-weight: 700;
  color: var(--heading-2);
  padding: 2mm 2.4mm;
  border: 1px solid var(--table-border);
}
td { padding: 1.8mm 2.4mm; border: 1px solid var(--table-border); vertical-align: top; }
tbody tr:nth-child(even) { background: var(--table-zebra); }
tbody tr { break-inside: avoid; page-break-inside: avoid; }
td code, th code { font-size: 8.6pt; white-space: normal; }
td:first-child, th:first-child { white-space: nowrap; }

.footnote-definition {
  margin-top: 3mm;
  padding-top: 2mm;
  border-top: 1px solid var(--rule-soft);
  font-size: 9pt;
  color: var(--muted-strong);
}
.footnote-definition p { margin: 0.3em 0; }
.footnote-definition-label { font-weight: 700; margin-right: 2mm; }
"#;

const TECHNICAL: &str = r#"
:root {
  --accent: #1668dc;
  --accent-2: #4c9bff;
  --ink: #24292f;
  --muted: #6b7a90;
  --muted-strong: #43536b;
  --heading: #101c33;
  --heading-2: #12365e;
  --rule: #dde3ec;
  --rule-soft: #eef1f6;
  --code-bg: #f8fafc;
  --code-border: #e2e8f0;
  --code-ink: #26303d;
  --inline-code-bg: #eef3fa;
  --inline-code-ink: #0b4f9c;
  --table-head: #eaf1fb;
  --table-border: #d5dfec;
  --table-zebra: #fbfcfe;
  --quote-bg: #f7faff;
  --quote-border: #f0a33c;
  --font-body: "Microsoft YaHei", "微软雅黑", "Segoe UI", "Helvetica Neue", Arial, sans-serif;
  --font-heading: "Microsoft YaHei", "微软雅黑", "Segoe UI", Arial, sans-serif;
  --font-mono: Consolas, "Cascadia Mono", "Courier New", monospace;
  --size: 10.5pt;
  --line: 1.62;
}
"#;

const COMPACT: &str = r#"
:root {
  --accent: #0f766e;
  --accent-2: #2dd4bf;
  --ink: #1f2933;
  --muted: #6b7280;
  --muted-strong: #374151;
  --heading: #0f172a;
  --heading-2: #134e4a;
  --rule: #d7e0e7;
  --rule-soft: #edf2f5;
  --code-bg: #f6f8f9;
  --code-border: #dfe7eb;
  --code-ink: #1f2933;
  --inline-code-bg: #e6f4f1;
  --inline-code-ink: #0f5f57;
  --table-head: #e8f3f1;
  --table-border: #d3e0e4;
  --table-zebra: #f8fbfb;
  --quote-bg: #f4f9f8;
  --quote-border: #0f766e;
  --font-body: "Segoe UI", "Microsoft YaHei", Arial, sans-serif;
  --font-heading: "Segoe UI Semibold", "Microsoft YaHei", Arial, sans-serif;
  --font-mono: "Cascadia Mono", Consolas, monospace;
  --size: 9.4pt;
  --line: 1.42;
}
.cover { min-height: 72vh; padding-top: 16mm; }
.cover-title { font-size: 24pt; }
.cover-sub { font-size: 11pt; margin-bottom: 7mm; }
.cover-bar { margin-bottom: 6mm; }
.doc h1 { font-size: 18pt; margin: 7mm 0 3.5mm; }
.doc h2 { font-size: 14pt; margin: 6mm 0 3mm; padding-bottom: 1.8mm; }
.doc h3 { font-size: 11.4pt; margin: 4.5mm 0 2mm; }
.doc h4 { font-size: 10.2pt; margin: 3.5mm 0 1.5mm; }
p { margin-bottom: 0.4em; }
pre { font-size: 8pt; padding: 2.4mm 3mm; margin: 1.8mm 0 2.4mm; }
table { font-size: 8.5pt; margin: 1.8mm 0 2.8mm; }
th { padding: 1.5mm 2mm; }
td { padding: 1.3mm 2mm; }
blockquote { margin: 1.8mm 0 2.2mm; padding: 1.8mm 2.8mm; font-size: 8.9pt; }
#TOC > ul > li > a { font-size: 10pt; padding: 1.5mm 0 1.2mm; }
#TOC ul ul a { font-size: 9pt; }
"#;

const EDITORIAL: &str = r#"
:root {
  --accent: #9a3412;
  --accent-2: #ea580c;
  --ink: #292524;
  --muted: #78716c;
  --muted-strong: #57534e;
  --heading: #1c1917;
  --heading-2: #44403c;
  --rule: #d6d3d1;
  --rule-soft: #e7e5e4;
  --code-bg: #fafaf9;
  --code-border: #e7e5e4;
  --code-ink: #292524;
  --inline-code-bg: #f5f5f4;
  --inline-code-ink: #7c2d12;
  --table-head: #f5f5f4;
  --table-border: #d6d3d1;
  --table-zebra: #fcfcfb;
  --quote-bg: #fdf8f4;
  --quote-border: #c2410c;
  --font-body: Georgia, "Source Han Serif SC", "Noto Serif SC", "Songti SC", SimSun, serif;
  --font-heading: Georgia, "Source Han Serif SC", "Noto Serif SC", "Songti SC", SimSun, serif;
  --font-mono: "Cascadia Mono", Consolas, "Courier New", monospace;
  --size: 10.8pt;
  --line: 1.75;
}
.cover-title { font-size: 33pt; font-weight: 600; letter-spacing: 0.2pt; }
.cover-kicker { letter-spacing: 0.5em; }
.cover-sub { font-style: italic; letter-spacing: 0.5pt; }
.doc h1 { font-size: 21pt; font-weight: 600; border-bottom: 1px solid var(--rule); break-before: page; page-break-before: always; }
.doc h1:first-child { break-before: auto; page-break-before: auto; }
.doc h2 { font-size: 16pt; font-weight: 600; border-bottom: 1px solid var(--rule); letter-spacing: 0.2pt; }
.doc h3 { font-size: 12.6pt; border-left: 0; padding-left: 0; font-style: italic; }
.doc h4 { font-size: 11pt; text-transform: uppercase; letter-spacing: 0.08em; }
p { margin-bottom: 0.7em; }
blockquote { border-left: 0; border-top: 1px solid var(--rule); border-bottom: 1px solid var(--rule); background: transparent; padding: 3mm 0; font-style: italic; }
table { font-size: 9.4pt; }
th { border: 0; border-bottom: 1.4pt solid var(--heading-2); background: transparent; }
td { border: 0; border-bottom: 1px solid var(--rule-soft); }
tbody tr:nth-child(even) { background: transparent; }
pre { border-left: 0; border-radius: 0; border-top: 1px solid var(--rule); border-bottom: 1px solid var(--rule); }
#TOC > ul > li > a { border-bottom: 1px solid var(--rule-soft); font-weight: 600; }
"#;

const MINIMAL: &str = r#"
:root {
  --accent: #111827;
  --accent-2: #6b7280;
  --ink: #1f2937;
  --muted: #9ca3af;
  --muted-strong: #4b5563;
  --heading: #111827;
  --heading-2: #374151;
  --rule: #e5e7eb;
  --rule-soft: #f3f4f6;
  --code-bg: #f9fafb;
  --code-border: #e5e7eb;
  --code-ink: #1f2937;
  --inline-code-bg: #f3f4f6;
  --inline-code-ink: #111827;
  --table-head: #ffffff;
  --table-border: #e5e7eb;
  --table-zebra: #fafafa;
  --quote-bg: #f9fafb;
  --quote-border: #9ca3af;
  --font-body: "Segoe UI", "Helvetica Neue", "Microsoft YaHei", Arial, sans-serif;
  --font-heading: "Segoe UI Light", "Segoe UI", "Microsoft YaHei", Arial, sans-serif;
  --font-mono: "Cascadia Mono", Consolas, monospace;
  --size: 10.2pt;
  --line: 1.65;
}
.cover-bar { background: var(--accent); width: 16mm; height: 2mm; }
.cover-title { font-weight: 300; font-size: 32pt; letter-spacing: 0.2pt; }
.cover-kicker { letter-spacing: 0.55em; }
.doc h1 { font-weight: 300; font-size: 24pt; border-bottom: 0; }
.doc h2 { font-weight: 400; font-size: 16pt; border-bottom: 1px solid var(--rule); }
.doc h3 { font-weight: 600; border-left: 0; padding-left: 0; }
.doc h4 { font-weight: 600; }
th { border: 0; border-bottom: 1.2pt solid var(--heading-2); background: transparent; }
td { border: 0; border-bottom: 1px solid var(--rule-soft); }
tbody tr:nth-child(even) { background: transparent; }
pre { border-left: 2pt solid var(--rule); }
blockquote { border-left: 2pt solid var(--rule); }
#TOC > ul > li > a { border-bottom: 1px solid var(--rule-soft); font-weight: 600; }
"#;

pub fn css(style: &str) -> String {
    let theme = match style {
        "compact" => COMPACT,
        "editorial" => EDITORIAL,
        "minimal" => MINIMAL,
        _ => TECHNICAL,
    };
    format!("{BASE}\n{theme}")
}

/// Page margins in millimetres: (top/bottom, left/right).
pub fn margins(style: &str) -> (f64, f64) {
    match style {
        "compact" => (12.0, 11.0),
        "editorial" => (20.0, 19.0),
        "minimal" => (22.0, 21.0),
        _ => (18.0, 16.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_has_theme_variables() {
        for style in ["technical", "compact", "editorial", "minimal"] {
            let output = css(style);
            assert!(output.contains("--accent:"), "{style}");
            assert!(output.contains(".cover"), "{style}");
            assert!(output.contains(".doc h2"), "{style}");
        }
    }

    #[test]
    fn unknown_style_falls_back_to_technical() {
        assert_eq!(css("unknown"), css("technical"));
    }
}
