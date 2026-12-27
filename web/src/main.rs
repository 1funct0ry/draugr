//! Builds the designed version of the draugr site from the Markdown sources.
//!
//! Usage: `draugr-web <output-folder>`, run from the repository root.

mod markdown;
mod pages;
mod roadmap;

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// One written tutorial, read from `tutorials/NN-slug/`.
pub struct Tutorial {
    pub number: u32,
    pub slug: String,
    pub title: String,
    pub dir: PathBuf,
}

fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))
}

fn write(path: &Path, content: impl AsRef<[u8]>) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    fs::write(path, content).with_context(|| format!("cannot write {}", path.display()))
}

fn tutorials(root: &Path) -> Result<Vec<Tutorial>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(root).with_context(|| format!("cannot read {}", root.display()))? {
        let dir = entry?.path();
        let Some(slug) = dir.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            continue;
        };
        let Some(number) = slug.split('-').next().and_then(|n| n.parse().ok()) else {
            continue;
        };
        if !dir.is_dir() {
            continue;
        }
        let readme = read(&dir.join("README.md"))?;
        let heading = readme
            .lines()
            .find_map(|l| l.strip_prefix("# "))
            .with_context(|| format!("{slug}/README.md has no title"))?;
        let title = heading
            .split_once(". ")
            .map_or(heading, |(_, t)| t)
            .to_owned();
        found.push(Tutorial {
            number,
            slug,
            title,
            dir,
        });
    }
    found.sort_by_key(|t| t.number);
    Ok(found)
}

fn main() -> Result<()> {
    let out = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .context("usage: draugr-web <output-folder>")?,
    );
    let roadmap_source = read(Path::new("ROADMAP.md"))?;
    let entries = roadmap::parse(&roadmap_source);
    let written = tutorials(Path::new("tutorials"))?;

    write(&out.join("style.css"), include_str!("../assets/style.css"))?;
    write(&out.join("app.js"), include_str!("../assets/app.js"))?;
    write(&out.join("hero.js"), include_str!("../assets/hero.js"))?;
    let icons: [(&str, &[u8]); 6] = [
        ("icon.svg", include_bytes!("../assets/icon.svg")),
        ("favicon-32.png", include_bytes!("../assets/favicon-32.png")),
        (
            "apple-touch-icon.png",
            include_bytes!("../assets/apple-touch-icon.png"),
        ),
        ("icon-192.png", include_bytes!("../assets/icon-192.png")),
        ("icon-512.png", include_bytes!("../assets/icon-512.png")),
        (
            "manifest.webmanifest",
            include_bytes!("../assets/manifest.webmanifest"),
        ),
    ];
    for (name, content) in icons {
        write(&out.join(name), content)?;
    }
    write(&out.join("index.html"), pages::home(&entries, &written))?;
    write(&out.join("roadmap.html"), pages::roadmap(&roadmap_source))?;

    for (index, tutorial) in written.iter().enumerate() {
        let folder = out.join("tutorials").join(&tutorial.slug);
        let previous = index.checked_sub(1).and_then(|i| written.get(i));
        let next = written.get(index + 1);
        for document in pages::Document::ALL {
            let source = read(&tutorial.dir.join(document.source()))?;
            write(
                &folder.join(document.page()),
                pages::tutorial(tutorial, document, &source, previous, next),
            )?;
        }
    }
    println!("built {} tutorials into {}", written.len(), out.display());
    Ok(())
}
