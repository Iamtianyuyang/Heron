use super::{
    MathAlignment::{Center, Left, Right},
    MathDiagnosticKind, MathNode, MathParser, StopMode,
};

impl MathParser<'_> {
    pub(super) fn environment(&mut self, start: usize) -> MathNode {
        let name = self.parse_raw_text_argument();
        let mut columns = Vec::new();
        let (left, right) = match name.as_str() {
            "matrix" | "aligned" | "align" | "align*" | "split" | "equation" | "equation*"
            | "gather" | "gather*" | "gathered" => (' ', ' '),
            "cases" => ('{', ' '),
            "array" => {
                let spec = self.parse_raw_text_argument();
                for ch in spec.chars().filter(|ch| !ch.is_whitespace()) {
                    match ch {
                        'l' => columns.push(Left),
                        'r' => columns.push(Right),
                        'c' => columns.push(Center),
                        _ => {
                            columns.clear();
                            break;
                        }
                    }
                }
                if columns.is_empty() || columns.len() > 128 {
                    self.diagnostic_at(
                        start,
                        MathDiagnosticKind::UnsupportedEnvironment,
                        "array 需要 1 到 128 个 l、c 或 r 列定义",
                        None,
                    );
                    columns.clear();
                }
                (' ', ' ')
            }
            "pmatrix" => ('(', ')'),
            "bmatrix" => ('[', ']'),
            "Bmatrix" => ('{', '}'),
            "vmatrix" => ('|', '|'),
            "Vmatrix" => ('‖', '‖'),
            _ => {
                let message = format!("原生公式暂不支持环境 {name}");
                self.diagnostic_at(
                    start,
                    MathDiagnosticKind::UnsupportedEnvironment,
                    &message,
                    Some("begin".into()),
                );
                return MathNode::Error {
                    source: format!(r"\begin{{{name}}}"),
                    message,
                };
            }
        };
        // An inner aligned, split or cases shares the surrounding equation's label.
        let numbered = matches!(
            name.as_str(),
            "equation" | "equation*" | "align" | "align*" | "gather" | "gather*"
        );
        let outer = numbered.then(|| std::mem::take(&mut self.row));
        let mut numbers = vec![];
        let rows = self.nested(|parser| parser.parse_grid(&name, numbered, &mut numbers));
        if let Some(row) = outer {
            self.row = row;
        }
        if numbers.iter().all(Option::is_none) {
            numbers.clear();
        }
        let count = rows.first().map_or(0, Vec::len);
        let max_cols = match name.as_str() {
            "cases" | "split" => 2,
            "gather" | "gather*" | "gathered" | "equation" | "equation*" => 1,
            "array" => columns.len(),
            _ => 128,
        };
        if count > max_cols {
            self.diagnostic_at(
                start,
                MathDiagnosticKind::UnbalancedGroup,
                format!("{name} 的 & 数量超过列数限制"),
                None,
            );
        }
        columns.truncate(count);
        for i in columns.len()..count {
            columns.push(match name.as_str() {
                "cases" => Left,
                "aligned" | "align" | "align*" | "split" => {
                    if i % 2 == 0 {
                        Right
                    } else {
                        Left
                    }
                }
                _ => Center,
            });
        }
        MathNode::Matrix {
            numbers,
            columns,
            left,
            right,
            rows,
        }
    }

    // Reuse this parser so nested groups and matrices own their separators
    // and the document-wide depth and token limits still apply.
    fn parse_grid(
        &mut self,
        name: &str,
        numbered: bool,
        numbers: &mut Vec<Option<String>>,
    ) -> Vec<Vec<MathNode>> {
        let mut rows = Vec::new();
        let mut row = Vec::new();
        let mut cols = 0;
        loop {
            let nodes = self.parse_sequence(StopMode::Cell).nodes;
            if self.stopped_for_complexity {
                return rows;
            }
            let end = self.peek_command() == Some("end");
            if !end || !nodes.is_empty() || !row.is_empty() {
                row.push(self.row_node(nodes));
                cols = cols.max(row.len());
                if cols > 128 || cols * (rows.len() + 1) > 4096 {
                    self.diagnostic(MathDiagnosticKind::TooComplex, "公式超出单元格上限", None);
                    self.stopped_for_complexity = true;
                    return Vec::new();
                }
            }
            if self.characters.get(self.index) == Some(&'&') {
                self.index += 1;
                continue;
            }
            if !row.is_empty() {
                if numbered {
                    numbers.push(self.finish_number(!name.ends_with('*')));
                }
                rows.push(std::mem::take(&mut row));
            }
            if end {
                let end_offset = self.index;
                self.index += 4;
                let actual = self.parse_raw_text_argument();
                if actual != name {
                    self.diagnostic_at(
                        end_offset,
                        MathDiagnosticKind::UnbalancedGroup,
                        format!(r"应为 \end{{{name}}}，实际为 \end{{{actual}}}"),
                        None,
                    );
                }
                break;
            }
            if self.index == self.characters.len() {
                self.diagnostic(
                    MathDiagnosticKind::UnbalancedGroup,
                    format!(r"缺少 \end{{{name}}}"),
                    None,
                );
                break;
            }
            self.index += 2;
            self.row_spacing();
        }
        if rows.is_empty() {
            self.diagnostic(MathDiagnosticKind::Empty, format!("环境 {name} 为空"), None);
        }
        for row in &mut rows {
            row.resize_with(cols, || MathNode::Row(vec![]));
        }
        rows
    }

    pub(super) fn row_spacing(&mut self) {
        // A spacing adjustment after \\ is layout metadata, not a cell.
        if self.take("[") {
            let start = self.index;
            while self
                .characters
                .get(self.index)
                .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '.' | ' '))
            {
                self.index += 1;
            }
            if !self.take("]") {
                self.diagnostic_at(
                    start - 1,
                    MathDiagnosticKind::UnbalancedGroup,
                    "行距参数没有闭合",
                    None,
                );
            }
        }
    }
}
