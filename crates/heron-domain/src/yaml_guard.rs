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
//! not use them, so every untrusted document is rejected when its parser event
//! stream contains an anchor or an alias. The check walks the events of
//! `unsafe-libyaml-norway`, the parser behind `serde_norway`, over the exact
//! bytes that are then handed to `serde_norway`. A textual scan cannot model
//! every spelling the parser accepts: line breaks (`\r`, NEL U+0085, LS
//! U+2028, PS U+2029), a column-0 byte-order mark, and a `:` followed directly
//! by `&` or `*` inside a flow collection all change where the parser sees a
//! node begin. Rejecting at the event level covers those forms, and any future
//! spelling, without maintaining a second tokenizer.
//!
//! If the parser cannot read the document, the scan returns `Ok`: the same
//! parser behind `serde_norway` fails at the same point, so no alias can be
//! expanded after the error.

use std::mem::MaybeUninit;

use unsafe_libyaml_norway as unsafe_libyaml;

/// Reject a document that uses YAML anchors or aliases, naming the file.
pub fn reject_yaml_anchors(text: &str, file: &str) -> Result<(), String> {
    match scan_for_anchor_or_alias(text.as_bytes()) {
        Scan::Found {
            marker,
            line,
            column,
        } => Err(format!(
            "无法打开项目：项目文件 {file} 使用了不支持的 YAML 锚点/别名（{marker}），位置为第 {line} 行第 {column} 列。请展开锚点/别名，改用普通 YAML 后重试。"
        )),
        Scan::None | Scan::Unreadable => Ok(()),
    }
}

enum Scan {
    /// The document parsed and contains no anchor or alias.
    None,
    /// The document does not parse, so `serde_norway` rejects it too.
    Unreadable,
    /// The first anchor or alias the parser reads.
    Found {
        marker: char,
        /// 1-based line number.
        line: usize,
        /// 1-based character column.
        column: usize,
    },
}

fn scan_for_anchor_or_alias(input: &[u8]) -> Scan {
    let Some(mut parser) = Parser::new(input) else {
        return Scan::Unreadable;
    };
    loop {
        let mut event = MaybeUninit::<unsafe_libyaml::yaml_event_t>::uninit();
        // SAFETY: `parser` was initialized by `Parser::new`, and `event` is a
        // properly aligned, writable slot for one event.
        if unsafe {
            unsafe_libyaml::yaml_parser_parse(parser.as_mut_ptr(), event.as_mut_ptr()).fail
        } {
            return Scan::Unreadable;
        }
        // SAFETY: a successful `yaml_parser_parse` initialized the event.
        let mut event = unsafe { event.assume_init() };
        let event_type = event.type_;
        let found = anchor_or_alias(&event);
        // SAFETY: the event was initialized above and is deleted exactly once.
        unsafe { unsafe_libyaml::yaml_event_delete(&mut event) };
        if let Some(found) = found {
            return found;
        }
        if event_type == unsafe_libyaml::YAML_STREAM_END_EVENT {
            return Scan::None;
        }
    }
}

/// The anchor or alias carried by a node-start or alias event.
fn anchor_or_alias(event: &unsafe_libyaml::yaml_event_t) -> Option<Scan> {
    // SAFETY: `event` is an initialized event; reading the union member that
    // matches its type is the parser's documented layout.
    let marker = unsafe {
        match event.type_ {
            unsafe_libyaml::YAML_ALIAS_EVENT => Some('*'),
            unsafe_libyaml::YAML_SCALAR_EVENT => {
                (!event.data.scalar.anchor.is_null()).then_some('&')
            }
            unsafe_libyaml::YAML_SEQUENCE_START_EVENT => {
                (!event.data.sequence_start.anchor.is_null()).then_some('&')
            }
            unsafe_libyaml::YAML_MAPPING_START_EVENT => {
                (!event.data.mapping_start.anchor.is_null()).then_some('&')
            }
            _ => None,
        }
    }?;
    Some(Scan::Found {
        marker,
        line: event.start_mark.line as usize + 1,
        column: event.start_mark.column as usize + 1,
    })
}

struct Parser {
    inner: Box<MaybeUninit<unsafe_libyaml::yaml_parser_t>>,
}

impl Parser {
    fn new(input: &[u8]) -> Option<Self> {
        let mut inner = Box::new(MaybeUninit::<unsafe_libyaml::yaml_parser_t>::uninit());
        // SAFETY: `inner` is a writable, properly aligned allocation. On
        // success the parser owns heap buffers that `Drop` releases exactly
        // once; a failed initialization leaves nothing to release.
        unsafe {
            let parser = inner.as_mut_ptr();
            if unsafe_libyaml::yaml_parser_initialize(parser).fail {
                return None;
            }
            unsafe_libyaml::yaml_parser_set_encoding(parser, unsafe_libyaml::YAML_UTF8_ENCODING);
            unsafe_libyaml::yaml_parser_set_input_string(
                parser,
                input.as_ptr(),
                input.len() as u64,
            );
        }
        Some(Self { inner })
    }

    fn as_mut_ptr(&mut self) -> *mut unsafe_libyaml::yaml_parser_t {
        self.inner.as_mut_ptr()
    }
}

impl Drop for Parser {
    fn drop(&mut self) {
        // SAFETY: `new` initialized the parser and `drop` runs once.
        unsafe { unsafe_libyaml::yaml_parser_delete(self.inner.as_mut_ptr()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rejects(text: &str, marker: char, line: usize) {
        let error = match reject_yaml_anchors(text, "plugin.yaml") {
            Ok(()) => panic!("guard accepted a document with an anchor or alias: {text:?}"),
            Err(error) => error,
        };
        let expected = format!("（{marker}），位置为第 {line} 行");
        assert!(error.contains(&expected), "{text:?}: {error}");
    }

    fn accepts(text: &str) {
        assert!(
            reject_yaml_anchors(text, "plugin.yaml").is_ok(),
            "false positive on {text:?}"
        );
        // The probe cases are ordinary YAML; prove the parser agrees.
        serde_norway::from_str::<serde_norway::Value>(text).unwrap_or_else(|error| {
            panic!("fixture is not valid YAML: {text:?}: {error}");
        });
    }

    #[test]
    fn anchor_error_is_chinese_and_actionable() {
        let error = reject_yaml_anchors("schema_version: &v \"0.1\"\n", "project.yaml")
            .expect_err("guard accepted an anchored project manifest");
        assert!(error.contains("无法打开项目"), "{error}");
        assert!(error.contains("project.yaml"), "{error}");
        assert!(error.contains("锚点"), "{error}");
        assert!(error.contains("第 1 行"), "{error}");
        assert!(error.contains("请展开"), "{error}");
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
        assert!(error.contains("theory/links.yaml"), "{error}");
        assert!(error.contains("锚点/别名"), "{error}");
        assert!(error.contains("第 1 行"), "{error}");
        assert!(reject_yaml_anchors("a: plain\n", "plugin.yaml").is_ok());
    }

    /// A manifest-shaped document whose lines are joined by a libyaml line
    /// break instead of `\n`. A scanner that only splits on `\n` reads the
    /// whole document as one line and accepts it; the parser still sees the
    /// anchor on the eighth line and the aliases after it.
    fn break_separated_plugin_bomb(separator: &str) -> String {
        let mut lines = vec![
            "schema_version: \"0.1\"".to_string(),
            "id: test.bomb".to_string(),
            "name: Bomb".to_string(),
            "version: \"0.0.1\"".to_string(),
            "science:".to_string(),
            "  theory: theory.md".to_string(),
            "  assumptions:".to_string(),
            format!("    - &a \"{}\"", "A".repeat(64)),
        ];
        lines.extend((0..200).map(|_| "    - *a".to_string()));
        lines.push("runner:".to_string());
        lines.push("  kind: python".to_string());
        lines.push("  entry: runner.py".to_string());
        let mut text = lines.join(separator);
        text.push_str(separator);
        text
    }

    #[test]
    fn rejects_anchors_and_aliases_across_every_libyaml_line_break() {
        for (name, separator) in [
            ("CR", "\r"),
            ("NEL", "\u{85}"),
            ("LS", "\u{2028}"),
            ("PS", "\u{2029}"),
        ] {
            let text = break_separated_plugin_bomb(separator);
            // Premise: the parser behind serde_norway reads this document, so
            // only the guard stands between it and the alias expansion.
            serde_norway::from_str::<serde_norway::Value>(&text)
                .unwrap_or_else(|error| panic!("{name} fixture must parse: {error}"));
            let error = reject_yaml_anchors(&text, "plugin.yaml")
                .expect_err("guard accepted a break-separated anchor bomb");
            assert!(error.contains("（&），位置为第 8 行"), "{name}: {error}");
        }
    }

    #[test]
    fn rejects_an_anchored_flow_root_after_a_byte_order_mark() {
        let text = "\u{feff}&a {k: v, j: w}";
        serde_norway::from_str::<serde_norway::Value>(text)
            .expect("fixture must parse for the guard to matter");
        let error = reject_yaml_anchors(text, "plugin.yaml")
            .expect_err("guard accepted an anchored root hidden behind a BOM");
        assert!(error.contains("（&），位置为第 1 行"), "{error}");
    }

    #[test]
    fn rejects_an_anchor_adjacent_to_a_flow_value_indicator() {
        let text = "{\"a\":&x 1,\"b\":*x}";
        serde_norway::from_str::<serde_norway::Value>(text)
            .expect("fixture must parse for the guard to matter");
        let error = reject_yaml_anchors(text, "plugin.yaml")
            .expect_err("guard accepted a flow-context anchor after `:`");
        assert!(error.contains("（&），位置为第 1 行"), "{error}");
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
                        "target" | "node_modules" | ".git" | "dist" | "build" | "tmp"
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
                reject_yaml_anchors(&text, &path.to_string_lossy())
                    .unwrap_or_else(|error| panic!("{}", error));
                found += 1;
            }
        }
        assert!(found > 0, "no registry YAML found under {}", root.display());
    }
}
