//! The entry points that lay a document out and write it, one for each kind of
//! thing shown. `render` is for a document, `render_apart` for a document that
//! may follow another after a blank line, `render_files` and `render_file`
//! for the files shown together, and `render_image` and `render_image_on` for
//! an image on its own.
//!
//! The layout is the typesetting engine's (`src/typeset/`), and the bytes
//! are written by this layer's writers (`output` and `encoder`, with kitty's
//! sequences in `kitty/`). This file only joins the two, so no layout rule
//! and no escape sequence belongs in it.

use std::io::{self, Write};

use crate::present::adapter::Sending;
use crate::present::encoder::Encoder;
use crate::present::output;
use crate::typeset::caps::Capabilities;
use crate::typeset::images::size;
use crate::typeset::images::{ImageKey, Images, Source};
use crate::typeset::inputs::Inputs;
use crate::typeset::model::{Document, File};
use crate::typeset::{driver, layout, style};

/// Renders `document` with `inputs`, sending images as `sending` says, the
/// half of the profile that goes with `inputs.caps`, with no header. The
/// pieces it places are numbered from `next`, the number last used, one
/// counter for all the documents of a run, so that two documents printed
/// one after the other never share a number. The caller starts the counter
/// at `sending.print_start`. Returns what the terminal holds of its images,
/// to check that they came.
pub fn render(
    document: &Document,
    inputs: &Inputs,
    (sending, next): (&Sending, &mut u32),
    out: &mut impl Write,
) -> io::Result<Encoder> {
    render_apart(document, false, inputs, (sending, next), out)
}

/// `render`, after a blank line when `apart`: the blank line that comes
/// between two documents printed one after the other.
pub fn render_apart(
    document: &Document,
    apart: bool,
    inputs: &Inputs,
    (sending, next): (&Sending, &mut u32),
    out: &mut impl Write,
) -> io::Result<Encoder> {
    render_numbered((document, 0), apart, inputs, (sending, next), out)
}

/// `render_apart`, of a document whose images' keys carry `number`.
pub(crate) fn render_numbered(
    (document, number): (&Document, usize),
    apart: bool,
    inputs: &Inputs,
    (sending, next): (&Sending, &mut u32),
    out: &mut impl Write,
) -> io::Result<Encoder> {
    let mut lines = Vec::new();
    if apart {
        lines.push(style::Line::blank());
    }
    lines.extend(driver::layout_numbered(document, number, inputs));
    let page = output::Page::of(&inputs.theme);
    output::write_numbering(
        &lines,
        &inputs.images,
        &inputs.caps,
        sending,
        next,
        page,
        out,
    )
}

/// Renders `files` with `inputs`, one after another, each under a header
/// that names it, as [`render`] renders a document.
#[cfg_attr(kiri_dead_code, expect(dead_code, reason = "tests/it/render_files.rs"))]
pub fn render_files(
    files: &[File],
    inputs: &Inputs,
    sending: &Sending,
    out: &mut impl Write,
) -> io::Result<Encoder> {
    let laid = driver::laid(driver::Content::Files(files), inputs);
    let page = output::Page::of(&inputs.theme);
    output::write(
        laid.lines(),
        &inputs.images,
        &inputs.caps,
        sending,
        page,
        out,
    )
}

/// Renders `file`, numbered `number` among the files shown together, under
/// its header, as `render_files` renders each of them, after the blank
/// line that comes between two files when `apart`, as [`render`] renders
/// a document. The pieces it places are numbered from `next`, one counter
/// for all the files of a run.
pub fn render_file(
    file: &File,
    number: usize,
    apart: bool,
    inputs: &Inputs,
    (sending, next): (&Sending, &mut u32),
    out: &mut impl Write,
) -> io::Result<Encoder> {
    let mut lines = Vec::new();
    if apart {
        lines.push(style::Line::blank());
    }
    lines.extend(driver::file(file, number, inputs));
    let page = output::Page::of(&inputs.theme);
    output::write_numbering(
        &lines,
        &inputs.images,
        &inputs.caps,
        sending,
        next,
        page,
        out,
    )
}

/// Shows `image` on its own, as large as fits the window and no larger
/// than its natural size: a raster image one pixel per terminal pixel, an
/// SVG in CSS pixels. A row is left below it for the shell's prompt. Does
/// nothing when `caps` cannot draw images. Returns what the terminal holds
/// of the image, and the image, to check that it came.
#[cfg_attr(
    kiri_dead_code,
    expect(dead_code, reason = "tests/it/render_images.rs")
)]
pub fn render_image(
    image: Source,
    caps: &Capabilities,
    sending: &Sending,
    out: &mut impl Write,
) -> io::Result<(Encoder, Images)> {
    render_image_on(image, caps, sending, output::Page::default(), out)
}

/// `render_image` on `page`, whose colours fill the rows beside the image,
/// as they do beside a document's lines.
pub fn render_image_on(
    image: Source,
    caps: &Capabilities,
    sending: &Sending,
    page: output::Page,
    out: &mut impl Write,
) -> io::Result<(Encoder, Images)> {
    let mut images = Images::new();
    if !caps.draws_images() {
        return Ok((Encoder::with(*sending, caps), images));
    }
    let Some(size) = size::on_its_own(&image, caps, 1) else {
        return Ok((Encoder::with(*sending, caps), images));
    };
    let key = ImageKey::from("");
    let lines = layout::image_rows(size::Placement::block(
        key.clone(),
        size,
        size::Shows::Image,
    ));
    images.insert(key, Ok(image));
    let encoder = output::write(&lines, &images, caps, sending, page, out)?;
    Ok((encoder, images))
}
