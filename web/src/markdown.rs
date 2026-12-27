//! Markdown to HTML, with the few changes the site needs.

use std::collections::HashMap;

use pulldown_cmark::{CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd, html};

pub struct Heading {
    pub level: u8,
    pub id: String,
    /// Already escaped.
    pub text: String,
}

pub struct Rendered {
    pub html: String,
    pub headings: Vec<Heading>,
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The anchor GitHub and mdBook would give a heading.
fn slug(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            c if c.is_alphanumeric() => Some(c.to_ascii_lowercase()),
            _ => None,
        })
        .collect()
}

/// Points links between tutorial files at the generated pages.
fn rewrite(url: &str) -> String {
    let (file, anchor) = url.split_at(url.find('#').unwrap_or(url.len()));
    let page = match file {
        "README.md" => "index.html",
        "SPEC.md" => "spec.html",
        "GUIDE.md" => "guide.html",
        other => other,
    };
    format!("{page}{anchor}")
}

/// A code block with a copy button. Lines of a wire transcript are marked by direction.
fn code_block(number: usize, language: &str, code: &str) -> String {
    let mut body = String::new();
    for line in code.lines() {
        let escaped = escape(line);
        match line.get(..2) {
            Some("C:") if language == "text" => {
                body.push_str(&format!("<span class=\"from-client\">{escaped}</span>\n"));
            }
            Some("S:") if language == "text" => {
                body.push_str(&format!("<span class=\"from-server\">{escaped}</span>\n"));
            }
            _ => {
                body.push_str(&escaped);
                body.push('\n');
            }
        }
    }
    format!(
        "<div class=\"code\"><button type=\"button\" class=\"copy\" command=\"--copy\" \
         commandfor=\"code-{number}\">Copy</button>\
         <span class=\"copy-status\" role=\"status\"></span>\
         <pre tabindex=\"0\"><code id=\"code-{number}\">{body}</code></pre></div>\n"
    )
}

pub fn render(source: &str) -> Rendered {
    let mut events = Vec::new();
    let mut headings = Vec::new();
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut blocks = 0;
    let mut parser = Parser::new_ext(source, Options::ENABLE_TABLES);

    while let Some(event) = parser.next() {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                let mut inner = Vec::new();
                let mut plain = String::new();
                for part in parser.by_ref() {
                    if matches!(part, Event::End(TagEnd::Heading(_))) {
                        break;
                    }
                    if let Event::Text(text) | Event::Code(text) = &part {
                        plain.push_str(text);
                    }
                    inner.push(part);
                }
                let base = slug(&plain);
                let seen = used.entry(base.clone()).or_default();
                let id = if *seen == 0 {
                    base
                } else {
                    format!("{base}-{seen}")
                };
                *seen += 1;
                let level = level as u8;
                events.push(Event::Html(format!("<h{level} id=\"{id}\">").into()));
                events.extend(inner);
                events.push(Event::Html(format!("</h{level}>\n").into()));
                headings.push(Heading {
                    level,
                    id,
                    text: escape(&plain),
                });
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                let language = match &kind {
                    CodeBlockKind::Fenced(info) => info.split(',').next().unwrap_or_default(),
                    CodeBlockKind::Indented => "",
                };
                let mut code = String::new();
                for part in parser.by_ref() {
                    match part {
                        Event::Text(text) => code.push_str(&text),
                        Event::End(TagEnd::CodeBlock) => break,
                        _ => {}
                    }
                }
                blocks += 1;
                events.push(Event::Html(code_block(blocks, language, &code).into()));
            }
            Event::Start(Tag::Table(alignment)) => {
                events.push(Event::Html(
                    "<div class=\"table\" tabindex=\"0\" role=\"region\" aria-label=\"Table\">"
                        .into(),
                ));
                events.push(Event::Start(Tag::Table(alignment)));
            }
            Event::End(TagEnd::Table) => {
                events.push(Event::End(TagEnd::Table));
                events.push(Event::Html("</div>\n".into()));
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => events.push(Event::Start(Tag::Link {
                link_type,
                dest_url: CowStr::from(rewrite(&dest_url)),
                title,
                id,
            })),
            other => events.push(other),
        }
    }

    let mut output = String::new();
    html::push_html(&mut output, events.into_iter());
    Rendered {
        html: output,
        headings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_match_the_ones_github_makes() {
        let page =
            render("## Limits and timeouts\n## Stage 1: Go (`cli`)\n## Stage 1: Go (`cli`)\n");
        let ids: Vec<_> = page.headings.iter().map(|h| h.id.as_str()).collect();
        assert_eq!(
            ids,
            ["limits-and-timeouts", "stage-1-go-cli", "stage-1-go-cli-1"]
        );
    }

    #[test]
    fn links_to_sibling_files_point_at_pages() {
        assert_eq!(rewrite("SPEC.md#framing"), "spec.html#framing");
        assert_eq!(
            rewrite("https://example.com/a.md"),
            "https://example.com/a.md"
        );
    }

    #[test]
    fn code_is_escaped_and_transcripts_are_marked() {
        let page = render("```text\nC: <hi>\n```\n");
        assert!(
            page.html
                .contains("<span class=\"from-client\">C: &lt;hi&gt;</span>")
        );
    }
}
