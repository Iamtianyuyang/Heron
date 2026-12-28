use heron_markdown::{
    MathAlignment::{Center, Left, Right},
    MathDiagnosticKind, MathFormula, MathNode, MAX_MATH_DEPTH,
};

fn valid(source: &str) -> MathFormula {
    let f = MathFormula::parse(source, true);
    assert!(f.is_valid(), "{source} -> {:?}", f.diagnostics);
    f
}

#[test]
fn nested_piecewise_derivation_preserves_source_and_column_ownership() {
    let input = r"\[
\begin{aligned}
\mathcal{L}(\theta)&=\sum_{i=1}^{n}\ell_i(\theta)\\[4pt]
\ell_i&=\begin{cases}
x_i^2 & x_i\ge 0 \\ % a comment with & and \\
0 & \text{其他 \& 50\% \{空\}}
\end{cases}
\end{aligned}
\]";
    let f = valid(input);
    assert_eq!(f.latex, input);
    assert!(f.fallback_text.contains("其他 & 50% {空}"));
    assert!(!f.fallback_text.contains("4pt"));
    let [MathNode::Matrix { columns, rows, .. }] = f.layout.nodes.as_slice() else {
        panic!()
    };
    assert_eq!(columns, &[Right, Left]);
    assert_eq!(rows.len(), 2);
    let MathNode::Row(rhs) = &rows[1][1] else {
        panic!()
    };
    let MathNode::Matrix {
        left,
        right,
        columns,
        rows,
        ..
    } = &rhs[1]
    else {
        panic!()
    };
    assert_eq!((*left, *right), ('{', ' '));
    assert_eq!(columns, &[Left, Left]);
    assert_eq!(rows.len(), 2);
}

#[test]
fn aligned_pairs_arrays_and_centered_groups() {
    for name in ["align", "align*", "aligned"] {
        let f = valid(&format!(
            r"\begin{{{name}}}a&=1 & b&=2 \\ c&=3\end{{{name}}}"
        ));
        let MathNode::Matrix { columns, rows, .. } = &f.layout.nodes[0] else {
            panic!()
        };
        assert_eq!(columns, &[Right, Left, Right, Left]);
        assert_eq!(rows[1].len(), 4);
    }
    for name in ["gather", "gather*", "gathered"] {
        let f = valid(&format!(r"\begin{{{name}}}x\\y\end{{{name}}}"));
        assert_eq!(f.fallback_text, "x\ny");
    }
    valid(r"\begin{equation*}\begin{split}x&=a\\&=b\end{split}\end{equation*}");
    let f = valid(r"\left\{\begin{array}{lcr}a&b&c\\x&y&z\end{array}\right.");
    assert!(matches!(&f.layout.nodes[0],MathNode::Delimited{body,..}
        if matches!(&body[0],MathNode::Matrix{columns,..} if columns == &[Left,Center,Right])));
}

#[test]
fn operator_limits_follow_display_mode_and_explicit_overrides() {
    for (source, display, expected) in [
        (r"\sum_{i=1}^n", true, true),
        (r"\sum_{i=1}^n", false, false),
        (r"\sum\nolimits_{i=1}^n", true, false),
        (r"\int \limits_0^1", false, true),
        (r"\int_0^1", true, false),
        (r"\lim_{t\to0}", true, true),
        (r"\argmin_\theta", true, true),
        (r"\operatorname*{arg\,max}_{x}", true, true),
        (r"\operatorname{softmax}_i", true, false),
        (r"\overset{a}{=}", false, true),
        (r"\underset{x}{\min}", false, true),
        (r"x_i^2", true, false),
    ] {
        let f = MathFormula::parse(source, display);
        assert!(f.is_valid(), "{source} -> {:?}", f.diagnostics);
        assert!(
            matches!(f.layout.nodes.as_slice(),[MathNode::Script{base,stacked,..}] if *stacked==expected && base.len()==1 && !matches!(base[0],MathNode::Space{..})),
            "{source}"
        );
    }
}

#[test]
fn wrappers_binom_and_escaped_symbols() {
    for input in [
        r"$x$",
        r"$$x$$",
        r"\(x\)",
        r"\[x\]",
        " % opening\n \\[x\\] % closing",
    ] {
        assert_eq!(valid(input).fallback_text, "x");
    }
    assert_eq!(valid(r"\binom{n}{k}").fallback_text, "(n\nk)");
    assert_eq!(valid(r"50\%+\$+\text{a\_b}").fallback_text, "50%+$+a_b");
    assert_eq!(
        valid(r"f\coloneqq g\circ h\longrightarrow X").fallback_text,
        "f≔g∘h⟶X"
    );
}

#[test]
fn single_and_double_vertical_fences_and_boxed_labels() {
    assert_eq!(valid(r"\left|x\right|").fallback_text, "|x|");
    assert_eq!(valid(r"\left\|x\right\|").fallback_text, "‖x‖");
    assert_eq!(
        valid(r"\begin{equation}\boxed{x=y}\label{eq:test}\end{equation}").fallback_text,
        "x=y"
    );
    assert!(!MathFormula::parse(r"\left(x\right", true).is_valid());
    assert!(!MathFormula::parse(r"\left\unknown x\right.", true).is_valid());
}

#[test]
fn diagnostics_point_to_original_unicode_positions() {
    for (prefix, tail, expected) in [
        ("  \n\\[\\text{中文} + ", r"\unknown{x}\]", r"\unknown"),
        (
            "\\begin{aligned}x&=1\\\\\ny&=2",
            r"\end{cases}",
            r"\end{aligned}",
        ),
        (r"\begin{cases}1&x", "", r"\end{cases}"),
        (r"\[x^2", "", r"\]"),
    ] {
        let f = MathFormula::parse(&format!("{prefix}{tail}"), true);
        let issue = &f.diagnostics[0];
        assert_eq!(issue.offset, prefix.chars().count());
        assert!(issue.message.contains(expected), "{issue:?}");
    }
}

#[test]
fn invalid_inputs_do_not_drop_cells_or_scripts_silently() {
    for input in [
        r"\begin{cases}a&b&c\end{cases}",
        r"\begin{array}{r|l}x&y\end{array}",
        r"\begin{array}{c}x&y\end{array}",
        r"\begin{gather}a&b\end{gather}",
        r"\begin{aligned}x&=\frac{y}\\a&=2\end{aligned}",
        r"\end{align}",
        r"$$x$",
        r"\[x\)",
        r"$x$y",
        r"\(\)",
        r"x^2^3",
        r"x_i_j",
        r"x^\right)",
        r"\sqrt",
        r"\operatorname*",
    ] {
        assert!(!MathFormula::parse(input, true).is_valid(), "{input}");
    }
}

#[test]
fn nesting_budget_includes_unbraced_arguments_and_root_indices() {
    for token in [r"\sqrt", r"\sqrt[", r"\hat", r"\begin{aligned}"] {
        let f = MathFormula::parse(&token.repeat(MAX_MATH_DEPTH * 20), true);
        assert!(
            f.diagnostics
                .iter()
                .any(|d| d.kind == MathDiagnosticKind::TooDeep),
            "{token}"
        );
    }
}
