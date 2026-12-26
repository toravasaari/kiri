use super::super::Pdf;
use super::super::tests::{one_page, opened, pdf_of};
use super::*;
use crate::typeset::images::page_links::{LONGEST_ADDRESS, WIDEST_FRAME, joined};

const EXAMPLE: &[u8] = include_bytes!("../../../../../examples/S11a-pdf.pdf");
const BAD_LINKS: &[u8] = include_bytes!("../../../../../tests/fixtures/pdf/bad-links.pdf");
const MANY_LINKS: &[u8] = include_bytes!("../../../../../tests/fixtures/pdf/many-links.pdf");

/// A link's annotation at `rect`, with `more` in its dictionary.
fn annotation(rect: &str, more: &str) -> String {
    format!("<< /Type /Annot /Subtype /Link /Rect [{rect}] {more} >>")
}

/// The links of a page of the media box `media_box`, with `more` in its
/// dictionary and `annotations` on it. The page is object 3.
fn links_on(media_box: &str, more: &str, annotations: &[String]) -> Vec<PageLink> {
    let more = format!("{more} /Annots [{}]", annotations.join(" "));
    opened(&one_page(media_box, &more)).links(0)
}

/// The links of a page 200 by 100 points with one link at 10 to 60 across
/// and 20 to 40 up, with `more` in its dictionary.
fn one_link(more: &str) -> Vec<PageLink> {
    links_on("0 0 200 100", "", &[annotation("10 20 60 40", more)])
}

/// The one of `links`.
fn only(links: Vec<PageLink>) -> PageLink {
    let [link] = <[PageLink; 1]>::try_from(links).expect("one link");
    link
}

fn piece(left: f32, top: f32, right: f32, bottom: f32) -> Piece {
    Piece {
        left,
        top,
        right,
        bottom,
    }
}

fn address_of(url: &str) -> LinkTarget {
    LinkTarget::Address(url.into())
}

const HERE: &str = "/Dest [3 0 R /Fit]";

#[test]
fn the_links_of_the_example_go_to_its_pages_and_one_to_the_web() {
    let pdf = opened(EXAMPLE);
    let links = pdf.links(0);
    let targets: Vec<LinkTarget> = links.iter().map(|link| link.target.clone()).collect();
    // The fourth page, the fonts, goes by a name.
    let mut expected: Vec<LinkTarget> = (2..=12).map(LinkTarget::Page).collect();
    expected.push(address_of("https://github.com/toravasaari/kiri"));
    // The sentence with a red frame of its own, to page 2.
    expected.push(LinkTarget::Page(2));
    assert_eq!(targets, expected);
    // [40 702 420 716] and [40 196 330 210] on a page 842 points tall.
    assert_eq!(links[0].pieces, [piece(40.0, 126.0, 420.0, 140.0)]);
    assert_eq!(links[11].pieces, [piece(40.0, 632.0, 330.0, 646.0)]);
    // Each but the last has a border 0 wide.
    assert!(
        links[..12].iter().all(|link| link.frame.is_none()),
        "{links:?}"
    );
    assert!(links[12].frame.is_some(), "{links:?}");
    assert_eq!(pdf.links(1), []);
}

#[test]
fn a_link_on_a_turned_page_is_where_the_page_shows_it() {
    let turned = |turn: u32| {
        let link = annotation("10 20 60 40", HERE);
        only(links_on("0 0 200 100", &format!("/Rotate {turn}"), &[link])).pieces
    };
    assert_eq!(turned(0), [piece(10.0, 60.0, 60.0, 80.0)]);
    assert_eq!(turned(90), [piece(20.0, 10.0, 40.0, 60.0)]);
    assert_eq!(turned(180), [piece(140.0, 20.0, 190.0, 40.0)]);
    assert_eq!(turned(270), [piece(60.0, 140.0, 80.0, 190.0)]);
}

#[test]
fn a_link_on_a_cropped_page_is_cut_to_what_is_shown() {
    let links = links_on(
        "0 0 200 100",
        "/CropBox [30 10 110 60]",
        &[
            annotation("10 20 60 40", HERE),
            annotation("120 20 160 40", HERE),
            annotation("40 70 60 90", HERE),
        ],
    );
    // The first is cut at the left; the others are outside the page.
    assert_eq!(only(links).pieces, [piece(0.0, 20.0, 30.0, 40.0)]);
}

#[test]
fn the_quads_of_a_link_are_its_pieces_when_they_lie_in_its_rectangle() {
    let link = |quads: &str| {
        let more = format!("{HERE} /QuadPoints [{quads}]");
        only(one_link(&more)).pieces
    };
    // The corners in the order programs write them, and in the standard's.
    let upper = "30 40 60 40 30 30 60 30";
    let lower = "10 20 40 20 40 30 10 30";
    let two = [piece(30.0, 60.0, 60.0, 70.0), piece(10.0, 70.0, 40.0, 80.0)];
    assert_eq!(link(&format!("{upper} {lower}")), two);
    // Rounded apart from the rectangle by half a point.
    let near = [piece(9.5, 70.0, 40.0, 80.0)];
    assert_eq!(link("9.5 20 40 20 40 30 9.5 30"), near);
    let whole = [piece(10.0, 60.0, 60.0, 80.0)];
    // Outside the rectangle, not whole, or none.
    assert_eq!(link(&format!("{upper} 10 20 90 20 90 30 10 30")), whole);
    assert_eq!(link(&format!("{upper} 10 20 40 20")), whole);
    let huge = "9".repeat(60);
    assert_eq!(link(&format!("{upper} {huge} 20 40 20 40 30 10 30")), whole);
    // Something that is no number after a whole quad, and inside one.
    assert_eq!(link(&format!("{upper} /no {lower}")), whole);
    assert_eq!(
        link(&format!("{upper} 10 20 (no) 40 20 40 30 10 30")),
        whole
    );
    assert_eq!(link(&format!("{upper} {lower} 99 0 R")), whole);
    assert_eq!(link(""), whole);
}

#[test]
fn a_link_has_at_most_a_hundred_pieces() {
    let quads = "30 40 60 40 30 30 60 30 ".repeat(MOST_PIECES + 5);
    let link = only(one_link(&format!("{HERE} /QuadPoints [{quads}]")));
    assert_eq!(link.pieces.len(), MOST_PIECES);
}

#[test]
fn a_link_goes_where_its_action_or_else_its_destination_says() {
    let target = |more: &str| {
        let links = one_link(more);
        links.into_iter().map(|link| link.target).next()
    };
    let page = Some(LinkTarget::Page(1));
    assert_eq!(target(HERE), page);
    assert_eq!(target("/Dest [0 /XYZ 0 0 0]"), page);
    assert_eq!(target("/A << /S /GoTo /D [3 0 R /Fit] >>"), page);
    for url in [
        "https://a.example/ü",
        "HTTP://a.example",
        "mailto:a@b.example",
    ] {
        let more = format!("/A << /S /URI /URI ({url}) >>");
        assert_eq!(target(&more), Some(address_of(url)));
    }
    for none in [
        "",
        "/Dest [9 0 R /Fit]",
        "/Dest [1 /Fit]",
        "/Dest [-1 /Fit]",
        "/Dest []",
        "/Dest 3 0 R",
        "/Dest (nowhere)",
        "/A << /S /URI /URI (ftp://a.example/) >>",
        "/A << /S /URI /URI (page.html) >>",
        "/A << /S /URI /URI (javascript:alert) >>",
        "/A << /S /URI /URI (https://a.example/\\n) >>",
        "/A << /S /URI /URI <68747470733a2f2f61c29b> >>",
        "/A << /S /URI /URI <68747470733a2f2f61ff> >>",
        "/A << /S /GoToR /F (other.pdf) /D [0 /Fit] >>",
        "/A << /S /Launch /F (program) >> /Dest [3 0 R /Fit]",
    ] {
        assert_eq!(target(none), None, "{none}");
    }
}

#[test]
fn an_address_too_long_is_no_link() {
    let long = |bytes: usize| format!("{:a<bytes$}", "https://");
    let links = |bytes| one_link(&format!("/A << /S /URI /URI ({}) >>", long(bytes)));
    assert_eq!(
        only(links(LONGEST_ADDRESS)).target,
        address_of(&long(LONGEST_ADDRESS))
    );
    assert_eq!(links(LONGEST_ADDRESS + 1), []);
}

#[test]
fn an_annotation_that_is_not_shown_or_not_a_link_is_none() {
    assert_eq!(one_link(&format!("{HERE} /F 2")), []);
    assert_eq!(one_link(&format!("{HERE} /F 32")), []);
    assert_eq!(one_link(&format!("{HERE} /F 36")), []);
    // Printed.
    only(one_link(&format!("{HERE} /F 4")));
    let note = "<< /Type /Annot /Subtype /Text /Rect [10 20 60 40] /Dest [3 0 R /Fit] >>";
    assert_eq!(links_on("0 0 200 100", "", &[note.into()]), []);
}

#[test]
fn a_link_has_the_frame_it_asks_for() {
    let frame = |more: &str| only(one_link(&format!("{HERE} {more}"))).frame;
    let line = |width, colour| Some(LinkFrame { width, colour });
    let black = [0; 3];
    assert_eq!(frame(""), line(1.0, black));
    assert_eq!(frame("/Border [0 0 2]"), line(2.0, black));
    assert_eq!(frame("/Border [0 0 2 [3 1]]"), line(2.0, black));
    assert_eq!(frame("/Border [0 0 0]"), None);
    assert_eq!(frame("/Border [0 0 -1]"), None);
    // The border style goes before the older border.
    assert_eq!(frame("/BS << /W 3 >> /Border [0 0 0]"), line(3.0, black));
    assert_eq!(frame("/BS << /S /U >> /Border [0 0 0]"), line(1.0, black));
    assert_eq!(frame("/BS << /W 0 >>"), None);
    assert_eq!(frame("/BS << /W 1000 >>"), line(WIDEST_FRAME, black));
    // Grey, RGB, CMYK, none, and out of range.
    assert_eq!(frame("/C [0.2]"), line(1.0, [51; 3]));
    assert_eq!(frame("/C [1 0 0.2]"), line(1.0, [255, 0, 51]));
    assert_eq!(frame("/C [0 1 0.6 0.5]"), line(1.0, [128, 0, 51]));
    assert_eq!(frame("/C []"), None);
    assert_eq!(frame("/C [-5 7 0]"), line(1.0, [0, 255, 0]));
}

#[test]
fn a_link_with_a_look_of_its_own_has_no_frame() {
    // hayro draws the look: the content stream here, as a form.
    let link = only(one_link(&format!("{HERE} /AP << /N 4 0 R >>")));
    assert_eq!(link.frame, None);
}

#[test]
fn of_the_bad_links_only_the_good_ones_are_read() {
    let pdf = opened(BAD_LINKS);
    let targets: Vec<LinkTarget> = pdf.links(0).into_iter().map(|link| link.target).collect();
    let good = [LinkTarget::Page(1), address_of("https://good.example/")];
    assert_eq!(targets, good);
}

#[test]
fn of_a_million_links_the_first_are_read() {
    let pdf = opened(MANY_LINKS);
    let links = pdf.links(0);
    assert_eq!(links.len(), MOST_LINKS);
    assert!(links.iter().all(|link| link.target == LinkTarget::Page(1)));
}

#[test]
fn annotations_past_the_limit_are_not_looked_at() {
    // Notes, and then a link.
    let of = |notes: usize| -> Pdf {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Annots [{} 5 0 R] >>",
                "4 0 R ".repeat(notes)
            ),
            "<< /Type /Annot /Subtype /Text /Rect [10 20 60 40] >>".to_owned(),
            annotation("10 20 60 40", HERE),
        ];
        opened(&pdf_of(&objects))
    };
    assert_eq!(of(MOST_ANNOTATIONS - 1).links(0).len(), 1);
    assert_eq!(of(MOST_ANNOTATIONS).links(0), []);
}

#[test]
fn links_are_not_read_past_their_time() {
    let link = format!("/Annots [{}]", annotation("10 20 60 40", HERE));
    let pdf = opened(&one_page("0 0 200 100", &link));
    let page = &pdf.pdf.pages()[0];
    let read = |until| links_until(until, &pdf.pdf, page, &pdf.destinations).len();
    assert_eq!(read(Instant::now()), 0);
    assert_eq!(read(Instant::now() + Duration::from_secs(600)), 1);
}

#[test]
fn every_link_of_the_example_page_is_a_stop_of_its_own() {
    let links = opened(EXAMPLE).links(0);
    let stops: Vec<usize> = (0..links.len()).collect();
    assert!(links.len() > 2);
    assert_eq!(joined(&links), stops);
}

#[test]
fn a_link_to_a_page_has_the_number_of_its_place_on_it() {
    let spot = |dest: &str| only(one_link(dest)).spot;
    let top = spot("/Dest [3 0 R /XYZ 0 100 0]");
    assert_eq!(top, spot("/Dest [3 0 R /XYZ 0 100 0]"));
    assert_eq!(top, spot("/A << /S /GoTo /D [3 0 R /XYZ 0 100 0] >>"));
    assert_ne!(top, spot("/Dest [3 0 R /XYZ 0 50 0]"));
    assert_ne!(top, spot("/Dest [3 0 R /XYZ null 100 0]"));
    assert_ne!(top, spot("/Dest [3 0 R /FitH 100]"));
    assert_eq!(
        only(one_link("/A << /S /URI /URI (https://a.example/) >>")).spot,
        0
    );
}

#[test]
fn a_link_by_a_name_has_the_number_of_the_name() {
    // Two names of one place are two destinations.
    let link = |dest: &str| annotation("10 20 60 40", &format!("/Dest {dest}"));
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R /Dests << /one [3 0 R /Fit] /two [3 0 R /Fit] >> >>"
            .to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Annots [{} {} {}] >>",
            link("/one"),
            link("/one"),
            link("/two"),
        ),
    ];
    let spots: Vec<u64> = (opened(&pdf_of(&objects)).links(0).iter())
        .map(|link| link.spot)
        .collect();
    assert_eq!(spots.len(), 3);
    assert_eq!(spots[0], spots[1]);
    assert_ne!(spots[0], spots[2]);
}
