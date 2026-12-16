//! The map of the window's areas: the one place that drawing and the
//! mouse both ask which part of the window is what, and the order a key
//! goes in.
//!
//! The window is divided into areas, each with a [`Role`]. The document,
//! the contents bar when it shows, and the status line's row when the window
//! has one, are areas of it, so that drawing them and answering the pointer
//! over them need no second list. [`Docks`] says what is docked besides the
//! document.
//!
//! Which area has the focus is kept apart from the [`Deck`]. The deck is
//! the stack of modals over the window; the focus is which docked area
//! takes keys when no card does. A key goes to the deck first, then to the
//! focused area, and then to the document ([`route`]).
//!
//! `Areas` is made from the window's size and its `Docks`. Its
//! `under` says which area is at a cell, and the cell in that area's own
//! count; drawing the lines and the mouse both ask it.
//!
//! [`route`] gives the order a key goes in: the deck's cards first, then the
//! docked area that has the focus (`State::key_area`, kept apart from the deck,
//! the document by default), then the document. A view over the window is such
//! a card and leaves its keys to the focused area too, as the view has a bar of
//! its own.
//!
//! The wheel, a click and a drag carry their cell and are answered by the area
//! under it. Over the bar the wheel scrolls its list,
//! a click chooses an entry or a fold glyph, a press on its scroll bar pages
//! the list or takes hold of the thumb, and a press on the border starts the
//! drag of its width. On the status line's row, over the bar's columns too, a
//! click is the status line's (a name of the path, or the pill), the
//! vertical wheel goes to the document, and so does the sideways wheel beside
//! the bar; over the bar's columns that one does nothing.

use crate::present::keys::Key;
use crate::present::scene::Area;
use crate::session::deck::{Deck, Routed};

/// What an area of the window is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Role {
    /// The document: the lines of the view.
    #[default]
    Document,
    /// The bar of the document's headings beside it.
    Contents,
    /// The status line's row at the bottom, across the bar's columns too.
    Status,
}

/// What is docked in a window besides the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Docks {
    /// The columns of the contents bar at the left; none when there is no
    /// bar.
    pub(crate) contents: u16,
    /// Whether the window's last row is the status line's.
    pub(crate) status: bool,
}

/// An area of the window and what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Region {
    pub(crate) role: Role,
    pub(crate) area: Area,
}

/// The areas of a window, from the bottom up: where two overlap, the later
/// one is on top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Areas {
    regions: Vec<Region>,
}

/// A cell of the window as the area under it sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Under {
    pub(crate) role: Role,
    /// The cell's column and row counted from the area's own top left
    /// corner, from 1.
    pub(crate) column: usize,
    pub(crate) row: usize,
}

impl Areas {
    /// A map of these areas.
    pub(crate) fn new(regions: Vec<Region>) -> Self {
        Self { regions }
    }

    /// The areas of a window of `window` columns and rows with `docks`: the
    /// status line's row at the bottom when it has one, the contents bar
    /// at the left above it, and the document in the rest.
    pub(crate) fn of(window: (u16, u16), docks: Docks) -> Self {
        let whole = Area::window(window);
        let status = docks.status && whole.rows > 0;
        let above = Area {
            rows: whole.rows - usize::from(status),
            ..whole
        };
        let bar = usize::from(docks.contents.min(window.0));
        let mut regions = Vec::new();
        if bar == 0 {
            regions.push(Region {
                role: Role::Document,
                area: above,
            });
        } else {
            regions.push(Region {
                role: Role::Contents,
                area: Area {
                    columns: bar,
                    ..above
                },
            });
            regions.push(Region {
                role: Role::Document,
                area: Area {
                    column: bar + 1,
                    columns: whole.columns - bar,
                    ..above
                },
            });
        }
        if status {
            regions.push(Region {
                role: Role::Status,
                area: Area {
                    row: whole.rows,
                    rows: 1,
                    ..whole
                },
            });
        }
        Self::new(regions)
    }

    /// The area of `role`, if the window has one.
    pub(crate) fn area(&self, role: Role) -> Option<Area> {
        (self.regions.iter())
            .find(|region| region.role == role)
            .map(|region| region.area)
    }

    /// The area of `role` as its lines are drawn: down to the window's last
    /// row also when the status line has the row, which it draws over what
    /// the lines leave there. The pointer's area, [`Areas::area`], stops above
    /// it. Painting the lines over the smaller area writes other bytes for
    /// the same screen (the presenter then writes the status row on every
    /// repaint), so the drawing keeps what it was.
    pub(crate) fn painted(&self, role: Role) -> Option<Area> {
        let area = self.area(role)?;
        let under_status = role != Role::Status && self.area(Role::Status).is_some();
        Some(Area {
            rows: area.rows + usize::from(under_status),
            ..area
        })
    }

    /// The area at `column` and `row` of the window, from 1, with the cell
    /// in the area's own count; none where no area is.
    pub(crate) fn under(&self, column: usize, row: usize) -> Option<Under> {
        let region = (self.regions.iter().rev()).find(|region| region.area.holds(row, column))?;
        Some(Under {
            role: region.role,
            column: column - region.area.column + 1,
            row: row - region.area.row + 1,
        })
    }
}

/// Where a key goes first.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// A card of the deck is on top, and this is what it answered.
    Deck(Routed),
    /// No card took the key; this docked area has the focus and is offered
    /// it before the document.
    Area(Role),
    /// The document takes the key: no card took it and the document has
    /// the focus.
    Document,
}

/// Gives `key` to the deck, and when the card on top, if any, leaves it to
/// the document, to the area in `focus`. A view over the window is a card
/// that leaves its keys to the document, and it has its own contents bar,
/// so its focused area is offered the key as in the base.
pub(crate) fn route(deck: &mut Deck, focus: Role, key: Key) -> Route {
    match deck.press(key) {
        Routed::Document if focus == Role::Document => Route::Document,
        Routed::Document => Route::Area(focus),
        routed => Route::Deck(routed),
    }
}

#[cfg(test)]
mod tests;
