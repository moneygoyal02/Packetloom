"""The Packetloom mark, drawn as geometry (brand/README.md). Needs Pillow; not part of any build.

    python brand/mark.py            writes the master, the extension sizes, the tray forms and the sheet
"""

from pathlib import Path

from PIL import Image, ImageDraw

NAVY = (10, 27, 61, 255)
BLUE = (47, 107, 255, 255)
MINT = (95, 242, 214, 255)
WHITE = (255, 255, 255, 255)
CLEAR = (0, 0, 0, 0)
SCALE = 4
SIZE = 1024 * SCALE


def s(value):
    return int(round(value * SCALE))


def rounded_bar(draw, box, radius, fill):
    draw.rounded_rectangle([s(box[0]), s(box[1]), s(box[2]), s(box[3])], radius=s(radius), fill=fill)


def weave_mark(draw, background, blue=BLUE, mint=MINT):
    """Two horizontal threads, three vertical ones (blue, mint, blue), woven over and under in a
    checkerboard; the mint thread runs on below the weave and ends as the arrow."""
    thickness = 118
    gap = 22
    rows = [372, 586]
    columns = [296, 512, 728]
    x_left, x_right = 150, 874
    y_top = 140
    colour_of = {296: blue, 512: mint, 728: blue}
    bottom_of = {296: 820, 512: 760, 728: 820}

    def rect(box, fill):
        draw.rectangle([s(box[0]), s(box[1]), s(box[2]), s(box[3])], fill=fill)

    for y in rows:
        rounded_bar(draw, (x_left, y - thickness / 2, x_right, y + thickness / 2), thickness / 2, blue)
    for x in columns:
        rounded_bar(draw, (x - thickness / 2 - gap, y_top - gap, x + thickness / 2 + gap, bottom_of[x] + gap), thickness / 2 + gap, background)
        rounded_bar(draw, (x - thickness / 2, y_top, x + thickness / 2, bottom_of[x]), thickness / 2, colour_of[x])
    for row_index, y in enumerate(rows):
        for column_index, x in enumerate(columns):
            if (row_index + column_index) % 2 == 1:
                half = thickness / 2 + gap + 6
                rect((x - half, y - thickness / 2 - gap, x + half, y + thickness / 2 + gap), background)
                rect((x - half, y - thickness / 2, x + half, y + thickness / 2), blue)
    head_top, head_bottom, head_half = 730, 905, 190
    rounded_bar(draw, (512 - head_half - gap, head_top - gap, 512 + head_half + gap, head_top + 2), 0, background)
    draw.polygon([(s(512 - head_half), s(head_top)), (s(512 + head_half), s(head_top)), (s(512), s(head_bottom))], fill=mint)


def render_tile(size):
    canvas = Image.new("RGBA", (SIZE, SIZE), CLEAR)
    draw = ImageDraw.Draw(canvas)
    draw.rounded_rectangle([0, 0, SIZE - 1, SIZE - 1], radius=s(224), fill=NAVY)
    weave_mark(draw, NAVY)
    return canvas.resize((size, size), Image.LANCZOS)


def render_tray(size, colour):
    """The tray's form: the arrow with two threads across it, bold, in one colour on nothing."""
    canvas = Image.new("RGBA", (SIZE, SIZE), CLEAR)
    draw = ImageDraw.Draw(canvas)
    thickness = 170
    gap = 58
    for y in (300, 560):
        rounded_bar(draw, (120, y - thickness / 2, 904, y + thickness / 2), thickness / 2, colour)
    rounded_bar(draw, (512 - thickness / 2 - gap, 60, 512 + thickness / 2 + gap, 300 + thickness / 2 + gap), thickness / 2 + gap, CLEAR)
    rounded_bar(draw, (512 - thickness / 2, 60, 512 + thickness / 2, 690), thickness / 2, colour)
    rounded_bar(draw, (120, 560 - thickness / 2, 904, 560 + thickness / 2), thickness / 2, colour)
    draw.polygon([(s(512 - 300), s(640)), (s(512 + 300), s(640)), (s(512), s(980))], fill=colour)
    return canvas.resize((size, size), Image.LANCZOS)


def main():
    folder = Path(__file__).resolve().parent
    render_tile(1024).save(folder / "packetloom-mark-1024.png")
    for size in (16, 32, 48, 128):
        render_tile(size).save(folder / f"extension-{size}.png")
    for colour, name in ((WHITE, "white"), (NAVY, "navy")):
        for size in (16, 24, 32):
            render_tray(size, colour).save(folder / f"tray-{size}-{name}.png")
    sheet = Image.new("RGBA", (640, 200), (236, 239, 244, 255))
    dark_bar = Image.new("RGBA", (300, 80), (32, 32, 32, 255))
    light_bar = Image.new("RGBA", (300, 80), (243, 243, 243, 255))
    for index, size in enumerate((16, 24, 32)):
        dark_bar.alpha_composite(render_tray(size, WHITE), (30 + index * 90, (80 - size) // 2))
        light_bar.alpha_composite(render_tray(size, NAVY), (30 + index * 90, (80 - size) // 2))
    sheet.alpha_composite(dark_bar, (20, 20))
    sheet.alpha_composite(light_bar, (330, 20))
    x = 20
    for size in (16, 32, 48, 128):
        sheet.alpha_composite(render_tile(size), (x, 110 + (80 - size) // 2 if size < 80 else 110))
        x += size + 40
    sheet.save(folder / "legibility-sheet.png")


if __name__ == "__main__":
    main()
