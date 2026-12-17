pub const MAX_TITLE_CHARS: usize = 80;

/// Case-fold a title for indexed exact/prefix/substring matching.
///
/// Uses Unicode lowercasing (not SQLite's ASCII-only `lower()`), so titles
/// such as "Café" match a query for "CAFÉ".
pub fn fold_title(title: &str) -> String {
    title.to_lowercase()
}

/// Derive a readable title from captured content.
///
/// Rules:
/// - use the first meaningful line;
/// - skip Markdown code-fence lines and use the first line inside the fence;
/// - strip common Markdown/list prefixes;
/// - collapse whitespace and truncate to 80 characters.
pub fn derive_title(content: &str) -> String {
    let mut fallback: Option<String> = None;

    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(rest) = line.strip_prefix("```") {
            let lang = rest.trim();
            if !lang.is_empty() && fallback.is_none() {
                fallback = Some(format!("{lang} snippet"));
            }
            continue;
        }
        if line == "~~~" || line.starts_with("~~~") {
            continue;
        }

        let cleaned = strip_prefixes(line);
        if cleaned.is_empty() {
            continue;
        }
        return truncate_title(&cleaned);
    }

    if let Some(title) = fallback {
        return truncate_title(&title);
    }

    "Untitled".to_string()
}

fn strip_prefixes(mut line: &str) -> String {
    loop {
        let before = line;
        line = line.trim_start();

        for marker in ["#", ">", "-", "*", "+"] {
            if let Some(rest) = line.strip_prefix(marker) {
                line = rest;
                break;
            }
        }
        if line != before {
            continue;
        }

        // Strip ordered-list markers such as "1. " or "2) ".
        let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 {
            let rest = &line[digits..];
            if let Some(after) = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')')) {
                if after.chars().next().is_some_and(char::is_whitespace) {
                    line = after;
                    continue;
                }
            }
        }

        if let Some(rest) = line.strip_prefix('`') {
            line = rest;
            continue;
        }

        break;
    }

    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_title(title: &str) -> String {
    if title.is_empty() {
        return "Untitled".to_string();
    }
    if title.chars().count() <= MAX_TITLE_CHARS {
        return title.to_string();
    }
    let mut out: String = title.chars().take(MAX_TITLE_CHARS).collect();
    out = out.trim_end().to_string();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_first_non_empty_line() {
        assert_eq!(derive_title("\n\n  hello   world \nsecond"), "hello world");
    }

    #[test]
    fn strips_markdown_and_list_markers() {
        assert_eq!(
            derive_title("## Git   release workflow"),
            "Git release workflow"
        );
        assert_eq!(derive_title("- item one"), "item one");
        assert_eq!(derive_title("1. first step"), "first step");
        assert_eq!(derive_title("> quoted note"), "quoted note");
    }

    #[test]
    fn skips_code_fence_and_uses_code_line() {
        assert_eq!(derive_title("```bash\ngit status\n```"), "git status");
    }

    #[test]
    fn uses_language_fallback_for_empty_code_block() {
        assert_eq!(derive_title("```rust\n```"), "rust snippet");
    }

    #[test]
    fn truncates_long_titles_at_char_boundary() {
        let long = "é".repeat(100);
        let title = derive_title(&long);
        assert_eq!(title.chars().count(), MAX_TITLE_CHARS + 1);
        assert!(title.ends_with('…'));
    }

    #[test]
    fn empty_content_is_untitled() {
        assert_eq!(derive_title("   \n\n"), "Untitled");
    }
}
