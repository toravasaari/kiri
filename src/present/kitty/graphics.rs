//! kitty's graphics protocol: sending images and showing them with Unicode
//! placeholders, or placed one row at a time.
//!
//! An image is sent once and then drawn as rows of placeholder characters,
//! which the terminal replaces with the image. The placeholders are ordinary
//! text, so the image scrolls with the document and survives in the
//! scrollback. A terminal that draws no placeholders, as zellij, is sent the
//! image without a placement, and each row of it is placed over its blank
//! cells and deleted by its number. This module only encodes: it takes
//! pixels already scaled to their final size and the cells they cover, and
//! knows nothing about layout, so the renderer can use another encoder for
//! terminals without this protocol.
//!
//! <https://sw.kovidgoyal.net/kitty/graphics-protocol/>

use std::io::{self, Write};
use std::num::NonZeroU32;
use std::ops::Range;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flate2::write::ZlibEncoder;

use crate::present::adapter::{Cells, Crop, Identity, Play};
use crate::present::cells::{Link, write_runs};
use crate::typeset::caps::{self, Effort};
use crate::typeset::images::decode::pixel_bytes;

/// The start of every sequence of the protocol, an APC with `G`: `ESC _ G`.
/// It ends with ST, `ESC \`.
pub const START: &str = "\x1b_G";

/// The protocol's limit for the base64 data in one escape sequence.
const CHUNK: usize = 4096;

/// The placeholder character the terminal replaces with a piece of an image.
pub const PLACEHOLDER: char = '\u{10EEEE}';

/// Combining characters that number the row and column of each placeholder
/// and carry its image id's most significant byte, in the order of kitty's
/// `rowcolumn-diacritics.txt`.
/// <https://sw.kovidgoyal.net/kitty/graphics-protocol/#unicode-placeholders>
#[rustfmt::skip]
pub const DIACRITICS: [char; 297] = [
    '\u{0305}', '\u{030D}', '\u{030E}', '\u{0310}', '\u{0312}', '\u{033D}', '\u{033E}', '\u{033F}',
    '\u{0346}', '\u{034A}', '\u{034B}', '\u{034C}', '\u{0350}', '\u{0351}', '\u{0352}', '\u{0357}',
    '\u{035B}', '\u{0363}', '\u{0364}', '\u{0365}', '\u{0366}', '\u{0367}', '\u{0368}', '\u{0369}',
    '\u{036A}', '\u{036B}', '\u{036C}', '\u{036D}', '\u{036E}', '\u{036F}', '\u{0483}', '\u{0484}',
    '\u{0485}', '\u{0486}', '\u{0487}', '\u{0592}', '\u{0593}', '\u{0594}', '\u{0595}', '\u{0597}',
    '\u{0598}', '\u{0599}', '\u{059C}', '\u{059D}', '\u{059E}', '\u{059F}', '\u{05A0}', '\u{05A1}',
    '\u{05A8}', '\u{05A9}', '\u{05AB}', '\u{05AC}', '\u{05AF}', '\u{05C4}', '\u{0610}', '\u{0611}',
    '\u{0612}', '\u{0613}', '\u{0614}', '\u{0615}', '\u{0616}', '\u{0617}', '\u{0657}', '\u{0658}',
    '\u{0659}', '\u{065A}', '\u{065B}', '\u{065D}', '\u{065E}', '\u{06D6}', '\u{06D7}', '\u{06D8}',
    '\u{06D9}', '\u{06DA}', '\u{06DB}', '\u{06DC}', '\u{06DF}', '\u{06E0}', '\u{06E1}', '\u{06E2}',
    '\u{06E4}', '\u{06E7}', '\u{06E8}', '\u{06EB}', '\u{06EC}', '\u{0730}', '\u{0732}', '\u{0733}',
    '\u{0735}', '\u{0736}', '\u{073A}', '\u{073D}', '\u{073F}', '\u{0740}', '\u{0741}', '\u{0743}',
    '\u{0745}', '\u{0747}', '\u{0749}', '\u{074A}', '\u{07EB}', '\u{07EC}', '\u{07ED}', '\u{07EE}',
    '\u{07EF}', '\u{07F0}', '\u{07F1}', '\u{07F3}', '\u{0816}', '\u{0817}', '\u{0818}', '\u{0819}',
    '\u{081B}', '\u{081C}', '\u{081D}', '\u{081E}', '\u{081F}', '\u{0820}', '\u{0821}', '\u{0822}',
    '\u{0823}', '\u{0825}', '\u{0826}', '\u{0827}', '\u{0829}', '\u{082A}', '\u{082B}', '\u{082C}',
    '\u{082D}', '\u{0951}', '\u{0953}', '\u{0954}', '\u{0F82}', '\u{0F83}', '\u{0F86}', '\u{0F87}',
    '\u{135D}', '\u{135E}', '\u{135F}', '\u{17DD}', '\u{193A}', '\u{1A17}', '\u{1A75}', '\u{1A76}',
    '\u{1A77}', '\u{1A78}', '\u{1A79}', '\u{1A7A}', '\u{1A7B}', '\u{1A7C}', '\u{1B6B}', '\u{1B6D}',
    '\u{1B6E}', '\u{1B6F}', '\u{1B70}', '\u{1B71}', '\u{1B72}', '\u{1B73}', '\u{1CD0}', '\u{1CD1}',
    '\u{1CD2}', '\u{1CDA}', '\u{1CDB}', '\u{1CE0}', '\u{1DC0}', '\u{1DC1}', '\u{1DC3}', '\u{1DC4}',
    '\u{1DC5}', '\u{1DC6}', '\u{1DC7}', '\u{1DC8}', '\u{1DC9}', '\u{1DCB}', '\u{1DCC}', '\u{1DD1}',
    '\u{1DD2}', '\u{1DD3}', '\u{1DD4}', '\u{1DD5}', '\u{1DD6}', '\u{1DD7}', '\u{1DD8}', '\u{1DD9}',
    '\u{1DDA}', '\u{1DDB}', '\u{1DDC}', '\u{1DDD}', '\u{1DDE}', '\u{1DDF}', '\u{1DE0}', '\u{1DE1}',
    '\u{1DE2}', '\u{1DE3}', '\u{1DE4}', '\u{1DE5}', '\u{1DE6}', '\u{1DFE}', '\u{20D0}', '\u{20D1}',
    '\u{20D4}', '\u{20D5}', '\u{20D6}', '\u{20D7}', '\u{20DB}', '\u{20DC}', '\u{20E1}', '\u{20E7}',
    '\u{20E9}', '\u{20F0}', '\u{2CEF}', '\u{2CF0}', '\u{2CF1}', '\u{2DE0}', '\u{2DE1}', '\u{2DE2}',
    '\u{2DE3}', '\u{2DE4}', '\u{2DE5}', '\u{2DE6}', '\u{2DE7}', '\u{2DE8}', '\u{2DE9}', '\u{2DEA}',
    '\u{2DEB}', '\u{2DEC}', '\u{2DED}', '\u{2DEE}', '\u{2DEF}', '\u{2DF0}', '\u{2DF1}', '\u{2DF2}',
    '\u{2DF3}', '\u{2DF4}', '\u{2DF5}', '\u{2DF6}', '\u{2DF7}', '\u{2DF8}', '\u{2DF9}', '\u{2DFA}',
    '\u{2DFB}', '\u{2DFC}', '\u{2DFD}', '\u{2DFE}', '\u{2DFF}', '\u{A66F}', '\u{A67C}', '\u{A67D}',
    '\u{A6F0}', '\u{A6F1}', '\u{A8E0}', '\u{A8E1}', '\u{A8E2}', '\u{A8E3}', '\u{A8E4}', '\u{A8E5}',
    '\u{A8E6}', '\u{A8E7}', '\u{A8E8}', '\u{A8E9}', '\u{A8EA}', '\u{A8EB}', '\u{A8EC}', '\u{A8ED}',
    '\u{A8EE}', '\u{A8EF}', '\u{A8F0}', '\u{A8F1}', '\u{AAB0}', '\u{AAB2}', '\u{AAB3}', '\u{AAB7}',
    '\u{AAB8}', '\u{AABE}', '\u{AABF}', '\u{AAC1}', '\u{FE20}', '\u{FE21}', '\u{FE22}', '\u{FE23}',
    '\u{FE24}', '\u{FE25}', '\u{FE26}', '\u{10A0F}', '\u{10A38}', '\u{1D185}', '\u{1D186}', '\u{1D187}',
    '\u{1D188}', '\u{1D189}', '\u{1D1AA}', '\u{1D1AB}', '\u{1D1AC}', '\u{1D1AD}', '\u{1D242}', '\u{1D243}',
    '\u{1D244}',
];

/// The most rows or columns one image can cover: one per diacritic. The
/// kitty adapter's limit, which detection gives the layout.
pub const MAX_CELLS: u16 = DIACRITICS.len() as u16;

/// The layout's copy, for capabilities made without asking a terminal, is
/// kept in step here.
const _: () = assert!(caps::MAX_CELLS == MAX_CELLS);

/// Pixels to send: 8-bit RGBA, row by row, `width * height * 4` bytes.
pub struct Pixels<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

/// Sends `pixels` as image `id`, compressed, with a virtual placement over
/// `cells`. Nothing appears until [`write_row_linked`] draws the placeholders.
/// An image whose every alpha is 255 goes as RGB, three bytes a pixel,
/// which the terminal then keeps at three; use [`transmit_rgba`] for one
/// that gets frames.
pub fn transmit(
    out: &mut impl Write,
    id: Identity,
    pixels: &Pixels,
    cells: Cells,
    effort: Effort,
) -> io::Result<()> {
    check_cells(cells)?;
    let (opaque, payload) = prepared(pixels, effort)?;
    let size = (pixels.width, pixels.height);
    transmit_prepared(out, id, size, (cells, opaque), &payload)
}

/// [`transmit`] that always sends four bytes a pixel: the terminal widens an
/// image to four when it gets frames, so there is nothing to save.
pub fn transmit_rgba(
    out: &mut impl Write,
    id: Identity,
    pixels: &Pixels,
    cells: Cells,
    effort: Effort,
) -> io::Result<()> {
    send_over(out, id, pixels, cells, effort)
}

/// Whether every pixel of `pixels` has an alpha of 255, so that [`transmit`]
/// leaves the alpha out. Stops at the first pixel that does not.
pub fn is_opaque(pixels: &Pixels) -> bool {
    pixels
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| pixel[3] == 255)
}

fn send_over(
    out: &mut impl Write,
    id: Identity,
    pixels: &Pixels,
    cells: Cells,
    effort: Effort,
) -> io::Result<()> {
    check_cells(cells)?;
    let payload = compressed(pixels, false, effort)?;
    announce(
        out,
        id,
        (pixels.width, pixels.height),
        cells,
        false,
        &payload,
    )
}

fn check_cells(cells: Cells) -> io::Result<()> {
    if !(1..=MAX_CELLS).contains(&cells.columns) || !(1..=MAX_CELLS).contains(&cells.rows) {
        return Err(invalid(&format!(
            "an image covers 1 to {MAX_CELLS} rows and columns"
        )));
    }
    Ok(())
}

/// Writes the transmission of image `id` of `size` pixels, whose `payload`
/// is made, with a virtual placement over `cells`.
fn announce(
    out: &mut impl Write,
    id: Identity,
    size: (u32, u32),
    cells: Cells,
    rgb: bool,
    payload: &[u8],
) -> io::Result<()> {
    let keys = format!(
        "a=T,U=1,q=2,f={},o=z,i={},s={},v={},c={},r={}",
        if rgb { 24 } else { 32 },
        id.value(),
        size.0,
        size.1,
        cells.columns,
        cells.rows
    );
    // kitty draws the placeholders on the screen anew only after a command
    // with `U=1`, and the image is there only with its last chunk. Not in
    // every chunk, as kitty goes through all the placeholders for each.
    // The protocol lists only `m` and `q` for a later chunk; kitty reads
    // `U` from it all the same, and Ghostty ignores it.
    write_chunks_as(out, &keys, ("", "U=1,"), payload)
}

/// What [`transmit`] and [`transmit_unplaced`] send of `pixels`, made ahead:
/// whether they are opaque, and the payload, compressed as `effort` says.
pub fn prepared(pixels: &Pixels, effort: Effort) -> io::Result<(bool, Vec<u8>)> {
    let opaque = is_opaque(pixels);
    Ok((opaque, compressed(pixels, opaque, effort)?))
}

/// [`transmit`] of a still whose payload [`prepared`] made, of `size`
/// pixels.
pub fn transmit_prepared(
    out: &mut impl Write,
    id: Identity,
    size: (u32, u32),
    (cells, opaque): (Cells, bool),
    payload: &[u8],
) -> io::Result<()> {
    check_cells(cells)?;
    announce(out, id, size, cells, opaque, payload)
}

/// [`transmit_unplaced`] of a still whose payload [`prepared`] made, of
/// `size` pixels.
pub fn transmit_unplaced_prepared(
    out: &mut impl Write,
    id: Identity,
    size: (u32, u32),
    opaque: bool,
    payload: &[u8],
) -> io::Result<()> {
    store_payload(out, id, size, opaque, payload)
}

/// Sends `pixels` as image `id`, compressed, without placing it: a
/// [`place`] puts it on the screen.
pub fn transmit_only(
    out: &mut impl Write,
    id: Identity,
    pixels: &Pixels,
    effort: Effort,
) -> io::Result<()> {
    store(out, id, pixels, effort)
}

/// Sends `pixels` as image `id`, compressed, without placing it, with their
/// alpha.
fn store(out: &mut impl Write, id: Identity, pixels: &Pixels, effort: Effort) -> io::Result<()> {
    let payload = compressed(pixels, false, effort)?;
    store_payload(out, id, (pixels.width, pixels.height), false, &payload)
}

fn store_payload(
    out: &mut impl Write,
    id: Identity,
    size: (u32, u32),
    rgb: bool,
    payload: &[u8],
) -> io::Result<()> {
    let keys = format!(
        "a=t,q=2,f={},o=z,i={},s={},v={}",
        if rgb { 24 } else { 32 },
        id.value(),
        size.0,
        size.1
    );
    write_chunks(out, &keys, payload)
}

/// Sends `pixels` as image `id`, compressed, without placing it, as RGB
/// when it is opaque, as [`transmit`] does: for a terminal that places its
/// images itself, which a [`place_row`] then shows a part of.
pub fn transmit_unplaced(
    out: &mut impl Write,
    id: Identity,
    pixels: &Pixels,
    effort: Effort,
) -> io::Result<()> {
    let (opaque, payload) = prepared(pixels, effort)?;
    transmit_unplaced_prepared(out, id, (pixels.width, pixels.height), opaque, &payload)
}

/// Adds `pixels` to image `id` as its next frame, shown for `gap` before
/// the one after it. The frame is as large as the image.
pub fn transmit_frame(
    out: &mut impl Write,
    id: Identity,
    pixels: &Pixels,
    gap: Duration,
    effort: Effort,
) -> io::Result<()> {
    let keys = format!(
        "a=f,q=2,f=32,o=z,i={},s={},v={},z={}",
        id.value(),
        pixels.width,
        pixels.height,
        gap.as_millis()
    );
    // The chunks after the first name the action too: kitty shows a frame
    // that comes in chunks only when they do.
    let payload = compressed(pixels, false, effort)?;
    write_chunks_as(out, &keys, ("a=f,", "a=f,"), &payload)
}

/// Sets how long the first frame of image `id` stays: the protocol gives
/// the root frame no gap of its own when it is sent.
pub fn first_frame_gap(out: &mut impl Write, id: Identity, gap: Duration) -> io::Result<()> {
    write!(
        out,
        "{START}a=a,q=2,i={},r=1,z={}\x1b\\",
        id.value(),
        gap.as_millis()
    )
}

/// Tells the terminal what to do with the animation of image `id`. The
/// protocol's loop count is one more than the plays: `v=2` plays once, and
/// `v=1` plays without end.
pub fn control(out: &mut impl Write, id: Identity, control: Play) -> io::Result<()> {
    let id = id.value();
    let loops = |plays: Option<NonZeroU32>| plays.map_or(1, |plays| plays.get().saturating_add(1));
    match control {
        Play::Stop => write!(out, "{START}a=a,q=2,i={id},s=1\x1b\\"),
        Play::Replay(plays) => write!(
            out,
            "{START}a=a,q=2,i={id},c=1,s=3,v={}\x1b\\",
            loops(plays)
        ),
        Play::Show(frame) => write!(out, "{START}a=a,q=2,i={id},c={frame}\x1b\\"),
    }
}

/// Places image `id` at the cursor, `down` pixels below the top of its
/// cell, over the text there, without moving the cursor. Clearing the
/// screen takes the placement away, and with it the image, when nothing
/// else places it.
pub fn place(out: &mut impl Write, id: Identity, down: u16) -> io::Result<()> {
    write!(
        out,
        "{START}a=p,q=2,i={},C=1,Y={down},z=1\x1b\\",
        id.value()
    )
}

/// [`place`] as placement `number` of the image, for a terminal that keeps a
/// placement apart by its image and number: placing the same pair again
/// somewhere else leaves a stuck copy in zellij. `number` is not 0, which
/// means none.
pub fn place_numbered(
    out: &mut impl Write,
    id: Identity,
    number: u32,
    down: u16,
) -> io::Result<()> {
    if number == 0 {
        return Err(invalid("a numbered placement has a number"));
    }
    write!(
        out,
        "{START}a=p,q=2,i={},p={number},C=1,Y={down},z=1\x1b\\",
        id.value()
    )
}

/// `pixels`, checked against their size, compressed as `effort` says and in
/// base64: as RGB when `rgb`, without their alpha, and otherwise as they are.
fn compressed(pixels: &Pixels, rgb: bool, effort: Effort) -> io::Result<Vec<u8>> {
    let expected = pixel_bytes((pixels.width, pixels.height));
    if pixels.rgba.len() as u64 != expected {
        return Err(invalid("pixel data does not match the image size"));
    }
    let mut compressor = ZlibEncoder::new(Vec::new(), effort.level());
    if rgb {
        let dropped: Vec<u8> = (pixels.rgba.as_chunks::<4>().0.iter())
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect();
        compressor.write_all(&dropped)?;
    } else {
        compressor.write_all(pixels.rgba)?;
    }
    Ok(STANDARD.encode(compressor.finish()?).into_bytes())
}

/// A cursor move that changes nothing: save the cursor, restore it.
/// kitty 0.48.2, with the cursor hidden as the pager has it, shows an image
/// sent again under placeholders that are on the screen already only once
/// it gets more output, although the last chunk has `U=1` (`announce`). So the move is written in a write of its
/// own after the images a check sent again. The move alone is not enough:
/// without that `U=1`, an image in chunks stays blank after it too.
pub const NUDGE: &str = "\x1b7\x1b8";

/// Writes [`NUDGE`].
pub fn nudge(out: &mut impl Write) -> io::Result<()> {
    out.write_all(NUDGE.as_bytes())
}

/// Deletes image `id` from the terminal: its placements, and its data, so
/// that the terminal frees the memory it took.
pub fn delete(out: &mut impl Write, id: Identity) -> io::Result<()> {
    write!(out, "{START}a=d,d=I,i={},q=2\x1b\\", id.value())
}

/// The image the shade over a panel's surroundings is made of. Ghostty
/// draws every image shown through placeholders at depth -1, as deep as the
/// shade, and of images at one depth those with the larger id over the
/// others: the shade has an id above every image's, which
/// [`Identity::of`] leaves to it.
pub const SHADE_ID: u32 = 0xFFFF_FFFF;
const SHADE: Identity = Identity::new(SHADE_ID);

/// The pixels across and down of the shade's image, which is one colour
/// all over. The terminal smooths an image when it stretches it, and fades
/// its outermost half pixel into what is behind: a pixel stretched over an
/// area would fade across all of it, and this many only at its very edge.
const SHADE_SIDE: u32 = 128;

/// How many pixels in from each edge of the shade's image a placement starts.
/// The fade at the edge of the image would otherwise show as a light line
/// wherever the shade meets an area that is not shaded, or another shaded
/// area, at the edges of the panel and the window; from inside the image the
/// colour is the same all the way to the edge of the area.
const SHADE_INSET: u32 = 2;

/// Sends the shade's image: black all over, `alpha` of 255 opaque.
pub fn send_shade(out: &mut impl Write, alpha: u8, effort: Effort) -> io::Result<()> {
    let side = SHADE_SIDE;
    let pixel = [0, 0, 0, alpha];
    let rgba: Vec<u8> = pixel.repeat((side * side) as usize);
    let pixels = Pixels {
        width: side,
        height: side,
        rgba: &rgba,
    };
    write!(
        out,
        "{START}a=t,q=2,f=32,o=z,s={side},v={side},i={SHADE_ID};"
    )?;
    out.write_all(&compressed(&pixels, false, effort)?)?;
    out.write_all(b"\x1b\\")
}

/// Places the shade as placement `number` over the `columns` and `rows`
/// from the cursor, without moving it. The placement shows the image from
/// [`SHADE_INSET`] pixels in, not from its edges.
pub fn place_shade(
    out: &mut impl Write,
    number: u32,
    (columns, rows): (usize, usize),
) -> io::Result<()> {
    let inset = SHADE_INSET;
    let side = SHADE_SIDE - 2 * inset;
    write!(
        out,
        "{START}a=p,q=2,i={SHADE_ID},p={number},c={columns},r={rows},x={inset},y={inset},w={side},h={side},C=1,z={SHADE_Z}\x1b\\"
    )
}

/// Takes the shade away: its placements and its image.
pub fn delete_shade(out: &mut impl Write) -> io::Result<()> {
    delete(out, SHADE)
}

/// Where the shade lies in depth: over the pictures, whether placed as
/// cells of text or directly, and the backgrounds, and under the text,
/// which the pager dims itself where it draws it.
pub const SHADE_Z: i32 = -1;

/// Where a piece placed by [`place_row`] lies in depth: under the shade,
/// so that a panel dims the pictures around it, and under the text but over
/// the cells' backgrounds, so that a bar written over the piece's row has
/// to be cut out of the piece.
pub const PIECE_Z: i32 = -2;

/// The shade dims the pieces only from above them.
const _: () = assert!(PIECE_Z < SHADE_Z);

/// Places what `crop` shows at the cursor, over its cells of one row, as
/// placement `number` of its image, under the text at [`PIECE_Z`], without
/// moving the cursor. Placing the same number again with another crop
/// leaves a stuck copy in zellij that no delete takes away, so a number is
/// placed again only after [`delete_placement`].
pub fn place_row(out: &mut impl Write, crop: &Crop, number: u32) -> io::Result<()> {
    // kitty takes 0 for no number, and a width or height of 0 for the rest
    // of the image.
    if number == 0 || crop.width == 0 || crop.height == 0 || crop.columns == 0 {
        return Err(invalid("a placed row shows some pixels under a number"));
    }
    let Crop {
        x,
        y,
        width,
        height,
        columns,
        ..
    } = *crop;
    write!(
        out,
        "{START}a=p,i={},p={number},x={x},y={y},w={width},h={height},c={columns},r=1,C=1,z={PIECE_Z},q=2\x1b\\",
        crop.image.value()
    )
}

/// Deletes placement `number` of image `id`, and leaves the image and its
/// other placements.
pub fn delete_placement(out: &mut impl Write, id: Identity, number: u32) -> io::Result<()> {
    if number == 0 {
        return Err(invalid("a placement is deleted by its number"));
    }
    write!(out, "{START}a=d,d=i,i={},p={number},q=2\x1b\\", id.value())
}

/// The placement id of the virtual placements [`check`] makes.
const CHECK: u32 = 0x4B49_5249;

/// Asks the terminal whether it holds image `id`, sent for `cells`: a
/// virtual placement over the same cells, which the terminal answers as
/// [`checked`] reads, and which goes again at once. It looks as the
/// image's own placement does, should the terminal draw it meanwhile.
pub fn check(out: &mut impl Write, id: Identity, cells: Cells) -> io::Result<()> {
    let (columns, rows) = (cells.columns, cells.rows);
    write!(
        out,
        "{START}a=p,U=1,i={},p={CHECK},c={columns},r={rows}\x1b\\",
        id.value()
    )?;
    delete_placement(out, id, CHECK)
}

/// What `answer`, one APC sequence from the terminal, says about an
/// image [`check`] asked about: its id, and whether the terminal holds
/// it. `None` for any other answer, and for an error other than the
/// image not being there.
pub fn checked(answer: &[u8]) -> Option<(Identity, bool)> {
    let answer = std::str::from_utf8(answer).ok()?;
    let body = answer.strip_prefix(START)?.strip_suffix("\x1b\\")?;
    let (keys, message) = body.split_once(';')?;
    let (id, placement) = keys.strip_prefix("i=")?.split_once(",p=")?;
    let id: u32 = id.parse().ok()?;
    if placement.parse() != Ok(CHECK) || id == 0 {
        return None;
    }
    let held = match message {
        "OK" => true,
        _ if message.starts_with("ENOENT:") => false,
        _ => return None,
    };
    Some((Identity::new(id), held))
}

/// Writes `payload` in chunks of at most [`CHUNK`] bytes. The first sequence
/// carries `keys`; `m=1` marks every chunk but the last.
fn write_chunks(out: &mut impl Write, keys: &str, payload: &[u8]) -> io::Result<()> {
    write_chunks_as(out, keys, ("", ""), payload)
}

/// `write_chunks`, with `lead` before the keys of each chunk between the
/// first and the last, and `last` before those of the last, when it is not
/// the first too.
fn write_chunks_as(
    out: &mut impl Write,
    keys: &str,
    (lead, last): (&str, &str),
    payload: &[u8],
) -> io::Result<()> {
    let mut chunks = payload.chunks(CHUNK).peekable();
    let mut first = true;
    while let Some(chunk) = chunks.next() {
        let more = u8::from(chunks.peek().is_some());
        if first {
            write!(out, "{START}{keys},m={more};")?;
            first = false;
        } else {
            let lead = if more == 1 { lead } else { last };
            write!(out, "{START}{lead}q=2,m={more};")?;
        }
        out.write_all(chunk)?;
        out.write_all(b"\x1b\\")?;
    }
    Ok(())
}

/// How the placeholders of a row tell their position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Each cell names its row, its column and the id's high byte.
    Whole,
    /// The first cell names them, and the first where a link starts or
    /// ends; the terminal takes the others from the cell on their left, as
    /// the protocol allows. A screen of images is then about 4 bytes a cell
    /// instead of 10, under the 8 bytes a cell past which tmux drops
    /// output. Text written later over the middle of the row
    /// leaves the cells after it showing another part of the image, as they
    /// then take their position from the text's cells.
    Short,
}

/// Writes the cells `columns` of row `row` of image `id` as placeholders,
/// one for each column, so that a row can show any part of the image. The
/// foreground colour carries the low 24 bits of the id and a third diacritic
/// carries its high byte, on each cell or as `form` says. The colour is
/// reset at the end.
#[cfg(test)]
pub fn write_row(
    out: &mut impl Write,
    id: Identity,
    row: u16,
    columns: Range<u16>,
    form: Form,
) -> io::Result<()> {
    write_row_linked(out, id, row, columns, &[], form)
}

/// `write_row`, with each of `links` as an OSC 8 hyperlink round the
/// placeholders it covers, as for text: kitty keeps a hyperlink on the
/// cells of placeholders and opens it as it does a link in text. The links
/// are in order and do not overlap.
pub fn write_row_linked(
    out: &mut impl Write,
    id: Identity,
    row: u16,
    columns: Range<u16>,
    links: &[Link<'_>],
    form: Form,
) -> io::Result<()> {
    if row >= MAX_CELLS || columns.end > MAX_CELLS || columns.start > columns.end {
        return Err(invalid("placeholder position has no diacritic"));
    }
    let [high, red, green, blue] = id.value().to_be_bytes();
    write!(out, "\x1b[38;2;{red};{green};{blue}m")?;
    let row = DIACRITICS[usize::from(row)];
    // The id's most significant byte, which the colour has no room for.
    let high = DIACRITICS[usize::from(high)];
    let columns = &DIACRITICS[usize::from(columns.start)..usize::from(columns.end)];
    // A cell names its position when it is the first, and in the short form
    // when it is the first where a link starts or ends.
    write_runs(out, columns.len() as u16, links, |out, at, fresh| {
        let column = columns[usize::from(at)];
        match fresh || form == Form::Whole {
            true => write!(out, "{PLACEHOLDER}{row}{column}{high}"),
            false => write!(out, "{PLACEHOLDER}"),
        }
    })?;
    out.write_all(b"\x1b[39m")
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
mod tests;
