use super::{MathDiagnosticKind, MathNode, MathParser};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Numbers {
    pub count: usize,
    pub labels: HashMap<String, String>,
    pub known: Option<HashMap<String, String>>,
    pub added: Vec<String>,
    pub has_refs: bool,
}

impl Numbers {
    pub fn rollback(&mut self, count: usize) {
        self.count = count;
        for label in self.added.drain(..) {
            self.labels.remove(&label);
        }
    }
}

#[derive(Default)]
pub(super) struct RowNumber {
    label: Option<(usize, String)>,
    tag: Option<(String, bool)>,
    suppress: bool,
}

impl MathParser<'_> {
    pub(super) fn number_command(&mut self, name: &str, start: usize) -> MathNode {
        let empty = MathNode::Row(vec![]);
        if matches!(name, "notag" | "nonumber") {
            self.row.suppress = true;
            return empty;
        }
        let raw = name == "tag" && self.take("*");
        self.skip_whitespace();
        if self.characters.get(self.index) != Some(&'{') {
            self.diagnostic_at(
                start,
                MathDiagnosticKind::MissingArgument,
                format!(r"\{name} 缺少花括号参数"),
                None,
            );
            return empty;
        }
        let text = self.parse_raw_text_argument().trim().to_owned();
        if text.is_empty() || text.chars().count() > 128 {
            self.diagnostic_at(
                start,
                MathDiagnosticKind::InvalidNumber,
                "公式编号或标签须为 1 到 128 个字符",
                None,
            );
            return empty;
        }
        match name {
            "label" => {
                if self.row.label.replace((start, text)).is_some() {
                    self.diagnostic_at(
                        start,
                        MathDiagnosticKind::InvalidNumber,
                        "同一行只能有一个公式标签",
                        None,
                    );
                }
            }
            "tag" => {
                if self.row.tag.replace((text, raw)).is_some() {
                    self.diagnostic_at(
                        start,
                        MathDiagnosticKind::InvalidNumber,
                        "同一行只能有一个公式编号",
                        None,
                    );
                }
            }
            _ => {
                self.numbers.has_refs = true;
                if let Some(known) = &self.numbers.known {
                    if let Some(value) = known.get(&text) {
                        return MathNode::Text(if name == "eqref" {
                            format!("({value})")
                        } else {
                            value.clone()
                        });
                    }
                    self.diagnostic_at(
                        start,
                        MathDiagnosticKind::UnresolvedReference,
                        format!("找不到公式标签 {text}"),
                        None,
                    );
                }
                return MathNode::Text("??".into());
            }
        }
        empty
    }

    pub(super) fn finish_number(&mut self, auto: bool) -> Option<String> {
        let row = std::mem::take(&mut self.row);
        let (value, raw) = if let Some(tag) = row.tag {
            tag
        } else if auto && !row.suppress {
            self.numbers.count += 1;
            (self.numbers.count.to_string(), false)
        } else {
            return None;
        };
        if let Some((start, label)) = row.label {
            if self.numbers.labels.contains_key(&label) {
                self.diagnostic_at(
                    start,
                    MathDiagnosticKind::InvalidNumber,
                    format!("重复的公式标签 {label}"),
                    None,
                );
            } else {
                self.numbers.added.push(label.clone());
                self.numbers.labels.insert(label, value.clone());
            }
        }
        Some(if raw { value } else { format!("({value})") })
    }
}
