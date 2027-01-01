//! The state engine: the pager's state, its decisions, and the components
//! and panels that it is made of. It is pure: the loop that reads keys and
//! draws frames is the platform's, in `src/pager/`, and it reaches this
//! part through messages in and effects out.

/// The state of the document on top, borrowing the deck and the base
/// alone, so that the other fields of the state stay free to borrow.
macro_rules! doc {
    ($state:ident) => {
        $crate::session::state::top(&mut $state.deck, &mut $state.base)
    };
}

pub mod animation;
pub(crate) mod areas;
pub(crate) mod arrivals;
pub(crate) mod bands;
pub mod changes;
pub(crate) mod commands;
pub(crate) mod contents_bar;
mod copy_code;
pub(crate) mod deck;
pub(crate) mod document;
pub(crate) mod edit;
pub(crate) mod edition;
pub mod eviction;
pub mod fade;
pub(crate) mod far_pages;
pub mod files;
pub(crate) mod follow;
pub mod frame;
pub(crate) mod go_to;
pub(crate) mod history;
pub(crate) mod layers;
pub(crate) mod links;
pub mod loading;
pub mod look;
pub(crate) mod outline;
pub(crate) mod page_texts;
pub(crate) mod pages;
pub(crate) mod panels;
pub mod plan;
pub(crate) mod polls;
pub mod prompt;
pub(crate) mod reader_place;
pub(crate) mod replaced;
pub(crate) mod rest;
pub(crate) mod reveal;
pub mod search;
pub mod settings;
pub(crate) mod settings_change;
pub mod sidebar;
pub mod sources;
pub mod state;
pub mod status;
pub(crate) mod step;
#[cfg(test)]
mod unlaid;
pub mod view;
pub mod warnings;
