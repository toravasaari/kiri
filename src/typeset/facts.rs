//! What kiri knows of particular terminals by their name, in one table beside
//! the capabilities.
//!
//! The capabilities (`caps.rs`) are what a terminal answered or what the
//! environment tells. A fact here is something kiri knows about terminals by
//! their name, from a measurement or from their source, that no query tells:
//! each fact has the terminals it holds for and one sentence on why. A
//! terminal the table does not name gets the general path, so a terminal that
//! is not listed behaves as before the fact existed, with one exception: on
//! the placed path (kitty's graphics protocol for a terminal that rejects
//! Unicode placeholders), a terminal the table does not name is treated as
//! kitty is, with no limit of its own on what it stores and its images kept over a
//! resize, until it is measured.
//!
//! The name is the terminal's answer to the version query, such as
//! `kitty(0.47.1)`, `ghostty 1.1.3-1.fc43` or `XTerm(407)`.
//!
//! The facts are: Unicode placeholders by version, a placeholder's position
//! taken from its left, an animation shown as its first frame, the screen
//! scrolling right, an image under cells shown late, tmux answering first,
//! tmux buffering an application's synchronized update itself, erased cells
//! keeping the pixels of a sixel under them, and a sixel growing to whole
//! bands of six pixels with the cursor moved below that height, a terminal
//! that stops storing images past a limit without a word, one that lets go
//! of its images on a resize, and, one fact for each, the groups of block
//! characters above half blocks and quadrants that a terminal draws itself: eighths, sextants, wedges and octants
//! (`block_set` puts them together, `block_why` says why).
//! Callers ask `holds(fact, name)` with the name from the version answer; a
//! fact about a carrier, such as tmux, is asked of the carrier's name the
//! same way, as the carrier is one of the terminals the table names.

use super::caps::{Group, Set};

/// A thing kiri knows about some terminals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fact {
    /// The terminal has the graphics protocol's Unicode placeholders.
    UnicodePlaceholders,
    /// A placeholder's missing row, column and high byte may be left out;
    /// the terminal takes them from the placeholder on its left.
    PositionFromTheLeft,
    /// The terminal shows only the first frame of an animated image, so
    /// kiri sends it the frames one after the other.
    FirstFrameOnly,
    /// The terminal scrolls its screen right for a shifted frame.
    ScrollsRight,
    /// The terminal scrolls its screen right while the graphics are sixel.
    ScrollsRightWithSixel,
    /// An image that comes under cells already on the screen shows only
    /// after further output.
    ShowsLateUnderCells,
    /// The terminal answers the device attributes query itself and passes
    /// it on, so the answer of the terminal outside it comes second.
    AnswersBeforeTheTerminalOutside,
    /// The carrier buffers an application's synchronized update itself, so
    /// kiri need not send its own bracket through the carrier.
    BuffersSynchronizedOutput,
    /// Erasing cells leaves the pixels of a sixel under them.
    EraseKeepsSixel,
    /// The terminal grows a sixel to whole six-pixel bands and moves the
    /// cursor below that height.
    PadsSixelToBands,
    /// The terminal stops storing images past a limit, without a word.
    StopsStoringImages,
    /// The terminal lets go of every image it stores when its pane is
    /// resized or split.
    LosesImagesOnResize,
    /// The terminal draws the eighth blocks (U+2581..U+2587 and so on) itself,
    /// filling the cell.
    DrawsEighths,
    /// The terminal draws the sextants (U+1FB00..) itself, filling the cell.
    DrawsSextants,
    /// The terminal draws the wedges (U+1FB3C..) itself, inside the cell.
    DrawsWedges,
    /// The terminal draws the octants (U+1CD00..) itself.
    DrawsOctants,
}

/// The terminals a fact holds for, as the start of the name they give.
#[derive(Debug, Clone, Copy)]
struct Named {
    prefix: &'static str,
    /// What the version is followed by in the name: the `)` of kitty's.
    suffix: &'static str,
    /// The first release it holds for, as major and minor version. Without
    /// it, every release with the name does, and the suffix is not read.
    since: Option<(u32, u32)>,
}

impl Named {
    const fn any(prefix: &'static str) -> Self {
        Self {
            prefix,
            suffix: "",
            since: None,
        }
    }

    const fn since(prefix: &'static str, suffix: &'static str, since: (u32, u32)) -> Self {
        Self {
            prefix,
            suffix,
            since: Some(since),
        }
    }

    fn names(&self, name_version: &str) -> bool {
        let Some(rest) = name_version.strip_prefix(self.prefix) else {
            return false;
        };
        let Some(since) = self.since else {
            return true;
        };
        let Some(version) = rest.strip_suffix(self.suffix) else {
            return false;
        };
        let mut parts = version.split('.');
        let major = parts.next().and_then(|major| major.parse::<u32>().ok());
        // tmux adds a letter to a release's minor version, as in 3.8a: the
        // leading digits are the minor version. A build of tmux's master
        // branch is `next-3.8`, whose major version is no number: it names
        // no release.
        let minor = parts.next().and_then(leading_number);
        match (major, minor) {
            (Some(major), Some(minor)) => (major, minor) >= since,
            _ => false,
        }
    }
}

/// The number a text starts with, such as the 8 of `8a`; `None` when it does
/// not start with a digit.
fn leading_number(text: &str) -> Option<u32> {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    text[..digits].parse().ok()
}

/// The first kitty release with the graphics protocol's Unicode
/// placeholders.
const KITTY_PLACEHOLDERS: Named = Named::since("kitty(", ")", (0, 28));

/// The first Ghostty release with them: 1.0, its first public one. Tested
/// with 1.1.3.
const GHOSTTY_PLACEHOLDERS: Named = Named::since("ghostty ", "", (1, 0));

/// One fact, the terminals it holds for and why.
struct Entry {
    fact: Fact,
    terminals: &'static [Named],
    why: &'static str,
}

const TABLE: &[Entry] = &[
    Entry {
        fact: Fact::UnicodePlaceholders,
        terminals: &[KITTY_PLACEHOLDERS, GHOSTTY_PLACEHOLDERS],
        why: "No query tells whether a terminal has Unicode placeholders and some that \
              answer the graphics query do not, so kitty from 0.28 and Ghostty from 1.0 \
              are known by name; other terminals that have them are not yet.",
    },
    Entry {
        fact: Fact::PositionFromTheLeft,
        // Named again, so that a terminal that comes to have placeholders
        // is not taken to do this too.
        terminals: &[KITTY_PLACEHOLDERS, GHOSTTY_PLACEHOLDERS],
        why: "kitty and Ghostty have taken a placeholder's position from its left \
              neighbour, as the protocol allows, since their first placeholders.",
    },
    Entry {
        fact: Fact::FirstFrameOnly,
        terminals: &[Named::any("ghostty")],
        why: "Ghostty 1.1.3 shows the first frame of an animated image and says nothing \
              about it, where kitty plays the animation itself.",
    },
    Entry {
        fact: Fact::ScrollsRight,
        terminals: &[
            Named::any("ghostty "),
            Named::any("foot("),
            Named::any("XTerm("),
        ],
        why: "Ghostty, foot (by hand) and xterm were measured to scroll right; kitty is \
              not among them, as after a scroll it can show the next row of a page's \
              picture in the status row, and not every time.",
    },
    Entry {
        fact: Fact::ScrollsRightWithSixel,
        terminals: &[Named::any("foot(")],
        why: "foot keeps every sixel image in its grid with no limit on their number and \
              erases only the ones that scroll off, where xterm keeps only 16 sixel \
              graphics when it draws its window again, which kiri is not told of.",
    },
    Entry {
        fact: Fact::ShowsLateUnderCells,
        terminals: &[Named::any("kitty(")],
        why: "kitty (measured in 0.48.2, taken to hold for the versions before it) shows \
              an image that comes under cells already on the screen only once it gets \
              further output, where Ghostty 1.1.3 shows it at once.",
    },
    Entry {
        fact: Fact::AnswersBeforeTheTerminalOutside,
        terminals: &[Named::any("tmux")],
        why: "tmux answers the device attributes query for itself and passes it on, so \
              the terminal outside it answers second.",
    },
    Entry {
        fact: Fact::BuffersSynchronizedOutput,
        terminals: &[Named::since("tmux ", "", (3, 7))],
        why: "tmux 3.7 buffers an application's synchronized update itself (commit \
              1c7e164c), where 3.6 ignores it; 3.8 was measured with a bracket through \
              the passthrough and was clean, 3.7 was not measured, so this row moves \
              if 3.7 turns out to differ.",
    },
    Entry {
        fact: Fact::EraseKeepsSixel,
        terminals: &[Named::any("Zellij(")],
        why: "zellij 0.46.1 removes a sixel's pixels only where a character is written \
              over them; its erase of cells (ECH) and its erase line leave them. Later \
              releases that fix it lose only a few bytes of spaces.",
    },
    Entry {
        fact: Fact::PadsSixelToBands,
        terminals: &[Named::any("Zellij(")],
        why: "zellij 0.46.1 draws a sixel through the sixel-image 0.2.1 crate, which pads \
              the image to whole six-pixel bands, and Grid::create_sixel_image moves the \
              cursor down by the padded height: a picture one row high of 21 pixels \
              becomes 24 and moves the cursor two rows. Later releases that fix it lose \
              only a few bytes of room.",
    },
    Entry {
        fact: Fact::StopsStoringImages,
        terminals: &[Named::any("Zellij(")],
        why: "zellij stops storing new images without a word past about 251 MB \
              (measured with zellij 0.46.1), so kiri's budget stays under the \
              measured number, `STORES` in the placed adapter, which this row says \
              where to apply.",
    },
    Entry {
        fact: Fact::LosesImagesOnResize,
        terminals: &[Named::any("Zellij(")],
        why: "zellij lets go of every image it stores when the pane is resized or \
              split, so the images are sent again with the frame drawn whole after \
              the resize.",
    },
    Entry {
        fact: Fact::DrawsEighths,
        terminals: &[
            Named::any("kitty("),
            Named::any("ghostty "),
            Named::any("VTE("),
            Named::any("Konsole"),
            Named::any("foot("),
            Named::any("Alacritty"),
            Named::any("WezTerm "),
        ],
        why: "Half blocks and quadrants are usable in every terminal measured (mlterm's \
              half blocks have a light fringe), but the eighths are drawn by the terminal \
              itself only in kitty 0.47.1, Ghostty 1.3.0-dev, VTE 8400, Konsole 25.12.3, \
              foot 1.25.0, Alacritty and WezTerm 20240203; xterm 407 and mlterm 3.9.4 take \
              them from a font, with seams inside the cell, so a terminal not named has \
              half blocks and quadrants only.",
    },
    Entry {
        fact: Fact::DrawsSextants,
        terminals: &[
            Named::any("kitty("),
            Named::any("ghostty "),
            Named::any("VTE("),
            Named::any("Konsole"),
            Named::any("foot("),
            Named::any("Alacritty"),
            Named::any("WezTerm "),
        ],
        why: "The sextants are drawn by the terminal itself in kitty 0.47.1, Ghostty \
              1.3.0-dev, VTE 8400, Konsole 25.12.3, foot 1.25.0, Alacritty and WezTerm \
              20240203; mlterm 3.9.4 and xterm 407 show them from a fallback font, blurred \
              or with gaps, which depends on the fonts installed.",
    },
    Entry {
        fact: Fact::DrawsWedges,
        terminals: &[
            Named::any("kitty("),
            Named::any("ghostty "),
            Named::any("VTE("),
            Named::any("Konsole"),
            Named::any("foot("),
        ],
        why: "The wedges are drawn by the terminal itself in kitty 0.47.1, Ghostty \
              1.3.0-dev, VTE 8400, Konsole 25.12.3 and foot 1.25.0; Alacritty and WezTerm \
              20240203 show them as font glyphs that run over the edges of the cell, which \
              puts stripes in a picture.",
    },
    Entry {
        fact: Fact::DrawsOctants,
        terminals: &[
            Named::any("kitty("),
            Named::any("ghostty "),
            Named::any("VTE("),
        ],
        why: "The octants (Unicode 16) are drawn by the terminal itself in kitty 0.47.1, \
              Ghostty 1.3.0-dev and VTE 8400; Konsole 25.12.3, Alacritty and WezTerm \
              20240203 show boxes where no font has them, and foot 1.25.0 lacks 4 of the \
              230.",
    },
];

fn entry(fact: Fact) -> &'static Entry {
    // Every fact has an entry: a test goes through them.
    TABLE
        .iter()
        .find(|entry| entry.fact == fact)
        .expect("a fact without an entry in the table")
}

/// Whether `fact` holds for the terminal that names itself `terminal` in
/// its answer to the version query. `None`, a terminal that named nothing,
/// is not in the table.
pub fn holds(fact: Fact, terminal: Option<&str>) -> bool {
    terminal.is_some_and(|name| entry(fact).terminals.iter().any(|named| named.names(name)))
}

/// Why `fact` holds for the terminals it does, in a sentence.
pub fn why(fact: Fact) -> &'static str {
    entry(fact).why
}

/// The groups of block characters that the terminal naming itself `terminal`
/// draws well. The half blocks and the quadrants every terminal measured
/// has right, so they are the safe set for a terminal the table does not
/// name; each group above them is a fact of its own.
pub fn block_set(terminal: Option<&str>) -> Set {
    let above = BLOCK_FACTS
        .iter()
        .filter(|(_, fact)| holds(*fact, terminal))
        .map(|(group, _)| *group);
    Set::of(&[Group::Half, Group::Quad]).with(above)
}

/// The groups above the safe set, from the safest up, each with its fact.
const BLOCK_FACTS: [(Group, Fact); 4] = [
    (Group::Eighths, Fact::DrawsEighths),
    (Group::Sextant, Fact::DrawsSextants),
    (Group::Wedge, Fact::DrawsWedges),
    (Group::Octant, Fact::DrawsOctants),
];

/// Why `terminal` has the set [`block_set`] gives it: the reason of the
/// first group above the safe set that it lacks, or of the last group when
/// it has them all.
pub fn block_why(terminal: Option<&str>) -> &'static str {
    let lacking = BLOCK_FACTS.iter().find(|(_, fact)| !holds(*fact, terminal));
    why(lacking.map_or(Fact::DrawsOctants, |(_, fact)| *fact))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::present::answers::interpret;
    use crate::term::testing::{TMUX_3_8, XTERM_407, ghostty_1_1_3, kitty_0_47_1};

    /// The name a recorded set of answers gives.
    fn named(answers: &str) -> String {
        let probe = interpret(answers.as_bytes());
        // tmux's answer is its own name, the carrier's.
        (probe.terminal.or(probe.carrier)).expect("the answers name the terminal")
    }

    /// The facts that hold for `terminal`, in the order of `Fact`'s variants
    /// as listed in the table.
    fn facts(terminal: Option<&str>) -> Vec<Fact> {
        TABLE
            .iter()
            .map(|entry| entry.fact)
            .filter(|&fact| holds(fact, terminal))
            .collect()
    }

    #[test]
    fn every_fact_has_one_entry_and_a_reason() {
        use Fact::*;
        for fact in [
            UnicodePlaceholders,
            PositionFromTheLeft,
            FirstFrameOnly,
            ScrollsRight,
            ScrollsRightWithSixel,
            ShowsLateUnderCells,
            AnswersBeforeTheTerminalOutside,
            BuffersSynchronizedOutput,
            EraseKeepsSixel,
            PadsSixelToBands,
            StopsStoringImages,
            LosesImagesOnResize,
            DrawsEighths,
            DrawsSextants,
            DrawsWedges,
            DrawsOctants,
        ] {
            assert_eq!(
                TABLE.iter().filter(|e| e.fact == fact).count(),
                1,
                "{fact:?}"
            );
            assert!(why(fact).ends_with('.'), "{fact:?}");
        }
        assert_eq!(TABLE.len(), 16);
    }

    #[test]
    fn what_recorded_answers_of_kitty_hold() {
        let kitty = named(&kitty_0_47_1(true));
        assert_eq!(kitty, "kitty(0.47.1)");
        assert_eq!(
            facts(Some(&kitty)),
            [
                Fact::UnicodePlaceholders,
                Fact::PositionFromTheLeft,
                Fact::ShowsLateUnderCells,
                Fact::DrawsEighths,
                Fact::DrawsSextants,
                Fact::DrawsWedges,
                Fact::DrawsOctants
            ]
        );
    }

    #[test]
    fn what_recorded_answers_of_ghostty_hold() {
        let ghostty = named(&ghostty_1_1_3(true));
        assert_eq!(ghostty, "ghostty 1.1.3-1.fc43");
        assert_eq!(
            facts(Some(&ghostty)),
            [
                Fact::UnicodePlaceholders,
                Fact::PositionFromTheLeft,
                Fact::FirstFrameOnly,
                Fact::ScrollsRight,
                Fact::DrawsEighths,
                Fact::DrawsSextants,
                Fact::DrawsWedges,
                Fact::DrawsOctants
            ]
        );
    }

    #[test]
    fn what_recorded_answers_of_xterm_and_tmux_hold() {
        let xterm = named(XTERM_407);
        assert_eq!(xterm, "XTerm(407)");
        assert_eq!(facts(Some(&xterm)), [Fact::ScrollsRight]);
        let tmux = named(TMUX_3_8);
        assert_eq!(tmux, "tmux 3.8");
        assert_eq!(
            facts(Some(&tmux)),
            [
                Fact::AnswersBeforeTheTerminalOutside,
                Fact::BuffersSynchronizedOutput
            ]
        );
    }

    #[test]
    fn tmux_from_3_7_buffers_synchronized_output_and_earlier_does_not() {
        let buffers = |name| holds(Fact::BuffersSynchronizedOutput, Some(name));
        for (name, held) in [
            ("tmux 3.6a", false),
            ("tmux 3.7", true),
            ("tmux 3.7a", true),
            ("tmux 3.8", true),
            ("tmux next-3.8", false),
            ("tmux", false),
        ] {
            assert_eq!(buffers(name), held, "{name}");
        }
        assert!(!holds(Fact::BuffersSynchronizedOutput, None));
    }

    #[test]
    fn zellij_keeps_a_sixel_under_erased_cells_and_others_do_not() {
        let keeps = |name| holds(Fact::EraseKeepsSixel, Some(name));
        assert!(keeps("Zellij(4601)"));
        assert!(!keeps("XTerm(411)"));
        assert!(!keeps("foot(1.28.0)"));
        assert!(!holds(Fact::EraseKeepsSixel, None));
    }

    #[test]
    fn zellij_pads_a_sixel_to_bands_and_others_do_not() {
        let pads = |name| holds(Fact::PadsSixelToBands, Some(name));
        assert!(pads("Zellij(4601)"));
        assert!(!pads("XTerm(411)"));
        assert!(!pads("foot(1.28.0)"));
        assert!(!holds(Fact::PadsSixelToBands, None));
    }

    #[test]
    fn zellij_stops_storing_images_and_loses_them_on_a_resize_and_others_do_not() {
        for fact in [Fact::StopsStoringImages, Fact::LosesImagesOnResize] {
            assert!(holds(fact, Some("Zellij(4601)")), "{fact:?}");
            assert!(!holds(fact, Some("kitty(0.47.1)")), "{fact:?}");
            assert!(!holds(fact, Some("foot(1.28.0)")), "{fact:?}");
            assert!(!holds(fact, None), "{fact:?}");
        }
    }

    #[test]
    fn foot_scrolls_right_with_sixel_too() {
        let foot = "foot(1.16.2)";
        assert_eq!(
            facts(Some(foot)),
            [
                Fact::ScrollsRight,
                Fact::ScrollsRightWithSixel,
                Fact::DrawsEighths,
                Fact::DrawsSextants,
                Fact::DrawsWedges
            ]
        );
    }

    #[test]
    fn terminals_not_named_get_the_general_path() {
        for name in [
            None,
            Some(""),
            Some("mlterm(3.9.4)"),
            Some("kitty"),
            Some("notkitty(0.30.0)"),
            Some("xterm(407)"),
        ] {
            assert_eq!(facts(name), [], "{name:?}");
        }
    }

    #[test]
    fn a_bare_ghostty_is_read_by_the_animation_fact_only() {
        // As the check was before the table: the name's start, no version.
        assert_eq!(facts(Some("ghostty")), [Fact::FirstFrameOnly]);
    }

    #[test]
    fn a_version_decides_the_placeholders() {
        use Fact::UnicodePlaceholders as P;
        for (name, held) in [
            ("kitty(0.28.0)", true),
            ("kitty(0.47.1)", true),
            ("kitty(0.100.0)", true),
            ("kitty(1.0.0)", true),
            ("kitty(0.27.1)", false),
            ("kitty(0.9.0)", false),
            ("kitty(0.28.0", false),
            ("ghostty 1.1.3-1.fc43", true),
            ("ghostty 1.0.0", true),
            ("ghostty 1.2.3", true),
            ("ghostty 0.9.0", false),
            ("ghostty next", false),
            ("ghostty(1.1.3)", false),
            ("foot(1.16.2)", false),
        ] {
            assert_eq!(holds(P, Some(name)), held, "{name}");
            assert_eq!(holds(Fact::PositionFromTheLeft, Some(name)), held, "{name}");
        }
    }

    #[test]
    fn tmux_names_its_release_with_a_letter_and_a_next_release_holds_no_version() {
        // A fact that holds from tmux 3.8 on, as the table may have one.
        let from_3_8 = Named::since("tmux ", "", (3, 8));
        for (name, held) in [
            ("tmux 3.8", true),
            ("tmux 3.8a", true),
            ("tmux 3.9", true),
            ("tmux 3.10b", true),
            ("tmux 4.0", true),
            ("tmux 3.7", false),
            ("tmux 3.7a", false),
            ("tmux 3.5a", false),
            ("tmux 2.9", false),
            // A build from tmux's master branch names no release.
            ("tmux next-3.8", false),
            ("tmux next-3.9", false),
            ("tmux 3.", false),
            ("tmux 3.a", false),
            ("tmux 3", false),
            ("tmux", false),
        ] {
            assert_eq!(from_3_8.names(name), held, "{name}");
        }
    }

    /// The terminals step 0 of the block images measured, with the name each
    /// gives to the version query (Alacritty gives none: kiri names it from
    /// the environment) and the groups it draws well.
    const MEASURED: [(&str, &[Group]); 9] = [
        ("kitty(0.47.1)", &Group::ALL),
        ("ghostty 1.3.0-dev+0000000", &Group::ALL),
        ("VTE(8400)", &Group::ALL),
        (
            "Konsole 25.12.3",
            &[
                Group::Half,
                Group::Quad,
                Group::Eighths,
                Group::Sextant,
                Group::Wedge,
            ],
        ),
        (
            "foot(1.25.0)",
            &[
                Group::Half,
                Group::Quad,
                Group::Eighths,
                Group::Sextant,
                Group::Wedge,
            ],
        ),
        (
            "Alacritty",
            &[Group::Half, Group::Quad, Group::Eighths, Group::Sextant],
        ),
        (
            "WezTerm 20240203-110809-5046fc22",
            &[Group::Half, Group::Quad, Group::Eighths, Group::Sextant],
        ),
        ("mlterm(3.9.4)", &[Group::Half, Group::Quad]),
        ("XTerm(407)", &[Group::Half, Group::Quad]),
    ];

    #[test]
    fn each_terminal_measured_gets_the_groups_it_draws_well() {
        for (name, groups) in MEASURED {
            assert_eq!(block_set(Some(name)), Set::of(groups), "{name}");
        }
    }

    #[test]
    fn a_terminal_not_named_gets_the_safe_set_whatever_its_version() {
        let safe = Set::of(&[Group::Half, Group::Quad]);
        for name in [None, Some(""), Some("tmux 3.8"), Some("Zellij(4601)")] {
            assert_eq!(block_set(name), safe, "{name:?}");
        }
        // By name only: a later version of a terminal has the same set, and
        // a name that only starts like a listed one has not.
        assert_eq!(block_set(Some("kitty(0.99.0)")), Set::ALL);
        assert_eq!(block_set(Some("VTE(9999)")), Set::ALL);
        assert_eq!(block_set(Some("notkitty(0.47.1)")), safe);
        // The names kiri gives a terminal that answers none, from the
        // environment, are the same as the ones the answers give.
        assert_eq!(
            block_set(Some("Konsole")),
            block_set(Some("Konsole 25.12.3"))
        );
        assert_eq!(block_set(Some("VTE(8400)")), Set::ALL);
        assert_eq!(block_set(Some("vte(8400)")), safe);
    }

    #[test]
    fn the_set_grows_by_group_and_never_skips_one() {
        // The ladder is cumulative: a terminal that draws a group draws
        // every group below it.
        for (name, _) in MEASURED {
            let set = block_set(Some(name));
            let mut lacking = false;
            for group in Group::ALL {
                if lacking {
                    assert!(!set.has(group), "{name}: {group:?} after a gap");
                }
                lacking |= !set.has(group);
            }
        }
    }

    #[test]
    fn the_reason_names_the_first_group_a_terminal_lacks() {
        // A terminal with every group: the last group's reason, which lists
        // the terminals that have them.
        assert!(block_why(Some("kitty(0.47.1)")).contains("octants"));
        assert!(block_why(Some("kitty(0.47.1)")).contains("kitty"));
        // Konsole stops before octants, Alacritty before wedges, and an
        // unnamed terminal before the eighths.
        assert_eq!(block_why(Some("Konsole 25.12.3")), why(Fact::DrawsOctants));
        assert_eq!(block_why(Some("Alacritty")), why(Fact::DrawsWedges));
        assert_eq!(block_why(Some("xterm")), why(Fact::DrawsEighths));
        assert_eq!(block_why(None), why(Fact::DrawsEighths));
    }

    #[test]
    fn the_reasons_name_the_terminals_and_versions_measured() {
        for (fact, names) in [
            (
                Fact::DrawsEighths,
                &["kitty 0.47.1", "WezTerm 20240203", "mlterm 3.9.4", "xterm"][..],
            ),
            (Fact::DrawsSextants, &["Alacritty", "WezTerm 20240203"][..]),
            (Fact::DrawsWedges, &["Alacritty", "WezTerm 20240203"][..]),
            (
                Fact::DrawsOctants,
                &["Konsole 25.12.3", "foot 1.25.0", "VTE 8400"][..],
            ),
        ] {
            for name in names {
                assert!(why(fact).contains(name), "{fact:?} does not say {name}");
            }
        }
    }
}
