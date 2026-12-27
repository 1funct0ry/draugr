//! Reads the tutorial list out of `ROADMAP.md`.

/// A row of one of the roadmap tables.
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub number: u32,
    pub name: String,
    pub level: String,
}

pub fn parse(source: &str) -> Vec<Entry> {
    let mut level = String::new();
    let mut entries = Vec::new();
    for line in source.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            heading.trim().clone_into(&mut level);
            continue;
        }
        let mut cells = line.split('|').map(str::trim);
        // The text before the first `|` of a table row is empty.
        if cells.next() != Some("") {
            continue;
        }
        let (Some(number), Some(name)) = (cells.next(), cells.next()) else {
            continue;
        };
        if let Ok(number) = number.parse() {
            entries.push(Entry {
                number,
                name: name.to_owned(),
                level: level.clone(),
            });
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_numbered_rows_and_their_level() {
        let source = "| Level | Tutorials |\n## Advanced\n### Large\n| # | Utility |\n|---|---|\n| 45 | BitTorrent | BEP 3 |\n";
        assert_eq!(
            parse(source),
            [Entry {
                number: 45,
                name: "BitTorrent".into(),
                level: "Advanced".into()
            }]
        );
    }
}
