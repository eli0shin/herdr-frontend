#!/usr/bin/env python3

import base64
import struct
import subprocess
import sys
import zlib

ESC = "\x1b"


def png(width, height, channels, pixel):
    kind = {3: 2, 4: 6}[channels]
    raw = bytearray()
    for y in range(height):
        raw.append(0)
        for x in range(width):
            raw.extend(pixel(x, y))

    def chunk(tag, data):
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", width, height, 8, kind, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b""))


def photo(x, y):
    if x == 0 or y == 0 or x == 135 or y == 73:
        return (255, 255, 255, 255)
    return (int(255 * (135 - x) / 135), 160, int(255 * x / 135), 255)


def dots(x, y):
    return (0, 0, 0) if (x + y) % 2 else (255, 220, 0)


def glass(x, y):
    return (255, 0, 255, 255) if x < 34 else (255, 255, 255, 128)


def apc(keys, payload=b""):
    data = base64.standard_b64encode(payload).decode()
    return f"{ESC}_G{keys};{data}{ESC}\\" if data else f"{ESC}_G{keys}{ESC}\\"


def commands():
    out = []
    quads = bytearray()
    for y in range(32):
        for x in range(32):
            quads.extend([(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 255)][(y >= 16) * 2 + (x >= 16)])
    out.append(apc("a=t,f=24,s=32,v=32,i=40,q=2", bytes(quads)))
    out.append(f"{ESC}[22;2H" + apc("a=p,i=40,x=16,y=0,w=16,h=16,c=3,r=1,X=5,Y=6,C=1,q=2"))
    rgba = bytes(b for i in range(0, len(quads), 3) for b in (*quads[i:i + 3], 255))
    out.append(f"{ESC}[22;8H" + apc("a=T,f=32,o=z,s=32,v=32,i=41,C=1,q=2", zlib.compress(rgba)))
    out.append(f"{ESC}[22;12H" + apc("a=T,f=24,s=32,v=32,i=42,C=1,q=2", bytes(quads)))
    out.append(apc("a=d,d=I,i=42,q=2"))
    return "".join(out)


def at(row, col, text=""):
    return f"{ESC}[{row + 1};{col + 1}H{text}"


def icat(kitten, *args):
    sys.stdout.flush()
    subprocess.run([kitten, "icat", "--transfer-mode=stream", "--stdin=no",
                    "--use-window-size=80,30,1360,1110", *args], check=True)


def show(kitten):
    out = sys.stdout
    red, blue, reset = f"{ESC}[41m", f"{ESC}[44m", f"{ESC}[0m"
    out.write(f"{ESC}[H{ESC}[2J" + at(0, 0, "kitty graphics, kitten icat 0.51.1 (row 22 by hand)"))
    out.write(at(1, 0))
    icat(kitten, "--align=left", "photo.png")
    icat(kitten, "--place=16x4@10x1", "--scale-up", "photo.png")
    out.write(at(1, 28, f"below text {red} red {reset} on it"))
    out.write(at(2, 28, f"{blue}  blue cells  {reset} more"))
    out.write(at(3, 28, "the letters stay on top"))
    icat(kitten, "--z-index=-1", "--place=20x3@28x1", "--scale-up", "photo.png")
    out.write(at(1, 52, f"below bg {red}  red  {reset}"))
    out.write(at(2, 52, f"{blue}   blue  cells   {reset}"))
    out.write(at(3, 52, "only default cells"))
    icat(kitten, "--z-index=--1", "--place=20x3@52x1", "--scale-up", "photo.png")
    out.write(at(6, 0, "above text: GLASSY covers me, and dots here:"))
    icat(kitten, "--place=4x1@12x6", "glass.png")
    icat(kitten, "--place=2x1@46x6", "dots.png")
    out.write(at(9, 0, "placeholders:"))
    out.write(at(10, 0))
    icat(kitten, "--unicode-placeholder", "--align=left", "photo.png")
    out.write(at(10, 20))
    icat(kitten, "--unicode-placeholder", "--place=16x4@20x10", "--scale-up", "photo.png")
    out.write(at(20, 0, "by hand: crop + offset, zlib RGBA, deleted:"))
    out.write(commands())
    out.write(at(29, 0, "$ "))
    out.flush()


def write_images():
    for name, image in (("photo.png", png(136, 74, 4, photo)), ("dots.png", png(34, 37, 3, dots)),
                        ("glass.png", png(68, 37, 4, glass))):
        with open(name, "wb") as f:
            f.write(image)


def main():
    write_images()
    if sys.argv[1:2] == ["show"]:
        show(sys.argv[2])


main()
