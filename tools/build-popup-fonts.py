"""Rebuild the checked-in Linux notification fonts with fonttools==4.68.0."""

import hashlib
from pathlib import Path
from urllib.request import urlopen

from fontTools import subset
from fontTools.ttLib import TTFont

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates/notify-channels/fonts"
CACHE = ROOT / "target/source-han"
REV = "a4f7cf94edfb9d7ffbdfc4841de276358bd7e0f2"
BASE = f"https://raw.githubusercontent.com/adobe-fonts/source-han-sans/{REV}"
FAMILY = "TermPing Sans"


def source(path, digest):
    file = CACHE / Path(path).name
    if not file.exists():
        with urlopen(f"{BASE}/{path}", timeout=90) as response:
            data = response.read()
    else:
        data = file.read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"Unexpected content for {path}")
    if not file.exists():
        file.write_bytes(data)
    return file


def repertoire():
    # Both levels of GB 2312, including 6,763 simplified Chinese characters.
    points = set()
    for lead in range(0xA1, 0xF8):
        for trail in range(0xA1, 0xFF):
            points.update(map(ord, bytes([lead, trail]).decode("gb2312", "ignore")))
    for start, end in [(0x20, 0xFF), (0x2000, 0x206F), (0x2190, 0x21FF),
                       (0x3000, 0x303F), (0xFF01, 0xFFEF)]:
        points.update(range(start, end + 1))
    points.update(map(ord, "€✓✔✗✘★☆●○·—～﹏"))
    return points


def build(style, digest, license_text):
    path = source(f"SubsetOTF/CN/SourceHanSansCN-{style}.otf", digest)
    font = TTFont(path, recalcTimestamp=False)
    opts = subset.Options()
    opts.name_IDs = ["*"]
    opts.layout_features = ["kern", "liga", "ccmp", "mark", "mkmk"]
    opts.drop_tables += ["BASE", "VORG", "vhea", "vmtx"]
    opts.hinting = False
    cutter = subset.Subsetter(options=opts)
    cutter.populate(unicodes=repertoire())
    cutter.subset(font)

    # Use an independent family and PostScript name for the modified fonts.
    ps = f"TermPingSans-{style}"
    full = f"{FAMILY} {style}"
    names = font["name"]
    for key, value in {1: FAMILY, 2: style, 3: f"2.005;TermPing;{ps}",
                       4: full, 6: ps, 13: license_text, 16: FAMILY, 17: style}.items():
        names.removeNames(nameID=key)
        names.setName(value, key, 3, 1, 0x409)
    cff = font["CFF "].cff
    original = cff.fontNames[0]
    cff.fontNames[0] = ps
    top = cff.topDictIndex[0]
    top.FamilyName = FAMILY
    top.FullName = full
    for fd in top.FDArray:
        fd.FontName = fd.FontName.replace(original, ps)
    dest = OUT / f"{ps}.otf"
    font.save(dest)
    print(dest.name, len(font.getBestCmap()), "codepoints,", dest.stat().st_size, "bytes")


if __name__ == "__main__":
    CACHE.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(parents=True, exist_ok=True)
    license_file = source("LICENSE.txt", "fcac737e761ec63dbfbdce11030a1780161920d80315edba9c8beff1c2bac5a2")
    license_text = license_file.read_text(encoding="utf-8")
    (OUT / "OFL.txt").write_text(license_text, encoding="utf-8", newline="\n")
    build("Regular", "e2bc8a2e7f37474b774fff8db758681ece40bb6947a90d571bce9dd60671a8e4", license_text)
    build("Medium", "a94e558a2fe972bee4f46bce0843abff37063fd68c33f1e7d9058f6f09432b01", license_text)
