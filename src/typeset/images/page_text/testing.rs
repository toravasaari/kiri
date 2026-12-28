//! Texts of pages for the tests.

use super::PageText;

/// A page whose lines are `lines`, each with its top in points, 12 points
/// tall and with characters 6 points wide.
pub(crate) fn page_of(lines: &[(&str, u16)]) -> PageText {
    let mut page = PageText::default();
    for &(line, top) in lines {
        page.lines.push((f32::from(top), f32::from(top) + 12.0));
        for (column, c) in line.chars().chain(['\n']).enumerate() {
            page.text.push(c);
            page.edges.push(60.0 + 6.0 * column as f32);
        }
    }
    page
}
