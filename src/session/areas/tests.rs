use super::*;
use crate::session::deck::Card;
use crate::session::prompt::Prompt;

/// A sidebar 30 columns wide and a document beside it, in a window of 100
/// columns and 20 rows, the last row being the status line's.
fn side_by_side() -> Areas {
    Areas::new(vec![
        Region {
            role: Role::Contents,
            area: Area {
                column: 1,
                row: 1,
                columns: 30,
                rows: 19,
            },
        },
        Region {
            role: Role::Document,
            area: Area {
                column: 31,
                row: 1,
                columns: 70,
                rows: 19,
            },
        },
    ])
}

#[test]
fn the_pointer_in_the_sidebar_is_answered_by_the_sidebar() {
    let map = side_by_side();
    assert_eq!(
        map.under(5, 3),
        Some(Under {
            role: Role::Contents,
            column: 5,
            row: 3
        })
    );
    assert_eq!(
        map.under(30, 19).map(|under| under.role),
        Some(Role::Contents)
    );
}

#[test]
fn the_pointer_in_the_document_gets_the_column_in_the_documents_area() {
    let map = side_by_side();
    assert_eq!(
        map.under(31, 1),
        Some(Under {
            role: Role::Document,
            column: 1,
            row: 1
        })
    );
    assert_eq!(
        map.under(45, 7),
        Some(Under {
            role: Role::Document,
            column: 15,
            row: 7
        })
    );
}

#[test]
fn the_pointer_outside_every_area_is_answered_by_none() {
    let map = side_by_side();
    // The status line's row, and the columns past the window.
    assert_eq!(map.under(5, 20), None);
    assert_eq!(map.under(101, 3), None);
    assert_eq!(map.under(0, 3), None);
}

#[test]
fn the_area_of_a_role_is_found() {
    let map = side_by_side();
    assert_eq!(map.area(Role::Contents).map(|area| area.columns), Some(30));
    assert_eq!(map.area(Role::Document).map(|area| area.column), Some(31));
}

#[test]
fn the_map_of_a_window_is_the_document_over_all_of_it() {
    let map = Areas::of((80, 24), Docks::default());
    assert_eq!(
        map,
        Areas::new(vec![Region {
            role: Role::Document,
            area: Area::window((80, 24)),
        }])
    );
    assert_eq!(
        map.under(80, 24),
        Some(Under {
            role: Role::Document,
            column: 80,
            row: 24
        })
    );
}

#[test]
fn the_map_of_a_window_with_a_bar_is_the_bar_and_the_document_in_the_rest() {
    let map = Areas::of(
        (120, 24),
        Docks {
            contents: 30,
            status: false,
        },
    );
    assert_eq!(
        map,
        Areas::new(vec![
            Region {
                role: Role::Contents,
                area: Area {
                    column: 1,
                    row: 1,
                    columns: 30,
                    rows: 24,
                },
            },
            Region {
                role: Role::Document,
                area: Area {
                    column: 31,
                    row: 1,
                    columns: 90,
                    rows: 24,
                },
            },
        ])
    );
    let under = |column| map.under(column, 5).map(|under| (under.role, under.column));
    assert_eq!(under(30), Some((Role::Contents, 30)));
    assert_eq!(under(31), Some((Role::Document, 1)));
    assert_eq!(under(120), Some((Role::Document, 90)));
}

#[test]
fn the_status_row_is_the_last_area_across_the_bar_and_the_document_stops_above_it() {
    let map = Areas::of(
        (120, 24),
        Docks {
            contents: 30,
            status: true,
        },
    );
    let under = |column, row| map.under(column, row).map(|under| (under.role, under.row));
    assert_eq!(under(5, 23), Some((Role::Contents, 23)));
    assert_eq!(under(5, 24), Some((Role::Status, 1)));
    assert_eq!(under(30, 24), Some((Role::Status, 1)));
    assert_eq!(under(60, 23), Some((Role::Document, 23)));
    assert_eq!(under(60, 24), Some((Role::Status, 1)));
    assert_eq!(map.area(Role::Document).map(|area| area.rows), Some(23));
    assert_eq!(map.area(Role::Contents).map(|area| area.rows), Some(23));
    let status = map.area(Role::Status).unwrap();
    assert_eq!((status.row, status.rows, status.columns), (24, 1, 120));
}

#[test]
fn the_lines_are_painted_down_to_the_status_row_and_the_pointers_areas_stop_above_it() {
    let docks = Docks {
        contents: 30,
        status: true,
    };
    let map = Areas::of((120, 24), docks);
    for role in [Role::Document, Role::Contents] {
        assert_eq!(map.painted(role).map(|area| area.rows), Some(24));
    }
    let bare = Areas::of(
        (120, 24),
        Docks {
            status: false,
            ..docks
        },
    );
    assert_eq!(bare.painted(Role::Document), bare.area(Role::Document));
    assert_eq!(
        map.painted(Role::Status),
        Some(map.area(Role::Status).unwrap())
    );
}

#[test]
fn a_window_with_a_status_row_and_no_bar_has_the_document_above_it() {
    let map = Areas::of(
        (80, 24),
        Docks {
            contents: 0,
            status: true,
        },
    );
    assert_eq!(map.area(Role::Contents), None);
    assert_eq!(map.area(Role::Document).map(|area| area.rows), Some(23));
    assert_eq!(map.under(1, 24).map(|under| under.role), Some(Role::Status));
}

#[test]
fn a_window_with_no_status_row_has_no_status_area_and_the_bar_keeps_its_last_row() {
    let map = Areas::of(
        (120, 24),
        Docks {
            contents: 30,
            status: false,
        },
    );
    assert_eq!(map.area(Role::Status), None);
    assert_eq!(
        map.under(5, 24).map(|under| under.role),
        Some(Role::Contents)
    );
}

#[test]
fn a_key_goes_to_the_focused_area_when_no_card_is_open() {
    let mut deck = Deck::default();
    assert_eq!(
        route(&mut deck, Role::Contents, Key::Char('j')),
        Route::Area(Role::Contents)
    );
}

#[test]
fn a_key_goes_to_the_document_when_it_has_the_focus() {
    let mut deck = Deck::default();
    assert_eq!(
        route(&mut deck, Role::Document, Key::Char('j')),
        Route::Document
    );
}

#[test]
fn a_card_of_the_deck_takes_the_key_before_the_focused_area() {
    let mut deck = Deck::default();
    deck.open(Card::Prompt(Prompt::default()));
    assert_eq!(
        route(&mut deck, Role::Contents, Key::Char('j')),
        Route::Deck(Routed::Taken)
    );
}

#[test]
fn a_document_card_on_top_leaves_the_key_to_the_focused_area() {
    let mut state = crate::session::state::State::new(crate::session::settings::SearchCase::Smart);
    state.push_view(
        crate::session::sources::ViewId::BASE,
        Vec::new(),
        std::time::Instant::now(),
    );
    assert!(matches!(state.deck.top(), Some(Card::Document(_))));
    // A view over the window has a bar of its own, so its focused area is
    // offered the key as in the base.
    assert_eq!(
        route(&mut state.deck, Role::Contents, Key::Char('j')),
        Route::Area(Role::Contents)
    );
    assert_eq!(
        route(&mut state.deck, Role::Document, Key::Char('j')),
        Route::Document
    );
}
