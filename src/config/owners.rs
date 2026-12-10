//! What each owner's settings are, built from the resolved settings.
//!
//! The pager's share is `Settings::pager`; the owner reads one value in place
//! of the fields it needs from `Settings`.

use super::registry::Settings;
use crate::session::animation::Pacing;
use crate::session::settings::PagerSettings;

impl Settings {
    /// What the settings ask of the pager's state engine.
    pub fn pager(&self) -> PagerSettings {
        PagerSettings {
            case: self.search_case,
            follow: self.follow,
            jump: self.follow_jump,
            sidebar: self.toc.visibility(),
            toc_preview: self.toc_preview,
            sticky_header: self.sticky_header,
            animation: Pacing::new(self.animation_plays),
            background_offset: self.background_offset,
        }
    }
}
