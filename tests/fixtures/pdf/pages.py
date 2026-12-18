#!/usr/bin/env python3
"""Writes the PDF that the examples and the tests of PDF pages show.

usage: python3 -I tests/fixtures/pdf/pages.py [DIRECTORY]

The file is about a kilobyte and the same bytes on every run (no clock, no
randomness), so it is committed and this script only remakes it. Every byte
is written here; nothing comes from another document.

- three-pages.pdf: three pages of different sizes, each with a coloured
  frame, a big number and a line that says its size: 1 is A4 portrait
  (595 x 842 points), 2 is A4 landscape (842 x 595), 3 is a tall strip
  (300 x 1200). The stub of the PDF's open in `src/frontend/pdf.rs` says
  the same three sizes.
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))

# The pages: width and height in points, the colour of the frame and what
# the page says of itself.
PAGES = [
    (595, 842, "0.8 0.2 0.2", "A4 portrait, 595 x 842 points"),
    (842, 595, "0.2 0.5 0.8", "A4 landscape, 842 x 595 points"),
    (300, 1200, "0.2 0.6 0.3", "Tall, 300 x 1200 points"),
]


def stream(data):
    return b"<< /Length %d >>\nstream\n%s\nendstream" % (len(data), data)


def content(number, width, height, colour, says):
    """A frame, a big number in the middle and the line that says the size."""
    text = (
        "%s RG 6 w 20 20 %d %d re S\n"
        "%s rg 0 0 %d 40 re f\n"
        "BT /F1 %d Tf 0.15 g %d %d Td (%d) Tj ET\n"
        "BT /F1 16 Tf 1 g 30 14 Td (%s) Tj ET\n"
    ) % (
        colour,
        width - 40,
        height - 40,
        colour,
        width,
        min(width, height) // 2,
        width // 2 - min(width, height) // 8,
        height // 2,
        number,
        says,
    )
    return text.encode()


def three_pages():
    """The objects: the catalog, the page tree, the font, then each page and
    its content."""
    kids = b" ".join(b"%d 0 R" % (4 + 2 * at) for at in range(len(PAGES)))
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [%s] /Count %d >>" % (kids, len(PAGES)),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>",
    ]
    for at, (width, height, colour, says) in enumerate(PAGES):
        number = 4 + 2 * at
        objects.append(
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d %d] /Contents %d 0 R "
            b"/Resources << /Font << /F1 3 0 R >> >> >>" % (width, height, number + 1)
        )
        objects.append(stream(content(at + 1, width, height, colour, says)))
    return pdf(objects)


def pdf(objects):
    """A PDF of `objects`, the bodies of objects 1, 2, ...; object 1 is the
    catalog."""
    out = bytearray(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")
    offsets = []
    for number, body in enumerate(objects, 1):
        offsets.append(len(out))
        out += b"%d 0 obj\n%s\nendobj\n" % (number, body)
    xref = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
    for offset in offsets:
        out += b"%010d 00000 n \n" % offset
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (
        len(objects) + 1,
        xref,
    )
    return bytes(out)


FILES = {"three-pages.pdf": three_pages}


def main():
    directory = sys.argv[1] if len(sys.argv) > 1 else HERE
    for name, make in FILES.items():
        with open(os.path.join(directory, name), "wb") as out:
            out.write(make())


if __name__ == "__main__":
    main()
