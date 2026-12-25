use super::*;

#[test]
fn visible_rows_stagger_once_and_do_not_restart_on_scroll_or_filter() {
    let mut entrance = Entrance::default();
    let start = Instant::now();
    let rows = [ElementId::from("first"), ElementId::from("second")];
    assert_eq!(entrance.advance(&[], start, true), [1.; ROW_LIMIT]);
    assert_eq!(entrance.advance(&rows, start, true)[0], 0.);
    let early = entrance.advance(&rows, start + ROW_DELAY, true);
    assert!(early[0] > 0. && early[0] < 1.);
    assert_eq!(early[1], 0.);
    let next = start + ROW_DELAY * 2;
    assert_eq!(entrance.advance(&rows[1..], next, true), [1.; ROW_LIMIT]);
    assert_eq!(entrance.advance(&rows, next, true), [1.; ROW_LIMIT]);
    assert!(entrance.done);
}

#[test]
fn only_eight_rows_contribute_to_the_deadline_and_reduction_finishes_early() {
    let rows: Vec<ElementId> = (0usize..80).map(ElementId::from).collect();
    let start = Instant::now();
    for animate in [true, false] {
        let mut entrance = Entrance::default();
        entrance.advance(&rows, start, true);
        let end = if animate {
            start + ROW_DURATION + ROW_DELAY * 7
        } else {
            start
        };
        assert_eq!(entrance.advance(&rows, end, animate), [1.; ROW_LIMIT]);
        assert!(entrance.done);
        assert_eq!(entrance.advance(&rows, end, true), [1.; ROW_LIMIT]);
    }
}
