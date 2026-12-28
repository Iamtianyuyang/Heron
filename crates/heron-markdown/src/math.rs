mod environments;
mod macros;
mod numbering;
use numbering::{Numbers, RowNumber};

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
        Self::parse_all(&[latex], display).pop().unwrap()
    }

    /// Parse inserts in paper order. A new invocation starts a fresh macro and label scope.
    pub fn parse_paper(inputs: &[&str]) -> Vec<Self> {
        Self::parse_all(inputs, true)
    }

    fn parse_all(inputs: &[&str], display: bool) -> Vec<Self> {
        let mut numbers = Numbers::default();
        loop {
            let mut defs = macros::Macros::default();
            let mut formulas = Vec::with_capacity(inputs.len());
            for &latex in inputs {
                let mut formula = Self {
                    latex: latex.trim().to_owned(),
                    display,
                    layout: MathLayout::default(),
                    fallback_text: String::new(),
                    diagnostics: vec![],
                };
                let snapshot = defs.clone();
                let before = numbers.count;
                match defs.expand(latex) {
                    Ok(expanded) => {
                        let mut parser = MathParser::new(expanded, display, &mut numbers);
                        formula.layout = parser.parse_root();
                        formula.diagnostics = parser.diagnostics;
                        formula.fallback_text = formula.layout.plain_text();
                    }
                    Err(issue) => formula.diagnostics.push(issue),
                }
                // Reference resolution must not shift the numbers assigned on the first pass.
                if formula
                    .diagnostics
                    .iter()
                    .any(|d| d.kind != MathDiagnosticKind::UnresolvedReference)
                {
                    defs = snapshot;
                    numbers.rollback(before);
                }
                numbers.added.clear();
                formulas.push(formula);
            }
            if !numbers.has_refs || numbers.known.is_some() {
                return formulas;
            }
            numbers = Numbers {
                known: Some(numbers.labels),
                ..Numbers::default()
            };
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
    Boxed(Vec<MathNode>),
    Operator {
        label: String,
        limits: bool,
    },
    Matrix {
        numbers: Vec<Option<String>>,
        columns: Vec<MathAlignment>,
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
        stacked: bool,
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
pub enum MathAlignment {
    Left,
    Center,
    Right,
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
    /// Zero-based Unicode scalar offset in the original input, before trimming.
    pub offset: usize,
    pub kind: MathDiagnosticKind,
    pub message: String,
    pub command: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathDiagnosticKind {
    InvalidMacro,
    InvalidNumber,
    UnresolvedReference,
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
    Root(Option<&'static str>),
    Cell,
    Brace,
    Bracket,
    Right,
}

#[derive(Default)]
struct SequenceResult {
    row_break: bool,
    nodes: Vec<MathNode>,
    right_delimiter: Option<String>,
}

struct MathParser<'a> {
    numbers: &'a mut Numbers,
    row: RowNumber,
    offsets: Vec<usize>,
    declared: bool,
    display: bool,
    characters: Vec<char>,
    index: usize,
    diagnostics: Vec<MathDiagnostic>,
    depth: usize,
    tokens: usize,
    stopped_for_complexity: bool,
}

impl<'a> MathParser<'a> {
    fn new(source: macros::Expansion, display: bool, numbers: &'a mut Numbers) -> Self {
        Self {
            display,
            numbers,
            row: RowNumber::default(),
            characters: source.chars,
            offsets: source.offsets,
            declared: source.declared,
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
        self.diagnostic_at(self.index, kind, message, command);
    }

    fn diagnostic_at(
        &mut self,
        offset: usize,
        kind: MathDiagnosticKind,
        message: impl Into<String>,
        command: Option<String>,
    ) {
        self.diagnostics.push(MathDiagnostic {
            offset: self.offsets[offset],
            kind,
            message: message.into(),
            command,
        });
    }

    fn parse_root(&mut self) -> MathLayout {
        self.skip_whitespace();
        let closing = [("$$", "$$"), ("$", "$"), (r"\[", r"\]"), (r"\(", r"\)")]
            .into_iter()
            .find_map(|(open, close)| self.take(open).then_some(close));
        // Finish each explicit display row before accepting metadata for the
        // next one. Nested environments still own their own separators.
        let mut rows = Vec::new();
        let mut numbers = Vec::new();
        let nodes = loop {
            let result = self.parse_sequence(StopMode::Root(closing));
            let number = self.finish_number(false);
            if !result.row_break && rows.is_empty() && number.is_none() {
                break result.nodes;
            }
            if result.row_break || !result.nodes.is_empty() {
                if rows.len() >= 4096 {
                    self.diagnostic(MathDiagnosticKind::TooComplex, "公式超出行数上限", None);
                    self.stopped_for_complexity = true;
                    break Vec::new();
                }
                rows.push(vec![self.row_node(result.nodes)]);
                numbers.push(number);
            }
            if !result.row_break {
                if numbers.iter().all(Option::is_none) {
                    numbers.clear();
                }
                break vec![MathNode::Matrix {
                    left: ' ',
                    right: ' ',
                    columns: vec![MathAlignment::Center],
                    rows,
                    numbers,
                }];
            }
        };
        self.skip_whitespace();
        if self.index < self.characters.len() && !self.stopped_for_complexity {
            self.diagnostic(
                MathDiagnosticKind::UnbalancedDelimited,
                "公式结束符后还有内容",
                None,
            );
        }
        if nodes.is_empty() && !self.declared && self.diagnostics.is_empty() {
            self.diagnostic(MathDiagnosticKind::Empty, "公式内容为空", None);
        }
        MathLayout { nodes }
    }

    fn take(&mut self, ascii: &str) -> bool {
        if self.characters[self.index..]
            .iter()
            .copied()
            .take(ascii.len())
            .eq(ascii.chars())
        {
            self.index += ascii.len();
            return true;
        }
        false
    }

    fn parse_sequence(&mut self, stop: StopMode) -> SequenceResult {
        let mut nodes = Vec::new();
        while !self.stopped_for_complexity {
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
                    StopMode::Root(Some(close)) => self.diagnostic(
                        MathDiagnosticKind::UnbalancedDelimited,
                        format!("缺少公式结束符 {close}"),
                        None,
                    ),
                    StopMode::Root(None) | StopMode::Cell => {}
                }
                break;
            };
            if matches!(stop, StopMode::Root(_)) && self.take(r"\\") {
                self.row_spacing();
                return SequenceResult {
                    nodes,
                    row_break: true,
                    right_delimiter: None,
                };
            }
            if let StopMode::Root(Some(close)) = stop {
                if self.take(close) {
                    break;
                }
            }
            if current == '$' {
                self.diagnostic(
                    MathDiagnosticKind::UnbalancedDelimited,
                    "多余的 $，如需美元符号请写 \\$",
                    None,
                );
                self.index += 1;
                continue;
            }
            if stop == StopMode::Cell
                && (current == '&'
                    || (current == '\\'
                        && (self.characters.get(self.index + 1) == Some(&'\\')
                            || self.peek_command() == Some("end"))))
            {
                break;
            }
            if current == '}' {
                if stop == StopMode::Brace {
                    self.index += 1;
                    break;
                }
                self.diagnostic(
                    MathDiagnosticKind::UnbalancedGroup,
                    "出现了多余的右花括号",
                    None,
                );
                self.index += 1;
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
                        row_break: false,
                        nodes,
                        right_delimiter: Some(right),
                    };
                }
                self.diagnostic(
                    MathDiagnosticKind::UnbalancedDelimited,
                    "出现了多余的 \\right",
                    Some("right".to_string()),
                );
                self.consume_command();
                let _ = self.parse_delimiter();
                continue;
            }
            if current == '^' || current == '_' {
                self.index += 1;
                let marker_offset = self.index - 1;
                let argument = self.parse_argument();
                self.attach_script(&mut nodes, current, marker_offset, argument);
                continue;
            }
            if let Some(node) = self.parse_single_atom() {
                nodes.push(node);
            }
        }
        SequenceResult {
            row_break: false,
            nodes,
            right_delimiter: None,
        }
    }

    fn parse_single_atom(&mut self) -> Option<MathNode> {
        self.skip_whitespace();
        let current = *self.characters.get(self.index)?;
        if current == '{' {
            self.index += 1;
            let result = self.nested(|p| p.parse_sequence(StopMode::Brace));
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
        let start_command = self.index;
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
                MathNode::Matrix {
                    numbers: vec![],
                    columns: vec![MathAlignment::Center],
                    left: '(',
                    right: ')',
                    rows: vec![vec![self.row_node(top)], vec![self.row_node(bottom)]],
                }
            }
            "sqrt" => {
                self.skip_whitespace();
                let index = if self.take("[") {
                    Some(self.nested(|p| p.parse_sequence(StopMode::Bracket).nodes))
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
                    stacked: true,
                    base: body,
                    superscript: Some(over),
                    subscript: None,
                }
            }
            "underset" => {
                let under = self.parse_argument();
                let body = self.parse_argument();
                MathNode::Script {
                    stacked: true,
                    base: body,
                    superscript: None,
                    subscript: Some(under),
                }
            }
            "left" => {
                let left = self.parse_delimiter();
                let result = self.nested(|p| p.parse_sequence(StopMode::Right));
                let right = result.right_delimiter.unwrap_or_default();
                MathNode::Delimited {
                    left,
                    right,
                    body: result.nodes,
                }
            }
            "boxed" => MathNode::Boxed(self.parse_argument()),
            "mathcal" | "mathscr" => self.styled_argument(MathStyle::Script),
            "mathbb" => self.styled_argument(MathStyle::DoubleStruck),
            "mathfrak" => self.styled_argument(MathStyle::Fraktur),
            "mathbf" | "boldsymbol" | "bm" => self.styled_argument(MathStyle::Bold),
            "mathit" => self.styled_argument(MathStyle::Italic),
            "mathrm" => self.styled_argument(MathStyle::Upright),
            "operatorname" => {
                self.skip_whitespace();
                let starred = self.take("*");
                let label = self.parse_raw_text_argument().replace(r"\,", " ");
                if label.is_empty() {
                    self.diagnostic(MathDiagnosticKind::MissingArgument, "缺少算子名称", None);
                }
                self.operator(label, starred && self.display)
            }
            "argmin" | "argmax" => self.operator(format!("arg {}", &name[3..]), self.display),
            "sum" | "prod" | "bigcup" | "bigcap" | "bigoplus" | "bigotimes" => {
                self.operator(named_symbol(&name).unwrap().into(), self.display)
            }
            "int" | "iint" | "iiint" | "oint" => {
                self.operator(named_symbol(&name).unwrap().into(), false)
            }
            "lim" | "liminf" | "limsup" | "min" | "max" | "sup" | "inf" | "det" | "Pr" | "gcd" => {
                self.operator(name, self.display)
            }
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
            "label" | "tag" | "notag" | "nonumber" | "eqref" | "ref" => {
                self.number_command(&name, start_command)
            }
            "begin" => self.environment(start_command),
            "end" => {
                let name = self.parse_raw_text_argument();
                self.diagnostic_at(
                    start_command,
                    MathDiagnosticKind::UnbalancedGroup,
                    format!(r"多余的 \end{{{name}}}"),
                    None,
                );
                MathNode::Row(vec![])
            }
            "displaystyle" | "textstyle" | "scriptstyle" | "scriptscriptstyle" => {
                MathNode::Space { em_hundredths: 0 }
            }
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

    fn operator(&mut self, label: String, mut limits: bool) -> MathNode {
        self.skip_whitespace();
        for (cmd, value) in [(r"\limits", true), (r"\nolimits", false)] {
            if !self
                .characters
                .get(self.index + cmd.len())
                .is_some_and(char::is_ascii_alphabetic)
                && self.take(cmd)
            {
                limits = value;
                break;
            }
        }
        MathNode::Operator { label, limits }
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
        if self.stopped_for_complexity {
            return Vec::new();
        }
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
            let result = self.nested(|p| p.parse_sequence(StopMode::Brace));
            return result.nodes;
        }
        if matches!(current, '}' | ']' | '&' | '$' | '^' | '_')
            || self.peek_command().is_some()
            || self.characters[self.index..].starts_with(&['\\', '\\'])
        {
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
        self.nested(|p| p.parse_single_atom().into_iter().collect())
    }

    fn nested<T: Default>(&mut self, parse: impl FnOnce(&mut Self) -> T) -> T {
        if self.depth >= MAX_MATH_DEPTH || self.stopped_for_complexity {
            if !self.stopped_for_complexity {
                self.diagnostic(MathDiagnosticKind::TooDeep, "公式嵌套超过安全上限", None);
                self.stopped_for_complexity = true;
            }
            return T::default();
        }
        self.depth += 1;
        let result = parse(self);
        self.depth -= 1;
        result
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
                    '\\' if matches!(
                        self.characters.get(self.index),
                        Some('{' | '}' | '%' | '$' | '#' | '&' | '_' | ' ')
                    ) =>
                    {
                        text.push(self.characters[self.index]);
                        self.index += 1;
                    }
                    '%' => self.skip_comment(),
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
            self.diagnostic(
                MathDiagnosticKind::MissingArgument,
                "缺少定界符，如需隐藏请使用 .",
                None,
            );
            return String::new();
        };
        if current == '.' {
            self.index += 1;
            return String::new();
        }
        if current == '\\' {
            self.index += 1;
            let Some(next) = self.characters.get(self.index).copied() else {
                self.diagnostic(MathDiagnosticKind::MissingArgument, "定界符不完整", None);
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
            if let Some(delimiter) = named_symbol(&name) {
                return delimiter.to_string();
            }
            let source = format!(r"\{name}");
            self.diagnostic_at(
                start - 1,
                MathDiagnosticKind::UnknownCommand,
                format!("不支持的定界符 {source}"),
                Some(name),
            );
            return source;
        }
        self.index += 1;
        current.to_string()
    }

    fn attach_script(
        &mut self,
        nodes: &mut Vec<MathNode>,
        marker: char,
        marker_offset: usize,
        argument: Vec<MathNode>,
    ) {
        self.bump_token();
        let (new_superscript, new_subscript) = if marker == '^' {
            (Some(argument), None)
        } else {
            (None, Some(argument))
        };
        if let Some(MathNode::Script {
            superscript,
            subscript,
            ..
        }) = nodes.last_mut()
        {
            let slot = if marker == '^' {
                superscript
            } else {
                subscript
            };
            if slot.is_some() {
                self.diagnostic_at(
                    marker_offset,
                    MathDiagnosticKind::UnbalancedGroup,
                    format!("重复的 {marker}，请用花括号分组"),
                    None,
                );
            } else {
                *slot = new_superscript.or(new_subscript);
            }
            return;
        }
        let stacked = matches!(nodes.last(), Some(MathNode::Operator { limits: true, .. }));
        let base = if nodes
            .last()
            .is_some_and(|n| !matches!(n, MathNode::Space { .. } | MathNode::LineBreak))
        {
            vec![nodes.pop().unwrap()]
        } else {
            Vec::new()
        };
        nodes.push(MathNode::Script {
            stacked,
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
        self.diagnostic_at(
            self.index.saturating_sub(source.chars().count()),
            MathDiagnosticKind::UnknownCommand,
            message.clone(),
            command,
        );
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
        while let Some(&ch) = self.characters.get(self.index) {
            if ch == '%' {
                self.skip_comment();
            } else if ch.is_whitespace() {
                self.index += 1;
            } else {
                break;
            }
        }
    }

    fn skip_comment(&mut self) {
        while let Some(&ch) = self.characters.get(self.index) {
            self.index += 1;
            if ch == '\n' {
                break;
            }
        }
    }
}

fn nodes_plain_text(nodes: &[MathNode]) -> String {
    let mut output = String::new();
    for node in nodes {
        match node {
            MathNode::Text(text) | MathNode::Operator { label: text, .. } => output.push_str(text),
            MathNode::Boxed(body) | MathNode::Row(body) => output.push_str(&nodes_plain_text(body)),
            MathNode::Matrix {
                left, right, rows, ..
            } => {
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
                ..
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
                if *em_hundredths == 0 {
                    continue;
                }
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
        "coloneqq" | "coloneq" => "≔",
        "triangleq" => "≜",
        "circ" => "∘",
        "lbrack" => "[",
        "rbrack" => "]",
        "longrightarrow" => "⟶",
        "longleftarrow" => "⟵",
        "Longrightarrow" => "⟹",
        "Longleftarrow" => "⟸",
        "Longleftrightarrow" => "⟺",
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
