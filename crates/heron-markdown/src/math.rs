pub const MAX_MATH_DEPTH: usize = 64;
pub const MAX_MATH_TOKENS: usize = 100_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MathFormula {
    pub latex: String,
    pub display: bool,
    pub fallback_text: String,
    pub layout: MathLayout,
    pub diagnostics: Vec<MathDiagnostic>,
}

impl MathFormula {
    pub fn parse(latex: &str, display: bool) -> Self {
        let trimmed = latex.trim();
        let mut parser = MathParser::new(trimmed);
        let layout = if trimmed.is_empty() {
            parser.diagnostic(MathDiagnosticKind::Empty, "公式内容为空", None);
            MathLayout::default()
        } else {
            parser.parse_root()
        };
        let fallback_text = layout.plain_text();
        Self {
            latex: trimmed.to_string(),
            display,
            fallback_text,
            layout,
            diagnostics: parser.diagnostics,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MathLayout {
    pub nodes: Vec<MathNode>,
}

impl MathLayout {
    pub fn plain_text(&self) -> String {
        nodes_plain_text(&self.nodes)
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MathNode {
    Text(String),
    Row(Vec<MathNode>),
    Matrix {
        left: char,
        right: char,
        rows: Vec<Vec<MathNode>>,
    },
    Styled {
        style: MathStyle,
        body: Vec<MathNode>,
    },
    Fraction {
        numerator: Vec<MathNode>,
        denominator: Vec<MathNode>,
    },
    Sqrt {
        index: Option<Vec<MathNode>>,
        body: Vec<MathNode>,
    },
    Script {
        base: Vec<MathNode>,
        superscript: Option<Vec<MathNode>>,
        subscript: Option<Vec<MathNode>>,
    },
    Delimited {
        left: String,
        right: String,
        body: Vec<MathNode>,
    },
    Accent {
        accent: MathAccent,
        body: Vec<MathNode>,
    },
    Space {
        em_hundredths: u16,
    },
    LineBreak,
    Error {
        source: String,
        message: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathStyle {
    Upright,
    Italic,
    Bold,
    Script,
    DoubleStruck,
    Fraktur,
    SansSerif,
    Monospace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathAccent {
    Bar,
    Hat,
    Tilde,
    Vec,
    Dot,
    Ddot,
    Acute,
    Grave,
    Breve,
    Check,
    Overline,
    Underline,
}

impl MathAccent {
    fn combining(self) -> &'static str {
        match self {
            Self::Bar => "\u{0304}",
            Self::Hat => "\u{0302}",
            Self::Tilde => "\u{0303}",
            Self::Vec => "\u{20d7}",
            Self::Dot => "\u{0307}",
            Self::Ddot => "\u{0308}",
            Self::Acute => "\u{0301}",
            Self::Grave => "\u{0300}",
            Self::Breve => "\u{0306}",
            Self::Check => "\u{030c}",
            Self::Overline => "\u{0305}",
            Self::Underline => "\u{0332}",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MathDiagnostic {
    pub kind: MathDiagnosticKind,
    pub message: String,
    pub command: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathDiagnosticKind {
    UnknownCommand,
    UnsupportedEnvironment,
    UnbalancedGroup,
    UnbalancedDelimited,
    MissingArgument,
    Empty,
    TooDeep,
    TooComplex,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StopMode {
    Root,
    Cell,
    Brace,
    Bracket,
    Right,
}

struct SequenceResult {
    nodes: Vec<MathNode>,
    right_delimiter: Option<String>,
}

struct MathParser {
    characters: Vec<char>,
    index: usize,
    diagnostics: Vec<MathDiagnostic>,
    depth: usize,
    tokens: usize,
    stopped_for_complexity: bool,
}

impl MathParser {
    fn new(source: &str) -> Self {
        Self {
            characters: source.chars().collect(),
            index: 0,
            diagnostics: Vec::new(),
            depth: 0,
            tokens: 0,
            stopped_for_complexity: false,
        }
    }

    fn diagnostic(
        &mut self,
        kind: MathDiagnosticKind,
        message: impl Into<String>,
        command: Option<String>,
    ) {
        self.diagnostics.push(MathDiagnostic {
            kind,
            message: message.into(),
            command,
        });
    }

    fn parse_root(&mut self) -> MathLayout {
        let result = self.parse_sequence(StopMode::Root);
        MathLayout {
            nodes: result.nodes,
        }
    }

    fn parse_sequence(&mut self, stop: StopMode) -> SequenceResult {
        let mut nodes = Vec::new();
        loop {
            self.skip_whitespace();
            let Some(&current) = self.characters.get(self.index) else {
                match stop {
                    StopMode::Brace => {
                        self.diagnostic(MathDiagnosticKind::UnbalancedGroup, "花括号没有闭合", None)
                    }
                    StopMode::Bracket => {
                        self.diagnostic(MathDiagnosticKind::MissingArgument, "方括号没有闭合", None)
                    }
                    StopMode::Right => self.diagnostic(
                        MathDiagnosticKind::UnbalancedDelimited,
                        "\\left 缺少匹配的 \\right",
                        Some("left".to_string()),
                    ),
                    StopMode::Root | StopMode::Cell => {}
                }
                break;
            };
            if stop == StopMode::Cell
                && (current == '&'
                    || (current == '\\'
                        && (self.characters.get(self.index + 1) == Some(&'\\')
                            || self.peek_command() == Some("end"))))
            {
                break;
            }
            if current == '}' {
                self.index += 1;
                if stop == StopMode::Brace {
                    break;
                }
                self.diagnostic(
                    MathDiagnosticKind::UnbalancedGroup,
                    "出现了多余的右花括号",
                    None,
                );
                continue;
            }
            if current == ']' && stop == StopMode::Bracket {
                self.index += 1;
                break;
            }
            if current == '\\' && self.peek_command() == Some("right") {
                if stop == StopMode::Right {
                    self.consume_command();
                    let right = self.parse_delimiter();
                    return SequenceResult {
                        nodes,
                        right_delimiter: Some(right),
                    };
                }
                self.consume_command();
                let _ = self.parse_delimiter();
                self.diagnostic(
                    MathDiagnosticKind::UnbalancedDelimited,
                    "出现了多余的 \\right",
                    Some("right".to_string()),
                );
                continue;
            }
            if current == '^' || current == '_' {
                self.index += 1;
                let argument = self.parse_argument();
                self.attach_script(&mut nodes, current, argument);
                continue;
            }
            if let Some(node) = self.parse_single_atom() {
                nodes.push(node);
            }
            if self.stopped_for_complexity {
                break;
            }
        }
        SequenceResult {
            nodes,
            right_delimiter: None,
        }
    }

    fn parse_single_atom(&mut self) -> Option<MathNode> {
        self.skip_whitespace();
        let current = *self.characters.get(self.index)?;
        if current == '{' {
            self.index += 1;
            self.depth += 1;
            if self.depth > MAX_MATH_DEPTH {
                self.diagnostic(MathDiagnosticKind::TooDeep, "公式嵌套超过安全上限", None);
                self.skip_group_contents();
                self.depth = self.depth.saturating_sub(1);
                return None;
            }
            let result = self.parse_sequence(StopMode::Brace);
            self.depth -= 1;
            return Some(self.row_node(result.nodes));
        }
        if current == '\\' {
            return Some(self.parse_command());
        }
        if current.is_ascii_digit() {
            let start = self.index;
            self.index += 1;
            while self
                .characters
                .get(self.index)
                .is_some_and(|character| character.is_ascii_digit() || *character == '.')
            {
                self.index += 1;
            }
            let text: String = self.characters[start..self.index].iter().collect();
            return Some(self.text_node(text));
        }
        if current.is_ascii_alphabetic() {
            self.index += 1;
            return Some(self.text_node(current.to_string()));
        }
        self.index += 1;
        let mapped = match current {
            '-' => "−".to_string(),
            '\'' => "′".to_string(),
            _ => current.to_string(),
        };
        Some(self.text_node(mapped))
    }

    fn parse_command(&mut self) -> MathNode {
        self.index += 1;
        let Some(first) = self.characters.get(self.index).copied() else {
            return self.error_node("\\".to_string(), "孤立的反斜杠", None);
        };
        if !first.is_ascii_alphabetic() {
            self.index += 1;
            let source = format!("\\{first}");
            if first == '\\' {
                return MathNode::LineBreak;
            }
            if let Some((space, delimiter)) = control_symbol(first) {
                if let Some(space) = space {
                    return MathNode::Space {
                        em_hundredths: space,
                    };
                }
                if let Some(delimiter) = delimiter {
                    return self.text_node(delimiter);
                }
            }
            return self.error_node(source.clone(), format!("不支持的公式符号：{source}"), None);
        }
        let start = self.index;
        while self
            .characters
            .get(self.index)
            .is_some_and(char::is_ascii_alphabetic)
        {
            self.index += 1;
        }
        let name: String = self.characters[start..self.index].iter().collect();
        self.bump_token();
        match name.as_str() {
            "frac" | "dfrac" | "tfrac" | "cfrac" => {
                let numerator = self.parse_argument();
                let denominator = self.parse_argument();
                self.bump_token();
                MathNode::Fraction {
                    numerator,
                    denominator,
                }
            }
            "binom" | "dbinom" | "tbinom" => {
                let top = self.parse_argument();
                let bottom = self.parse_argument();
                self.bump_token();
                MathNode::Delimited {
                    left: "(".to_string(),
                    right: ")".to_string(),
                    body: vec![MathNode::Fraction {
                        numerator: top,
                        denominator: bottom,
                    }],
                }
            }
            "sqrt" => {
                let index = if self.peek_non_space() == Some('[') {
                    self.skip_whitespace();
                    self.index += 1;
                    Some(self.parse_sequence(StopMode::Bracket).nodes)
                } else {
                    None
                };
                let body = self.parse_argument();
                self.bump_token();
                MathNode::Sqrt { index, body }
            }
            "root" => {
                let index = self.parse_argument();
                let body = self.parse_argument();
                self.bump_token();
                MathNode::Sqrt {
                    index: Some(index),
                    body,
                }
            }
            "overset" | "stackrel" => {
                let over = self.parse_argument();
                let body = self.parse_argument();
                MathNode::Script {
                    base: body,
                    superscript: Some(over),
                    subscript: None,
                }
            }
            "underset" => {
                let under = self.parse_argument();
                let body = self.parse_argument();
                MathNode::Script {
                    base: body,
                    superscript: None,
                    subscript: Some(under),
                }
            }
            "left" => {
                let left = self.parse_delimiter();
                self.depth += 1;
                if self.depth > MAX_MATH_DEPTH {
                    self.diagnostic(MathDiagnosticKind::TooDeep, "公式嵌套超过安全上限", None);
                    self.depth = self.depth.saturating_sub(1);
                    return self.error_node(
                        "\\left".to_string(),
                        "公式嵌套过深",
                        Some("left".to_string()),
                    );
                }
                let result = self.parse_sequence(StopMode::Right);
                self.depth -= 1;
                let right = result.right_delimiter.unwrap_or_default();
                MathNode::Delimited {
                    left,
                    right,
                    body: result.nodes,
                }
            }
            "mathcal" | "mathscr" => self.styled_argument(MathStyle::Script),
            "mathbb" => self.styled_argument(MathStyle::DoubleStruck),
            "mathfrak" => self.styled_argument(MathStyle::Fraktur),
            "mathbf" | "boldsymbol" | "bm" => self.styled_argument(MathStyle::Bold),
            "mathit" => self.styled_argument(MathStyle::Italic),
            "mathrm" | "operatorname" => self.styled_argument(MathStyle::Upright),
            "mathsf" => self.styled_argument(MathStyle::SansSerif),
            "mathtt" => self.styled_argument(MathStyle::Monospace),
            "text" | "textrm" | "textbf" | "textit" | "texttt" | "mbox" | "hbox" => {
                let text = self.parse_raw_text_argument();
                self.text_node(text)
            }
            "bar" | "overline" => self.accent_argument(MathAccent::Bar),
            "hat" | "widehat" => self.accent_argument(MathAccent::Hat),
            "tilde" | "widetilde" => self.accent_argument(MathAccent::Tilde),
            "vec" => self.accent_argument(MathAccent::Vec),
            "dot" => self.accent_argument(MathAccent::Dot),
            "ddot" => self.accent_argument(MathAccent::Ddot),
            "acute" => self.accent_argument(MathAccent::Acute),
            "grave" => self.accent_argument(MathAccent::Grave),
            "breve" => self.accent_argument(MathAccent::Breve),
            "check" => self.accent_argument(MathAccent::Check),
            "underline" => self.accent_argument(MathAccent::Underline),
            "quad" => MathNode::Space { em_hundredths: 100 },
            "qquad" => MathNode::Space { em_hundredths: 200 },
            "enspace" => MathNode::Space { em_hundredths: 50 },
            "thinspace" => MathNode::Space { em_hundredths: 17 },
            "begin" | "end" => {
                let environment = self.parse_raw_text_argument();
                if name == "begin" {
                    let fences = match environment.as_str() {
                        "matrix" => Some((' ', ' ')),
                        "pmatrix" => Some(('(', ')')),
                        "bmatrix" => Some(('[', ']')),
                        "Bmatrix" => Some(('{', '}')),
                        "vmatrix" => Some(('|', '|')),
                        "Vmatrix" => Some(('‖', '‖')),
                        _ => None,
                    };
                    if let Some((left, right)) = fences {
                        if self.depth >= MAX_MATH_DEPTH {
                            self.diagnostic(
                                MathDiagnosticKind::TooDeep,
                                "矩阵嵌套超过安全上限",
                                None,
                            );
                            self.stopped_for_complexity = true;
                            return MathNode::Row(Vec::new());
                        }
                        self.depth += 1;
                        let rows = self.parse_matrix(&environment);
                        self.depth -= 1;
                        return MathNode::Matrix { left, right, rows };
                    }
                }
                self.diagnostic(
                    MathDiagnosticKind::UnsupportedEnvironment,
                    format!("原生公式暂不支持环境 `{environment}`"),
                    Some(name.clone()),
                );
                MathNode::Error {
                    source: format!("\\{name}{{{environment}}}"),
                    message: format!("不支持公式环境 `{environment}`"),
                }
            }
            "displaystyle" | "textstyle" | "scriptstyle" | "scriptscriptstyle" | "limits"
            | "nolimits" | "nonumber" | "notag" => MathNode::Space { em_hundredths: 0 },
            _ => {
                if let Some(symbol) = named_symbol(&name) {
                    self.text_node(symbol.to_string())
                } else if let Some(space) = named_space(&name) {
                    MathNode::Space {
                        em_hundredths: space,
                    }
                } else if is_text_function(&name) {
                    MathNode::Styled {
                        style: MathStyle::Upright,
                        body: vec![self.text_node(name)],
                    }
                } else {
                    self.error_node(
                        format!("\\{name}"),
                        format!("不支持的公式命令：\\{name}"),
                        Some(name),
                    )
                }
            }
        }
    }

    // Reuse this parser so nested groups and matrices own their separators
    // and the document-wide depth and token limits still apply.
    fn parse_matrix(&mut self, name: &str) -> Vec<Vec<MathNode>> {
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
                    self.diagnostic(MathDiagnosticKind::TooComplex, "矩阵超出单元格上限", None);
                    self.stopped_for_complexity = true;
                    return Vec::new();
                }
            }
            if self.characters.get(self.index) == Some(&'&') {
                self.index += 1;
                continue;
            }
            if !row.is_empty() {
                rows.push(std::mem::take(&mut row));
            }
            if end {
                self.index += 4;
                if self.parse_raw_text_argument() != name {
                    self.diagnostic(
                        MathDiagnosticKind::UnbalancedGroup,
                        "矩阵结束标记不匹配",
                        None,
                    );
                }
                break;
            }
            if self.index == self.characters.len() {
                self.diagnostic(MathDiagnosticKind::UnbalancedGroup, "矩阵没有闭合", None);
                break;
            }
            self.index += 2;
        }
        if rows.is_empty() {
            self.diagnostic(MathDiagnosticKind::Empty, "空矩阵", None);
        }
        for row in &mut rows {
            row.resize_with(cols, || MathNode::Row(vec![]));
        }
        rows
    }

    fn styled_argument(&mut self, style: MathStyle) -> MathNode {
        let body = self.parse_argument();
        self.bump_token();
        MathNode::Styled { style, body }
    }

    fn accent_argument(&mut self, accent: MathAccent) -> MathNode {
        let body = self.parse_argument();
        self.bump_token();
        MathNode::Accent { accent, body }
    }

    fn parse_argument(&mut self) -> Vec<MathNode> {
        self.skip_whitespace();
        let Some(&current) = self.characters.get(self.index) else {
            self.diagnostic(
                MathDiagnosticKind::MissingArgument,
                "公式命令缺少参数",
                None,
            );
            return Vec::new();
        };
        if current == '{' {
            self.index += 1;
            self.depth += 1;
            if self.depth > MAX_MATH_DEPTH {
                self.diagnostic(MathDiagnosticKind::TooDeep, "公式嵌套超过安全上限", None);
                self.skip_group_contents();
                self.depth = self.depth.saturating_sub(1);
                return Vec::new();
            }
            let result = self.parse_sequence(StopMode::Brace);
            self.depth -= 1;
            return result.nodes;
        }
        if current == '}' || current == ']' {
            self.diagnostic(
                MathDiagnosticKind::MissingArgument,
                "公式命令缺少参数",
                None,
            );
            return Vec::new();
        }
        if current.is_ascii_digit() {
            self.index += 1;
            return vec![self.text_node(current.to_string())];
        }
        self.parse_single_atom().into_iter().collect()
    }

    fn parse_raw_text_argument(&mut self) -> String {
        self.skip_whitespace();
        if self.characters.get(self.index) == Some(&'{') {
            self.index += 1;
            let mut depth = 1usize;
            let mut text = String::new();
            while let Some(character) = self.characters.get(self.index).copied() {
                self.index += 1;
                match character {
                    '{' => {
                        depth += 1;
                        text.push(character);
                    }
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            return text;
                        }
                        text.push(character);
                    }
                    _ => text.push(character),
                }
            }
            self.diagnostic(
                MathDiagnosticKind::UnbalancedGroup,
                "文本参数的花括号没有闭合",
                None,
            );
            return text;
        }
        let mut text = String::new();
        while let Some(character) = self.characters.get(self.index).copied() {
            if character.is_whitespace() || matches!(character, '\\' | '^' | '_' | '{' | '}') {
                break;
            }
            text.push(character);
            self.index += 1;
        }
        text
    }

    fn parse_delimiter(&mut self) -> String {
        self.skip_whitespace();
        let Some(current) = self.characters.get(self.index).copied() else {
            return String::new();
        };
        if current == '.' {
            self.index += 1;
            return String::new();
        }
        if current == '\\' {
            self.index += 1;
            let Some(next) = self.characters.get(self.index).copied() else {
                return "\\".to_string();
            };
            if !next.is_ascii_alphabetic() {
                self.index += 1;
                return delimiter_symbol(next).unwrap_or_else(|| next.to_string());
            }
            let start = self.index;
            while self
                .characters
                .get(self.index)
                .is_some_and(char::is_ascii_alphabetic)
            {
                self.index += 1;
            }
            let name: String = self.characters[start..self.index].iter().collect();
            return named_symbol(&name)
                .map(str::to_string)
                .unwrap_or_else(|| format!("\\{name}"));
        }
        self.index += 1;
        delimiter_symbol(current).unwrap_or_else(|| current.to_string())
    }

    fn attach_script(&mut self, nodes: &mut Vec<MathNode>, marker: char, argument: Vec<MathNode>) {
        self.bump_token();
        let (new_superscript, new_subscript) = if marker == '^' {
            (Some(argument), None)
        } else {
            (None, Some(argument))
        };
        if matches!(nodes.last(), Some(MathNode::Script { .. })) {
            let Some(MathNode::Script {
                base: existing_base,
                superscript,
                subscript,
            }) = nodes.pop()
            else {
                unreachable!()
            };
            nodes.push(MathNode::Script {
                base: existing_base,
                superscript: if new_superscript.is_some() {
                    new_superscript
                } else {
                    superscript
                },
                subscript: if new_subscript.is_some() {
                    new_subscript
                } else {
                    subscript
                },
            });
            return;
        }
        let base = if nodes
            .last()
            .is_some_and(|node| !matches!(node, MathNode::Space { .. }))
        {
            vec![nodes.pop().unwrap()]
        } else {
            Vec::new()
        };
        nodes.push(MathNode::Script {
            base,
            superscript: new_superscript,
            subscript: new_subscript,
        });
    }

    fn peek_command(&self) -> Option<&str> {
        if self.characters.get(self.index) != Some(&'\\') {
            return None;
        }
        let mut end = self.index + 1;
        while matches!(self.characters.get(end), Some(character) if character.is_ascii_alphabetic())
        {
            end += 1;
        }
        if end == self.index + 1 {
            return None;
        }
        let name: String = self.characters[self.index + 1..end].iter().collect();
        match name.as_str() {
            "right" => Some("right"),
            "end" => Some("end"),
            _ => None,
        }
    }

    fn consume_command(&mut self) {
        self.index += "\\right".len();
    }

    fn text_node(&mut self, text: impl Into<String>) -> MathNode {
        let text = text.into();
        self.bump_token();
        MathNode::Text(text)
    }

    fn row_node(&mut self, nodes: Vec<MathNode>) -> MathNode {
        if nodes.len() == 1 {
            return nodes.into_iter().next().unwrap();
        }
        MathNode::Row(nodes)
    }

    fn error_node(
        &mut self,
        source: String,
        message: impl Into<String>,
        command: Option<String>,
    ) -> MathNode {
        self.bump_token();
        let message = message.into();
        self.diagnostic(MathDiagnosticKind::UnknownCommand, message.clone(), command);
        MathNode::Error { source, message }
    }

    fn bump_token(&mut self) {
        if self.stopped_for_complexity {
            return;
        }
        self.tokens += 1;
        if self.tokens > MAX_MATH_TOKENS {
            self.stopped_for_complexity = true;
            self.diagnostic(
                MathDiagnosticKind::TooComplex,
                "公式节点数量超过安全上限",
                None,
            );
        }
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.characters.get(self.index), Some(character) if character.is_whitespace())
        {
            self.index += 1;
        }
    }

    fn peek_non_space(&self) -> Option<char> {
        self.characters[self.index..]
            .iter()
            .copied()
            .find(|character| !character.is_whitespace())
    }

    fn skip_group_contents(&mut self) {
        let mut depth = 0usize;
        while let Some(character) = self.characters.get(self.index).copied() {
            self.index += 1;
            match character {
                '{' => depth += 1,
                '}' if depth == 0 => return,
                '}' => depth -= 1,
                _ => {}
            }
        }
    }
}

fn nodes_plain_text(nodes: &[MathNode]) -> String {
    let mut output = String::new();
    for node in nodes {
        match node {
            MathNode::Text(text) => output.push_str(text),
            MathNode::Row(body) => output.push_str(&nodes_plain_text(body)),
            MathNode::Matrix { left, right, rows } => {
                if *left != ' ' {
                    output.push(*left);
                }
                for (i, row) in rows.iter().enumerate() {
                    if i > 0 {
                        output.push('\n');
                    }
                    for (j, cell) in row.iter().enumerate() {
                        if j > 0 {
                            output.push(' ');
                        }
                        output.push_str(&nodes_plain_text(std::slice::from_ref(cell)));
                    }
                }
                if *right != ' ' {
                    output.push(*right);
                }
            }
            MathNode::Styled { body, .. } => output.push_str(&nodes_plain_text(body)),
            MathNode::Fraction {
                numerator,
                denominator,
            } => {
                output.push('(');
                output.push_str(&nodes_plain_text(numerator));
                output.push_str(")/(");
                output.push_str(&nodes_plain_text(denominator));
                output.push(')');
            }
            MathNode::Sqrt { index, body } => {
                output.push('√');
                if let Some(index) = index {
                    output.push('(');
                    output.push_str(&nodes_plain_text(index));
                    output.push(')');
                }
                output.push('(');
                output.push_str(&nodes_plain_text(body));
                output.push(')');
            }
            MathNode::Script {
                base,
                superscript,
                subscript,
            } => {
                output.push_str(&nodes_plain_text(base));
                if let Some(superscript) = superscript {
                    output.push_str("^(");
                    output.push_str(&nodes_plain_text(superscript));
                    output.push(')');
                }
                if let Some(subscript) = subscript {
                    output.push_str("_(");
                    output.push_str(&nodes_plain_text(subscript));
                    output.push(')');
                }
            }
            MathNode::Delimited { left, right, body } => {
                output.push_str(left);
                output.push_str(&nodes_plain_text(body));
                output.push_str(right);
            }
            MathNode::Accent { accent, body } => {
                output.push_str(&nodes_plain_text(body));
                output.push_str(accent.combining());
            }
            MathNode::Space { em_hundredths } => {
                let count = usize::from((*em_hundredths / 25).max(1));
                output.extend(std::iter::repeat_n(' ', count));
            }
            MathNode::LineBreak => output.push('\n'),
            MathNode::Error { source, .. } => output.push_str(source),
        }
    }
    output
}

fn control_symbol(character: char) -> Option<(Option<u16>, Option<&'static str>)> {
    match character {
        ' ' => Some((Some(25), None)),
        ',' => Some((Some(17), None)),
        ':' => Some((Some(22), None)),
        ';' => Some((Some(28), None)),
        '!' => Some((Some(0), None)),
        '>' => Some((Some(22), None)),
        '\\' => Some((None, Some("\n"))),
        '|' => Some((None, Some("‖"))),
        '{' => Some((None, Some("{"))),
        '}' => Some((None, Some("}"))),
        '_' => Some((None, Some("_"))),
        '%' => Some((None, Some("%"))),
        '$' => Some((None, Some("$"))),
        '#' => Some((None, Some("#"))),
        '&' => Some((None, Some("&"))),
        _ => None,
    }
}

fn delimiter_symbol(character: char) -> Option<String> {
    match character {
        '{' => Some("{".to_string()),
        '}' => Some("}".to_string()),
        '|' => Some("‖".to_string()),
        _ => None,
    }
}

fn named_space(name: &str) -> Option<u16> {
    match name {
        "negthinspace" => Some(0),
        "thinspace" => Some(17),
        "medspace" => Some(22),
        "thickspace" => Some(28),
        "enspace" => Some(50),
        "quad" => Some(100),
        "qquad" => Some(200),
        _ => None,
    }
}

fn is_text_function(name: &str) -> bool {
    matches!(
        name,
        "arccos"
            | "arcsin"
            | "arctan"
            | "arg"
            | "cos"
            | "cosh"
            | "cot"
            | "coth"
            | "csc"
            | "deg"
            | "det"
            | "dim"
            | "exp"
            | "gcd"
            | "hom"
            | "inf"
            | "ker"
            | "lg"
            | "lim"
            | "liminf"
            | "limsup"
            | "ln"
            | "log"
            | "max"
            | "min"
            | "Pr"
            | "sec"
            | "sin"
            | "sinh"
            | "sup"
            | "tan"
            | "tanh"
    )
}

fn named_symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" => "ϵ",
        "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "vartheta" => "ϑ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "omicron" => "ο",
        "pi" => "π",
        "varpi" => "ϖ",
        "rho" => "ρ",
        "varrho" => "ϱ",
        "sigma" => "σ",
        "varsigma" => "ς",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" => "ϕ",
        "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "times" => "×",
        "cdot" => "·",
        "ast" => "∗",
        "star" => "⋆",
        "div" => "÷",
        "pm" => "±",
        "mp" => "∓",
        "le" | "leq" => "≤",
        "ge" | "geq" => "≥",
        "neq" | "ne" => "≠",
        "approx" => "≈",
        "sim" => "∼",
        "simeq" => "≃",
        "equiv" => "≡",
        "propto" => "∝",
        "in" => "∈",
        "notin" => "∉",
        "ni" => "∋",
        "subset" => "⊂",
        "subseteq" => "⊆",
        "supset" => "⊃",
        "supseteq" => "⊇",
        "cup" => "∪",
        "cap" => "∩",
        "emptyset" | "varnothing" => "∅",
        "forall" => "∀",
        "exists" => "∃",
        "nexists" => "∄",
        "land" => "∧",
        "lor" => "∨",
        "neg" | "lnot" => "¬",
        "to" | "rightarrow" => "→",
        "leftarrow" | "gets" => "←",
        "leftrightarrow" => "↔",
        "Rightarrow" | "implies" => "⇒",
        "Leftarrow" => "⇐",
        "Leftrightarrow" | "iff" => "⇔",
        "mapsto" => "↦",
        "uparrow" => "↑",
        "downarrow" => "↓",
        "infty" => "∞",
        "partial" => "∂",
        "nabla" => "∇",
        "sum" => "∑",
        "prod" => "∏",
        "int" => "∫",
        "iint" => "∬",
        "iiint" => "∭",
        "oint" => "∮",
        "bigcup" => "⋃",
        "bigcap" => "⋂",
        "bigoplus" => "⨁",
        "bigotimes" => "⨂",
        "angle" => "∠",
        "perp" => "⊥",
        "parallel" => "∥",
        "mid" => "∣",
        "vert" | "lvert" | "rvert" => "|",
        "Vert" | "lVert" | "rVert" => "‖",
        "langle" => "⟨",
        "rangle" => "⟩",
        "lfloor" => "⌊",
        "rfloor" => "⌋",
        "lceil" => "⌈",
        "rceil" => "⌉",
        "lbrace" => "{",
        "rbrace" => "}",
        "backslash" => "\\",
        "ldots" | "dots" => "…",
        "cdots" => "⋯",
        "vdots" => "⋮",
        "ddots" => "⋱",
        "hbar" => "ℏ",
        "ell" => "ℓ",
        "Re" => "ℜ",
        "Im" => "ℑ",
        "aleph" => "ℵ",
        "wp" => "℘",
        "prime" => "′",
        "dagger" => "†",
        "ddagger" => "‡",
        "top" => "⊤",
        "bot" => "⊥",
        "models" => "⊨",
        "vdash" => "⊢",
        "dashv" => "⊣",
        "lhd" => "⊲",
        "rhd" => "⊳",
        "unlhd" => "⊴",
        "unrhd" => "⊵",
        "oplus" => "⊕",
        "ominus" => "⊖",
        "otimes" => "⊗",
        "oslash" => "⊘",
        "odot" => "⊙",
        "bigcirc" => "◯",
        "triangle" => "△",
        "Box" | "square" => "□",
        "Diamond" | "lozenge" => "◇",
        "clubsuit" => "♣",
        "diamondsuit" => "♢",
        "heartsuit" => "♡",
        "spadesuit" => "♠",
        "flat" => "♭",
        "natural" => "♮",
        "sharp" => "♯",
        "checkmark" => "✓",
        _ => return None,
    })
}
