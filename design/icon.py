"""Draws the icon: res/ripple.ico and assets/icon-256.png. Needs Pillow."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

HERE = Path(__file__).resolve().parent.parent
S = 1024

def tone(a, b, size=(S, S)):
    """From a at the top to b at the bottom."""
    col = Image.new("RGB", (1, size[1]))
    for y in range(size[1]):
        t = y / (size[1] - 1)
        col.putpixel((0, y), tuple(round(p + (q - p) * t) for p, q in zip(a, b)))
    return col.resize(size)

def mask(draw):
    m = Image.new("L", (S, S), 0)
    draw(ImageDraw.Draw(m))
    return m

out = Image.new("RGBA", (S, S), (0, 0, 0, 0))
out.paste(tone((42, 58, 120), (13, 18, 44)), (0, 0), mask(lambda d: d.rounded_rectangle((24, 24, S - 24, S - 24), 230, fill=255)))
# The dock's pill with what is in it: a person, sound, a battery.
pill = (104, 372, S - 104, 652)
glow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
ImageDraw.Draw(glow).rounded_rectangle((pill[0], pill[1] + 30, pill[2], pill[3] + 40), 140, fill=(0, 0, 0, 150))
out = Image.alpha_composite(out, glow.filter(ImageFilter.GaussianBlur(34)))
out.paste(tone((244, 248, 255), (196, 211, 245)), (0, 0), mask(lambda d: d.rounded_rectangle(pill, 140, fill=255)))
d = ImageDraw.Draw(out)
d.ellipse((150, 418, 338, 606), fill=(88, 101, 242))
d.ellipse((208, 458, 280, 530), fill=(255, 255, 255))
d.pieslice((178, 536, 310, 668), 180, 360, fill=(255, 255, 255))
for i, h in enumerate((70, 150, 104, 176, 84)):
    x = 402 + i * 50
    d.rounded_rectangle((x, 512 - h / 2, x + 28, 512 + h / 2), 14, fill=(40, 56, 118))
d.rounded_rectangle((690, 452, 860, 572), 34, outline=(40, 56, 118), width=20)
d.rounded_rectangle((866, 490, 884, 534), 9, fill=(40, 56, 118))
d.rounded_rectangle((722, 484, 802, 540), 14, fill=(43, 178, 104))

out.resize((256, 256), Image.LANCZOS).save(HERE / "assets/icon-256.png")
out.resize((256, 256), Image.LANCZOS).save(HERE / "res/ripple.ico", sizes=[(s, s) for s in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
