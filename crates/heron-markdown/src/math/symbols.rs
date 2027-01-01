use super::*;

pub(super) fn nodes_plain_text(nodes: &[MathNode]) -> String {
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

pub(super) fn control_symbol(character: char) -> Option<(Option<u16>, Option<&'static str>)> {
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

pub(super) fn delimiter_symbol(character: char) -> Option<String> {
    match character {
        '{' => Some("{".to_string()),
        '}' => Some("}".to_string()),
        '|' => Some("‖".to_string()),
        _ => None,
    }
}

pub(super) fn named_space(name: &str) -> Option<u16> {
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

pub(super) fn is_text_function(name: &str) -> bool {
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

pub(super) fn named_symbol(name: &str) -> Option<&'static str> {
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
