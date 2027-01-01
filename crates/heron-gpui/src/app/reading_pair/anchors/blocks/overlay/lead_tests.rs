use super::place_lead_rows;

#[test]
fn leads_stack_apart_and_stay_in_the_gap() {
    let rows = place_lead_rows(&[190., 195., 60.], 60., 200., 16.);
    assert_eq!(rows, vec![184., 200., 60.]);
    assert!(rows.iter().all(|y| *y >= 60. && *y <= 200.));
    assert!((rows[0] - rows[1]).abs() >= 15.9);
}
