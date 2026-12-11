//! Markdown to HTML rendering for the built-in PDF export tool.

use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};
use serde::{Deserialize, Serialize};

use super::md_pdf_style;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MdPdfInput {
    pub markdown: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub kicker: String,
    #[serde(default)]
    pub footer: String,
    #[serde(default = "default_style")]
    pub style: String,
    #[serde(default = "default_paper")]
    pub paper: String,
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(default)]
    pub landscape: bool,
    #[serde(default = "default_true")]
    pub cover: bool,
    #[serde(default = "default_true")]
    pub toc: bool,
    #[serde(default)]
    pub header_footer: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MdPdfResultDto {
    pub path: String,
    pub bytes: u64,
    pub elapsed_ms: f64,
}

fn default_style() -> String {
    "technical".to_owned()
}

fn default_paper() -> String {
    "a4".to_owned()
}

fn default_locale() -> String {
    "zh".to_owned()
}

fn is_english(input: &MdPdfInput) -> bool {
    input.locale.to_ascii_lowercase().starts_with("en")
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone)]
struct Heading {
    level: u8,
    text: String,
    id: String,
}

fn level_num(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn slug(text: &str) -> String {
    let mut output = String::new();
    let mut last_dash = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            output.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !last_dash && !output.is_empty()
        {
            output.push('-');
            last_dash = true;
        }
    }
    while output.ends_with('-') {
        output.pop();
    }
    if output.is_empty() {
        "section".to_owned()
    } else {
        output
    }
}

fn escape_html(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#39;"),
            _ => output.push(ch),
        }
    }
    output
}

fn scheme(url: &str) -> Option<String> {
    let trimmed = url.trim_start();
    let end = trimmed.find([':', '/', '?', '#']).unwrap_or(trimmed.len());
    if end < trimmed.len() && trimmed.as_bytes()[end] == b':' {
        Some(trimmed[..end].to_ascii_lowercase())
    } else {
        None
    }
}

fn safe_link(url: &str) -> bool {
    match scheme(url).as_deref() {
        None | Some("http") | Some("https") | Some("mailto") | Some("ftp") => true,
        Some(_) => false,
    }
}

fn safe_image(url: &str) -> bool {
    match scheme(url).as_deref() {
        None | Some("http") | Some("https") => true,
        Some("data") => url
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("data:image/"),
        Some(_) => false,
    }
}

fn parser_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_SMART_PUNCTUATION
}

fn collect_headings(markdown: &str) -> Vec<Heading> {
    let mut headings = Vec::new();
    let mut current: Option<(u8, String)> = None;
    for event in Parser::new_ext(markdown, parser_options()) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                current = Some((level_num(level), String::new()));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, text)) = current.take() {
                    let text = text.trim().to_owned();
                    let index = headings.len() + 1;
                    headings.push(Heading {
                        level,
                        id: format!("h-{index}-{}", slug(&text)),
                        text: if text.is_empty() {
                            format!("Section {index}")
                        } else {
                            text
                        },
                    });
                }
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some((_, collected)) = current.as_mut() {
                    collected.push_str(&text);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((_, collected)) = current.as_mut() {
                    collected.push(' ');
                }
            }
            _ => {}
        }
    }
    headings
}

fn render_toc(headings: &[Heading]) -> String {
    if headings.is_empty() {
        return String::new();
    }
    let mut output = String::new();
    let mut stack: Vec<u8> = Vec::new();
    for heading in headings {
        let level = heading.level;
        if stack.is_empty() || stack.last().is_some_and(|top| level > *top) {
            output.push_str("<ul>");
            stack.push(level);
        } else {
            output.push_str("</li>");
            while stack.last().is_some_and(|top| level < *top) {
                output.push_str("</ul></li>");
                stack.pop();
            }
            if stack.last().is_some_and(|top| level > *top) {
                output.push_str("<ul>");
                stack.push(level);
            }
        }
        output.push_str(&format!(
            "<li><a href=\"#{}\">{}</a>",
            escape_html(&heading.id),
            escape_html(&heading.text)
        ));
    }
    while stack.pop().is_some() {
        output.push_str("</li></ul>");
    }
    output
}

fn render_body(markdown: &str, headings: &[Heading]) -> String {
    let mut index = 0usize;
    let events: Vec<Event<'_>> = Parser::new_ext(markdown, parser_options())
        .filter_map(|event| match event {
            // Raw HTML is dropped: Markdown files may be untrusted, and the
            // generated page is rendered inside a Tauri WebView.
            Event::Html(_) | Event::InlineHtml(_) => None,
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                let dest_url = if safe_link(&dest_url) {
                    dest_url
                } else {
                    CowStr::Borrowed("#")
                };
                Some(Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }))
            }
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                let dest_url = if safe_image(&dest_url) {
                    dest_url
                } else {
                    CowStr::Borrowed("")
                };
                Some(Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    title,
                    id,
                }))
            }
            Event::Start(Tag::Heading {
                level,
                id: _,
                classes,
                attrs,
            }) => {
                let id = headings.get(index).map(|heading| heading.id.clone());
                index += 1;
                Some(Event::Start(Tag::Heading {
                    level,
                    id: id.map(Into::into),
                    classes,
                    attrs,
                }))
            }
            other => Some(other),
        })
        .collect();
    let mut output = String::new();
    html::push_html(&mut output, events.into_iter());
    output
}

fn cover_meta(input: &MdPdfInput) -> String {
    let mut rows = String::new();
    let (author_label, date_label) = if is_english(input) {
        ("Author", "Date")
    } else {
        ("作者", "日期")
    };
    if !input.author.trim().is_empty() {
        rows.push_str(&format!(
            "<div class=\"row\"><dt>{author_label}</dt><dd>{}</dd></div>",
            escape_html(input.author.trim())
        ));
    }
    if !input.date.trim().is_empty() {
        rows.push_str(&format!(
            "<div class=\"row\"><dt>{date_label}</dt><dd>{}</dd></div>",
            escape_html(input.date.trim())
        ));
    }
    if !rows.is_empty() {
        format!("<dl class=\"cover-meta\">{rows}</dl>")
    } else {
        String::new()
    }
}

fn render_cover(input: &MdPdfInput) -> String {
    let title = if input.title.trim().is_empty() {
        "Document"
    } else {
        input.title.trim()
    };
    let kicker = if input.kicker.trim().is_empty() {
        if is_english(input) {
            "Technical Document"
        } else {
            "技术文档"
        }
    } else {
        input.kicker.trim()
    };
    let subtitle = if input.subtitle.trim().is_empty() {
        String::new()
    } else {
        format!(
            "<p class=\"cover-sub\">{}</p>",
            escape_html(input.subtitle.trim())
        )
    };
    let footer_left = if input.footer.trim().is_empty() {
        escape_html(title)
    } else {
        escape_html(input.footer.trim())
    };
    format!(
        "<section class=\"cover\">\
           <div class=\"cover-bar\"></div>\
           <div class=\"cover-kicker\">{}</div>\
           <h1 class=\"cover-title\">{}</h1>\
           {}\
           <div class=\"cover-rule\"></div>\
           {}\
           <div class=\"cover-foot\"><span>{}</span><span>Modbus Tool · Markdown PDF</span></div>\
         </section>",
        escape_html(kicker),
        escape_html(title),
        subtitle,
        cover_meta(input),
        footer_left
    )
}

pub fn render(input: &MdPdfInput) -> String {
    let headings = collect_headings(&input.markdown);
    let body = render_body(&input.markdown, &headings);
    let cover = if input.cover {
        render_cover(input)
    } else {
        String::new()
    };
    let toc = if input.toc && !headings.is_empty() {
        let label = if is_english(input) {
            "Contents"
        } else {
            "目　录"
        };
        format!(
            "<section class=\"toc\"><h2 class=\"toc-title\">{label}</h2><nav id=\"TOC\">{}</nav></section>",
            render_toc(&headings)
        )
    } else {
        String::new()
    };
    let title = if input.title.trim().is_empty() {
        "Document"
    } else {
        input.title.trim()
    };
    format!(
        "<!DOCTYPE html>\
<html lang=\"zh-CN\">\
<head>\
<meta charset=\"utf-8\" />\
<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data: https: http: file:; style-src 'unsafe-inline'; font-src data: https:; media-src data: https:; base-uri 'none'; form-action 'none'\" />\
<title>{}</title>\
<style>{}</style>\
</head>\
<body>\
{}\
{}\
<main class=\"doc\">{}</main>\
</body>\
</html>",
        escape_html(title),
        md_pdf_style::css(&input.style),
        cover,
        toc,
        body
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> MdPdfInput {
        MdPdfInput {
            markdown: "# Intro\n\nHello **world**.\n\n## Usage\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n".to_owned(),
            title: "Demo".to_owned(),
            subtitle: "Sub".to_owned(),
            author: "Alice".to_owned(),
            date: "2026-01-01".to_owned(),
            kicker: "Kicker".to_owned(),
            footer: "Footer".to_owned(),
            style: "technical".to_owned(),
            paper: "a4".to_owned(),
            locale: "zh".to_owned(),
            landscape: false,
            cover: true,
            toc: true,
            header_footer: false,
        }
    }

    #[test]
    fn renders_cover_toc_and_body() {
        let html = render(&sample());
        assert!(html.contains("<title>Demo</title>"));
        assert!(html.contains("cover-title"));
        assert!(html.contains("id=\"TOC\""));
        assert!(html.contains("href=\"#h-1-intro\""));
        assert!(html.contains("href=\"#h-2-usage\""));
        assert!(html.contains("<h2 id=\"h-2-usage\">"));
        assert!(html.contains("<table>"));
        assert!(html.contains("fn main() {}"));
    }

    #[test]
    fn can_disable_cover_and_toc() {
        let mut input = sample();
        input.cover = false;
        input.toc = false;
        let html = render(&input);
        assert!(!html.contains("class=\"cover\""));
        assert!(!html.contains("id=\"TOC\""));
        assert!(html.contains("<main class=\"doc\">"));
    }

    #[test]
    fn escapes_cover_metadata() {
        let mut input = sample();
        input.title = "<script>alert(1)</script>".to_owned();
        let html = render(&input);
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;"));
    }

    #[test]
    fn blocks_unsafe_link_and_image_schemes() {
        let mut input = sample();
        input.markdown = "[bad](javascript:alert(1)) [html](data:text/html,x) [ok](https://example.com) ![bad](javascript:alert(1)) ![img](data:image/png;base64,AA)".to_owned();
        let html = render(&input);
        assert!(!html.contains("javascript:"));
        assert!(!html.contains("data:text/html"));
        assert!(html.contains("https://example.com"));
        assert!(html.contains("data:image/png"));
    }

    #[test]
    fn keeps_page_break_classes_and_localizes_toc() {
        let mut input = sample();
        input.locale = "en-US".to_owned();
        input.markdown = "## Part one {.sec}

Body
"
        .to_owned();
        let html = render(&input);
        assert!(html.contains("class=\"sec\""));
        assert!(html.contains("Contents"));
        assert!(!html.contains("目　录"));
    }

    #[test]
    fn drops_raw_html_and_sets_a_restrictive_csp() {
        let mut input = sample();
        input.markdown =
            "Before\n\n<script>alert(1)</script>\n\n<img src=x onerror=alert(2)>\n\nAfter"
                .to_owned();
        let html = render(&input);
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(!html.contains("onerror"));
        assert!(html.contains("Content-Security-Policy"));
        assert!(html.contains("default-src 'none'"));
        assert!(html.contains("After"));
    }

    #[test]
    fn toc_is_nested_for_deeper_headings() {
        let mut input = sample();
        input.markdown = "# One\n\n## Two\n\n### Three\n\n## Four\n".to_owned();
        let html = render(&input);
        assert!(html.contains("<ul><li><a href=\"#h-1-one\">One</a><ul>"));
        assert!(html.contains("Three"));
        assert!(html.contains("Four"));
    }

    #[test]
    fn slug_handles_non_ascii_titles() {
        let mut input = sample();
        input.markdown = "## 中文标题\n".to_owned();
        let html = render(&input);
        assert!(html.contains("h-1-section"));
        assert!(html.contains("中文标题"));
    }
}
