use heron_domain::paths::is_safe_relative;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    External(String),
    Project(String),
    Anchor(String),
    Invalid(String),
}

impl LinkTarget {
    pub fn parse(destination: &str) -> Self {
        let trimmed = destination.trim();
        if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.chars().any(char::is_control) {
            return Self::Invalid(destination.to_string());
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("mailto:")
            || lower.starts_with("//")
        {
            return Self::External(trimmed.to_string());
        }
        if has_unsupported_scheme(trimmed) {
            return Self::Invalid(destination.to_string());
        }
        if trimmed.starts_with('#') && trimmed.len() > 1 {
            return Self::Anchor(trimmed.to_string());
        }
        let (path, fragment) = trimmed
            .split_once('#')
            .map(|(path, fragment)| (path, Some(fragment)))
            .unwrap_or((trimmed, None));
        if is_safe_relative(path)
            && fragment.is_none_or(|fragment| {
                !fragment.is_empty()
                    && fragment.len() <= 512
                    && !fragment.chars().any(char::is_control)
            })
        {
            return Self::Project(trimmed.to_string());
        }
        Self::Invalid(destination.to_string())
    }

    pub fn resolve_for_document(destination: &str, document_path: &str) -> Self {
        let trimmed = destination.trim();
        if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.chars().any(char::is_control) {
            return Self::Invalid(destination.to_string());
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("mailto:")
            || lower.starts_with("//")
        {
            return Self::External(trimmed.to_string());
        }
        if has_unsupported_scheme(trimmed) {
            return Self::Invalid(destination.to_string());
        }
        let (raw_path, raw_fragment) = trimmed
            .split_once('#')
            .map(|(path, fragment)| (path, Some(fragment)))
            .unwrap_or((trimmed, None));
        let fragment = match raw_fragment {
            Some(fragment) => match validate_fragment(fragment) {
                Some(fragment) => Some(fragment),
                None => return Self::Invalid(destination.to_string()),
            },
            None => None,
        };
        if raw_path.is_empty() {
            return fragment
                .map(|fragment| Self::Anchor(format!("#{fragment}")))
                .unwrap_or_else(|| Self::Invalid(destination.to_string()));
        }
        if raw_path.contains('\\') || raw_path.starts_with('/') {
            return Self::Invalid(destination.to_string());
        }
        let decoded_path = match percent_decode(raw_path) {
            Some(path) if !path.contains('\\') && !path.starts_with('/') => path,
            _ => return Self::Invalid(destination.to_string()),
        };
        if decoded_path.chars().any(char::is_control) {
            return Self::Invalid(destination.to_string());
        }
        let mut components = match document_base_components(document_path) {
            Some(components) => components,
            None => return Self::Invalid(destination.to_string()),
        };
        for part in decoded_path.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    if components.pop().is_none() {
                        return Self::Invalid(destination.to_string());
                    }
                }
                value => components.push(value.to_string()),
            }
        }
        if components.is_empty() {
            return Self::Invalid(destination.to_string());
        }
        let mut resolved = components.join("/");
        if let Some(fragment) = fragment {
            resolved.push('#');
            resolved.push_str(&fragment);
        }
        Self::Project(resolved)
    }

    pub fn raw(&self) -> &str {
        match self {
            Self::External(value)
            | Self::Project(value)
            | Self::Anchor(value)
            | Self::Invalid(value) => value,
        }
    }

    pub fn external_href(&self) -> Option<String> {
        match self {
            Self::External(value) if value.starts_with("//") => Some(format!("https:{value}")),
            Self::External(value) => Some(value.clone()),
            _ => None,
        }
    }

    pub fn is_openable(&self) -> bool {
        !matches!(self, Self::Invalid(_))
    }
}

fn has_unsupported_scheme(destination: &str) -> bool {
    let Some((scheme, _)) = destination.split_once(':') else {
        return false;
    };
    let mut characters = scheme.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && characters.all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
        })
}

fn validate_fragment(fragment: &str) -> Option<String> {
    let decoded = percent_decode(fragment)?;
    (!decoded.is_empty() && decoded.len() <= 512 && !decoded.chars().any(char::is_control))
        .then_some(decoded)
}

fn document_base_components(document_path: &str) -> Option<Vec<String>> {
    if document_path.is_empty() {
        return Some(Vec::new());
    }
    let normalized = document_path.replace('\\', "/");
    if normalized.starts_with('/') || normalized.chars().any(char::is_control) {
        return None;
    }
    let mut components = Vec::new();
    for part in normalized.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            value => components.push(value.to_string()),
        }
    }
    components.pop();
    Some(components)
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return None;
            }
            let high = hex_digit(bytes[index + 1])?;
            let low = hex_digit(bytes[index + 2])?;
            decoded.push((high << 4) | low);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
