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

mod parser;
mod symbols;

use parser::*;
use symbols::*;
