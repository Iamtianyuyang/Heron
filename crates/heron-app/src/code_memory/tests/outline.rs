use super::*;

#[test]
fn parses_line_ranges_and_labels() {
    assert_eq!(parse_line_range("37-50"), Some((37, 50)));
    assert_eq!(parse_line_range("83"), Some((83, 83)));
    assert_eq!(parse_line_range("12-12, 40-42"), Some((12, 12)));
    assert_eq!(parse_line_range("0-1"), None);
    assert_eq!(parse_line_range("9-3"), None);
    assert_eq!(map_label_kind("Function"), Some("function"));
    assert_eq!(map_label_kind("Method"), Some("method"));
    assert_eq!(map_label_kind("Field"), Some("variable"));
    assert_eq!(map_label_kind("Macro"), Some("macro"));
    assert_eq!(map_label_kind("Section"), None);
}

#[test]
fn builds_nesting_depth_parent_and_same_line_siblings() {
    let entries = vec![
        OutlineEntry {
            name: "Widget".into(),
            kind: "class".into(),
            line: 10,
            end_line: 40,
        },
        OutlineEntry {
            name: "width".into(),
            kind: "variable".into(),
            line: 11,
            end_line: 11,
        },
        OutlineEntry {
            name: "height".into(),
            kind: "variable".into(),
            line: 11,
            end_line: 11,
        },
        OutlineEntry {
            name: "draw".into(),
            kind: "method".into(),
            line: 13,
            end_line: 20,
        },
        OutlineEntry {
            name: "helper".into(),
            kind: "function".into(),
            line: 15,
            end_line: 17,
        },
        OutlineEntry {
            name: "close".into(),
            kind: "method".into(),
            line: 22,
            end_line: 30,
        },
        OutlineEntry {
            name: "build".into(),
            kind: "function".into(),
            line: 42,
            end_line: 44,
        },
    ];
    let outline = build_outline(entries, false);
    let shape: Vec<(&str, u32, Option<&str>)> = outline
        .symbols
        .iter()
        .map(|symbol| (symbol.name.as_str(), symbol.depth, symbol.parent.as_deref()))
        .collect();
    assert_eq!(
        shape,
        vec![
            ("Widget", 0, None),
            ("width", 1, Some("Widget")),
            ("height", 1, Some("Widget")),
            ("draw", 1, Some("Widget")),
            ("helper", 2, Some("draw")),
            ("close", 1, Some("Widget")),
            ("build", 0, None),
        ]
    );
}
