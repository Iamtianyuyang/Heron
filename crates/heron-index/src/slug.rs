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

pub fn heading_slugs(markdown: &str) -> std::collections::HashSet<String> {
    markdown
        .lines()
        .filter_map(|line| {
            let heading = line.trim_start();
            let hashes = heading
                .chars()
                .take_while(|character| *character == '#')
                .count();
            (hashes > 0 && heading.chars().nth(hashes) == Some(' '))
                .then(|| slugify(&heading[hashes..]))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn slug_matches_github_style() {
        assert_eq!(
            super::slugify("Spatial Discretization"),
            "spatial-discretization"
        );
        assert_eq!(super::slugify("Time Stepping"), "time-stepping");
        assert_eq!(super::slugify("A, B & C"), "a-b--c");
    }

    #[test]
    fn collects_heading_slugs() {
        let slugs = super::heading_slugs("# Title\n\n## Spatial Discretization\n");
        assert!(slugs.contains("title"));
        assert!(slugs.contains("spatial-discretization"));
    }
}
