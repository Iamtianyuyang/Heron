use heron_markdown::{MathDiagnosticKind, MathFormula, MathNode};

fn paper(inputs: &[&str]) -> Vec<MathFormula> {
    let f = MathFormula::parse_paper(inputs);
    for (source, formula) in inputs.iter().zip(&f) {
        assert_eq!(formula.latex, source.trim());
        assert!(formula.is_valid(), "{source}: {:?}", formula.diagnostics);
    }
    f
}
fn numbers(f: &MathFormula) -> Vec<Option<&str>> {
    let [MathNode::Matrix { numbers, .. }] = f.layout.nodes.as_slice() else {
        panic!("{:?}", f.layout);
    };
    numbers.iter().map(Option::as_deref).collect()
}

#[test]
fn numbered_equations_resolve_across_inserts_and_restart_in_another_paper() {
    let f = paper(&[
        r"\newcommand{\E}{\mathbb{E}}\newcommand{\norm}[1]{\left\|#1\right\|}",
        r"\begin{equation}\begin{aligned}L&=\E_x\norm{x}^2\\&=1\end{aligned}\label{loss}\end{equation}",
        r"\begin{align}a&=1\notag\\b&=2\tag{4a}\label{custom}\\c&=\eqref{loss}\\d&=0\nonumber\end{align}",
        r"\ref{custom}+\eqref{later}",
        r"\begin{gather}x=3\label{later}\\z=4\end{gather}",
    ]);
    assert!(f[0].layout.nodes.is_empty());
    assert_eq!(numbers(&f[1]), [Some("(1)")]);
    assert!(f[1].fallback_text.contains("‖x‖"));
    assert_eq!(numbers(&f[2]), [None, Some("(4a)"), Some("(2)"), None]);
    assert_eq!(f[3].fallback_text, "4a+(3)");
    assert_eq!(numbers(&f[4]), [Some("(3)"), Some("(4)")]);
    let other = paper(&[r"\begin{equation}x\end{equation}"]);
    assert_eq!(numbers(&other[0]), [Some("(1)")]);
    assert!(!MathFormula::parse(r"\norm{x}", true).is_valid());
}

#[test]
fn starred_environments_and_manual_numbers_do_not_advance_counter() {
    let f = paper(&[
        r"\begin{align*}x&=1\\y&=2\tag*{A}\end{align*}",
        r"\begin{equation*}z\end{equation*}",
        r"x^2\tag{S1}\label{s}",
        r"\begin{equation}\eqref{s}\end{equation}",
    ]);
    assert_eq!(numbers(&f[0]), [None, Some("A")]);
    assert!(numbers(&f[1]).is_empty());
    assert_eq!(numbers(&f[2]), [Some("(S1)")]);
    assert_eq!(numbers(&f[3]), [Some("(1)")]);
    assert_eq!(f[3].fallback_text, "(S1)");
}

#[test]
fn nested_macros_defaults_operators_and_redefinitions() {
    let f = paper(&[
        r"\newcommand{\vecx}[2][i]{#2_{#1}}\def\pair#1#2{(#1,#2)}\pair{\vecx{x}}{\vecx[j]{y}}",
        r"\providecommand{\vecx}{bad}\vecx{\alpha}",
        r"\renewcommand{\vecx}[1]{\mathbf{#1}}\vecx{z}",
        r"\DeclareMathOperator*{\best}{arg\,max}\best_{x}",
        r"\newcommand{\A}{\alpha}\newcommand{\B}[1]{\A#1}\B{x}",
        "\\newcommand{\\rate}{50\\%}% \\bad\n\\rate",
    ]);
    assert_eq!(f[0].fallback_text, "(x_(i),y_(j))");
    assert_eq!(f[1].fallback_text, "α_(i)");
    assert_eq!(f[2].fallback_text, "z");
    assert!(matches!(
        f[3].layout.nodes[0],
        MathNode::Script { stacked: true, .. }
    ));
    assert_eq!(f[4].fallback_text, "αx");
    assert_eq!(f[5].fallback_text, "50%");
}

#[test]
fn invalid_macros_report_original_positions_and_cannot_change_later_content() {
    let prefix = "\\text{中文} + \\newcommand{\\A}{\\missing}\n  ";
    let f = MathFormula::parse_paper(&[
        &format!(r"{prefix}\A"),
        r"\A",
        r"\begin{equation}x\end{equation}",
    ]);
    assert_eq!(f[0].diagnostics[0].offset, prefix.chars().count());
    assert!(!f[1].is_valid());
    assert_eq!(numbers(&f[2]), [Some("(1)")]);
    for bad in [
        r"\newcommand{\A}[1]{#2}\A{x}",
        r"\newcommand{\A}[2]{#1#2}\A{x}",
        r"\newcommand{\A}{1}\newcommand{\A}{2}",
        r"\newcommand{\A}{\B}\newcommand{\B}{\A}\A",
        r"\newcommand{\A}[1]{\A{#1#1}}\A{x}",
        r"\def\foo#2{#2}",
        r"\newcommand{\oops}[3",
    ] {
        assert_eq!(
            MathFormula::parse(bad, true).diagnostics[0].kind,
            MathDiagnosticKind::InvalidMacro,
            "{bad}"
        );
    }
}

#[test]
fn incomplete_rows_and_duplicate_labels_do_not_consume_numbers() {
    let f = MathFormula::parse_paper(&[
        r"\begin{equation}x\label{a}\end{equation}",
        r"\begin{equation}x\label{a}\end{equation}",
        r"\begin{align}x&=y\\",
        r"\begin{equation}b\end{equation}",
        r"\eqref{bad}",
    ]);
    assert!(f[0].is_valid());
    assert!(!f[1].is_valid() && !f[2].is_valid() && !f[4].is_valid());
    assert_eq!(numbers(&f[3]), [Some("(2)")]);
}

#[test]
fn unresolved_reference_does_not_change_other_resolved_numbers() {
    let f = MathFormula::parse_paper(&[
        r"\begin{equation}x=\eqref{absent}\end{equation}",
        r"\begin{equation}y\label{valid}\end{equation}",
        r"\eqref{valid}",
    ]);
    assert_eq!(
        f[0].diagnostics[0].kind,
        MathDiagnosticKind::UnresolvedReference
    );
    assert_eq!(numbers(&f[1]), [Some("(2)")]);
    assert_eq!(f[2].fallback_text, "(2)");
}

#[test]
fn optional_argument_diagnostic_belongs_to_the_call_site() {
    let f = MathFormula::parse_paper(&[r"\newcommand{\A}[1][\missing]{#1}", r"中+\A"]);
    assert_eq!(f[1].diagnostics[0].offset, 2);
}

#[test]
fn bare_rows_keep_tags_references_and_suppression_local() {
    let f = paper(&[
        r"\newcommand{\sq}[1]{#1^2}\[A=\sq{x}+\sq{y}\\B=2xy\notag\\C=A+B\tag{C7}\label{total}\\D=\sqrt{C}\]",
        r"a\tag{1a}\\[4pt]b\tag*{ii}\\c\tag{1c}\\",
        r"\begin{equation}z=\eqref{total}\end{equation}",
    ]);
    assert_eq!(numbers(&f[0]), [None, None, Some("(C7)"), None]);
    assert_eq!(f[0].fallback_text.lines().count(), 4);
    assert_eq!(numbers(&f[1]), [Some("(1a)"), Some("ii"), Some("(1c)")]);
    assert_eq!(numbers(&f[2]), [Some("(1)")]);
    assert_eq!(f[2].fallback_text, "z=(C7)");
    assert!(!MathFormula::parse(r"a\tag{A}\tag{B}\\b", true).is_valid());
}

#[test]
fn bare_breaks_do_not_split_nested_grids_or_escape_the_row_limit() {
    let f = paper(&[r"a\\\begin{bmatrix}1&2\\3&4\end{bmatrix}\\b"]);
    let [MathNode::Matrix { rows, numbers, .. }] = f[0].layout.nodes.as_slice() else {
        panic!()
    };
    assert_eq!(rows.len(), 3);
    assert!(numbers.is_empty());
    assert!(matches!(&rows[1][0],MathNode::Matrix{rows,..} if rows.len()==2));
    let huge = MathFormula::parse(&r"x\\".repeat(4097), true);
    assert_eq!(huge.diagnostics[0].kind, MathDiagnosticKind::TooComplex);
}
