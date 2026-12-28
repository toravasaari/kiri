#!/usr/bin/env python3
"""Writes the two example PDFs that try the limits of PDF pages.

usage: python3 -I tests/fixtures/pdf/examples.py [DIRECTORY]
       python3 -I tests/fixtures/pdf/examples.py --check [DIRECTORY]

The files are committed, in examples/ (where DIRECTORY is not given), and this
script only remakes them. It has no clock and no randomness. Unlike the other
scripts here it needs Pillow, for JPEG, JPEG 2000 and CCITT G4; another Pillow
or zlib may give other bytes.

- S11a-pdf.pdf: thirteen pages of compressions, colours, fonts, page sizes,
  heavy drawing, a broken page and text to search. Each page says what one should see.
- S11b-long.pdf: 1000 light A4 pages with a big page number, its objects in
  compressed object streams with a cross-reference stream (PDF 1.5).

Each file carries the SHA-256 of this script, writer.py and the embedded font
in a comment, so `--check` can tell, with nothing but Python, whether the files
were made from these as they are now. The embedded font is
tests/fixtures/fonts/DejaVuSans.ttf (its licence is beside it and allows
embedding). Nothing else comes from another document.
"""
import base64
import hashlib
import io
import math
import os
import struct
import sys
import zlib
from typing import Callable, NamedTuple

HERE = os.path.dirname(os.path.abspath(__file__))
# python3 -I does not look in the script's folder for modules.
sys.path.insert(0, HERE)

from writer import pdf, pdf_packed, stream, write_files  # noqa: E402

EXAMPLES = os.path.normpath(os.path.join(HERE, "..", "..", "..", "examples"))
FONT = os.path.join(HERE, "..", "fonts", "DejaVuSans.ttf")
# The two files are this large together at most: they stay in git's history.
LARGEST = 2_000_000
MARK = b"%kiri-examples-sha256 "

A4 = (595, 842)
TICKET = (150, 80)
RECEIPT = (200, 6000)
MARGIN = 40


def digest():
    """The SHA-256 of the scripts and the font that make the files."""
    sha = hashlib.sha256()
    for path in (os.path.join(HERE, "examples.py"), os.path.join(HERE, "writer.py"), FONT):
        with open(path, "rb") as made_of:
            sha.update(made_of.read())
    return sha.hexdigest().encode()


# Text and streams.


def literal(text):
    """A PDF string of `text` in WinAnsiEncoding."""
    raw = text.encode("cp1252")
    for special in (b"\\", b"(", b")"):
        raw = raw.replace(special, b"\\" + special)
    return b"(" + raw + b")"


def text(x, y, size, words, font=b"F1", colour=b"0 g"):
    return b"BT /%s %g Tf %s %g %g Td %s Tj ET\n" % (font, size, colour, x, y, literal(words))


def heading(height, title, lines):
    """The heading of a page `height` points tall and the lines below it that
    say what one should see."""
    out = text(MARGIN, height - 52, 22, title, b"B")
    for at, line in enumerate(lines):
        out += text(MARGIN, height - 76 - 15 * at, 11, line)
    return out


def flate(data, dictionary=b""):
    return stream(dictionary + b" /Filter /FlateDecode", zlib.compress(data, 9))


# How a page's number is written, in grey.
GREY = b"0.45 g"


def folio(place, size):
    """The number of the page at `place` in the file, in the outer bottom
    corner of an open book: odd pages at the right, even ones at the left."""
    wide, tall = size
    words = str(place)
    if size == TICKET:
        # Inside the frame, which leaves no margin.
        points, edge, bottom = 5, 10, 9
    elif size == RECEIPT:
        points, edge, bottom = 8, 12, 8
    else:
        points = round(9 * min(wide, tall) / A4[0])
        edge, bottom = points * 40 / 9, points * 22 / 9
    # Helvetica's digits are 556 thousandths wide.
    x = wide - edge - len(words) * 0.556 * points if place % 2 else edge
    return text(round(x, 1), round(bottom, 1), points, words, colour=GREY)


class Document:
    """The objects of a document; object 1 is the catalog, object 2 the page
    tree."""

    def __init__(self):
        self.objects = [b"", b""]
        font = b"<< /Type /Font /Subtype /Type1 /BaseFont /%s /Encoding /WinAnsiEncoding >>"
        self.fonts = {
            b"F1": self.add(font % b"Helvetica"),
            b"B": self.add(font % b"Helvetica-Bold"),
        }
        # The hidden layer of the document, if a page has one.
        self.layer = None
        # The place in the file of each page that shows a number, by the
        # page's object number.
        self.places = {}

    def hidden_layer(self, name):
        """A layer that is off, listed in the catalog by the caller."""
        self.layer = self.add(b"<< /Type /OCG /Name %s >>" % literal(name))
        return self.layer

    def add(self, body):
        self.objects.append(body)
        return len(self.objects)

    def reserve(self, count):
        """Numbers for `count` objects that are written later."""
        return [self.add(b"") for _ in range(count)]

    def set(self, number, body):
        self.objects[number - 1] = body

    def page(self, number, size, content, fonts=None, resources=b"", extra=b""):
        """Writes the page `number`, `size` points, with `content`."""
        if number in self.places:
            content += folio(self.places[number], size)
        named = {**self.fonts, **(fonts or {})}
        font_map = b" ".join(b"/%s %d 0 R" % (name, at) for name, at in named.items())
        contents = self.add(flate(content))
        self.set(
            number,
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d %d] /Contents %d 0 R "
            b"/Resources << /Font << %s >> %s >> %s >>"
            % (size[0], size[1], contents, font_map, resources, extra),
        )

    def tree(self, pages):
        kids = b" ".join(b"%d 0 R" % page for page in pages)
        self.set(2, b"<< /Type /Pages /Kids [%s] /Count %d >>" % (kids, len(pages)))


# The pictures of page 2.

WIDE, TALL = 320, 240


def picture():
    """A gradient with a yellow disc and a red square."""
    from PIL import Image, ImageDraw

    image = Image.new("RGB", (WIDE, TALL))
    pixels = image.load()
    for y in range(TALL):
        for x in range(WIDE):
            pixels[x, y] = (x * 255 // WIDE, y * 255 // TALL, 255 - x * 255 // WIDE)
    draw = ImageDraw.Draw(image)
    draw.ellipse((90, 50, 230, 190), fill=(250, 210, 40))
    draw.rectangle((0, 0, 40, 40), fill=(220, 30, 30))
    return image


def lzw(data):
    """`data` compressed as PDF's LZWDecode reads it, with early change."""
    out, buffer, held = bytearray(), 0, 0

    def put(code, width):
        nonlocal buffer, held
        buffer = (buffer << width) | code
        held += width
        while held >= 8:
            held -= 8
            out.append((buffer >> held) & 255)
        buffer &= (1 << held) - 1

    def fresh():
        return {bytes([at]): at for at in range(256)}, 258, 9

    table, following, width = fresh()
    put(256, width)
    run = b""
    for byte in data:
        longer = run + bytes([byte])
        if longer in table:
            run = longer
            continue
        put(table[run], width)
        table[longer] = following
        following += 1
        if following + 1 > (1 << width) and width < 12:
            width += 1
        if following >= 4094:
            put(256, width)
            table, following, width = fresh()
        run = bytes([byte])
    put(table[run], width)
    put(257, width)
    if held:
        put(0, 8 - held)
    return bytes(out)


def run_length(data):
    """`data` as PDF's RunLengthDecode reads it, in literal runs only."""
    out = bytearray()
    for at in range(0, len(data), 128):
        piece = data[at : at + 128]
        out.append(len(piece) - 1)
        out += piece
    out.append(128)
    return bytes(out)


def png_predicted(data):
    """The rows of `data`, each with PNG's filter Up."""
    across = WIDE * 3
    out, above = bytearray(), bytes(across)
    for at in range(0, len(data), across):
        row = data[at : at + across]
        out.append(2)
        out += bytes((here - up) & 255 for here, up in zip(row, above))
        above = row
    return bytes(out)


def encoded(image, format, **options):
    out = io.BytesIO()
    image.save(out, format, **options)
    return out.getvalue()


def group4(image):
    """The CCITT G4 data of the one-bit `image`, with its white pixels as
    CCITT's white runs, as CCITTFaxDecode and JBIG2 both take them."""
    from PIL import Image, ImageChops

    def strip(bits):
        tiff = encoded(bits, "TIFF", compression="group4", tiffinfo={278: bits.height})
        tags = Image.open(io.BytesIO(tiff)).tag_v2
        (offset,), (count,) = tags[273], tags[279]
        return tiff[offset : offset + count], tags[262]

    data, photometric = strip(image)
    if photometric == 1:
        # libtiff codes a 1 as a black run; here a 1 is white.
        data, _ = strip(ImageChops.invert(image))
    return data


def jbig2(image):
    """A JBIG2 page of one generic region, which takes the G4 data as it is."""
    wide, tall = image.size

    def segment(number, kind, data):
        return struct.pack(">IBBBI", number, kind, 0, 1, len(data)) + data

    information = struct.pack(">IIIIBH", wide, tall, 0, 0, 0, 0)
    region = struct.pack(">IIIIBB", wide, tall, 0, 0, 0, 1) + group4(image)
    return segment(0, 48, information) + segment(1, 38, region)


def image_object(colours, bits, filters, data, extra=b"", size=(WIDE, TALL)):
    named = b" /Filter " + filters if filters else b""
    return stream(
        b" /Type /XObject /Subtype /Image /Width %d /Height %d /ColorSpace %s "
        b"/BitsPerComponent %d%s %s" % (size[0], size[1], colours, bits, named, extra),
        data,
    )


def cells():
    """The name and image object of each cell of page 2, in reading order."""
    colour = picture()
    raw = colour.tobytes()
    black = colour.convert("1")
    rgb, gray = b"/DeviceRGB", b"/DeviceGray"
    fax = b"/DecodeParms << /K -1 /Columns %d /Rows %d >>" % (WIDE, TALL)
    predictor = b"/DecodeParms << /Predictor 15 /Colors 3 /Columns %d >>" % WIDE
    jpeg = encoded(colour, "JPEG", quality=85)
    progressive = encoded(colour, "JPEG", quality=85, progressive=True)
    cmyk = encoded(colour.convert("CMYK"), "JPEG", quality=85)
    jpx = encoded(colour, "JPEG2000", quality_mode="rates", quality_layers=[20])
    ascii85 = base64.a85encode(zlib.compress(raw, 9)) + b"~>"
    return [
        ("Raw", image_object(rgb, 8, b"", raw)),
        ("Flate", image_object(rgb, 8, b"/FlateDecode", zlib.compress(raw, 9))),
        (
            "Flate with PNG predictor",
            image_object(
                rgb, 8, b"/FlateDecode", zlib.compress(png_predicted(raw), 9), predictor
            ),
        ),
        ("LZW", image_object(rgb, 8, b"/LZWDecode", lzw(raw))),
        ("RunLength", image_object(rgb, 8, b"/RunLengthDecode", run_length(raw))),
        ("ASCII85 and Flate", image_object(rgb, 8, b"[/ASCII85Decode /FlateDecode]", ascii85)),
        ("JPEG", image_object(rgb, 8, b"/DCTDecode", jpeg)),
        ("JPEG, progressive", image_object(rgb, 8, b"/DCTDecode", progressive)),
        (
            "JPEG, CMYK",
            image_object(b"/DeviceCMYK", 8, b"/DCTDecode", cmyk, b"/Decode [1 0 1 0 1 0 1 0]"),
        ),
        ("JPEG 2000", image_object(rgb, 8, b"/JPXDecode", jpx)),
        ("CCITT G4", image_object(gray, 1, b"/CCITTFaxDecode", group4(black), fax)),
        ("JBIG2", image_object(gray, 1, b"/JBIG2Decode", jbig2(black))),
    ]


def pictures_page(document, number):
    content = heading(
        A4[1],
        "One picture, twelve ways",
        [
            "Each cell is the same picture, stored with another compression.",
            "The colour cells look alike, but for CMYK: its blue turns teal along a visible edge,",
            "as in Ghostscript; poppler draws it duller but smooth.",
            "The two black and white cells, CCITT G4 and JBIG2, are the same.",
        ],
    )
    names = []
    for at, (name, body) in enumerate(cells()):
        column, row = at % 3, at // 3
        x, y = MARGIN + column * 177.5, 560 - row * 155
        content += b"q 160 0 0 120 %g %g cm /I%d Do Q\n" % (x, y, at)
        content += text(x, y - 14, 11, name)
        names.append(b"/I%d %d 0 R" % (at, document.add(body)))
    document.page(number, A4, content, resources=b"/XObject << %s >>" % b" ".join(names))


# Page 3: colours.


def fixed(value):
    """A number of an ICC profile, 16 bits after the point."""
    return struct.pack(">i", round(value * 65536))


def swapped_profile():
    """An ICC profile of RGB whose red and blue are swapped: sRGB's primaries
    for the other channel, with a gamma of 2.2."""

    def xyz(x, y, z):
        return b"XYZ \0\0\0\0" + fixed(x) + fixed(y) + fixed(z)

    curve = b"curv\0\0\0\0" + struct.pack(">IH", 1, round(2.2 * 256))
    name = b"Red and blue swapped\0"
    description = b"desc\0\0\0\0" + struct.pack(">I", len(name)) + name + bytes(79)
    tags = [
        (b"desc", description),
        (b"cprt", b"text\0\0\0\0No rights reserved\0"),
        (b"wtpt", xyz(0.9642, 1.0, 0.8249)),
        (b"rXYZ", xyz(0.1431, 0.0606, 0.7139)),
        (b"gXYZ", xyz(0.3851, 0.7169, 0.0971)),
        (b"bXYZ", xyz(0.4361, 0.2225, 0.0139)),
        (b"rTRC", curve),
        (b"gTRC", curve),
        (b"bTRC", curve),
    ]
    start = 128 + 4 + 12 * len(tags)
    table, data = struct.pack(">I", len(tags)), b""
    for signature, body in tags:
        table += struct.pack(">4sII", signature, start + len(data), len(body))
        data += body + bytes(-len(body) % 4)
    header = struct.pack(
        ">I4sI4s4s4s12s4s",
        start + len(data),
        b"none",
        0x02100000,
        b"mntr",
        b"RGB ",
        b"XYZ ",
        bytes(12),
        b"acsp",
    )
    header += bytes(28) + fixed(0.9642) + fixed(1.0) + fixed(0.8249)
    return header + bytes(128 - len(header)) + table + data


def colours_page(document, number):
    content = heading(
        A4[1],
        "Colours and transparency",
        [
            "Three smooth gradients, a pattern, special colour spaces and blends.",
            "Nothing shows a hard edge inside a gradient.",
        ],
    )
    fade = b"<< /FunctionType 2 /Domain [0 1] /C0 [%s] /C1 [%s] /N 1 >>"
    red_to_blue = fade % (b"1 0 0", b"0 0 1")

    # Row 1: axial, mesh and radial gradients.
    points = [(0, 0, (255, 0, 0)), (65535, 0, (0, 255, 0)), (32768, 65535, (0, 0, 255))]
    mesh = document.add(
        stream(
            b" /ShadingType 4 /ColorSpace /DeviceRGB /BitsPerCoordinate 16 "
            b"/BitsPerComponent 8 /BitsPerFlag 8 /Decode [217 377 620 720 0 1 0 1 0 1]",
            b"".join(struct.pack(">BHHBBB", 0, x, y, *rgb) for x, y, rgb in points),
        )
    )
    content += b"q 40 620 160 100 re W n /A sh Q\n"
    content += b"q 217 620 160 100 re W n /M sh Q\n"
    content += b"q 395 620 160 100 re W n /R sh Q\n"
    content += text(40, 606, 11, "Axial gradient")
    content += text(217, 606, 11, "Mesh of triangles")
    content += text(395, 606, 11, "Radial gradient")

    # Row 2: tiling pattern, Lab, Separation, ICC.
    tile = document.add(
        stream(
            b" /Type /Pattern /PatternType 1 /PaintType 1 /TilingType 1 "
            b"/BBox [0 0 10 10] /XStep 10 /YStep 10 /Resources << >>",
            b"0.8 0.3 0 rg 0 0 5 5 re f 0 0.4 0.6 rg 5 5 5 5 re f",
        )
    )
    profile = document.add(flate(swapped_profile(), b" /N 3"))
    content += b"/Pattern cs /T scn 40 490 110 80 re f\n"
    content += b"/Lab cs 60 60 -60 scn 175 490 110 80 re f\n"
    content += b"/Sep cs 1 scn 310 490 110 80 re f\n"
    content += b"/Swap cs 1 0 0 scn 445 490 110 80 re f\n"
    content += text(40, 476, 11, "Tiling pattern")
    content += text(175, 476, 11, "Lab: purple")
    content += text(310, 476, 11, "Separation: orange")
    content += text(445, 476, 11, "ICC: red made blue")

    # Row 3: transparency, a soft mask, an inline image and an annotation.
    mask = document.add(
        stream(
            b" /Type /XObject /Subtype /Form /BBox [0 0 595 842] "
            b"/Group << /S /Transparency /CS /DeviceGray >> /Resources << /Shading << /S "
            b"<< /ShadingType 2 /ColorSpace /DeviceGray /Coords [175 0 285 0] "
            b"/Function << /FunctionType 2 /Domain [0 1] /C0 [0] /C1 [1] /N 1 >> "
            b"/Extend [true true] >> >> >>",
            b"/S sh",
        )
    )
    content += b"1 0 0 rg 40 370 70 60 re f q /Half gs 0 0 1 rg 80 350 70 60 re f Q\n"
    content += b"q /Mask gs 0 0.5 0 rg 175 350 110 80 re f Q\n"
    checker = bytearray()
    for y in range(8):
        for x in range(8):
            checker += b"\x20\x40\x90" if (x + y) % 2 else b"\xf0\xd0\x60"
    content += (
        b"q 80 0 0 80 325 350 cm BI /W 8 /H 8 /CS /RGB /BPC 8 /F /AHx ID %s> EI Q\n"
        % checker.hex().encode()
    )
    content += text(40, 336, 11, "Half transparent")
    content += text(175, 336, 11, "Soft mask: fades")
    content += text(310, 336, 11, "Inline image: squares")
    content += text(445, 336, 11, "Annotation: a stamp")
    stamp = document.add(
        stream(
            b" /Type /XObject /Subtype /Form /BBox [0 0 110 60] "
            b"/Resources << /Font << /B %d 0 R >> >>" % document.fonts[b"B"],
            b"0.7 0.1 0.1 RG 3 w 3 3 104 54 re S "
            b"BT /B 20 Tf 0.7 0.1 0.1 rg 17 23 Td (STAMP) Tj ET",
        )
    )
    annotation = document.add(
        b"<< /Type /Annot /Subtype /Stamp /Rect [445 360 555 420] /F 4 "
        b"/AP << /N %d 0 R >> >>" % stamp
    )

    # Row 4: blend modes.
    modes = [b"Multiply", b"Screen", b"Overlay", b"Difference", b"Luminosity"]
    for at, mode in enumerate(modes):
        x = MARGIN + at * 105
        content += b"0.7 0.8 0.5 rg %d 225 60 60 re f\n" % x
        content += b"q /%s gs 0.9 0.1 0.9 rg %d 245 60 60 re f Q\n" % (mode, x + 25)
        content += text(x, 210, 11, mode.decode())
    content += text(MARGIN, 185, 11, "Blend modes: each pair overlaps in another colour.")

    # A hidden layer: nothing is seen in the frame.
    content += b"0.6 G 1 w 40 90 515 60 re S\n"
    layer = document.hidden_layer("A red cross")
    content += b"/OC /Hidden BDC 1 0 0 RG 6 w 40 90 m 555 150 l S 40 150 m 555 90 l S EMC\n"
    content += text(
        MARGIN, 72, 11, "A hidden layer draws a red cross in this frame: the frame stays empty."
    )

    modes_states = b" ".join(b"/%s << /BM /%s >>" % (mode, mode) for mode in modes)
    resources = (
        b"/Shading << /A << /ShadingType 2 /ColorSpace /DeviceRGB /Coords [40 0 200 0] "
        b"/Function %s >> /M %d 0 R /R << /ShadingType 3 /ColorSpace /DeviceRGB "
        b"/Coords [475 670 0 475 670 90] /Function %s /Extend [true true] >> >> "
        % (red_to_blue, mesh, red_to_blue)
        + b"/Pattern << /T %d 0 R >> " % tile
        + b"/ColorSpace << /Lab [/Lab << /WhitePoint [0.95 1 1.09] "
        b"/Range [-100 100 -100 100] >>] /Sep [/Separation /Orange /DeviceCMYK "
        b"<< /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [0 0.5 1 0] /N 1 >>] "
        b"/Swap [/ICCBased %d 0 R] >> " % profile
        + b"/ExtGState << /Half << /ca 0.5 >> /Mask << /SMask << /S /Luminosity /G %d 0 R >> >> "
        % mask
        + modes_states
        + b" >> /Properties << /Hidden %d 0 R >>" % layer
    )
    document.page(
        number, A4, content, resources=resources, extra=b"/Annots [%d 0 R]" % annotation
    )


# Page 4: fonts.


def font_tables():
    """The bytes of the embedded font and its tables by name."""
    with open(FONT, "rb") as font:
        data = font.read()
    count = struct.unpack_from(">H", data, 4)[0]
    tables = {}
    for at in range(count):
        tag, _, offset, length = struct.unpack_from(">4sIII", data, 12 + 16 * at)
        tables[tag] = data[offset : offset + length]
    return data, tables


def glyph_of(cmap, character):
    """The glyph number of `character` by the font's table of format 4."""
    for at in range(struct.unpack_from(">H", cmap, 2)[0]):
        platform, encoding, offset = struct.unpack_from(">HHI", cmap, 4 + 8 * at)
        if (platform, encoding) == (3, 1):
            break
    table = cmap[offset:]
    segments = struct.unpack_from(">H", table, 6)[0] // 2
    ends = struct.unpack_from(">%dH" % segments, table, 14)
    starts = struct.unpack_from(">%dH" % segments, table, 16 + 2 * segments)
    deltas = struct.unpack_from(">%dH" % segments, table, 16 + 4 * segments)
    ranges_at = 16 + 6 * segments
    ranges = struct.unpack_from(">%dH" % segments, table, ranges_at)
    code = ord(character)
    for segment, (first, last) in enumerate(zip(starts, ends)):
        if first <= code <= last:
            if not ranges[segment]:
                return (code + deltas[segment]) & 0xFFFF
            at = ranges_at + 2 * segment + ranges[segment] + 2 * (code - first)
            glyph = struct.unpack_from(">H", table, at)[0]
            return (glyph + deltas[segment]) & 0xFFFF if glyph else 0
    raise ValueError("the font has no %r" % character)


def embedded_font(document, lines):
    """The DejaVu Sans of the fixtures as a font of glyph numbers that the
    PDF carries, with the widths and the Unicode of the characters of `lines`.
    Returns the font's object and the hex string of a line."""
    data, tables = font_tables()
    glyphs = {char: glyph_of(tables[b"cmap"], char) for line in lines for char in line}
    units = struct.unpack_from(">H", tables[b"head"], 18)[0]
    box = [value * 1000 // units for value in struct.unpack_from(">4h", tables[b"head"], 36)]
    ascent, descent = struct.unpack_from(">hh", tables[b"hhea"], 4)
    metrics = struct.unpack_from(">H", tables[b"hhea"], 34)[0]

    def width(glyph):
        advance = struct.unpack_from(">H", tables[b"hmtx"], 4 * min(glyph, metrics - 1))[0]
        return advance * 1000 // units

    by_glyph = sorted((glyph, char) for char, glyph in glyphs.items())
    widths = b" ".join(b"%d [%d]" % (glyph, width(glyph)) for glyph, _ in by_glyph)
    mapping = b"".join(b"<%04X> <%04X>\n" % (glyph, ord(char)) for glyph, char in by_glyph)
    unicode_map = (
        b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n"
        b"/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n"
        b"/CMapName /Adobe-Identity-UCS def /CMapType 2 def\n"
        b"1 begincodespacerange <0000> <FFFF> endcodespacerange\n"
        b"%d beginbfchar\n%sendbfchar\n"
        b"endcmap CMapName currentdict /CMap defineresource pop end end" % (len(by_glyph), mapping)
    )
    file = document.add(flate(data, b" /Length1 %d" % len(data)))
    descriptor = document.add(
        b"<< /Type /FontDescriptor /FontName /DejaVuSans /Flags 32 /FontBBox [%d %d %d %d] "
        b"/ItalicAngle 0 /Ascent %d /Descent %d /CapHeight 729 /StemV 80 /FontFile2 %d 0 R >>"
        % (*box, ascent * 1000 // units, descent * 1000 // units, file)
    )
    descendant = document.add(
        b"<< /Type /Font /Subtype /CIDFontType2 /BaseFont /DejaVuSans /CIDToGIDMap /Identity "
        b"/CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> "
        b"/FontDescriptor %d 0 R /W [%s] >>" % (descriptor, widths)
    )
    to_unicode = document.add(flate(unicode_map))
    font = document.add(
        b"<< /Type /Font /Subtype /Type0 /BaseFont /DejaVuSans /Encoding /Identity-H "
        b"/DescendantFonts [%d 0 R] /ToUnicode %d 0 R >>" % (descendant, to_unicode)
    )

    def hex_of(line):
        return b"<%s>" % b"".join(b"%04X" % glyphs[char] for char in line)

    return font, hex_of


def type3_font(document):
    """A font whose glyphs are drawings: `a` a square, `b` a triangle."""
    square = document.add(stream(b"", b"1000 0 0 0 750 750 d1 0 0 750 750 re f"))
    triangle = document.add(
        stream(b"", b"1000 0 0 0 750 750 d1 0 0 m 375 750 l 750 0 l f")
    )
    return document.add(
        b"<< /Type /Font /Subtype /Type3 /FontBBox [0 0 750 750] "
        b"/FontMatrix [0.001 0 0 0.001 0 0] /CharProcs << /sq %d 0 R /tr %d 0 R >> "
        b"/Encoding << /Type /Encoding /Differences [97 /sq /tr] >> /FirstChar 97 "
        b"/LastChar 98 /Widths [1000 1000] /Resources << >> >>" % (square, triangle)
    )


def japanese_font(document):
    """A Japanese font that the PDF names and does not carry."""
    descriptor = document.add(
        b"<< /Type /FontDescriptor /FontName /KozMinPr6N-Regular /Flags 4 "
        b"/FontBBox [0 -200 1000 900] /ItalicAngle 0 /Ascent 880 /Descent -120 "
        b"/CapHeight 700 /StemV 80 >>"
    )
    descendant = document.add(
        b"<< /Type /Font /Subtype /CIDFontType0 /BaseFont /KozMinPr6N-Regular "
        b"/CIDSystemInfo << /Registry (Adobe) /Ordering (Japan1) /Supplement 6 >> "
        b"/FontDescriptor %d 0 R >>" % descriptor
    )
    return document.add(
        b"<< /Type /Font /Subtype /Type0 /BaseFont /KozMinPr6N-Regular "
        b"/Encoding /UniJIS-UTF16-H /DescendantFonts [%d 0 R] >>" % descendant
    )


def fonts_page(document, number):
    content = heading(
        A4[1],
        "Fonts",
        [
            "Standard fonts, a font that the PDF carries, one made of drawings, a Japanese",
            "font that it does not carry, small text, outlined and slanted text.",
        ],
    )
    standard = [b"Helvetica-Bold", b"Times-Italic", b"Courier", b"Symbol", b"ZapfDingbats"]
    fonts = {}
    for at, name in enumerate(standard):
        fonts[b"N%d" % at] = document.add(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /%s >>" % name
        )
        y = 718 - 26 * at
        content += text(MARGIN, y, 11, name.decode())
        content += text(170, y, 20, "abc ABC 123", b"N%d" % at)

    lines = [
        "Finnish: Hyvää yötä! Älä herätä pöllöä.",
        "Greek: Αλφάβητο, αβγδε ΩΨΦ.",
        "Mathematics: ∑ ∫ √ ≤ ≠ ∞ ∂ π ≈ ∈.",
    ]
    fonts[b"DV"], hex_of = embedded_font(document, lines)
    content += text(MARGIN, 575, 11, "A font the PDF carries, DejaVu Sans, by glyph number:")
    for at, line in enumerate(lines):
        content += b"BT /DV 18 Tf 0 g %d %d Td %s Tj ET\n" % (MARGIN, 551 - 24 * at, hex_of(line))

    fonts[b"T3"] = type3_font(document)
    content += text(MARGIN, 473, 11, "A font of drawings (Type 3): squares and triangles.")
    content += b"BT /T3 24 Tf 0 g 40 440 Td (abababab) Tj ET\n"

    fonts[b"JP"] = japanese_font(document)
    content += text(MARGIN, 414, 11, "Japanese in a font the PDF does not carry, drawn with one of")
    content += text(MARGIN, 399, 11, "the system's. With none, the line is empty and kiri says:")
    warning = "Japanese text is left out: no Japanese font is installed"
    content += text(MARGIN, 384, 11, warning, b"N2")
    content += b"BT /JP 26 Tf 0 g 40 350 Td <%s> Tj ET\n" % (
        "日本語の文字".encode("utf-16-be").hex().encode()
    )

    words = "Text of 2 to 8 points; zoom in (z) to read it from 3 points up:"
    content += text(MARGIN, 322, 11, words)
    y = 308
    for size in (2, 3, 4, 6, 8):
        content += text(
            MARGIN, y, size, "%d points: the quick brown fox jumps over the lazy dog" % size
        )
        y -= size + 8

    content += b"q 1 Tr 0.8 w 0 G BT /B 54 Tf 40 130 Td (Outlined) Tj ET Q\n"
    content += b"BT /F1 20 Tf 0 g 0.866 0.5 -0.5 0.866 340 100 Tm (Text at 30 degrees) Tj ET\n"
    document.page(number, A4, content, fonts=fonts)


# Pages 5 to 8: sizes.


def lying_page(document, number):
    size = (A4[1], A4[0])
    content = heading(
        size[1],
        "A4 lying down",
        [
            "This page is wider and lower than the A4 pages that stand.",
            "In a window narrower than it, it is as wide as the window.",
        ],
    )
    content += b"0.2 0.5 0.8 RG 3 w 40 60 762 420 re S\n"
    # A rule: the distance from the frame's left edge in points.
    for distance in range(100, 701, 100):
        x = 40 + distance
        content += b"%d 60 m %d 80 l S\n" % (x, x)
        content += text(x - 14, 88, 11, "%d pt" % distance)
    document.page(number, size, content)


def turned_page(document, number):
    """A page turned by /Rotate and cut by /CropBox; written upright here, it
    is seen turned a quarter clockwise."""
    # Red outside the cut.
    content = b"0.85 0.1 0.1 rg 0 0 595 40 re f 0 802 595 40 re f\n"
    content += b"0 0 40 842 re f 555 0 40 842 re f\n"
    content += b"0 0 0 RG 2 w 50 50 495 742 re S\n"
    content += text(70, 750, 22, "Turned and cut", b"B")
    for at, line in enumerate(
        [
            "This page is turned a quarter: the text runs downwards.",
            "All four sides of the black frame are seen, just inside the cut.",
            "Outside the cut the paper is red, and no red is seen.",
        ]
    ):
        content += text(70, 720 - 18 * at, 13, line)
    content += text(70, 62, 13, "The far end of the line of reading.")
    # The number stands in the bottom left corner of the page as it is seen
    # (the place is even), turned back so that it reads upright.
    content += b"BT /F1 9 Tf %s 0 1 -1 0 536 60 Tm %s Tj ET\n" % (
        GREY,
        literal(str(place_of(turned_page))),
    )
    document.page(number, A4, content, extra=b"/Rotate 90 /CropBox [40 40 555 802]")


def ticket_page(document, number):
    content = b"0.8 0.4 0 RG 2 w 5 5 140 70 re S\n"
    content += text(14, 54, 14, "Ticket", b"B")
    content += text(14, 38, 7, "150 x 80 points: a small page.")
    content += text(14, 26, 7, "Where the window is wider, it")
    content += text(14, 16, 7, "stands in the middle.")
    document.page(number, TICKET, content)


def poster_page(document, number):
    size = (2384, 3370)
    content = b"0 0.3 0.6 RG 24 w 60 60 2264 3250 re S\n"
    content += text(180, 3050, 220, "A0 poster", b"B")
    for at, line in enumerate(
        [
            "Where this page is wider than the",
            "window, it fills the window's width.",
            "With its top in view, press z: the",
            "percent has a star, and the page",
            "grows no more.",
        ]
    ):
        content += text(180, 2820 - 140 * at, 110, line)
    colours = [b"0.8 0.2 0.2", b"0.9 0.6 0.1", b"0.2 0.6 0.3", b"0.2 0.5 0.8", b"0.5 0.3 0.7"]
    for at, colour in enumerate(colours):
        content += b"%s rg %d 500 %d %d re f\n" % (colour, 220 + 400 * at, 320, 500 + 250 * at)
    document.page(number, size, content)


# Pages 9 to 12: heavy and odd.

# How many times page 9 draws the map of lines.
LAYERS = 96


def contours():
    """The lines of page 9's map: closed rings around the middle of the form."""
    out = [b"0.3 w 0.35 0.3 0.2 RG"]
    for ring in range(1, 61):
        phase = ring * 0.21
        points = []
        for step in range(150):
            turn = step / 150 * 2 * math.pi
            radius = ring * 4.0 * (
                1
                + 0.12 * math.sin(3 * turn + phase)
                + 0.07 * math.sin(7 * turn - 2 * phase)
                + 0.03 * math.sin(17 * turn + 5 * phase)
            )
            points.append(
                b"%.1f %.1f" % (radius * math.cos(turn), 1.35 * radius * math.sin(turn))
            )
        out.append(points[0] + b" m " + b" l ".join(points[1:]) + b" l h S")
    return b"\n".join(out)


def map_page(document, number):
    form = document.add(
        flate(contours(), b" /Type /XObject /Subtype /Form /BBox [-300 -400 300 400]")
    )
    content = heading(
        A4[1],
        "A heavy map",
        [
            "One map of faint lines, drawn %d times over itself." % LAYERS,
            "It takes longer to draw than the other pages. kiri draws the next page",
            "ahead, so the wait is seen only when one jumps here.",
        ],
    )
    content += b"q 40 40 515 678 re W n 0.96 0.94 0.86 rg 40 40 515 678 re f\n"
    for layer in range(LAYERS):
        along = layer / (LAYERS - 1)
        angle = along * math.pi / 6
        scale = 0.52 + along * 0.22
        cos, sin = scale * math.cos(angle), scale * math.sin(angle)
        content += b"q /Faint gs %.4f %.4f %.4f %.4f %d %d cm /Map Do Q\n" % (
            cos,
            sin,
            -sin,
            cos,
            round(282 + along * 30),
            round(370 + along * 30),
        )
    content += b"Q 0.35 0.3 0.2 RG 1 w 40 40 515 678 re S\n"
    document.page(
        number,
        A4,
        content,
        resources=b"/XObject << /Map %d 0 R >> /ExtGState << /Faint << /CA 0.15 >> >>" % form,
    )


def scan():
    """An A4 page of text as a scanner at 600 dots to the inch would give it."""
    from PIL import Image, ImageDraw, ImageFont

    dots = 600 / 72
    wide, tall = 4960, 7016
    page = Image.new("1", (wide, tall), 255)
    draw = ImageDraw.Draw(page)

    def write(y, points, words):
        font = ImageFont.truetype(FONT, round(points * dots), layout_engine=ImageFont.Layout.BASIC)
        draw.text((round(MARGIN * dots), round(y * dots)), words, fill=0, font=font)

    write(30, 22, "A scanned page")
    write(66, 11, "A black and white picture of 600 dots to the inch, CCITT G4.")
    write(81, 11, "The next page, page %d, is broken on purpose." % place_of(broken_page))
    for line in range(48):
        write(
            112 + 14 * line,
            10,
            "%02d  The quick brown fox jumps over the lazy dog, and the dog sleeps on."
            % (line + 1),
        )
    edge = round(MARGIN * dots)
    draw.rectangle((edge, round(800 * dots), wide - edge, round(802 * dots)), fill=0)
    return page


def scan_page(document, number):
    bits = scan()
    wide, tall = bits.size
    fax = b"/DecodeParms << /K -1 /Columns %d /Rows %d >>" % (wide, tall)
    picture = document.add(
        image_object(b"/DeviceGray", 1, b"/CCITTFaxDecode", group4(bits), fax, bits.size)
    )
    content = b"q 595 0 0 842 0 0 cm /Scan Do Q\n"
    document.page(number, A4, content, resources=b"/XObject << /Scan %d 0 R >>" % picture)


def broken_page(document, number):
    """A page whose box has no size."""
    document.page(number, (0, 0), b"")


# The lines of the two columns of the page to search.
LEFT = [
    "A library is only as good as the way",
    "back to its books. For that it needs a",
    "classification: each book has one",
    "place, and its neighbours are about",
    "the same thing. Whoever finds one",
    "book has found the others too.",
    "",
    "The oldest lists went by the size of",
    "the books, or by who had given them.",
    "A list by subject came later, and its",
    "makers soon argued over the classi-",
    "fication of books about two things at",
    "once. Some bought two copies.",
]
RIGHT = [
    "This column is drawn after the left",
    "one, so a search comes here last,",
    "also for a line that is higher up on",
    "the page than the match before it.",
    "",
    "Today a machine can suggest the",
    "classification of a book it has read.",
    "Asked why, it may show its chain-of-",
    "thought, and a librarian in the reading",
    "room can still say no.",
]


def search_page(document, number):
    """Text in two columns, drawn one after the other, with a word broken over
    two lines."""
    content = heading(
        A4[1],
        "Text to search",
        [
            "Type /classification and Enter: 4 matches, with this one. One is broken over two",
            "lines, and both its parts are marked. The one you are at has a frame, and n goes",
            "down the left column first and then the right.",
            "Broken over a line too, each found once below: /chain-of-thought and /reading room",
        ],
    )
    for x, lines in [(MARGIN, LEFT), (310, RIGHT)]:
        for at, line in enumerate(lines):
            if line:
                content += text(x, 670 - 18 * at, 13, line)
    document.page(number, A4, content)


ROWS = 300


def receipt_page(document, number):
    size = RECEIPT
    content = text(12, 5970, 14, "Receipt", b"B")
    for at, line in enumerate(
        [
            "200 x 6000 points. In kitty a",
            "page covers at most 297 rows,",
            "so this one is narrower than its",
            "natural size at 100 %. The last",
            "row says that it is the last.",
        ]
    ):
        content += text(12, 5950 - 13 * at, 10, line)
    top, bottom = 5860, 30
    for row in range(1, ROWS + 1):
        y = top - (top - bottom) * (row - 1) / (ROWS - 1)
        note = "  the last row" if row == ROWS else ""
        content += text(12, round(y, 1), 10, "row %d%s" % (row, note))
        content += text(150, round(y, 1), 10, "%d,%02d" % (row % 7 + 1, row * 37 % 100))
    document.page(number, size, content)


# Page 1, the outline, the labels.


def title_page(document, number, pages):
    content = heading(
        A4[1],
        "kiri's example PDF",
        [
            "Thirteen pages that try the limits of PDF pages. Each says what one should see,",
            "but for the broken one; anything else is a bug.",
        ],
    )
    content += text(MARGIN, 725, 14, "The pages", b"B")
    annotations = []
    for place, page in enumerate(PAGES[1:], 2):
        y = 705 - 16 * (place - 2)
        content += text(MARGIN, y, 11, "%2d" % place)
        content += text(70, y, 11, page.entry)
        # The entry of the fonts goes by a named destination.
        target = b"(fonts)" if page.draw is fonts_page else b"[%d 0 R /Fit]" % pages[place - 1]
        annotations.append(
            document.add(
                b"<< /Type /Annot /Subtype /Link /Rect [40 %d 420 %d] /Border [0 0 0] "
                b"/Dest %s >>" % (y - 3, y + 11, target)
            )
        )

    content += text(MARGIN, 505, 14, "What to try", b"B")
    tries = [
        ("z, Z, Ctrl and wheel", "Zoom in and out."),
        ("v", "Zoom once so that one page fills the window's height or width."),
        ("V", "Back to 100 %."),
        ("Space, b", "Down and up, stopping at the tops of the pages; a page taller"),
        ("", "than the window goes a window at a time."),
        ("PgDn, PgUp", "A window down or up."),
        ("G, End", "The end of the document."),
        ("/", "Search the text; page %d says what for." % place_of(search_page)),
        ("The status line", "Shows the page most in view, such as 1/13."),
        ("A narrower window", "Drag the edge in and back: no page turns paler, and each"),
        ("", "is sharp a moment after you let go."),
        ("Another file", "Copy another PDF over a copy of this one while it is open,"),
        ("", "then press r: the pager shows the new pages."),
    ]
    for at, (what, how) in enumerate(tries):
        y = 486 - 15 * at
        content += text(MARGIN, y, 11, what, b"B")
        content += text(175, y, 11, how)
    # Commands and paths are in Courier, whose letters are 6.6 points wide here.
    content += text(MARGIN, 293, 11, "Printing", b"B")
    content += text(175, 293, 11, "kiri --paging never examples/S11a-pdf.pdf", b"M")

    content += text(MARGIN, 259, 11, "S11b-long.pdf beside this file has 1000 pages: try :500 and Enter.")
    # How the files are made.
    content += text(MARGIN, 235, 11, "Made by", b"B")
    content += text(175, 235, 11, "tests/fixtures/pdf/examples.py", b"M")
    content += text(379, 235, 11, "writes both PDFs.")
    content += text(MARGIN, 219, 11, "To write them again", b"B")
    content += text(175, 219, 11, "make example-pdfs", b"M")
    content += text(293, 219, 11, "in a checkout, with Python and Pillow")

    link = "https://github.com/toravasaari/kiri"
    content += text(MARGIN, 199, 11, "kiri's home: " + link)
    annotations.append(
        document.add(
            b"<< /Type /Annot /Subtype /Link /Rect [40 196 330 210] /Border [0 0 0] "
            b"/A << /S /URI /URI (%s) >> >>" % link.encode()
        )
    )
    # A link with a frame of its own: a red one, a point wide, to page 2.
    content += text(MARGIN, 179, 11, "This sentence links to page 2 and has a red frame of its own.")
    content += text(MARGIN, 163, 11, "Press A to change the frames: none, the PDF's own, or kiri's on every link.")
    annotations.append(
        document.add(
            b"<< /Type /Annot /Subtype /Link /Rect [40 176 420 190] /Border [0 0 1] /C [1 0 0] "
            b"/Dest [%d 0 R /Fit] >>" % pages[1]
        )
    )
    refs = b" ".join(b"%d 0 R" % at for at in annotations)
    courier = document.add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>")
    document.page(number, A4, content, {b"M": courier}, extra=b"/Annots [%s]" % refs)


class Page(NamedTuple):
    """A page of S11a-pdf.pdf: what draws it, its line in page 1's list, its
    title in the outline and the group of the outline it is in."""

    draw: Callable
    entry: str = ""
    title: str = ""
    group: str = ""


# The pages in their order in the file; page 1 is in neither list.
PAGES = [
    Page(title_page),
    Page(pictures_page, "One picture, twelve compressions", "Compressions", "Drawing"),
    Page(colours_page, "Colours and transparency", "Colours", "Drawing"),
    Page(fonts_page, "Fonts", "Fonts", "Drawing"),
    Page(lying_page, "A4 lying down", "Lying", "Page sizes"),
    Page(turned_page, "A page turned and cut", "Turned", "Page sizes"),
    Page(ticket_page, "A small ticket", "Ticket", "Page sizes"),
    Page(poster_page, "An A0 poster", "Poster", "Page sizes"),
    Page(map_page, "A heavy map", "Heavy map", "Limits"),
    Page(scan_page, "A scan", "Scan", "Limits"),
    Page(
        broken_page,
        "A broken page: in its place kiri says why it cannot be drawn",
        "A broken page",
        "Limits",
    ),
    Page(search_page, "Text to search, in two columns", "Text to search", "Drawing"),
    Page(receipt_page, "A long receipt", "Receipt", "Page sizes"),
]

# The groups of the outline in their order, and whether each is open.
GROUPS = [("Drawing", True), ("Page sizes", False), ("Limits", True)]
# A page of a group not listed would be missing from the outline.
assert {page.group for page in PAGES[1:]} == {title for title, _ in GROUPS}


def place_of(draw):
    """The place in the file, from 1, of the page that `draw` draws."""
    return 1 + [page.draw for page in PAGES].index(draw)


def outline(document, pages):
    """The outline of two levels, one group of it closed."""
    root = document.reserve(1)[0]
    groups = document.reserve(len(GROUPS))
    seen = 0
    for at, (title, open_) in enumerate(GROUPS):
        entries = [
            (page.title, place)
            for place, page in enumerate(PAGES, 1)
            if page.group == title
        ]
        items = document.reserve(len(entries))
        for index, (item, (name, page)) in enumerate(zip(items, entries)):
            document.set(
                item,
                b"<< /Title %s /Parent %d 0 R /Dest [%d 0 R /Fit]%s >>"
                % (literal(name), groups[at], pages[page - 1], siblings(items, index)),
            )
        count = len(entries) if open_ else -len(entries)
        seen += 1 + (len(entries) if open_ else 0)
        document.set(
            groups[at],
            b"<< /Title %s /Parent %d 0 R /Dest [%d 0 R /Fit] /First %d 0 R /Last %d 0 R "
            b"/Count %d%s >>"
            % (
                literal(title),
                root,
                pages[entries[0][1] - 1],
                items[0],
                items[-1],
                count,
                siblings(groups, at),
            ),
        )
    document.set(
        root,
        b"<< /Type /Outlines /First %d 0 R /Last %d 0 R /Count %d >>"
        % (groups[0], groups[-1], seen),
    )
    return root


def siblings(items, at):
    previous = b" /Prev %d 0 R" % items[at - 1] if at else b""
    following = b" /Next %d 0 R" % items[at + 1] if at + 1 < len(items) else b""
    return previous + following


def limits_pdf():
    """S11a-pdf.pdf."""
    document = Document()
    pages = document.reserve(len(PAGES))
    document.places = {number: place for place, number in enumerate(pages, 1)}
    # The turned page places its own number, and the broken one has none.
    for apart in (turned_page, broken_page):
        del document.places[pages[place_of(apart) - 1]]
    title_page(document, pages[0], pages)
    for number, page in zip(pages[1:], PAGES[1:]):
        page.draw(document, number)
    document.tree(pages)
    # Labels: page 1 is i, the last is A-1, the ones between are numbered anew.
    labels = b"<< /Nums [0 << /S /r >> 1 << /S /D >> %d << /S /D /P (A-) >>] >>" % (
        len(pages) - 1
    )
    document.set(
        1,
        b"<< /Type /Catalog /Pages 2 0 R /Outlines %d 0 R /PageLabels %s "
        b"/Names << /Dests << /Names [(fonts) [%d 0 R /Fit]] >> >> "
        b"/OCProperties << /OCGs [%d 0 R] /D << /OFF [%d 0 R] /Order [%d 0 R] >> >> >>"
        % (
            outline(document, pages),
            labels,
            pages[place_of(fonts_page) - 1],
            document.layer,
            document.layer,
            document.layer,
        ),
    )
    return pdf(document.objects, comment=MARK + digest() + b"\n")


def long_pdf(count=1000):
    """S11b-long.pdf."""
    document = Document()
    pages = document.reserve(count)
    for at, number in enumerate(pages, 1):
        words = str(at)
        content = b"0.7 G 2 w 30 30 535 782 re S\n"
        # Helvetica-Bold's digits are 556 thousandths wide.
        content += text((A4[0] - len(words) * 0.556 * 160) / 2, 370, 160, words, b"B")
        content += text(MARGIN + 10, 50, 11, "Page %d of %d" % (at, count))
        document.page(number, A4, content)
    document.tree(pages)
    document.set(1, b"<< /Type /Catalog /Pages 2 0 R >>")
    return pdf_packed(document.objects, comment=MARK + digest() + b"\n")


FILES = {"S11a-pdf.pdf": limits_pdf, "S11b-long.pdf": long_pdf}


def check(directory):
    """Fails, naming the file, when one is missing or is not of the scripts and
    the font as they are."""
    wanted = MARK + digest() + b"\n"
    wrong = []
    for name in FILES:
        path = os.path.join(directory, name)
        try:
            with open(path, "rb") as file:
                head = file.read(200)
        except FileNotFoundError:
            wrong.append((path, "is missing"))
            continue
        if wanted not in head:
            wrong.append((path, "is not of the scripts as they are"))
    for path, why in wrong:
        print(
            "%s %s: run `make example-pdfs`" % (os.path.relpath(path), why),
            file=sys.stderr,
        )
    return 1 if wrong else 0


def main():
    arguments = sys.argv[1:]
    checking = arguments[:1] == ["--check"]
    if checking:
        arguments = arguments[1:]
    directory = arguments[0] if arguments else EXAMPLES
    if checking:
        sys.exit(check(directory))
    made = {name: make() for name, make in FILES.items()}
    total = sum(len(data) for data in made.values())
    if total > LARGEST:
        sys.exit("the files would be %d bytes together, more than %d" % (total, LARGEST))
    write_files({name: lambda data=data: data for name, data in made.items()}, directory)


if __name__ == "__main__":
    main()
