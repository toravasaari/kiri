use super::*;
use crate::load::worker::protocol::CEILING;
use crate::typeset::fonts::Fonts;

#[test]
fn a_pdf_of_more_pages_than_the_ceiling_is_refused() {
    assert_eq!(within(0), Ok(()));
    assert_eq!(within(CEILING - 1), Ok(()));
    assert_eq!(within(CEILING), Ok(()));
    let said = "the PDF has 100001 pages, more than the 100000 kiri opens";
    assert_eq!(within(CEILING + 1), Err(said.to_owned()));
    let said = "the PDF has 1000000000 pages, more than the 100000 kiri opens";
    assert_eq!(within(1_000_000_000), Err(said.to_owned()));
}

/// A document of `pages` pages, each an object of its own under one node of
/// the page tree.
fn of_pages(pages: usize) -> Vec<u8> {
    let kids: String = (0..pages)
        .map(|page| format!("{} 0 R ", page + 3))
        .collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!("<< /Type /Pages /Kids [{kids}] /Count {pages} >>"),
    ];
    objects.extend((0..pages).map(|_| "<< /Type /Page /Parent 2 0 R >>".to_owned()));
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (number, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out += &format!("{} 0 obj\n{body}\nendobj\n", number + 1);
    }
    let xref = out.len();
    let size = objects.len() + 1;
    out += &format!("xref\n0 {size}\n0000000000 65535 f \n");
    for offset in offsets {
        out += &format!("{offset:010} 00000 n \n");
    }
    out += &format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
    out.into_bytes()
}

#[test]
fn the_open_refuses_a_pdf_of_more_pages_than_the_ceiling() {
    let mut drawing = Drawing::new(Arc::new(Fonts::none()));
    let opened = drawing.open(Source::Bytes(of_pages(CEILING)));
    assert_eq!(opened.map(|opened| opened.sizes.len()), Ok(CEILING));
    let said = "the PDF has 100001 pages, more than the 100000 kiri opens";
    let opened = drawing.open(Source::Bytes(of_pages(CEILING + 1)));
    assert_eq!(opened.map(|_| ()), Err(said.to_owned()));
}

#[test]
fn a_panic_in_the_outline_keeps_the_entries_before_it() {
    use crate::typeset::contents::Given;

    let entry = Given {
        level: 1,
        text: "Before".into(),
        page: Some(0),
        folded: false,
    };
    let read = kept(|read| {
        read.entries.push(entry.clone());
        panic!("the second entry");
    });
    assert_eq!((read.entries, read.more), (vec![entry], false));
}

#[test]
fn a_look_or_links_that_panic_lose_no_page_that_drew() {
    use crate::typeset::images::page_links::{LinkTarget, Piece};

    let image = RgbaImage::new(2, 1);
    let missing = BTreeSet::from([Region::Japan]);
    let link = PageLink {
        pieces: vec![Piece {
            left: 0.0,
            top: 0.0,
            right: 1.0,
            bottom: 1.0,
        }],
        target: LinkTarget::Page(1),
        spot: 0,
        frame: None,
    };
    let draw = || Ok(image.clone());
    let page = drawn(draw, || panic!("the second look"), || vec![link.clone()]);
    let with_links = Drawn {
        links: vec![link.clone()],
        ..Drawn::from(image.clone())
    };
    assert_eq!(page, Ok(with_links));
    let page = drawn(draw, || missing.clone(), || panic!("the links"));
    let with_note = Drawn {
        missing: missing.clone(),
        ..Drawn::from(image.clone())
    };
    assert_eq!(page, Ok(with_note));
}
