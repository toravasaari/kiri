use super::*;
use crate::load::worker::protocol::CEILING;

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
