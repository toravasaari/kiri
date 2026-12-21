#!/usr/bin/env python3
"""Writes the hostile PDFs that the tests of kiri's worker open.

usage: python3 -I tests/fixtures/pdf/hostile.py [DIRECTORY]

Each file is a few KB at most and uses no clock and no randomness, so the
files are committed and this script only remakes them. The same zlib gives the
same bytes on every run; the compressed files (bomb.pdf, bombs.pdf) differ in
their compressed bytes between zlib and zlib-ng, which inflate to the same 256
MiB, so a rerun with another zlib may show a diff in them: commit it only on
purpose. Every byte is written here; nothing comes from another document.

- fanout.pdf: a form that draws the next form twice, 21 levels deep, so a
  page draws a square 2^20 times: minutes of CPU time.
- bomb.pdf: a content stream compressed twice that inflates to 256 MiB.
- bombs.pdf: eight pages that each draw bomb.pdf's stream, one object that
  all of them share.
- lie.pdf: a 1-bit image whose header says 100000 x 100000 pixels, with 64
  bytes of data: hayro expands it to one byte a pixel, 10 GB.
- tall.pdf: a page 612 x 21000 points, 65883 pixels tall at 1920 pixels.
- encrypted.pdf: a page encrypted with the user password "kiri" (RC4,
  40 bits, revision 2 of the standard security handler).
- truncated.pdf: one-page.pdf cut inside its first object.
"""
import hashlib
import os
import sys
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))


def pdf(objects, trailer=b""):
    """A PDF of `objects`, the bodies of objects 1, 2, ...; object 1 is the
    catalog. `trailer` is added to the trailer's dictionary."""
    out = bytearray(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")
    offsets = []
    for number, body in enumerate(objects, 1):
        offsets.append(len(out))
        out += b"%d 0 obj\n%s\nendobj\n" % (number, body)
    xref = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
    for offset in offsets:
        out += b"%010d 00000 n \n" % offset
    out += b"trailer\n<< /Size %d /Root 1 0 R %s>>\nstartxref\n%d\n%%%%EOF\n" % (
        len(objects) + 1,
        trailer,
        xref,
    )
    return bytes(out)


def stream(dictionary, data):
    return b"<< %s /Length %d >>\nstream\n%s\nendstream" % (dictionary, len(data), data)


def page(content, box=b"0 0 612 792", resources=b""):
    """The objects of a one-page document: catalog, pages, page, content."""
    return [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [%s] /Contents 4 0 R "
        b"/Resources << %s >> >>" % (box, resources),
        stream(b"", content),
    ]


def fanout(levels=21):
    objects = page(b"/F0 Do\n", resources=b"/XObject << /F0 5 0 R >>")
    for level in range(levels):
        if level + 1 < levels:
            body = b"/F%d Do\n" % (level + 1) * 2
            resources = b"/Resources << /XObject << /F%d %d 0 R >> >>" % (level + 1, level + 6)
        else:
            body, resources = b"0 0 1 rg 0 0 10 10 re f\n", b""
        objects.append(stream(b"/Type /XObject /Subtype /Form /BBox [0 0 612 792] " + resources, body))
    return pdf(objects)


def bomb(total=256 << 20):
    deflate = zlib.compressobj(9)
    chunk = b" " * (1 << 20)
    inner = b"".join(deflate.compress(chunk) for _ in range(total // len(chunk))) + deflate.flush()
    data = zlib.compress(inner, 9)
    objects = page(b"")
    objects[3] = stream(b"/Filter [/FlateDecode /FlateDecode]", data)
    return pdf(objects)


def bombs(pages=8):
    """`pages` pages whose contents are one shared stream, bomb.pdf's."""
    content = bomb().split(b"4 0 obj\n", 1)[1].split(b"\nendobj\n", 1)[0]
    stream_number = pages + 3
    kids = b" ".join(b"%d 0 R" % (3 + n) for n in range(pages))
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [%s] /Count %d >>" % (kids, pages),
    ]
    objects += [
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents %d 0 R "
        b"/Resources << >> >>" % stream_number
    ] * pages
    objects.append(content)
    return pdf(objects)


def lie(side=100000):
    objects = page(b"q 600 0 0 600 0 0 cm /Im1 Do Q\n", resources=b"/XObject << /Im1 5 0 R >>")
    image = b"/Type /XObject /Subtype /Image /Width %d /Height %d /ColorSpace /DeviceGray /BitsPerComponent 1" % (
        side,
        side,
    )
    objects.append(stream(image, b"\x00" * 64))
    return pdf(objects)


def tall(height=21000):
    content = b"0 0 1 rg 0 0 612 100 re f 1 0 0 rg 0 %d 612 100 re f\n" % (height - 100)
    return pdf(page(content, box=b"0 0 612 %d" % height))


def rc4(key, data):
    box = list(range(256))
    j = 0
    for i in range(256):
        j = (j + box[i] + key[i % len(key)]) % 256
        box[i], box[j] = box[j], box[i]
    out = bytearray()
    i = j = 0
    for byte in data:
        i = (i + 1) % 256
        j = (j + box[i]) % 256
        box[i], box[j] = box[j], box[i]
        out.append(byte ^ box[(box[i] + box[j]) % 256])
    return bytes(out)


# The padding of passwords in the standard security handler.
PAD = bytes.fromhex("28bf4e5e4e758a4164004e56fffa01082e2e00b6d0683e802f0ca9fe6453697a")


def encrypted(user=b"kiri", owner=b"kiri's owner"):
    padded = lambda password: (password + PAD)[:32]
    permissions = -4
    file_id = hashlib.md5(b"kiri's encrypted fixture").digest()
    o = rc4(hashlib.md5(padded(owner)).digest()[:5], padded(user))
    key = hashlib.md5(padded(user) + o + permissions.to_bytes(4, "little", signed=True) + file_id).digest()[:5]
    u = rc4(key, PAD)
    content = b"BT /F1 18 Tf 20 40 Td (Hi kiri) Tj ET"
    object_key = hashlib.md5(key + (4).to_bytes(3, "little") + (0).to_bytes(2, "little")).digest()[:10]
    objects = page(rc4(object_key, content), box=b"0 0 200 100", resources=b"/Font << /F1 6 0 R >>")
    objects.append(b"<< /Filter /Standard /V 1 /R 2 /O <%s> /U <%s> /P %d >>" % (o.hex().encode(), u.hex().encode(), permissions))
    objects.append(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
    trailer = b"/Encrypt 5 0 R /ID [<%s> <%s>] " % (file_id.hex().encode(), file_id.hex().encode())
    return pdf(objects, trailer)


def truncated():
    with open(os.path.join(HERE, "one-page.pdf"), "rb") as whole:
        return whole.read()[:40]


FILES = {
    "fanout.pdf": fanout,
    "bomb.pdf": bomb,
    "bombs.pdf": bombs,
    "lie.pdf": lie,
    "tall.pdf": tall,
    "encrypted.pdf": encrypted,
    "truncated.pdf": truncated,
}


def main():
    directory = sys.argv[1] if len(sys.argv) > 1 else HERE
    for name, make in FILES.items():
        with open(os.path.join(directory, name), "wb") as out:
            out.write(make())


if __name__ == "__main__":
    main()
