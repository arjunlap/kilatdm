#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
generate_icons.py -- pembuat ikon aplikasi KilatDM.

Menggambar ikon "kilat" (petir amber di atas kotak gelap) dengan Pillow,
lalu menulis semua format yang dibutuhkan electron-builder:

  icon.ico        -> Windows  (buildResources: assets/icon.ico)
  icon.icns       -> macOS    (buildResources: assets/icon.icns)
  icons/NxN.png   -> Linux    (buildResources: assets/icons/)

Cara pakai (lokal):
  pip install pillow
  python assets/generate_icons.py     # dijalankan dari folder desktop/

Workflow CI (build-desktop.yml) menjalankan script ini otomatis
sebelum electron-builder, jadi aset ikon selalu tersedia saat build.
"""

import os

from PIL import Image, ImageDraw, ImageFilter

OUT_DIR = os.path.dirname(os.path.abspath(__file__))
ICONS_DIR = os.path.join(OUT_DIR, "icons")

SIZE = 1024                    # resolusi master
RADIUS = int(SIZE * 0.2237)    # sudut membulat gaya ikon macOS Big Sur

# Poligon petir (diadaptasi dari ikon "flash_on" Material, grid 24 -> skala 1024)
BOLT = [
    (322, 132),
    (322, 550),
    (436, 550),
    (436, 892),
    (702, 436),
    (550, 436),
    (702, 132),
]

GRAD_TOP = (10, 14, 23)        # #0a0e17 -- warna latar aplikasi
GRAD_BOTTOM = (27, 37, 60)     # navy lebih terang
GLOW = (245, 158, 11)          # amber
BOLT_TOP = (253, 224, 71)      # #fde047
BOLT_BOTTOM = (245, 158, 11)   # #f59e0b


def vertical_gradient(size, top, bottom):
    """Gambar gradasi vertikal RGB dari warna top ke bottom."""
    grad = Image.new("RGB", (size, size))
    gd = ImageDraw.Draw(grad)
    for y in range(size):
        t = y / (size - 1)
        c = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3))
        gd.line([(0, y), (size, y)], fill=c)
    return grad


def build_master():
    """Kembalikan ikon master 1024x1024 RGBA."""
    size = SIZE
    canvas = vertical_gradient(size, GRAD_TOP, GRAD_BOTTOM).convert("RGBA")

    # cahaya amber lembut di belakang petir
    glow_mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(glow_mask).ellipse(
        [int(size * 0.18), int(size * 0.16), int(size * 0.82), int(size * 0.88)],
        fill=110,
    )
    glow_mask = glow_mask.filter(ImageFilter.GaussianBlur(size * 0.12))
    canvas = Image.composite(
        Image.new("RGBA", (size, size), GLOW + (255,)), canvas, glow_mask
    )

    # petir dengan gradasi kuning -> amber
    bolt = vertical_gradient(size, BOLT_TOP, BOLT_BOTTOM).convert("RGBA")
    bolt_mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(bolt_mask).polygon(BOLT, fill=255)
    canvas.paste(bolt, (0, 0), bolt_mask)

    # potong sudut membulat
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).rounded_rectangle(
        [0, 0, size - 1, size - 1], radius=RADIUS, fill=255
    )
    icon = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    icon.paste(canvas, (0, 0), mask)

    # garis tepi tipis semi-transparan
    border = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ImageDraw.Draw(border).rounded_rectangle(
        [3, 3, size - 4, size - 4],
        radius=RADIUS - 2,
        outline=(255, 255, 255, 34),
        width=max(2, size // 170),
    )
    icon.alpha_composite(border)
    return icon


def resized(master, side):
    return master.resize((side, side), Image.LANCZOS)


def main():
    master = build_master()
    os.makedirs(ICONS_DIR, exist_ok=True)
    outputs = []

    # macOS: icns multi-resolusi
    icns_sizes = [16, 32, 64, 128, 256, 512, 1024]
    icns_path = os.path.join(OUT_DIR, "icon.icns")
    master.save(
        icns_path,
        format="ICNS",
        append_images=[resized(master, s) for s in icns_sizes],
    )
    outputs.append(icns_path)

    # Windows: ico multi-resolusi
    ico_sizes = [16, 24, 32, 48, 64, 128, 256]
    ico_path = os.path.join(OUT_DIR, "icon.ico")
    master.save(
        ico_path,
        format="ICO",
        append_images=[resized(master, s) for s in ico_sizes],
    )
    outputs.append(ico_path)

    # Linux: set png NxN.png (konvensi electron-builder)
    png_sizes = [16, 24, 32, 48, 64, 128, 256, 512]
    for s in png_sizes:
        p = os.path.join(ICONS_DIR, "%dx%d.png" % (s, s))
        resized(master, s).save(p, format="PNG")
        outputs.append(p)

    print("Ikon KilatDM berhasil dibuat:")
    for p in outputs:
        print("  %s (%d bytes)" % (os.path.relpath(p, OUT_DIR), os.path.getsize(p)))


if __name__ == "__main__":
    main()
