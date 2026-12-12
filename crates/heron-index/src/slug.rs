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
/// trailing hashes stripped, duplicate headings suffixed, and heading text
/// reduced by `heading_text` so the checker and the document renderer agree.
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

/// The plain inline text of a heading. Link and image labels are kept and
/// their destinations dropped; code spans keep their content without
/// backticks; emphasis markers are dropped; raw HTML stays literal because the
/// reader disables HTML. Line breaks collapse to one space. This mirrors
/// `headingText` in `frontend/src/lib/headingSlugs.ts`, which the document
/// renderer uses to derive heading IDs.
pub fn heading_text(source: &str) -> String {
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    strip_inline(&normalized)
        .replace('\n', " ")
        .trim()
        .to_string()
}

fn strip_inline(source: &str) -> String {
    let characters: Vec<char> = source.chars().collect();
    let mut output = String::new();
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index];
        if character == '\\'
            && index + 1 < characters.len()
            && characters[index + 1].is_ascii_punctuation()
        {
            output.push(characters[index + 1]);
            index += 2;
            continue;
        }
        if character == '`' {
            let opening = run_length(&characters, index, '`');
            match find_run(&characters, index + opening, '`', opening) {
                Some(close) => {
                    let mut code: String = characters[index + opening..close]
                        .iter()
                        .copied()
                        .collect::<String>()
                        .replace('\n', " ");
                    if code.len() > 1
                        && code.starts_with(' ')
                        && code.ends_with(' ')
                        && !code.trim().is_empty()
                    {
                        code = code[1..code.len() - 1].to_string();
                    }
                    output.push_str(&code);
                    index = close + opening;
                }
                None => {
                    for _ in 0..opening {
                        output.push('`');
                    }
                    index += opening;
                }
            }
            continue;
        }
        if character == '!' && characters.get(index + 1) == Some(&'[') {
            if let Some((label, end)) = parse_inline_link(&characters, index + 1) {
                output.push_str(&strip_inline(&label));
                index = end;
                continue;
            }
            output.push('!');
            index += 1;
            continue;
        }
        if character == '[' {
            if let Some((label, end)) = parse_inline_link(&characters, index) {
                output.push_str(&strip_inline(&label));
                index = end;
                continue;
            }
            output.push('[');
            index += 1;
            continue;
        }
        if character == '*' || character == '_' {
            let run = run_length(&characters, index, character);
            let previous = index.checked_sub(1).map(|value| characters[value]);
            let next = characters.get(index + run).copied();
            let left_flanking = next.is_some_and(|value| {
                !value.is_whitespace()
                    && (!value.is_ascii_punctuation()
                        || previous
                            .is_none_or(|prev| prev.is_whitespace() || prev.is_ascii_punctuation()))
            });
            let right_flanking = previous.is_some_and(|value| {
                !value.is_whitespace()
                    && (!value.is_ascii_punctuation()
                        || next
                            .is_none_or(|next| next.is_whitespace() || next.is_ascii_punctuation()))
            });
            // `*` delimiters work intraword; `_` only acts as a delimiter when
            // it is not both left- and right-flanking, so `foo_bar` keeps its
            // underscore. Only a matched pair is emphasis: a lone or unmatched
            // run is literal text, so GitHub keeps its underscores (and
            // asterisks) in the slug instead of silently changing anchors.
            let can_open = if character == '*' {
                left_flanking
            } else {
                left_flanking && !right_flanking
            };
            let close = if can_open {
                find_emphasis_close(&characters, index + run, character, run)
            } else {
                None
            };
            match close {
                Some(close) => {
                    let inner: String = characters[index + run..close].iter().copied().collect();
                    output.push_str(&strip_inline(&inner));
                    index = close + run;
                }
                None => {
                    for _ in 0..run {
                        output.push(character);
                    }
                    index += run;
                }
            }
            continue;
        }
        output.push(character);
        index += 1;
    }
    output
}

fn flanking(characters: &[char], start: usize, run: usize) -> (bool, bool) {
    let previous = start.checked_sub(1).map(|value| characters[value]);
    let next = characters.get(start + run).copied();
    let left = next.is_some_and(|value| {
        !value.is_whitespace()
            && (!value.is_ascii_punctuation()
                || previous.is_none_or(|prev| prev.is_whitespace() || prev.is_ascii_punctuation()))
    });
    let right = previous.is_some_and(|value| {
        !value.is_whitespace()
            && (!value.is_ascii_punctuation()
                || next.is_none_or(|next| next.is_whitespace() || next.is_ascii_punctuation()))
    });
    (left, right)
}

fn find_emphasis_close(
    characters: &[char],
    from: usize,
    character: char,
    length: usize,
) -> Option<usize> {
    let mut index = from;
    while index < characters.len() {
        if characters[index] == character {
            let run = run_length(characters, index, character);
            let (left_flanking, right_flanking) = flanking(characters, index, run);
            let can_close = if character == '*' {
                right_flanking
            } else {
                right_flanking && !left_flanking
            };
            // CommonMark's rule of three: a pair whose lengths sum to a
            // multiple of three matches only when both lengths are multiples
            // of three.
            let rule_of_three_blocks = (length + run).is_multiple_of(3)
                && !(length.is_multiple_of(3) && run.is_multiple_of(3));
            if can_close && run >= length && !rule_of_three_blocks {
                // Consume the trailing `length` characters of the closing
                // run; any surplus stays for later text.
                return Some(index + run - length);
            }
            index += run;
            continue;
        }
        index += 1;
    }
    None
}

fn run_length(characters: &[char], start: usize, character: char) -> usize {
    characters[start..]
        .iter()
        .take_while(|value| **value == character)
        .count()
}

fn find_run(characters: &[char], from: usize, character: char, length: usize) -> Option<usize> {
    let mut index = from;
    while index < characters.len() {
        if characters[index] == character {
            let run = run_length(characters, index, character);
            if run == length {
                return Some(index);
            }
            index += run;
        } else {
            index += 1;
        }
    }
    None
}

fn parse_inline_link(characters: &[char], start: usize) -> Option<(String, usize)> {
    let mut depth = 0usize;
    let mut index = start;
    loop {
        let character = *characters.get(index)?;
        match character {
            '\\' => {
                index += 1;
                characters.get(index)?;
            }
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        index += 1;
    }
    let label: String = characters[start + 1..index].iter().copied().collect();
    if characters.get(index + 1) != Some(&'(') {
        return None;
    }
    let mut parens = 1usize;
    let mut end = index + 2;
    while let Some(&character) = characters.get(end) {
        match character {
            '\\' => {
                end += 1;
                characters.get(end)?;
            }
            '(' => parens += 1,
            ')' => {
                parens -= 1;
                if parens == 0 {
                    return Some((label, end + 1));
                }
            }
            _ => {}
        }
        end += 1;
    }
    None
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
            headings.push(heading_text(&text));
            paragraph.clear();
            continue;
        }
        if is_setext_underline(line) {
            if !paragraph.is_empty() {
                headings.push(heading_text(&paragraph.join(" ")));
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
