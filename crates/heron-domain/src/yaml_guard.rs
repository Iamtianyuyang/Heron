//! Refuse YAML anchors and aliases in YAML Heron reads from disk.
//!
//! `plugin.yaml`, `theory/links.yaml`, `project.yaml`, and
//! `experiments/experiment.yaml` are attacker-controlled project or plugin
//! content. `serde_norway` bounds nesting depth and the number of alias
//! *jumps*, but every jump materializes the anchored subtree again, so a few
//! hundred aliases of a few hundred anchored nodes expand quadratically from a
//! small file and can freeze or exhaust the process that parses it.
//!
//! Heron's writers never emit anchors or aliases, and the documented schemas do
//! not use them, so every untrusted document is scanned before deserialization
//! and rejected when `&name` or `*name` appears where YAML would read it as an
//! anchor or alias. The scan is lexical because `serde_norway` exposes no
//! parser option to disable aliases. It tracks the constructs that decide
//! whether those characters are indicators: quoted scalars, block scalars,
//! comments, flow collections, line indentation, sequence entries, mapping
//! values, explicit keys, tags, and multi-line plain scalars. A `&` or `*`
//! inside scalar content stays content, so URLs, glob arguments, quoted
//! strings, and values such as `a & b` still load.

/// Where an anchor or alias indicator was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AnchorOrAlias {
    pub marker: char,
    /// 1-based line number.
    pub line: usize,
    /// 1-based byte column.
    pub column: usize,
}

/// Reject a document that uses YAML anchors or aliases, naming the file.
pub(crate) fn reject_yaml_anchors(text: &str, file: &str) -> Result<(), String> {
    match find_anchor_or_alias(text) {
        None => Ok(()),
        Some(found) => Err(format!(
            "{file}: YAML anchors and aliases are not supported (found `{}` at line {}, column {})",
            found.marker, found.line, found.column
        )),
    }
}

/// Find the first `&` or `*` the YAML parser would read as an anchor or alias.
pub(crate) fn find_anchor_or_alias(text: &str) -> Option<AnchorOrAlias> {
    Scanner::default().scan(text)
}

#[derive(Default)]
struct Scanner {
    /// Quote character of a quoted scalar that continues on the next line.
    quote: Option<u8>,
    /// Block scalar whose indented content lines are literal text.
    block_scalar: Option<BlockScalar>,
    /// Plain scalar that may continue on the next line.
    plain: Option<PlainScalar>,
    /// Unclosed `[` and `{` count.
    flow_depth: usize,
    /// Block indent that a plain scalar on the next line would continue at.
    carry_block_indent: usize,
}

#[derive(Clone, Copy)]
struct BlockScalar {
    /// Content lines must be indented more than this block collection.
    parent_indent: usize,
}

#[derive(Clone, Copy)]
struct PlainScalar {
    /// Continuation lines must be indented more than this block collection.
    block_indent: usize,
}

impl Scanner {
    fn scan(mut self, text: &str) -> Option<AnchorOrAlias> {
        for (index, raw_line) in text.split('\n').enumerate() {
            let line_number = index + 1;
            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            let bytes = line.as_bytes();
            let indent = leading_spaces(bytes);
            let blank = bytes[indent..]
                .iter()
                .all(|byte| matches!(byte, b' ' | b'\t'));

            if let Some(quote) = self.quote {
                // A quoted scalar that started on an earlier line continues.
                if let Some(end) = quoted_end(bytes, 0, quote) {
                    self.quote = None;
                    let block_indent = self.carry_block_indent;
                    if let Some(found) =
                        self.scan_line(bytes, end, line_number, false, false, block_indent)
                    {
                        return Some(found);
                    }
                }
                continue;
            }
            if let Some(block) = self.block_scalar {
                if blank || indent > block.parent_indent {
                    continue;
                }
                self.block_scalar = None;
            }
            if let Some(plain) = self.plain {
                if blank {
                    // A blank line is folded into the plain scalar; it ends
                    // only at a following line that is not indented enough.
                    continue;
                }
                let marker = indent == 0 && is_document_marker(bytes);
                if !marker && indent > plain.block_indent {
                    if let Some(found) =
                        self.scan_line(bytes, indent, line_number, false, true, plain.block_indent)
                    {
                        return Some(found);
                    }
                    continue;
                }
                self.plain = None;
            }

            let mut start = 0;
            let mut block_indent = self.carry_block_indent;
            if indent == 0 && is_document_marker(bytes) {
                self.flow_depth = 0;
                if bytes.starts_with(b"...") {
                    self.carry_block_indent = 0;
                    continue;
                }
                // `---` starts a new document; a node may follow it.
                start = 3;
                block_indent = 0;
            }

            if let Some(found) =
                self.scan_line(bytes, start, line_number, true, false, block_indent)
            {
                return Some(found);
            }
        }
        None
    }

    /// Scan one line from `start`.
    ///
    /// `in_plain` means the line continues a plain scalar that started on an
    /// earlier line; `node_start` means a node may begin at `start`.
    fn scan_line(
        &mut self,
        bytes: &[u8],
        start: usize,
        line_number: usize,
        mut node_start: bool,
        mut in_plain: bool,
        mut block_indent: usize,
    ) -> Option<AnchorOrAlias> {
        let mut position = start;
        let mut token_column = start;
        let mut token_on_this_line = false;
        let mut sequence_indicator_allowed = !in_plain;
        if in_plain {
            self.plain = None;
        }

        while position < bytes.len() {
            let byte = bytes[position];
            if matches!(byte, b' ' | b'\t') {
                position += 1;
                continue;
            }
            if byte == b'#' && (position == 0 || matches!(bytes[position - 1], b' ' | b'\t')) {
                // A comment ends any plain scalar; it is not scalar content.
                self.plain = None;
                self.carry_block_indent = block_indent;
                return None;
            }

            if in_plain {
                match plain_terminator(bytes, position, self.flow_depth) {
                    None => {
                        position += 1;
                        continue;
                    }
                    Some(PlainEnd::Comment) => {
                        self.plain = None;
                        self.carry_block_indent = block_indent;
                        return None;
                    }
                    Some(PlainEnd::Value) => {
                        in_plain = false;
                        if self.flow_depth == 0 && token_on_this_line {
                            block_indent = token_column;
                        }
                        node_start = true;
                        sequence_indicator_allowed = false;
                        position += 1;
                        continue;
                    }
                    Some(PlainEnd::Flow(marker)) => {
                        in_plain = false;
                        self.flow_marker(marker);
                        node_start = plain_starts_node(marker);
                        sequence_indicator_allowed = false;
                        position += 1;
                        continue;
                    }
                }
            }

            if self.flow_depth > 0 {
                match byte {
                    b',' => {
                        node_start = true;
                        sequence_indicator_allowed = false;
                        position += 1;
                        continue;
                    }
                    b']' | b'}' => {
                        self.flow_depth -= 1;
                        node_start = false;
                        sequence_indicator_allowed = false;
                        position += 1;
                        continue;
                    }
                    _ => {}
                }
            }

            if byte == b':' && boundary(bytes, position + 1) {
                // A mapping value indicator. The value node starts after it.
                if self.flow_depth == 0 && token_on_this_line {
                    block_indent = token_column;
                }
                node_start = true;
                sequence_indicator_allowed = false;
                position += 1;
                continue;
            }

            if node_start {
                match byte {
                    b'&' | b'*' => {
                        return Some(AnchorOrAlias {
                            marker: byte as char,
                            line: line_number,
                            column: position + 1,
                        });
                    }
                    b'!' => {
                        // A tag may be followed by an anchor for the same node,
                        // so the node still starts after the tag token.
                        token_column = position;
                        token_on_this_line = true;
                        position += 1;
                        while position < bytes.len()
                            && !matches!(bytes[position], b' ' | b'\t')
                            && !is_flow_indicator(bytes[position])
                        {
                            position += 1;
                        }
                        continue;
                    }
                    b'|' | b'>' if self.flow_depth == 0 => {
                        if block_scalar_header_end(bytes, position).is_some() {
                            self.block_scalar = Some(BlockScalar {
                                parent_indent: block_indent,
                            });
                            break;
                        }
                    }
                    b'?' if boundary(bytes, position + 1) => {
                        block_indent = position;
                        token_column = position;
                        token_on_this_line = true;
                        sequence_indicator_allowed = true;
                        node_start = true;
                        position += 1;
                        continue;
                    }
                    b'-' if sequence_indicator_allowed && boundary(bytes, position + 1) => {
                        block_indent = position;
                        token_column = position;
                        token_on_this_line = true;
                        node_start = true;
                        position += 1;
                        continue;
                    }
                    b'[' | b'{' => {
                        self.flow_depth += 1;
                        token_column = position;
                        token_on_this_line = true;
                        node_start = true;
                        sequence_indicator_allowed = false;
                        position += 1;
                        continue;
                    }
                    b'\'' | b'"' => {
                        token_column = position;
                        token_on_this_line = true;
                        match quoted_end(bytes, position + 1, byte) {
                            Some(end) => {
                                node_start = false;
                                sequence_indicator_allowed = false;
                                position = end;
                                continue;
                            }
                            None => {
                                self.quote = Some(byte);
                                break;
                            }
                        }
                    }
                    _ => {
                        // A plain scalar starts here. It consumes the rest of
                        // the token, including `&` and `*` inside the value.
                        token_column = position;
                        token_on_this_line = true;
                        node_start = false;
                        sequence_indicator_allowed = false;
                        in_plain = true;
                        position += 1;
                        continue;
                    }
                }
            }

            // A complete node (quoted scalar or flow collection) is followed
            // by a character that cannot start a node; adjacent scalars are
            // invalid YAML, so skip it.
            position += 1;
        }

        if in_plain {
            self.plain = Some(PlainScalar { block_indent });
        } else {
            self.plain = None;
        }
        self.carry_block_indent = block_indent;
        None
    }

    fn flow_marker(&mut self, marker: u8) {
        match marker {
            b'[' | b'{' => self.flow_depth += 1,
            b']' | b'}' => self.flow_depth = self.flow_depth.saturating_sub(1),
            _ => {}
        }
    }
}

enum PlainEnd {
    Comment,
    Value,
    Flow(u8),
}

fn plain_terminator(bytes: &[u8], position: usize, flow_depth: usize) -> Option<PlainEnd> {
    let byte = bytes[position];
    if byte == b'#' && position > 0 && matches!(bytes[position - 1], b' ' | b'\t') {
        return Some(PlainEnd::Comment);
    }
    if byte == b':' && boundary(bytes, position + 1) {
        return Some(PlainEnd::Value);
    }
    if flow_depth > 0 && matches!(byte, b',' | b'[' | b']' | b'{' | b'}' | b'?') {
        return Some(PlainEnd::Flow(byte));
    }
    None
}

fn plain_starts_node(marker: u8) -> bool {
    matches!(marker, b',' | b'[' | b'{')
}

/// Whether the byte after `position` ends the token: end of line or whitespace.
fn boundary(bytes: &[u8], position: usize) -> bool {
    bytes
        .get(position)
        .is_none_or(|byte| matches!(byte, b' ' | b'\t'))
}

fn is_flow_indicator(byte: u8) -> bool {
    matches!(byte, b',' | b'[' | b']' | b'{' | b'}')
}

fn leading_spaces(bytes: &[u8]) -> usize {
    bytes.iter().take_while(|byte| **byte == b' ').count()
}

fn is_document_marker(bytes: &[u8]) -> bool {
    (bytes.starts_with(b"---") || bytes.starts_with(b"..."))
        && bytes.get(3).is_none_or(|byte| matches!(byte, b' ' | b'\t'))
}

/// End of a block scalar header (`|`, `>`, optional chomping and indentation
/// indicators) when it is followed by whitespace or the end of the line.
fn block_scalar_header_end(bytes: &[u8], position: usize) -> Option<usize> {
    let mut end = position + 1;
    let mut chomping = false;
    let mut indentation = false;
    while end < bytes.len() {
        match bytes[end] {
            b'+' | b'-' if !chomping => chomping = true,
            b'1'..=b'9' if !indentation => indentation = true,
            _ => break,
        }
        end += 1;
    }
    boundary(bytes, end).then_some(end)
}

/// Index one past the closing quote, or `None` when the scalar continues on the
/// next line.
fn quoted_end(bytes: &[u8], mut position: usize, quote: u8) -> Option<usize> {
    while position < bytes.len() {
        let byte = bytes[position];
        if quote == b'"' && byte == b'\\' {
            position += 2;
            continue;
        }
        if byte == quote {
            if quote == b'\'' && bytes.get(position + 1) == Some(&b'\'') {
                // `''` is an escaped quote inside a single-quoted scalar.
                position += 2;
                continue;
            }
            return Some(position + 1);
        }
        position += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn accepts(text: &str) {
        assert_eq!(
            find_anchor_or_alias(text),
            None,
            "false positive on {text:?}"
        );
        // The probe cases are ordinary YAML; prove the parser agrees.
        serde_norway::from_str::<serde_norway::Value>(text).unwrap_or_else(|error| {
            panic!("fixture is not valid YAML: {text:?}: {error}");
        });
    }

    fn rejects(text: &str, marker: char, line: usize) {
        let found = find_anchor_or_alias(text).unwrap_or_else(|| {
            panic!("missing anchor/alias in {text:?}");
        });
        assert_eq!(found.marker, marker, "{text:?}");
        assert_eq!(found.line, line, "{text:?}");
    }

    #[test]
    fn rejects_anchors_and_aliases_in_node_position() {
        rejects("a: &x 1\nb: *x\n", '&', 1);
        rejects("a: 1\nb: *x\n", '*', 2);
        rejects("&x key: 1\n", '&', 1);
        rejects("x: a\n*a : 2\n", '*', 2);
        rejects("? *missing\n: 1\n", '*', 1);
        rejects("key:\n  *missing\n", '*', 2);
        rejects("- &x 1\n- *x\n", '&', 1);
        rejects("- a\n- *x\n", '*', 2);
        rejects("a: {k: *x}\n", '*', 1);
        rejects("a: [p, *x]\n", '*', 1);
        rejects("- - a\n  - *missing\n", '*', 2);
        rejects("key: !!str &x hi\n", '&', 1);
        rejects("x: a\na: {*a : 1}\n", '*', 2);
        rejects("- key: a\n  *b: 1\n", '*', 2);
        rejects("\"k\":\n  *missing\n", '*', 2);
        rejects("key: [p,\n  *b]\n", '*', 2);
    }

    #[test]
    fn accepts_scalar_content_that_looks_like_an_alias() {
        accepts("key: http://x?a=1&b=2\n");
        accepts("key: http://x/a*b\n");
        accepts("key: 1 * 2\n");
        accepts("key: a & b\n");
        accepts("key: a - *b\n");
        accepts("key: a:b*c\n");
        accepts("key: a # *b\n");
        accepts("key: \"a *b &c\"\n");
        accepts("key: 'a '' *b'\n");
        accepts("key: |\n  &x *y\n");
        accepts("key: >-\n  &x *y\nnext: 1\n");
        accepts("key: |2\n    &x *y\n");
        accepts("args: ['*.py']\n");
        accepts("args: [\"*.py\", '&x']\n");
        accepts("key: a\n  * b\n");
        accepts("key: a\n  & b\n");
        accepts("key: a\n  *b\n");
        accepts("- a\n  *b\n");
        accepts("- key: a\n   *b\n");
        accepts("- - a\n   *b\n");
        accepts("a: [p\n  *b]\n");
        accepts("key: a\n  - b\n");
        accepts("key: \"a\n  *b\"\n");
        accepts("---\nkey: a\n");
        accepts("%YAML 1.2\n---\nkey: a\n");
        accepts("key: a\r\n  *b\r\n");
    }

    #[test]
    fn named_error_reports_file_and_position() {
        let error = reject_yaml_anchors("a: &bomb [1]\n", "theory/links.yaml").unwrap_err();
        assert!(error.starts_with("theory/links.yaml"), "{error}");
        assert!(error.contains("anchors and aliases"), "{error}");
        assert!(error.contains("line 1"), "{error}");
        assert!(reject_yaml_anchors("a: plain\n", "plugin.yaml").is_ok());
    }

    #[test]
    fn accepts_every_registry_file_in_the_repository() {
        // Walk the checked-out repository so a new plugin or example that uses
        // anchors is caught. A packaged crate has no repository to walk.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        if !root.join("Cargo.toml").is_file() {
            return;
        }
        let mut found = 0;
        let mut pending = vec![root.clone()];
        while let Some(directory) = pending.pop() {
            let entries = match std::fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if path.is_dir() {
                    if !matches!(
                        name.as_ref(),
                        "target" | "node_modules" | ".git" | "dist" | "build"
                    ) {
                        pending.push(path);
                    }
                    continue;
                }
                if !matches!(
                    name.as_ref(),
                    "plugin.yaml" | "project.yaml" | "experiment.yaml" | "links.yaml"
                ) {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                assert_eq!(
                    find_anchor_or_alias(&text),
                    None,
                    "{} uses a YAML anchor or alias",
                    path.display()
                );
                found += 1;
            }
        }
        assert!(found > 0, "no registry YAML found under {}", root.display());
    }
}
