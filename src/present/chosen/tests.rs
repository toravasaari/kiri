use super::*;
use crate::present::adapter::Model;

#[test]
fn a_kitty_terminal_gets_kitty_s_adapter_with_its_facts() {
    let mut chosen = Chosen::for_terminal(&Capabilities::kitty(80), Sending::default());
    assert!(matches!(chosen, Chosen::Kitty(_)));
    assert_eq!(chosen.facts().model, Model::Held);
    assert!(chosen.holds_images() && chosen.held().is_some());
}

#[test]
fn a_terminal_that_draws_sixel_gets_sixel_s_adapter_which_holds_nothing() {
    let mut chosen = Chosen::for_terminal(&Capabilities::sixel(80), Sending::default());
    assert!(matches!(chosen, Chosen::Sixel(_)));
    assert_eq!(chosen.facts().model, Model::Inline);
    assert!(!chosen.holds_images() && chosen.held().is_none());
}

#[test]
fn sixel_behind_tmux_at_the_pane_s_place_gets_sixel_s_adapter() {
    let behind = Capabilities {
        carrier: crate::typeset::caps::Carrier::tmux_at(2, 41),
        ..Capabilities::sixel(80)
    };
    let chosen = Chosen::for_terminal(&behind, Sending::default());
    assert!(matches!(chosen, Chosen::Sixel(_)));
    // It draws again what tmux drops while the pane is hidden.
    assert!(chosen.facts().redraws_on_focus);
}

#[test]
fn sixel_behind_tmux_without_a_place_and_no_graphics_get_kitty_s_adapter() {
    // No image is drawn on either, and the guards of what is held answer
    // as they did before the adapters: true wherever sixel is not drawn.
    let behind = Capabilities {
        carrier: crate::typeset::caps::Carrier::tmux(),
        ..Capabilities::sixel(80)
    };
    let none = Capabilities {
        graphics: Graphics::None,
        ..Capabilities::sixel(80)
    };
    for caps in [behind, none] {
        let chosen = Chosen::for_terminal(&caps, Sending::default());
        assert!(matches!(chosen, Chosen::Kitty(_)), "{caps:?}");
        assert!(chosen.holds_images());
    }
}

#[test]
fn the_placed_adapter_is_reached_through_the_chosen_one() {
    use crate::present::adapter::Drawing;
    let mut chosen = Chosen::Placed(Placed::new(Sending::default()));
    assert_eq!(chosen.facts(), Placed::new(Sending::default()).facts());
    assert_eq!(chosen.facts().drawing, Drawing::Pixels);
    assert!(chosen.holds_images() && chosen.held().is_some());
    // What a row keeps back comes through it.
    assert!(chosen.take_kept().is_empty());
}

#[test]
fn images_placed_without_placeholders_get_the_placed_adapter_but_never_behind_tmux() {
    use crate::typeset::caps::Carrier;
    let placed = Capabilities {
        graphics: Graphics::kitty_placed(),
        ..Capabilities::kitty(80)
    };
    assert!(matches!(
        Chosen::for_terminal(&placed, Sending::default()),
        Chosen::Placed(_)
    ));
    assert!(matches!(
        Chosen::for_terminal(&Capabilities::kitty(80), Sending::default()),
        Chosen::Kitty(_)
    ));
    let behind = Capabilities {
        carrier: Carrier::tmux(),
        ..placed
    };
    assert!(matches!(
        Chosen::for_terminal(&behind, Sending::default()),
        Chosen::Kitty(_)
    ));
}

#[test]
fn a_terminal_that_shows_pictures_in_blocks_gets_the_block_adapter_which_holds_nothing() {
    use crate::present::adapter::Drawing;
    let mut chosen = Chosen::for_terminal(&Capabilities::blocks(80), Sending::default());
    assert!(matches!(chosen, Chosen::Blocks(_)));
    let facts = chosen.facts();
    assert_eq!(
        (facts.model, facts.drawing),
        (Model::Inline, Drawing::Cells)
    );
    assert!(!chosen.holds_images() && chosen.held().is_none());
    // Without colour no picture is drawn, but the adapter is still blocks.
    let no_colour = Capabilities {
        color: false,
        ..Capabilities::blocks(80)
    };
    assert!(matches!(
        Chosen::for_terminal(&no_colour, Sending::default()),
        Chosen::Blocks(_)
    ));
}
