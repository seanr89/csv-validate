//! Parser for Keep-a-Changelog-style `CHANGELOG.md` embedded in the desktop application.

/// Repository changelog embedded at compile time so the About screen works offline
/// and inside packaged `.app` bundles.
pub const EMBEDDED_CHANGELOG: &str = include_str!("../../../CHANGELOG.md");

/// A single version entry (e.g. `## [0.1.0] - 2026-12-23`) in `CHANGELOG.md`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangelogRelease {
    pub version: String,
    pub date: Option<String>,
    pub sections: Vec<ChangelogSection>,
}

/// Optional `### Heading` group of bullet items within a [`ChangelogRelease`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangelogSection {
    pub heading: Option<String>,
    pub items: Vec<String>,
}

/// Parse Keep-a-Changelog-style markdown into structured release entries.
///
/// Recognizes `## [0.1.0] - 2026-12-23`, `## v0.1.0 - 2026-12-23`, and `## 0.1.0`
/// headings, optional `### <Section>` subheadings, and `- ` / `* ` bullet items
/// (including indented continuation lines). Text before the first `## ` heading
/// is ignored.
pub fn parse_changelog(markdown: &str) -> Vec<ChangelogRelease> {
    let mut releases: Vec<ChangelogRelease> = Vec::new();
    let mut current: Option<ChangelogRelease> = None;
    let mut current_section: Option<ChangelogSection> = None;

    for raw_line in markdown.lines() {
        let trimmed = raw_line.trim();

        if let Some(rest) = trimmed.strip_prefix("## ") {
            flush_section(&mut current, &mut current_section);
            if let Some(release) = current.take() {
                releases.push(release);
            }
            let (version, date) = parse_release_header(rest);
            current = Some(ChangelogRelease {
                version,
                date,
                sections: Vec::new(),
            });
            continue;
        }

        if current.is_none() {
            continue;
        }

        if let Some(heading) = trimmed.strip_prefix("### ") {
            flush_section(&mut current, &mut current_section);
            let heading = heading.trim();
            current_section = Some(ChangelogSection {
                heading: (!heading.is_empty()).then(|| heading.to_string()),
                items: Vec::new(),
            });
            continue;
        }

        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let section = current_section.get_or_insert_with(|| ChangelogSection {
                heading: None,
                items: Vec::new(),
            });
            section.items.push(item.trim().to_string());
            continue;
        }

        let is_indented = raw_line.starts_with("  ") || raw_line.starts_with('\t');
        if is_indented
            && !trimmed.is_empty()
            && let Some(section) = current_section.as_mut()
            && let Some(last) = section.items.last_mut()
        {
            last.push(' ');
            last.push_str(trimmed);
        }
    }

    flush_section(&mut current, &mut current_section);
    if let Some(release) = current.take() {
        releases.push(release);
    }

    releases
}

fn flush_section(
    current: &mut Option<ChangelogRelease>,
    current_section: &mut Option<ChangelogSection>,
) {
    if let Some(section) = current_section.take()
        && !section.items.is_empty()
        && let Some(release) = current.as_mut()
    {
        release.sections.push(section);
    }
}

fn parse_release_header(header: &str) -> (String, Option<String>) {
    let header = header.trim();
    let (raw_version, raw_date) = if let Some((v, d)) = header.split_once(" - ") {
        (v, Some(d))
    } else if let Some((v, d)) = header.split_once(" — ") {
        (v, Some(d))
    } else {
        (header, None)
    };

    let mut version = raw_version.trim();
    if let Some(inner) = version.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        version = inner.trim();
    }
    if let Some(stripped) = version
        .strip_prefix('v')
        .or_else(|| version.strip_prefix('V'))
        && stripped.chars().next().is_some_and(|c| c.is_ascii_digit())
    {
        version = stripped;
    }

    let date = raw_date
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    (version.to_string(), date)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_embedded_changelog() {
        let releases = parse_changelog(EMBEDDED_CHANGELOG);
        assert!(
            !releases.is_empty(),
            "embedded CHANGELOG.md should contain at least one release"
        );
        let initial = releases.iter().find(|r| r.version == "0.1.0");
        assert!(initial.is_some(), "embedded changelog should include 0.1.0");
        assert!(
            !initial.unwrap().sections.is_empty(),
            "0.1.0 release should contain parsed entries"
        );
    }

    #[test]
    fn parses_bracketed_v_prefixed_and_bare_headers() {
        let md = "\
# Changelog

Ignored preamble line.

## [1.2.0] - 2026-12-24
### Added
- First feature
  with continuation line
* Second feature

### Fixed
- Bug fix

## v1.1.0 — 2026-12-10
- Uncategorized change

## 1.0.0
- Bare version without date
";
        let releases = parse_changelog(md);
        assert_eq!(releases.len(), 3);

        assert_eq!(releases[0].version, "1.2.0");
        assert_eq!(releases[0].date.as_deref(), Some("2026-12-24"));
        assert_eq!(releases[0].sections.len(), 2);
        assert_eq!(releases[0].sections[0].heading.as_deref(), Some("Added"));
        assert_eq!(
            releases[0].sections[0].items,
            vec!["First feature with continuation line", "Second feature"]
        );
        assert_eq!(releases[0].sections[1].heading.as_deref(), Some("Fixed"));
        assert_eq!(releases[0].sections[1].items, vec!["Bug fix"]);

        assert_eq!(releases[1].version, "1.1.0");
        assert_eq!(releases[1].date.as_deref(), Some("2026-12-10"));
        assert_eq!(releases[1].sections.len(), 1);
        assert_eq!(releases[1].sections[0].heading, None);
        assert_eq!(releases[1].sections[0].items, vec!["Uncategorized change"]);

        assert_eq!(releases[2].version, "1.0.0");
        assert_eq!(releases[2].date, None);
        assert_eq!(
            releases[2].sections[0].items,
            vec!["Bare version without date"]
        );
    }

    #[test]
    fn returns_empty_for_empty_or_preamble_only_markdown() {
        assert!(parse_changelog("").is_empty());
        assert!(parse_changelog("# Changelog\n\nJust an intro paragraph.\n").is_empty());
    }
}
