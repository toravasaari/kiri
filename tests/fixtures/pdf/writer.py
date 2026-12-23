"""The writer of the PDF fixtures: the scripts pages.py and hostile.py import it.

It has no clock and no randomness, so the same objects give the same bytes on
every run. Nothing here comes from another document.
"""
import os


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
