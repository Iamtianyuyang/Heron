use super::commands::Item;
use super::view::highlighted;
use super::{Side, Target};

#[test]
fn emphasis_follows_real_focus_or_the_current_primary_action() {
    assert!(!highlighted(Item::Sticky, Target::Selection, None, false));
    assert!(!highlighted(
        Item::Cycle {
            current: 1,
            count: 2,
            next: 3,
        },
        Target::Paper,
        None,
        false,
    ));
    assert!(!highlighted(Item::SaveCode, Target::Selection, None, false));
    assert!(highlighted(Item::SavePaper, Target::Draft, None, false));
    assert!(highlighted(
        Item::Exit(Some(Side::Top)),
        Target::Paper,
        Some(Side::Top),
        false,
    ));
    assert!(!highlighted(
        Item::Exit(Some(Side::Bottom)),
        Target::Paper,
        Some(Side::Top),
        false,
    ));
    assert!(highlighted(Item::Sticky, Target::Selection, None, true));
}

#[test]
fn danger_actions_form_a_stable_trailing_group() {
    for item in [
        Item::Disconnect,
        Item::Unpair,
        Item::RemoveCode,
        Item::PortDelete,
        Item::StickyDelete,
    ] {
        assert!(
            item.dangerous(),
            "{item:?} must remain in the trailing group"
        );
    }
    for item in [
        Item::Note,
        Item::Deselect,
        Item::StickyEdit,
        Item::Replace,
        Item::PortAuto,
    ] {
        assert!(!item.dangerous(), "{item:?} must stay with safe actions");
    }
    assert_eq!(
        Item::group_danger_last(vec![
            Item::Disconnect,
            Item::Note,
            Item::StickyDelete,
            Item::Deselect,
            Item::Unpair,
        ]),
        vec![
            Item::Note,
            Item::Deselect,
            Item::Disconnect,
            Item::StickyDelete,
            Item::Unpair,
        ]
    );
}
