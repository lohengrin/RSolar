"""Render the RSolar icon (a keyboard key with a sun) into crates/rsolar/assets.

Usage: python tools/make_icon.py        (needs Pillow)
"""
import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

OUT = Path(__file__).resolve().parent.parent / "crates" / "rsolar" / "assets"
S = 1024  # master size; everything is drawn at this scale and downsampled

ACCENT = (255, 196, 61)
ACCENT_DARK = (240, 150, 30)


def vertical_gradient(size, top, bottom):
    w, h = size
    img = Image.new("RGB", size)
    px = img.load()
    for y in range(h):
        t = y / max(h - 1, 1)
        c = tuple(round(top[i] + (bottom[i] - top[i]) * t) for i in range(3))
        for x in range(w):
            px[x, y] = c
    return img


def rounded_mask(size, box, radius):
    m = Image.new("L", size, 0)
    ImageDraw.Draw(m).rounded_rectangle(box, radius=radius, fill=255)
    return m


def render():
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))

    # Soft drop shadow under the key.
    shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle((70, 100, S - 70, S - 40), radius=170, fill=(0, 0, 0, 150))
    img.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(26)))

    # Key base (the visible "side" of the keycap).
    base_box = (56, 70, S - 56, S - 70)
    base = vertical_gradient((S, S), (46, 49, 56), (20, 22, 26)).convert("RGBA")
    base.putalpha(rounded_mask((S, S), base_box, 190))
    img.alpha_composite(base)

    # Keycap top face.
    face_box = (96, 96, S - 96, S - 150)
    face = vertical_gradient((S, S), (88, 94, 106), (52, 56, 64)).convert("RGBA")
    face.putalpha(rounded_mask((S, S), face_box, 150))
    img.alpha_composite(face)
    # Thin highlight along the top edge of the face.
    hl = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(hl).rounded_rectangle(face_box, radius=150, outline=(255, 255, 255, 70), width=6)
    img.alpha_composite(hl)

    # Sun: rays then disc, centred on the face.
    cx = (face_box[0] + face_box[2]) / 2
    cy = (face_box[1] + face_box[3]) / 2
    d = ImageDraw.Draw(img)
    r_in, r_out, w = 190, 290, 46
    for k in range(8):
        a = math.radians(k * 45)
        x0, y0 = cx + r_in * math.cos(a), cy + r_in * math.sin(a)
        x1, y1 = cx + r_out * math.cos(a), cy + r_out * math.sin(a)
        d.line((x0, y0, x1, y1), fill=ACCENT, width=w)
        for (x, y) in ((x0, y0), (x1, y1)):
            d.ellipse((x - w / 2, y - w / 2, x + w / 2, y + w / 2), fill=ACCENT)
    disc = vertical_gradient((S, S), (255, 214, 90), ACCENT_DARK).convert("RGBA")
    m = Image.new("L", (S, S), 0)
    ImageDraw.Draw(m).ellipse((cx - 150, cy - 150, cx + 150, cy + 150), fill=255)
    disc.putalpha(m)
    img.alpha_composite(disc)
    return img


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    master = render()
    master.resize((256, 256), Image.LANCZOS).save(OUT / "icon-256.png")
    master.resize((64, 64), Image.LANCZOS).save(OUT / "icon-64.png")
    sizes = [16, 24, 32, 48, 64, 128, 256]
    frames = [master.resize((s, s), Image.LANCZOS) for s in sizes]
    frames[-1].save(OUT / "icon.ico", format="ICO", sizes=[(s, s) for s in sizes], append_images=frames[:-1])
    print("wrote", sorted(p.name for p in OUT.iterdir()))


if __name__ == "__main__":
    main()
