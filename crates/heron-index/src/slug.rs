use std::collections::{HashMap, HashSet};

pub fn slugify(heading: &str) -> String {
    heading
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|character| {
            if character.is_alphanumeric() || matches!(character, '_' | '-') {
                Some(character)
            } else if character.is_whitespace() {
                Some('-')
            } else {
                None
            }
        })
        .collect()
}

/// GitHub's duplicate-heading suffixes: `notes`, `notes-1`, `notes-2`, ...
#[derive(Default)]
pub struct Slugger {
    occurrences: HashMap<String, usize>,
}

impl Slugger {
    pub fn slug(&mut self, text: &str) -> String {
        let base = slugify(text);
        if base.is_empty() {
            return base;
        }
        let mut result = base.clone();
        while self.occurrences.contains_key(&result) {
            let count = self.occurrences.get_mut(&base).unwrap();
            *count += 1;
            result = format!("{base}-{count}");
        }
        self.occurrences.insert(result.clone(), 0);
        result
    }
}

/// Heading slugs in a Markdown document, following GitHub for the supported
/// subset: ATX and setext headings outside fenced code blocks, closed ATX
/// trailing hashes stripped, and duplicate headings suffixed.
pub fn heading_slugs(markdown: &str) -> HashSet<String> {
    let mut slugger = Slugger::default();
    let mut slugs = HashSet::new();
    for text in heading_texts(markdown) {
        let slug = slugger.slug(&text);
        if !slug.is_empty() {
            slugs.insert(slug);
        }
    }
    slugs
}

fn heading_texts(markdown: &str) -> Vec<String> {
    let mut headings = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    let mut paragraph: Vec<String> = Vec::new();
    for line in markdown.lines() {
        if let Some((character, length)) = fence {
            if closes_fence(line, character, length) {
                fence = None;
            }
            continue;
        }
        if let Some(open) = opens_fence(line) {
            fence = Some(open);
            paragraph.clear();
            continue;
        }
        if let Some(text) = atx_heading(line) {
            headings.push(text);
            paragraph.clear();
            continue;
        }
        if is_setext_underline(line) {
            if !paragraph.is_empty() {
                headings.push(paragraph.join(" "));
                paragraph.clear();
            }
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || leading_spaces(line) > 3 || starts_block(trimmed) {
            paragraph.clear();
            continue;
        }
        paragraph.push(trimmed.to_string());
    }
    headings
}

fn leading_spaces(line: &str) -> usize {
    line.chars()
        .take_while(|character| *character == ' ')
        .count()
}

fn opens_fence(line: &str) -> Option<(char, usize)> {
    let indent = leading_spaces(line);
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let character = rest.chars().next()?;
    if character != '`' && character != '~' {
        return None;
    }
    let length = rest.chars().take_while(|value| *value == character).count();
    if length < 3 {
        return None;
    }
    let info = &rest[length..];
    if character == '`' && info.contains('`') {
        return None;
    }
    Some((character, length))
}

fn closes_fence(line: &str, character: char, open_length: usize) -> bool {
    let indent = leading_spaces(line);
    if indent > 3 {
        return false;
    }
    let rest = &line[indent..];
    let length = rest.chars().take_while(|value| *value == character).count();
    length >= open_length && rest[length..].trim().is_empty()
}

fn atx_heading(line: &str) -> Option<String> {
    let indent = leading_spaces(line);
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let hashes = rest
        .chars()
        .take_while(|character| *character == '#')
        .count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let after = &rest[hashes..];
    if !after.is_empty() && !after.starts_with(' ') && !after.starts_with('\t') {
        return None;
    }
    Some(strip_closing_hashes(after.trim()).to_string())
}

fn strip_closing_hashes(content: &str) -> &str {
    let trimmed = content.trim_end();
    let hashes = trimmed
        .chars()
        .rev()
        .take_while(|character| *character == '#')
        .count();
    if hashes == 0 {
        return trimmed;
    }
    let rest = &trimmed[..trimmed.len() - hashes];
    if rest.is_empty() || rest.ends_with(' ') || rest.ends_with('\t') {
        rest.trim_end()
    } else {
        trimmed
    }
}

fn is_setext_underline(line: &str) -> bool {
    let indent = leading_spaces(line);
    if indent > 3 {
        return false;
    }
    let rest = line[indent..].trim_end();
    let mut characters = rest.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    (first == '=' || first == '-') && characters.all(|character| character == first)
}

fn starts_block(trimmed: &str) -> bool {
    trimmed.starts_with('>')
        || trimmed.starts_with('|')
        || trimmed.starts_with("- ")
        || trimmed.starts_with("* ")
        || trimmed.starts_with("+ ")
        || trimmed == "-"
        || trimmed == "*"
        || trimmed == "+"
        || ordered_list_marker(trimmed)
}

fn ordered_list_marker(value: &str) -> bool {
    let digits = value
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .count();
    digits > 0 && value[digits..].starts_with(". ")
}

#[cfg(test)]
pub(crate) const CONTRACT_FIXTURE: &str = include_str!(
    "../../../frontend/src/features/algorithms/__tests__/fixtures/reference-contract.json"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_matches_github_style() {
        assert_eq!(slugify("Spatial Discretization"), "spatial-discretization");
        assert_eq!(slugify("Time Stepping"), "time-stepping");
        assert_eq!(slugify("A, B & C"), "a-b--c");
    }

    #[test]
    fn heading_slugs_match_the_shared_contract_fixtures() {
        let fixture: serde_json::Value = serde_json::from_str(CONTRACT_FIXTURE).unwrap();
        let cases = fixture["heading_slugs"].as_array().unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let markdown = case["markdown"].as_str().unwrap();
            let expected: HashSet<String> = case["slugs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_str().unwrap().to_string())
                .collect();
            assert_eq!(heading_slugs(markdown), expected, "fixture `{name}`");
        }
    }

    #[test]
    fn collects_heading_slugs() {
        let slugs = heading_slugs("# Title\n\n## Spatial Discretization\n");
        assert!(slugs.contains("title"));
        assert!(slugs.contains("spatial-discretization"));
    }
}
