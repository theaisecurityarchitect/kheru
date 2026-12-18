#!/usr/bin/env python3
"""Writes advance widths of a TrueType font as a Rust table.

Kheru measures text to tell whether it fits on a slide. It does not ship
fonts for that, only the widths of their characters. This script reads the
widths from a font file and prints the Rust source of one table.

    python3 -I tools/font_metrics.py NAME regular.ttf bold.ttf > table.rs

Only the standard library is used. The font is parsed, never executed.
"""
import struct
import sys

RANGES = [(0x20, 0x7E), (0xA0, 0x17F), (0x391, 0x3C9), (0x400, 0x45F),
          (0x2010, 0x2026), (0x2030, 0x2030), (0x2039, 0x203A), (0x20AC, 0x20AC),
          (0x2122, 0x2122), (0x2190, 0x2193), (0x2212, 0x2212), (0x2022, 0x2022)]


def tables(data):
    count = struct.unpack(">H", data[4:6])[0]
    out = {}
    for i in range(count):
        tag, _, off, length = struct.unpack(">4sIII", data[12 + 16 * i:28 + 16 * i])
        out[tag.decode("latin-1")] = data[off:off + length]
    return out


def cmap4(cmap):
    count = struct.unpack(">H", cmap[2:4])[0]
    best = None
    for i in range(count):
        plat, enc, off = struct.unpack(">HHI", cmap[4 + 8 * i:12 + 8 * i])
        if (plat, enc) in ((3, 1), (0, 3)) and struct.unpack(">H", cmap[off:off + 2])[0] == 4:
            best = cmap[off:]
    if best is None:
        raise SystemExit("no format 4 character map")
    seg = struct.unpack(">H", best[6:8])[0] // 2
    ends = struct.unpack(f">{seg}H", best[14:14 + 2 * seg])
    at = 16 + 2 * seg
    starts = struct.unpack(f">{seg}H", best[at:at + 2 * seg])
    deltas = struct.unpack(f">{seg}h", best[at + 2 * seg:at + 4 * seg])
    ro_at = at + 4 * seg
    offsets = struct.unpack(f">{seg}H", best[ro_at:ro_at + 2 * seg])
    mapping = {}
    for i in range(seg):
        for c in range(starts[i], ends[i] + 1):
            if c == 0xFFFF:
                continue
            if offsets[i] == 0:
                g = (c + deltas[i]) & 0xFFFF
            else:
                p = ro_at + 2 * i + offsets[i] + 2 * (c - starts[i])
                g = struct.unpack(">H", best[p:p + 2])[0]
                if g:
                    g = (g + deltas[i]) & 0xFFFF
            if g:
                mapping[c] = g
    return mapping


def read(path):
    data = open(path, "rb").read()
    t = tables(data)
    upem = struct.unpack(">H", t["head"][18:20])[0]
    ascent, descent, gap = struct.unpack(">hhh", t["hhea"][4:10])
    n = struct.unpack(">H", t["hhea"][34:36])[0]
    adv = [struct.unpack(">H", t["hmtx"][4 * i:4 * i + 2])[0] for i in range(n)]
    cm = cmap4(t["cmap"])

    def width(c):
        g = cm.get(c)
        if g is None:
            return 0
        return round(adv[min(g, n - 1)] * 1000 / upem)

    return width, [round(v * 1000 / upem) for v in (ascent, -descent, gap)]


def main():
    name, regular, bold = sys.argv[1:4]
    wr, vertical = read(regular)
    wb, _ = read(bold)
    print(f"/// Widths of {name} in 1000ths of the font size: regular, then bold.")
    print(f"pub const {name.upper()}: Table = Table {{")
    print("    ranges: &[")
    for lo, hi in sorted(set(RANGES)):
        reg = ", ".join(str(wr(c)) for c in range(lo, hi + 1))
        bld = ", ".join(str(wb(c)) for c in range(lo, hi + 1))
        print(f"        (0x{lo:04X}, &[{reg}], &[{bld}]),")
    print("    ],\n};")


if __name__ == "__main__":
    main()
