use image::ImageFormat;

use super::*;
use crate::typeset::caps::{Graphics, KittyGraphics};
use crate::typeset::images::Format;
use crate::typeset::parse::csv::Separator;

fn ghostty() -> Capabilities {
    let mut caps = Capabilities::kitty(80);
    caps.playback = Playback::Redraw;
    caps.graphics = Graphics::Kitty(KittyGraphics {
        terminal: Some("ghostty 1.1.3".into()),
        ..match caps.graphics {
            Graphics::Kitty(kitty) => kitty,
            Graphics::None | Graphics::Sixel(_) | Graphics::Blocks(_) => unreachable!(),
        }
    });
    caps
}

#[test]
fn printed_animations_show_their_first_frame_in_every_terminal() {
    for caps in [Capabilities::kitty(80), ghostty(), Capabilities::ansi(80)] {
        assert_eq!(printing_still(caps).playback, Playback::None);
    }
}

/// A sixel terminal behind tmux, in a pane whose place is known when
/// `placed`.
fn sixel_behind_tmux(placed: bool) -> Capabilities {
    use crate::typeset::caps::{Carrier, PanePlace};
    Capabilities {
        carrier: Carrier {
            place: placed.then_some(PanePlace { row: 1, column: 1 }),
            ..Carrier::tmux()
        },
        ..Capabilities::sixel(80)
    }
}

#[test]
fn printing_through_tmux_draws_blocks_in_place_of_sixel_and_changes_nothing_else() {
    use crate::typeset::caps::{Depth, Group, SixelGraphics};
    let foot = |caps: Capabilities| Capabilities {
        graphics: Graphics::Sixel(SixelGraphics::unknown(Some("foot(1.25.0)".into()))),
        colours: Depth::C256,
        ..caps
    };
    let printed = for_printing(foot(sixel_behind_tmux(true)));
    // Blocks of the terminal's name and the depth it has, with no animation.
    let Graphics::Blocks(blocks) = &printed.graphics else {
        panic!("block graphics: {:?}", printed.graphics);
    };
    assert_eq!(blocks.terminal.as_deref(), Some("foot(1.25.0)"));
    assert_eq!(blocks.colours, Depth::C256);
    assert!(blocks.set.has(Group::Wedge) && !blocks.set.has(Group::Octant));
    assert!(printed.draws_images());
    assert_eq!(printed.playback, Playback::None);
    // Blocks are not fine enough for reading mode.
    assert!(!reading(true, &printed));
    // Without colour, or on the Linux console, there is nothing to draw
    // with: the images show their alt text, as before.
    for caps in [
        Capabilities {
            color: false,
            ..sixel_behind_tmux(true)
        },
        Capabilities {
            console: true,
            ..sixel_behind_tmux(true)
        },
    ] {
        let printed = for_printing(caps);
        assert_eq!(printed.graphics, Graphics::None);
        assert!(!printed.draws_images());
    }
    // Outside tmux, behind a carrier with no place, and on kitty behind
    // tmux, printing draws as the pager does.
    let kitty = Capabilities {
        carrier: sixel_behind_tmux(true).carrier,
        ..Capabilities::kitty(80)
    };
    for caps in [Capabilities::sixel(80), sixel_behind_tmux(false), kitty] {
        assert_eq!(for_printing(caps.clone()), caps);
    }
}

#[test]
fn auto_pages_a_document_longer_than_the_window() {
    assert!(pages(Paging::Auto, true, 25, Some(24)));
    assert!(!pages(Paging::Auto, true, 24, Some(24)));
    // Without a height, nothing tells that it is longer.
    assert!(!pages(Paging::Auto, true, 1000, None));
}

#[test]
fn always_pages_even_a_short_document() {
    assert!(pages(Paging::Always, true, 1, Some(24)));
    assert!(pages(Paging::Always, true, 1, None));
}

#[test]
fn nothing_is_paged_into_a_pipe_or_with_never() {
    for paging in [Paging::Always, Paging::Auto, Paging::Never] {
        assert!(!pages(paging, false, 100, Some(24)), "{paging:?}");
    }
    assert!(!pages(Paging::Never, true, 100, Some(24)));
}

#[test]
fn standard_input_and_the_doctor_report_are_paged_only_when_paging_is_always() {
    assert_eq!(only_always(Paging::Always), Paging::Always);
    assert_eq!(only_always(Paging::Auto), Paging::Never);
    assert_eq!(only_always(Paging::Never), Paging::Never);
}

#[test]
fn printing_wraps_wide_blocks_and_leaves_headings_where_they_are() {
    let mut reading = Reading {
        fonts: std::rc::Rc::new(crate::typeset::reading::Fonts::fixture()),
        wide: Wide::Scroll,
        snap: true,
        zoom: 100,
        pictures: Default::default(),
        glyphs: Default::default(),
    };
    printing(Some(&mut reading));
    assert_eq!(reading.wide, Wide::Wrap);
    assert!(!reading.snap);
    // Without reading mode, there is nothing to change.
    printing(None);
}

#[test]
fn paper_says_whether_the_background_is_dark() {
    let dark = on_page(Capabilities::kitty(80), Some(Paper::Dark));
    assert_eq!(dark.dark_background, Some(true));
    let light = on_page(Capabilities::kitty(80), Some(Paper::Light));
    assert_eq!(light.dark_background, Some(false));
}

#[test]
fn without_paper_the_background_is_left_as_the_terminal_has_it() {
    let caps = Capabilities {
        dark_background: Some(true),
        ..Capabilities::kitty(80)
    };
    assert_eq!(on_page(caps.clone(), None).dark_background, Some(true));
    let unknown = Capabilities {
        dark_background: None,
        ..caps
    };
    assert_eq!(on_page(unknown, None).dark_background, None);
}

#[test]
fn reading_mode_is_shown_when_asked_and_images_are_drawn() {
    assert!(reading(true, &Capabilities::kitty(80)));
    assert!(!reading(true, &Capabilities::ansi(80)));
    assert!(!reading(false, &Capabilities::kitty(80)));
}

#[test]
fn reading_mode_is_left_off_for_tables_and_text_unless_it_is_named() {
    let plain = Files {
        plain: true,
        ..files(Route::One, false, false)
    };
    let document = files(Route::One, false, false);
    assert!(!reading_for(true, false, &plain));
    assert!(reading_for(true, true, &plain));
    assert!(!reading_for(false, true, &plain));
    assert!(reading_for(true, false, &document));
    assert!(!reading_for(false, false, &document));
}

#[test]
fn a_report_is_in_reading_mode_only_when_it_is_named() {
    assert!(reading_for_report(true, true));
    assert!(!reading_for_report(true, false));
    assert!(!reading_for_report(false, true));
    assert!(!reading_for_report(false, false));
}

#[test]
fn reading_mode_that_is_asked_for_but_not_drawn_is_warned_of() {
    let warning = reading_warning(true, &Capabilities::ansi(80)).unwrap();
    assert_eq!(warning.code, Code::ReadingMode);
    let warning = warning.to_string();
    assert!(
        warning.starts_with("reading mode needs pictures"),
        "{warning}"
    );
    assert_eq!(reading_warning(true, &Capabilities::kitty(80)), None);
    // Blocks draw pictures, but not fine enough for text: reading mode is off.
    assert!(reading_warning(true, &Capabilities::blocks(80)).is_some());
    assert_eq!(reading_warning(false, &Capabilities::ansi(80)), None);
}

#[test]
fn paging_is_always_only_with_paging_always_on_a_terminal_that_styles() {
    let styled = Capabilities::ansi(80);
    assert!(opens_surely(Paging::Always, true, &styled));
    assert!(!opens_surely(Paging::Auto, true, &styled));
    assert!(!opens_surely(Paging::Never, true, &styled));
    assert!(!opens_surely(Paging::Always, false, &styled));
    assert!(!opens_surely(
        Paging::Always,
        true,
        &Capabilities::plain(80)
    ));
}

#[test]
fn images_load_after_the_pager_opens_when_the_pager_may_page_them() {
    let kitty = Capabilities::kitty(80);
    for paging in [Paging::Always, Paging::Auto] {
        assert!(
            may_load_later(paging, ImageMode::Auto, true, &kitty),
            "{paging:?}"
        );
    }
    assert!(!may_load_later(Paging::Never, ImageMode::On, true, &kitty));
    assert!(!may_load_later(Paging::Auto, ImageMode::Off, true, &kitty));
    assert!(!may_load_later(Paging::Auto, ImageMode::On, false, &kitty));
    // Without styling, or without images a terminal can draw, there is
    // nothing to load later.
    assert!(!may_load_later(
        Paging::Auto,
        ImageMode::On,
        true,
        &Capabilities::plain(80)
    ));
    assert!(!may_load_later(
        Paging::Auto,
        ImageMode::On,
        true,
        &Capabilities::ansi(80)
    ));
}

#[test]
fn always_pages_without_measuring() {
    assert!(surely_paged(Paging::Always, || panic!("measured")));
}

#[test]
fn auto_pages_when_the_measured_document_is_longer_than_the_window() {
    let measured = |rows, height| move || Measured { rows, height };
    assert!(surely_paged(Paging::Auto, measured(25, Some(24))));
    assert!(!surely_paged(Paging::Auto, measured(24, Some(24))));
    assert!(!surely_paged(Paging::Auto, measured(1000, None)));
}

#[test]
fn never_is_measured_as_auto() {
    // The callers pass no `never` here; this pins what it would do.
    let measured = |rows, height| move || Measured { rows, height };
    assert!(surely_paged(Paging::Never, measured(25, Some(24))));
    assert!(!surely_paged(Paging::Never, measured(24, Some(24))));
}

#[test]
fn images_load_now_unless_the_document_surely_goes_to_the_pager() {
    for initial_load in [InitialLoad::Wait, InitialLoad::Background] {
        assert_eq!(load(false, initial_load), Load::Now, "{initial_load:?}");
    }
}

#[test]
fn images_of_a_surely_paged_document_wait_or_load_later() {
    assert_eq!(load(true, InitialLoad::Wait), Load::Wait);
    assert_eq!(load(true, InitialLoad::Background), Load::Later);
}

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

#[test]
fn one_file_is_shown_alone_and_standard_input_is_its_own_route() {
    assert_eq!(route(&paths(&["a.md"]), false), Route::One);
    assert_eq!(route(&paths(&["-"]), false), Route::Stdin);
    assert_eq!(route(&paths(&["-"]), true), Route::Stdin);
}

#[test]
fn no_file_reads_standard_input_unless_it_is_a_terminal() {
    assert_eq!(route(&[], false), Route::Stdin);
    assert_eq!(route(&[], true), Route::Missing);
}

#[test]
fn several_files_are_shown_one_after_another() {
    assert_eq!(route(&paths(&["a.md", "b.md"]), true), Route::Several);
    assert_eq!(route(&paths(&["a.md", "-"]), false), Route::Several);
}

#[test]
fn standard_input_can_be_given_only_once() {
    assert_eq!(route(&paths(&["-", "-"]), false), Route::RepeatedStdin);
    assert_eq!(
        route(&paths(&["-", "a.md", "-"]), false),
        Route::RepeatedStdin
    );
}

#[test]
fn a_followed_file_is_paged_when_paging_is_auto() {
    for follow in [Follow::On, Follow::Auto] {
        assert_eq!(for_follow(Paging::Auto, follow, true), Paging::Always);
    }
    assert_eq!(for_follow(Paging::Auto, Follow::Off, true), Paging::Auto);
    assert_eq!(for_follow(Paging::Auto, Follow::On, false), Paging::Auto);
}

#[test]
fn following_leaves_other_paging_as_it_is() {
    for paging in [Paging::Always, Paging::Never] {
        assert_eq!(for_follow(paging, Follow::On, true), paging, "{paging:?}");
    }
}

fn files(route: Route, images_only: bool, reloadable: bool) -> Files {
    Files {
        route,
        images_only,
        reloadable,
        text: false,
        plain: false,
    }
}

#[test]
fn reading_mode_is_told_unless_a_bare_file_alone_is_printed() {
    assert!(tells_reading(true, true, false, false));
    assert!(tells_reading(true, true, true, true));
    assert!(tells_reading(true, false, true, false));
    assert!(!tells_reading(true, true, true, false));
    assert!(!tells_reading(false, true, false, true));
}

#[test]
fn a_file_alone_shown_as_text_draws_no_diagrams() {
    let text = Files {
        text: true,
        ..files(Route::One, false, true)
    };
    assert!(!diagrams(true, &text));
    assert!(!diagrams(false, &text));
    // Among several files, there is nothing to load again.
    let several = Files {
        route: Route::Several,
        ..text
    };
    assert!(diagrams(true, &several));
    assert!(diagrams(true, &files(Route::One, false, true)));
}

#[test]
fn several_files_follow_the_setting_whatever_they_are() {
    // Images, diagrams, documents and a mix: the rows decide with auto.
    for images_only in [true, false] {
        let several = files(Route::Several, images_only, false);
        for setting in [Paging::Always, Paging::Auto, Paging::Never] {
            assert_eq!(paging(setting, &several, Follow::On), setting);
        }
    }
}

#[test]
fn standard_input_is_paged_only_when_paging_is_always() {
    let stdin = files(Route::Stdin, false, false);
    assert_eq!(paging(Paging::Auto, &stdin, Follow::On), Paging::Never);
    assert_eq!(paging(Paging::Always, &stdin, Follow::On), Paging::Always);
    assert_eq!(paging(Paging::Never, &stdin, Follow::On), Paging::Never);
}

#[test]
fn an_image_or_a_diagram_alone_is_paged_as_the_setting_says() {
    // An image is taller than the window only with others, so with
    // auto the rows decide.
    for images_only in [true, false] {
        let file = files(Route::One, images_only, false);
        for setting in [Paging::Always, Paging::Auto, Paging::Never] {
            assert_eq!(paging(setting, &file, Follow::On), setting);
        }
    }
}

#[test]
fn a_document_alone_is_paged_when_it_is_followed() {
    let file = files(Route::One, false, true);
    assert_eq!(paging(Paging::Auto, &file, Follow::Auto), Paging::Always);
    assert_eq!(paging(Paging::Auto, &file, Follow::Off), Paging::Auto);
    let pipe = files(Route::One, false, false);
    assert_eq!(paging(Paging::Auto, &pipe, Follow::On), Paging::Auto);
}

#[test]
fn the_settings_warnings_are_left_out_only_for_an_image_alone_that_is_printed() {
    let image = files(Route::One, true, false);
    assert!(!tells_warnings(&image, false));
    assert!(tells_warnings(&image, true));
    let images = files(Route::Several, true, false);
    assert!(tells_warnings(&images, false));
    let document = files(Route::One, false, true);
    assert!(tells_warnings(&document, false));
}

#[test]
fn images_and_diagrams_are_shown_on_their_own() {
    assert!(shown_alone(Input::Diagram("mermaid")));
    assert!(shown_alone(Input::Diagram("math")));
    assert!(shown_alone(Input::Image(Format::Svg)));
    assert!(shown_alone(Input::Image(Format::Detect)));
    assert!(shown_alone(Input::Image(Format::Raster(ImageFormat::Png))));
    assert!(!shown_alone(Input::Markdown));
    assert!(!shown_alone(Input::Table(Separator::Comma)));
    assert!(!shown_alone(Input::Text));
}

#[test]
fn a_file_or_standard_input_is_alone_and_several_files_are_not() {
    assert!(Route::One.is_alone());
    assert!(Route::Stdin.is_alone());
    assert!(!Route::Several.is_alone());
}

#[test]
fn auto_pages_every_route_but_standard_input_behind_tmux_with_sixel() {
    let placed = sixel_behind_tmux(true);
    for route in [Route::One, Route::Several] {
        assert_eq!(
            for_placed_sixel(Paging::Auto, route, &placed, ImageMode::Auto, true),
            Paging::Always,
            "{route:?}"
        );
    }
    // Standard input keeps `only_always`, which `auto` makes never.
    assert_eq!(
        for_placed_sixel(Paging::Auto, Route::Stdin, &placed, ImageMode::Auto, true),
        Paging::Auto
    );
    assert_eq!(
        only_always(for_placed_sixel(
            Paging::Auto,
            Route::Stdin,
            &placed,
            ImageMode::Auto,
            true
        )),
        Paging::Never
    );
}

#[test]
fn auto_pages_as_before_where_sixel_is_not_placed_through_tmux() {
    use crate::typeset::caps::{Carrier, PanePlace};
    let kitty = Capabilities {
        carrier: Carrier {
            place: Some(PanePlace { row: 1, column: 1 }),
            ..Carrier::tmux()
        },
        ..Capabilities::kitty(80)
    };
    for caps in [
        Capabilities::sixel(80),
        sixel_behind_tmux(false),
        kitty,
        Capabilities::kitty(80),
    ] {
        assert_eq!(
            for_placed_sixel(Paging::Auto, Route::One, &caps, ImageMode::Auto, true),
            Paging::Auto
        );
    }
}

#[test]
fn never_and_always_stay_as_they_are_behind_tmux_with_sixel() {
    let placed = sixel_behind_tmux(true);
    for route in [Route::One, Route::Several, Route::Stdin] {
        for paging in [Paging::Never, Paging::Always] {
            assert_eq!(
                for_placed_sixel(paging, route, &placed, ImageMode::Auto, true),
                paging
            );
        }
    }
}

#[test]
fn the_print_gate_and_the_paging_rule_agree() {
    // Wherever the rule pages, printing would draw no sixel (it draws
    // blocks); so a run that pages always draws it, and one that prints
    // never has it to draw.
    let placed = sixel_behind_tmux(true);
    for (paging, pages_for_sure) in [
        (Paging::Auto, true),
        (Paging::Always, true),
        (Paging::Never, false),
    ] {
        let paged = for_placed_sixel(paging, Route::One, &placed, ImageMode::Auto, true);
        assert_eq!(paged != Paging::Never, pages_for_sure, "{paging:?}");
        let caps = for_output(paged != Paging::Never, placed.clone());
        assert_eq!(caps.sixel_through_carrier(), pages_for_sure, "{paging:?}");
    }
}

#[test]
fn auto_prints_behind_tmux_with_sixel_when_keys_cannot_be_read_and_images_are_auto() {
    let placed = sixel_behind_tmux(true);
    for route in [Route::One, Route::Several] {
        // The pager could not open, so printed it is, with blocks.
        let paging = for_placed_sixel(Paging::Auto, route, &placed, ImageMode::Auto, false);
        assert_eq!(paging, Paging::Never, "{route:?}");
        let printed = for_output(paging != Paging::Never, placed.clone());
        assert!(!printed.sixel_through_carrier());
        assert_eq!(printed.graphics.name(), "blocks");
        // `--images` and `images = true` force the pictures, blank cells too.
        for (paging, images) in [
            (Paging::Auto, ImageMode::On),
            (Paging::Always, ImageMode::On),
        ] {
            let chosen = for_placed_sixel(paging, route, &placed, images, false);
            assert_eq!(chosen, Paging::Always, "{route:?} {paging:?} {images:?}");
        }
        // `-p` prints blocks too; the caller tells why.
        let chosen = for_placed_sixel(Paging::Always, route, &placed, ImageMode::Auto, false);
        assert_eq!(chosen, Paging::Never, "{route:?}");
        let chosen = for_placed_sixel(Paging::Always, route, &placed, ImageMode::Auto, true);
        assert_eq!(chosen, Paging::Always, "{route:?}");
        // `--no-images` has no picture to place: it pages as on master,
        // with or without keys.
        for keys in [true, false] {
            let chosen = for_placed_sixel(Paging::Auto, route, &placed, ImageMode::Off, keys);
            assert_eq!(chosen, Paging::Auto, "{route:?} {keys}");
        }
    }
    // `-p` on standard input prints alt text too; with keys it pages.
    let chosen = for_placed_sixel(
        Paging::Always,
        Route::Stdin,
        &placed,
        ImageMode::Auto,
        false,
    );
    assert_eq!(chosen, Paging::Never);
    let chosen = for_placed_sixel(Paging::Always, Route::Stdin, &placed, ImageMode::Auto, true);
    assert_eq!(chosen, Paging::Always);
    // Standard input keeps its rule either way.
    let stdin = for_placed_sixel(Paging::Auto, Route::Stdin, &placed, ImageMode::Auto, false);
    assert_eq!(stdin, Paging::Auto);
}

#[test]
fn other_terminals_page_as_before_whether_or_not_keys_can_be_read() {
    for caps in [
        Capabilities::sixel(80),
        sixel_behind_tmux(false),
        Capabilities::kitty(80),
    ] {
        for images in [ImageMode::Auto, ImageMode::On, ImageMode::Off] {
            for keys in [true, false] {
                let paging = for_placed_sixel(Paging::Auto, Route::One, &caps, images, keys);
                assert_eq!(paging, Paging::Auto, "{images:?} {keys}");
            }
        }
    }
}

#[test]
fn reading_mode_is_shown_where_the_terminal_draws_fine_pictures() {
    // Kitty and sixel draw the pictures reading mode is made of; without
    // images it is not shown, and says why when it was asked for.
    for caps in [Capabilities::kitty(80), Capabilities::sixel(80)] {
        assert!(reading(true, &caps));
        assert!(!reading(false, &caps));
        assert!(reading_warning(true, &caps).is_none());
    }
    let ansi = Capabilities::ansi(80);
    assert!(!reading(true, &ansi));
    assert!(reading_warning(true, &ansi).is_some());
    assert!(reading_warning(false, &ansi).is_none());
}
