"""The writer of the PDF fixtures: the scripts pages.py, hostile.py and
examples.py import it.

It has no clock and no randomness, so the same objects give the same bytes on
every run. Nothing here comes from another document.
"""
import os
import struct
import zlib


HEADER = b"%%PDF-1.%d\n%%\xe2\xe3\xcf\xd3\n"


def pdf(objects, trailer=b"", comment=b""):
    """A PDF of `objects`, the bodies of objects 1, 2, ...; object 1 is the
    catalog. `trailer` is added to the trailer's dictionary, `comment` after
    the header."""
    out = bytearray(HEADER % 7 + comment)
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


def pdf_packed(objects, comment=b"", per_stream=100):
    """As `pdf`, but a PDF 1.5 whose objects that are not streams lie in
    compressed object streams of `per_stream` objects, with a cross-reference
    stream in place of the table and the trailer."""
    out = bytearray(HEADER % 5 + comment)
    # An entry of the cross-reference stream of each object: its type, then
    # the offset, or the object stream and the place in it.
    entries = {}
    packed = [n for n, body in enumerate(objects, 1) if b"\nstream\n" not in body]

    def write(number, body):
        entries[number] = (1, len(out), 0)
        out.extend(b"%d 0 obj\n%s\nendobj\n" % (number, body))

    for number, body in enumerate(objects, 1):
        if b"\nstream\n" in body:
            write(number, body)
    next_number = len(objects) + 1
    for at in range(0, len(packed), per_stream):
        numbers = packed[at : at + per_stream]
        index, bodies = [], b""
        for place, number in enumerate(numbers):
            index.append(b"%d %d" % (number, len(bodies)))
            bodies += objects[number - 1] + b"\n"
            entries[number] = (2, next_number, place)
        head = b" ".join(index) + b"\n"
        data = zlib.compress(head + bodies, 9)
        dictionary = b" /Type /ObjStm /N %d /First %d /Filter /FlateDecode" % (
            len(numbers),
            len(head),
        )
        write(next_number, stream(dictionary, data))
        next_number += 1
    xref = len(out)
    entries[next_number] = (1, xref, 0)
    table = struct.pack(">BIH", 0, 0, 65535) + b"".join(
        struct.pack(">BIH", *entries[number]) for number in range(1, next_number + 1)
    )
    dictionary = b" /Type /XRef /Size %d /Root 1 0 R /W [1 4 2] /Filter /FlateDecode" % (
        next_number + 1
    )
    out.extend(
        b"%d 0 obj\n%s\nendobj\n" % (next_number, stream(dictionary, zlib.compress(table, 9)))
    )
    out.extend(b"startxref\n%d\n%%%%EOF\n" % xref)
    return bytes(out)


def stream(dictionary, data):
    """A stream object. `dictionary` is written between `<<` and `/Length`
    as it is, so it carries its own leading space: b" /Filter ..." gives
    `<< /Filter ... /Length`, and b"" gives `<< /Length`."""
    return b"<<%s /Length %d >>\nstream\n%s\nendstream" % (dictionary, len(data), data)


def write_files(files, directory):
    """Writes each file of `files`, a dictionary of name to the function that
    makes its bytes, into `directory`."""
    for name, make in files.items():
        with open(os.path.join(directory, name), "wb") as out:
            out.write(make())
