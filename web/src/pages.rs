//! Page templates.

use crate::Tutorial;
use crate::markdown::{self, escape};
use crate::roadmap::Entry;

const REPOSITORY: &str = "https://github.com/1funct0ry/draugr";

#[derive(Clone, Copy, PartialEq)]
pub enum Document {
    Overview,
    Spec,
    Guide,
}

impl Document {
    pub const ALL: [Self; 3] = [Self::Overview, Self::Spec, Self::Guide];

    pub fn source(self) -> &'static str {
        match self {
            Self::Overview => "README.md",
            Self::Spec => "SPEC.md",
            Self::Guide => "GUIDE.md",
        }
    }

    pub fn page(self) -> &'static str {
        match self {
            Self::Overview => "index.html",
            Self::Spec => "spec.html",
            Self::Guide => "guide.html",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Spec => "Specification",
            Self::Guide => "Guide",
        }
    }
}

/// `root` leads from the page back to the top of this site, as in `../../`.
fn layout(root: &str, title: &str, body: &str) -> String {
    format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light dark">
<title>{title}</title>
<link rel="icon" href="{root}favicon-32.png" sizes="32x32" type="image/png">
<link rel="icon" href="{root}icon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="{root}apple-touch-icon.png">
<link rel="manifest" href="{root}manifest.webmanifest">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Alegreya:ital,wght@0,500;0,800;1,400&family=Alegreya+Sans:ital,wght@0,400;0,700;1,400&family=JetBrains+Mono:wght@400;600&display=swap">
<link rel="stylesheet" href="{root}style.css">
<script src="{root}app.js" defer></script>
</head>
<body>
<a class="skip" href="#content">Skip to content</a>
<header class="top">
<a class="brand" href="{root}index.html"><img src="{root}icon.svg" alt="" width="32" height="32">Draugr</a>
<nav aria-label="Site">
<a href="{root}roadmap.html">Roadmap</a>
<a href="{root}../book/index.html">Book version</a>
<a href="{REPOSITORY}">GitHub</a>
</nav>
</header>
{body}
<footer class="foot">
<p>Learn by doing. Grow by solving. Master through practice.</p>
<details class="secret">
<summary aria-label="A secret"><svg viewBox="6 20 52 22" width="40" height="17" aria-hidden="true"><path d="M8 24L28 31Q24 42 15 38Q10 34 8 24ZM56 24L36 31Q40 42 49 38Q54 34 56 24Z"/></svg></summary>
<p>Master the dark art of network programming, with blood and sweat</p>
</details>
</footer>
</body>
</html>
"##,
        title = escape(title),
    )
}

fn board(entries: &[Entry], written: &[Tutorial]) -> String {
    let mut html = String::new();
    let mut levels: Vec<&str> = entries.iter().map(|e| e.level.as_str()).collect();
    levels.dedup();
    for level in levels {
        html.push_str(&format!(
            "<section class=\"level\"><h3>{}</h3><ol>",
            escape(level)
        ));
        for entry in entries.iter().filter(|e| e.level == level) {
            let number = format!("{:02}", entry.number);
            let name = escape(&entry.name);
            match written.iter().find(|t| t.number == entry.number) {
                Some(t) => html.push_str(&format!(
                    "<li><a href=\"tutorials/{slug}/index.html\" data-name=\"{number} {name}\">\
                     <span aria-hidden=\"true\">{number}</span>\
                     <span class=\"hidden\">{number} {name}</span></a></li>",
                    slug = t.slug
                )),
                None => html.push_str(&format!(
                    "<li><span class=\"later\" data-name=\"{number} {name}, not written yet\">\
                     <span aria-hidden=\"true\">{number}</span>\
                     <span class=\"hidden\">{number} {name}, not written yet</span></span></li>"
                )),
            }
        }
        html.push_str("</ol></section>");
    }
    html
}

pub fn home(entries: &[Entry], written: &[Tutorial]) -> String {
    let start = written.first().map_or(String::new(), |t| {
        format!(
            "<a class=\"button\" href=\"tutorials/{}/index.html\">Start with tutorial {:02}</a>",
            t.slug, t.number
        )
    });
    let cards: String = written
        .iter()
        .map(|t| {
            format!(
                "<li><a href=\"tutorials/{}/index.html\"><span class=\"no\">{:02}</span>{}</a></li>",
                t.slug,
                t.number,
                escape(&t.title)
            )
        })
        .collect();
    let body = format!(
        r#"<main id="content" class="home">
<section class="hero">
<div>
<h1>Learn Network Programming the Hard Way</h1>
<p>A graded course of tutorials in network programming with Rust, from TCP sockets to distributed systems.</p>
{start}
</div>
<div id="swarm" class="swarm" hidden></div>
<canvas class="swarm-layer" aria-hidden="true"></canvas>
</section>
<script src="hero.js" defer></script>
<section class="board" aria-labelledby="board-title">
<h2 id="board-title">The Roadmap</h2>
<p id="caption" class="caption" data-rest="Rest the pointer upon a square to read the detail and start working.">Rest the pointer upon a square to read the detail and start working.</p>
{board}
</section>
<section aria-labelledby="ready-title">
<h2 id="ready-title">Ready to build</h2>
<ul class="ready">{cards}</ul>
</section>
<section aria-labelledby="how-title">
<h2 id="how-title">How one tutorial goes</h2>
<ol class="steps">
<li><h3>Read the specification</h3><p>The command line, the wire protocol and what counts as done.</p></li>
<li><h3>Follow the guide</h3><p>Small stages, with hints you open only when you want them. You write the code.</p></li>
<li><h3>Run the harness</h3><p>It runs your program and checks what it sends and prints.</p></li>
</ol>
</section>
</main>"#,
        board = board(entries, written),
    );
    layout("", "Draugr: network programming in Rust", &body)
}

pub fn roadmap(source: &str) -> String {
    let rendered = markdown::render(source);
    let body = format!(
        "<main id=\"content\" class=\"prose wide\">{}</main>",
        rendered.html
    );
    layout("", "Roadmap, Draugr", &body)
}

pub fn tutorial(
    tutorial: &Tutorial,
    current: Document,
    source: &str,
    previous: Option<&Tutorial>,
    next: Option<&Tutorial>,
) -> String {
    let rendered = markdown::render(source);
    let tabs: String = Document::ALL
        .into_iter()
        .map(|d| {
            let mark = if d == current {
                " aria-current=\"page\""
            } else {
                ""
            };
            format!("<a href=\"{}\"{mark}>{}</a>", d.page(), d.label())
        })
        .collect();
    let contents: String = rendered
        .headings
        .iter()
        .filter(|h| h.level == 2)
        .map(|h| format!("<li><a href=\"#{}\">{}</a></li>", h.id, h.text))
        .collect();
    let aside = if contents.is_empty() {
        String::new()
    } else {
        format!("<nav class=\"toc\" aria-label=\"On this page\"><ol>{contents}</ol></nav>")
    };
    let link = |other: Option<&Tutorial>, class: &str, word: &str| {
        other.map_or(String::new(), |t| {
            format!(
                "<a class=\"{class}\" href=\"../{}/index.html\">{word}: {}</a>",
                t.slug,
                escape(&t.title)
            )
        })
    };
    let body = format!(
        "<div class=\"page\">{aside}<main id=\"content\" class=\"prose\">\
         <nav class=\"tabs\" aria-label=\"Documents\">{tabs}</nav>{content}\
         <nav class=\"pager\" aria-label=\"Tutorials\">{back}{forward}</nav></main></div>",
        content = rendered.html,
        back = link(previous, "previous", "Previous"),
        forward = link(next, "next", "Next"),
    );
    let title = format!("{} ({}), Draugr", tutorial.title, current.label());
    layout("../../", &title, &body)
}
