use super::*;
use crate::present::adapter::Model;
use crate::typeset::caps::Playback;

#[test]
fn a_kitty_terminal_gets_kitty_s_adapter_with_its_facts() {
    let mut chosen = Chosen::for_terminal(&Capabilities::kitty(80));
    assert!(matches!(chosen, Chosen::Kitty(_)));
    assert_eq!(chosen.facts().model, Model::Held);
    // The terminal's own, not the default's.
    assert_eq!(chosen.facts().playback, Playback::Terminal);
    assert_eq!(Chosen::default().facts().playback, Playback::None);
    assert!(chosen.holds_images() && chosen.held().is_some());
}
