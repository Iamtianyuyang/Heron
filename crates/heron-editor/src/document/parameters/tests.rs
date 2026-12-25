use super::*;

fn document(text: &str) -> EditorDocument {
    EditorDocument::from_bytes(text.as_bytes()).unwrap()
}

fn anchor(line: u32, left: u32, right: u32, text: &str) -> CodeAnchor {
    CodeAnchor {
        path: "code/model.py".into(),
        symbol: None,
        language: None,
        start: line,
        end: line,
        start_column: Some(left),
        end_column: Some(right),
        snippet: text.into(),
        hash: hash_bytes(text.trim().as_bytes()),
    }
}

fn span(line: usize, start: usize, end: usize) -> TextRange {
    TextRange {
        start: Position {
            line,
            column: start,
        },
        end: Position { line, column: end },
    }
}

#[test]
fn parameter_numbers_follow_registry_order_and_reuse_first_tone_per_occurrence() {
    let editor = document("T = t + t\r\nT = t + t\n");
    let first = anchor(1, 5, 6, "t");
    let second = anchor(1, 9, 10, "t");
    let through_break = anchor(1, 9, 1, "t");
    let other_line = anchor(2, 5, 6, "t");
    let start = anchor(1, 1, 2, "T");
    let pairs = ParameterPairs::resolve(
        &editor,
        [
            (9, &first, 2),
            (3, &first, 1),
            (7, &second, 3),
            (8, &through_break, 5),
            (1, &other_line, 6),
            (5, &start, 1),
        ],
    );
    assert_eq!(
        pairs.get(9),
        Some(ParameterMark {
            number: 1,
            tone: 2,
            range: span(0, 4, 5)
        })
    );
    assert_eq!(pairs.get(3), pairs.get(9));
    assert_eq!(pairs.get(7).unwrap().number, 2);
    assert_eq!(pairs.get(8), pairs.get(7));
    assert_eq!(pairs.get(1).unwrap().number, 3);
    assert_eq!(pairs.get(5).unwrap().number, 4);
}

#[test]
fn parameter_whole_lines_and_multiline_keep_wires_unless_explicitly_named() {
    let editor = document("T = t + t\r\n变量\n");
    let line = anchor(1, 1, 10, "T = t + t");
    let through_break = anchor(1, 1, 1, "T = t + t");
    let unselected = CodeAnchor {
        start_column: None,
        end_column: None,
        ..line.clone()
    };
    let multiline = CodeAnchor {
        end: 2,
        ..anchor(1, 5, 3, "t + t\n变量")
    };
    let word = anchor(2, 1, 3, "变量");
    let symbol = CodeAnchor {
        symbol: Some("变量".into()),
        ..word.clone()
    };
    let pairs = ParameterPairs::resolve(
        &editor,
        [
            (0, &line, 0),
            (1, &through_break, 0),
            (2, &unselected, 0),
            (3, &multiline, 0),
            (4, &word, 0),
            (5, &symbol, 4),
        ],
    );
    for index in 0..5 {
        assert_eq!(pairs.get(index), None);
        assert!(!pairs.is_stale(index));
    }
    assert_eq!(
        pairs.get(5),
        Some(ParameterMark {
            number: 1,
            tone: 4,
            range: span(1, 0, 2)
        })
    );
}

#[test]
fn parameter_utf16_columns_round_trip_unicode_and_reject_split_surrogates() {
    let mut editor = document("😀\r\n😀变量 = 𝛼\r\n");
    let variable = anchor(2, 3, 5, "变量");
    let math = anchor(2, 8, 1, "𝛼");
    let split = anchor(2, 2, 4, "😀");
    let pairs =
        ParameterPairs::resolve(&editor, [(0, &variable, 1), (1, &math, 2), (2, &split, 3)]);
    for (index, range, text) in [(0, span(1, 1, 3), "变量"), (1, span(1, 6, 7), "𝛼")] {
        assert_eq!(pairs.get(index).unwrap().range, range);
        editor.set_selection(range).unwrap();
        assert_eq!(editor.selected_text().unwrap(), text);
        assert!(editor.is_identifier(range));
    }
    assert!(pairs.is_stale(2));
}

#[test]
fn parameter_preview_preserves_the_full_utf16_span_and_whole_line_wires() {
    for prefix_bytes in 3997..=4000 {
        let selected = format!("\u{3000}{}😀变量\u{3000}", "x".repeat(prefix_bytes - 3));
        let editor = document(&format!("🚀{selected}!\r\n{selected}\r\n"));
        let width = selected.encode_utf16().count() as u32;
        let mut inline = anchor(1, 3, 3 + width, &selected);
        inline.snippet.truncate(selected.floor_char_boundary(4000));
        assert_eq!(inline.snippet.len(), prefix_bytes);
        let mut whole = anchor(2, 1, 1, &selected);
        whole.snippet.clone_from(&inline.snippet);
        let pairs = ParameterPairs::resolve(&editor, [(0, &whole, 1), (1, &inline, 2)]);
        assert!(!pairs.is_stale(0));
        assert!(pairs.get(0).is_none());
        let mark = pairs.get(1).unwrap();
        assert_eq!(mark.number, 1);
        assert_eq!(mark.range, span(0, 1, 1 + selected.chars().count()));
    }
}

#[test]
fn parameter_preview_rejects_changed_tail_shorter_prefix_and_incomplete_symbol() {
    let selected = "x".repeat(4001);
    let editor = document(&format!("{selected}!"));
    let mut valid = anchor(1, 1, 4002, &selected);
    valid.snippet.truncate(4000);
    let mut shorter = valid.clone();
    shorter.snippet.pop();
    let mut named = valid.clone();
    named.symbol = Some(valid.snippet.clone());
    let pairs =
        ParameterPairs::resolve(&editor, [(0, &valid, 1), (1, &shorter, 1), (2, &named, 1)]);
    assert!(pairs.get(0).is_some());
    assert!(pairs.is_stale(1));
    assert!(pairs.is_stale(2));
    let changed = document(&format!("{}y!", valid.snippet));
    assert!(ParameterPairs::resolve(&changed, [(0, &valid, 1)]).is_stale(0));
}

#[test]
fn parameter_stale_malformed_hash_and_dirty_edits_never_jump_to_a_different_occurrence() {
    let mut editor = document("v = t + t\n");
    let valid = anchor(1, 5, 6, "t");
    let stale = [
        anchor(1, 1, 2, "t"),
        anchor(1, 9, 10, "v"),
        anchor(1, 0, 2, "t"),
        anchor(2, 1, 1, "t"),
        anchor(1, 6, 7, " "),
        anchor(1, 5, 400, "t"),
        CodeAnchor {
            hash: hash_bytes(b"v"),
            ..valid.clone()
        },
        CodeAnchor {
            end_column: None,
            ..valid.clone()
        },
    ];
    let pairs = ParameterPairs::resolve(
        &editor,
        stale
            .iter()
            .enumerate()
            .map(|(index, code)| (index, code, 0)),
    );
    for index in 0..stale.len() {
        assert_eq!(pairs.get(index), None);
        assert!(pairs.is_stale(index));
    }
    editor
        .insert_at(Position { line: 1, column: 0 }, "# draft")
        .unwrap();
    assert!(ParameterPairs::resolve(&editor, [(0, &valid, 0)]).is_stale(0));
    editor.undo().unwrap();
    assert!(ParameterPairs::resolve(&editor, [(0, &valid, 0)])
        .get(0)
        .is_some());
}

#[test]
fn parameter_identifier_picks_unicode_continuations_and_restores_legacy_line_ends() {
    let editor = document("🚀参数\u{301}\r\nx² = $a\u{200c}b\u{200d}c\n");
    let complete = span(0, 1, 4);
    for column in 1..4 {
        assert_eq!(
            editor.identifier_at(Position { line: 0, column }),
            Some(complete)
        );
    }
    assert!(editor.is_identifier(complete));
    assert!(!editor.is_identifier(span(0, 1, 3)));
    assert_eq!(
        editor.identifier_at(Position { line: 1, column: 0 }),
        Some(span(1, 0, 1))
    );
    assert_eq!(editor.identifier_at(Position { line: 1, column: 1 }), None);
    assert!(editor.is_identifier(span(1, 5, 11)));
    let named = CodeAnchor {
        symbol: Some("参数\u{301}".into()),
        ..anchor(1, 3, 1, "参数\u{301}")
    };
    let partial = CodeAnchor {
        symbol: Some("参数".into()),
        ..anchor(1, 3, 5, "参数")
    };
    let pairs = ParameterPairs::resolve(&editor, [(0, &named, 3), (1, &partial, 4)]);
    assert_eq!(pairs.get(0).unwrap().range, complete);
    assert!(pairs.is_stale(1));
}

#[test]
fn parameter_identifier_picks_a_complete_name_and_rejects_symbol_substrings() {
    let editor = document("$数_2 = 123abc + t0");
    assert_eq!(
        editor.identifier_at(Position { line: 0, column: 2 }),
        Some(span(0, 0, 4))
    );
    for column in [4, 5, 7, 9, 10, 13, 18, 150] {
        assert_eq!(editor.identifier_at(Position { line: 0, column }), None);
    }
    assert!(!editor.is_identifier(span(0, 1, 4)));
    assert!(!editor.is_identifier(span(0, 16, 17)));
    let partial = anchor(1, 17, 18, "t");
    let named = CodeAnchor {
        symbol: Some("t".into()),
        ..partial.clone()
    };
    let pairs = ParameterPairs::resolve(&editor, [(0, &partial, 0), (1, &named, 0)]);
    assert!(pairs.get(0).is_some());
    assert!(pairs.is_stale(1));
}
