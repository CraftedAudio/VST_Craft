"""Builds the plugin user guides (PDF) in manuals/<Suite>/.

Each manual's text lives in content/<suite>/<crate>.py as a MANUAL dictionary; this script lays
them out the same way: cover, contents, introduction, what sets the plugin apart, quick start,
an annotated tour of the interface, control-by-control sections with close-ups, the factory
presets (read straight from the plugin's factory.rs), tips, and specifications.

    python tools/manuals/build.py            # every manual
    python tools/manuals/build.py b_delay    # one or more by crate name

Needs reportlab and Pillow (pip install reportlab pillow). Screenshots are in screens/.
"""

import importlib.util
import re
import sys
from pathlib import Path

from PIL import Image, ImageDraw
from reportlab.lib import colors
from reportlab.lib.enums import TA_CENTER, TA_LEFT
from reportlab.lib.pagesizes import letter
from reportlab.lib.styles import ParagraphStyle
from reportlab.lib.units import inch
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.platypus import (
    BaseDocTemplate,
    CondPageBreak,
    Flowable,
    Frame,
    KeepTogether,
    NextPageTemplate,
    PageBreak,
    PageTemplate,
    Paragraph,
    Spacer,
    Table,
    TableStyle,
)
from reportlab.platypus.tableofcontents import TableOfContents

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SCREENS = HERE / "screens"
CACHE = HERE / ".cache"
IMAGES = ROOT / "manuals" / "images"
PAGE_W, PAGE_H = letter
MARGIN = 0.75 * inch
CONTENT_W = PAGE_W - 2 * MARGIN
VERSION = "1.0"

# --- Fonts -----------------------------------------------------------------------------------

# Open-licensed fonts (SIL OFL 1.1) kept in the repository, so the guides look the same on
# every machine: Source Sans 3 and Source Code Pro (Adobe), Barlow (the Barlow Project
# Authors). Sources and versions are in ATTRIBUTION.md.
FONT_DIR = HERE / "fonts"


def register_fonts():
    faces = {
        "Body": "SourceSans3-Regular.ttf",
        "Body-Bold": "SourceSans3-Bold.ttf",
        "Body-Italic": "SourceSans3-It.ttf",
        "Body-BoldItalic": "SourceSans3-BoldIt.ttf",
        "Body-Semi": "SourceSans3-Semibold.ttf",
        "Body-Light": "SourceSans3-Light.ttf",
        "Mono": "SourceCodePro-Regular.ttf",
        "Mono-Bold": "SourceCodePro-Bold.ttf",
    }
    for name, f in faces.items():
        pdfmetrics.registerFont(TTFont(name, str(FONT_DIR / f)))
    pdfmetrics.registerFontFamily("Body", normal="Body", bold="Body-Bold", italic="Body-Italic", boldItalic="Body-BoldItalic")
    pdfmetrics.registerFontFamily("Mono", normal="Mono", bold="Mono-Bold", italic="Mono", boldItalic="Mono-Bold")
    return {"body": "Body", "bold": "Body-Bold", "semi": "Body-Semi", "light": "Body-Light", "italic": "Body-Italic", "mono": "Mono"}


F = register_fonts()

# --- Suites, series and colors ---------------------------------------------------------------

INK = colors.HexColor("#1F2937")
MUTED = colors.HexColor("#5B6472")
RULE = colors.HexColor("#D9DEE5")
PAPER_TINT = colors.HexColor("#F4F6F9")

SUITES = {
    "breakers": {
        "name": "Breakers Audio",
        "folder": "Breakers",
        "documents": "Breakers Audio",
        "dark": colors.HexColor("#0B1F2E"),
        "logo_dark": IMAGES / "Breakers" / "Suite logo — dark@2x.png",
        "logo_light": IMAGES / "Breakers" / "Suite logo — light@2x.png",
        "plugins_dir": ROOT / "suites" / "breakers" / "plugins",
    },
    "fantastic": {
        "name": "FantasticPlugins",
        "folder": "FantasticPlugins",
        "documents": "FantasticPlugins",
        "dark": colors.HexColor("#12141A"),
        "accent": colors.HexColor("#14B8A6"),
        "gold": colors.HexColor("#F5B700"),
        "logo_dark": IMAGES / "FantasticPlugins" / "Primary lockup — dark@2x.png",
        "logo_light": IMAGES / "FantasticPlugins" / "Primary lockup — light@2x.png",
        "icon": IMAGES / "FantasticPlugins" / "Icon mark@2x.png",
        "plugins_dir": ROOT / "suites" / "fantastic" / "plugins",
    },
    "nucleon": {
        "name": "Nucleon Audio",
        "folder": "Nucleon Audio",
        "documents": "Nucleon Audio",
        "dark": colors.HexColor("#10132B"),
        "accent": colors.HexColor("#EA580C"),
        # The plugin's own display color, as the second stripe
        "gold": colors.HexColor("#22B8CF"),
        "logo_dark": IMAGES / "Nucleon Audio" / "Suite logo — dark@2x.png",
        "logo_light": IMAGES / "Nucleon Audio" / "Suite logo — light@2x.png",
        "icon": IMAGES / "Nucleon Audio" / "Icon mark@2x.png",
        "plugins_dir": ROOT / "suites" / "nucleon" / "plugins",
    },
    "aldebaran": {
        "name": "Aldebaran Audio",
        "folder": "Aldebaran Audio",
        "documents": "Aldebaran Audio",
        # The brand's navy and the star's orange
        "dark": colors.HexColor("#0E1230"),
        "accent": colors.HexColor("#F2662A"),
        "gold": colors.HexColor("#F2C96B"),
        "logo_dark": IMAGES / "Aldebaran Audio" / "Primary logo — dark@2x.png",
        # The logo files have wide margins: crop to the logo on the cover
        "trim_logo": True,
        "logo_light": IMAGES / "Aldebaran Audio" / "Primary logo — light@2x.png",
        "icon": IMAGES / "Aldebaran Audio" / "Icon mark@2x.png",
        "plugins_dir": ROOT / "suites" / "aldebaran" / "plugins",
    },
    "folkvang": {
        "name": "Folkvang Audio",
        "folder": "Folkvang Audio",
        "documents": "Folkvang Audio",
        # The brand's forest green, with its sun gold as the second stripe
        "dark": colors.HexColor("#13281F"),
        "accent": colors.HexColor("#2F6B52"),
        "gold": colors.HexColor("#D4A24C"),
        "logo_dark": IMAGES / "Folkvang Audio" / "Primary logo — dark@2x.png",
        # The logo files have wide margins: crop to the logo on the cover
        "trim_logo": True,
        "logo_light": IMAGES / "Folkvang Audio" / "Primary logo — light@2x.png",
        "icon": IMAGES / "Folkvang Audio" / "Icon mark.png",
        "plugins_dir": ROOT / "suites" / "folkvang" / "plugins",
    },
    "audiocrew": {
        "name": "Audio Crew",
        "folder": "Audio Crew",
        "documents": "Audio Crew",
        # The logo's navy card, a deeper version of its teal for text on paper, and its gold
        "dark": colors.HexColor("#161A2E"),
        "accent": colors.HexColor("#1A9488"),
        "gold": colors.HexColor("#FFC145"),
        "logo_dark": IMAGES / "Audio Crew" / "Audio Crew Logo Set-png" / "Primary logo — dark.png",
        # The logo files have wide margins: crop to the logo on the cover
        "trim_logo": True,
        "logo_light": IMAGES / "Audio Crew" / "Audio Crew Logo Set-png" / "Primary logo — light.png",
        "icon": IMAGES / "Audio Crew" / "Audio Crew Logo Set-png" / "Icon mark.png",
        "plugins_dir": ROOT / "suites" / "audiocrew" / "plugins",
    },
    "birchsound": {
        "name": "birchsound",
        "folder": "birchsound",
        "documents": "birchsound",
        # The logo's dark forest green, its leaf green (deep enough for text on paper) and bark
        "dark": colors.HexColor("#22322B"),
        "accent": colors.HexColor("#44751F"),
        "gold": colors.HexColor("#B8703C"),
        "logo_dark": IMAGES / "birchsound" / "birchsound Logo Set-png" / "Primary logo — dark.png",
        # The logo files have wide margins: crop to the logo on the cover
        "trim_logo": True,
        "logo_light": IMAGES / "birchsound" / "birchsound Logo Set-png" / "Primary logo — light.png",
        "icon": IMAGES / "birchsound" / "birchsound Logo Set-png" / "Icon mark.png",
        "plugins_dir": ROOT / "suites" / "birchsound" / "plugins",
    },
}

SERIES = {
    "core": {"name": "Core Series", "color": colors.HexColor("#1D4ED8"), "card": 0},
    "classic": {"name": "Classic Series", "color": colors.HexColor("#B91C1C"), "card": 1},
    "vintage": {"name": "Vintage Series", "color": colors.HexColor("#A16207"), "card": 2},
    "florence": {"name": "Florence Series", "color": colors.HexColor("#C2410C"), "card": ("florence", (0xC2, 0x41, 0x0C))},
    "session": {"name": "Session Series", "color": colors.HexColor("#6D28D9"), "card": 3},
    "guild": {"name": "Guild Series", "color": colors.HexColor("#0F766E"), "card": ("guild", (0x0F, 0x76, 0x6E))},
}


def mix(c1, c2, t):
    """Blend two colors: t=0 gives c1, t=1 gives c2."""
    return colors.Color(c1.red + (c2.red - c1.red) * t, c1.green + (c2.green - c1.green) * t, c1.blue + (c2.blue - c1.blue) * t)


def hexof(c):
    return "#%02X%02X%02X" % (int(c.red * 255), int(c.green * 255), int(c.blue * 255))


# --- Image helpers ---------------------------------------------------------------------------


def content_crop(region):
    """Crops an image to its non-white content (with a small margin)."""
    px = region.load()
    xs, ys = [], []
    for y in range(0, region.height, 2):
        for x in range(0, region.width, 2):
            r, g, b = px[x, y]
            if r + g + b < 690:
                xs.append(x)
                ys.append(y)
    box = (max(min(xs) - 10, 0), max(min(ys) - 10, 0), min(max(xs) + 10, region.width), min(max(ys) + 10, region.height))
    return region.crop(box)


def drawn_lockup(key, rgb):
    """The lockup of a series that isn't on the series sheet. A file in manuals/images/Breakers
    with the series name (e.g. "Florence") in its name is used when there is one; until then a
    stand-in is drawn from the series sheet: a card's icon and rule recolored to the series
    color, with the series name in the sheet's style."""
    CACHE.mkdir(exist_ok=True)
    real = sorted(p for p in (IMAGES / "Breakers").glob("*.png") if key in p.name.lower())
    if real:
        out = CACHE / f"series_{key}_real.png"
        if not out.exists() or out.stat().st_mtime < real[0].stat().st_mtime:
            content_crop(Image.open(real[0]).convert("RGB")).save(out)
        return out
    out = CACHE / f"series_{key}.png"
    if out.exists():
        return out
    from PIL import ImageFont

    sheet = Image.open(IMAGES / "Breakers" / "Series lockups@2x.png").convert("RGB")
    # The fourth card (violet) is the template
    card = sheet.crop((80, 80 + 3 * 400, 1840, 80 + 3 * 400 + 350))
    terra = rgb
    px = card.load()
    for y in range(card.height):
        for x in range(card.width):
            r, g, b = px[x, y]
            # Violet and its blends with white; the navy lettering is left alone
            if b - g > 25 and r - g > 15:
                a = max(0.0, min(1.0, (255 - g) / (255 - 40)))
                px[x, y] = tuple(int(255 * (1 - a) + c * a) for c in terra)
    draw = ImageDraw.Draw(card)
    draw.rectangle((370, 172, card.width - 1, 290), fill=(255, 255, 255))
    bold = ImageFont.truetype(str(FONT_DIR / "Barlow-Bold.ttf"), 92)
    light = ImageFont.truetype(str(FONT_DIR / "Barlow-Light.ttf"), 92)
    top = 191
    x = 362
    word = key.upper()
    bb = bold.getbbox(word)
    draw.text((x, top - bb[1]), word, font=bold, fill=terra)
    x += bb[2] + 34
    for ch in "SERIES":
        cb = light.getbbox(ch)
        draw.text((x, top - light.getbbox("S")[1]), ch, font=light, fill=(15, 23, 42))
        x += cb[2] + 26
    content_crop(card).save(out)
    return out


def series_lockup(card):
    """Crops one series card (logo and name) out of the series lockup sheet."""
    if isinstance(card, tuple):
        return drawn_lockup(*card)
    CACHE.mkdir(exist_ok=True)
    out = CACHE / f"series_{card}.png"
    if out.exists():
        return out
    im = Image.open(IMAGES / "Breakers" / "Series lockups@2x.png").convert("RGB")
    # Cards are stacked with equal spacing; find the content (non-white) inside each card
    top = 80 + card * 400
    region = im.crop((80, top, 1840, top + 350))
    px = region.load()
    xs, ys = [], []
    for y in range(0, region.height, 2):
        for x in range(0, region.width, 2):
            r, g, b = px[x, y]
            if r + g + b < 690:
                xs.append(x)
                ys.append(y)
    box = (max(min(xs) - 10, 0), max(min(ys) - 10, 0), min(max(xs) + 10, region.width), min(max(ys) + 10, region.height))
    region.crop(box).save(out)
    return out


def crop(name, box):
    """Crops a screenshot by fractions (x0, y0, x1, y1) and returns the cached file."""
    CACHE.mkdir(exist_ok=True)
    src = SCREENS / name
    key = "%s_%d_%d_%d_%d.png" % (src.stem, *(int(v * 1000) for v in box))
    out = CACHE / key
    if not out.exists() or out.stat().st_mtime < src.stat().st_mtime:
        im = Image.open(src).convert("RGB")
        w, h = im.size
        im.crop((int(box[0] * w), int(box[1] * h), int(box[2] * w), int(box[3] * h))).save(out)
    return out


def trimmed(path):
    """A copy of a logo cropped to its content: the margin of background color (the corner
    pixel's) is cut down to a small border. Cached."""
    CACHE.mkdir(exist_ok=True)
    out = CACHE / f"trim_{Path(path).stem.encode('ascii', 'ignore').decode()}_{abs(hash(str(path))) % 100000}.png"
    if out.exists() and out.stat().st_mtime >= Path(path).stat().st_mtime:
        return out
    im = Image.open(path).convert("RGB")
    bg = im.getpixel((2, 2))
    px = im.load()
    xs, ys = [], []
    for y in range(0, im.height, 2):
        for x in range(0, im.width, 2):
            if sum(abs(a - b) for a, b in zip(px[x, y], bg)) > 30:
                xs.append(x)
                ys.append(y)
    pad = int(0.06 * (max(ys) - min(ys)))
    im.crop((max(min(xs) - pad, 0), max(min(ys) - pad, 0), min(max(xs) + pad, im.width), min(max(ys) + pad, im.height))).save(out)
    return out


def image_size(path):
    with Image.open(path) as im:
        return im.size


# --- Flowables -------------------------------------------------------------------------------


class Picture(Flowable):
    """An image with rounded corners, a hairline border, a soft shadow and optional numbered
    callouts placed by fractions of the image."""

    def __init__(self, path, width=None, max_height=None, callouts=(), accent=colors.black, align="CENTER", caption=None):
        super().__init__()
        self.path = str(path)
        iw, ih = image_size(path)
        w = width or CONTENT_W
        h = w * ih / iw
        if max_height and h > max_height:
            h = max_height
            w = h * iw / ih
        self.w, self.h = w, h
        self.callouts = callouts
        self.accent = accent
        self.hAlign = align
        self.caption = caption

    def wrap(self, aw, ah):
        extra = 16 if self.caption else 0
        return self.w, self.h + 6 + extra

    def draw(self):
        c = self.canv
        extra = 16 if self.caption else 0
        y0 = extra + 4
        r = 7
        # Shadow
        c.setFillColor(colors.Color(0, 0, 0, alpha=0.12))
        c.roundRect(2, y0 - 3, self.w, self.h, r, stroke=0, fill=1)
        # The shadow's transparency must not carry over to the image
        c.setFillAlpha(1)
        c.setStrokeAlpha(1)
        # Image clipped to a rounded rectangle
        c.saveState()
        p = c.beginPath()
        p.roundRect(0, y0, self.w, self.h, r)
        c.clipPath(p, stroke=0, fill=0)
        c.drawImage(self.path, 0, y0, self.w, self.h, mask="auto")
        c.restoreState()
        c.setStrokeColor(colors.Color(0, 0, 0, alpha=0.35))
        c.setLineWidth(0.6)
        c.roundRect(0, y0, self.w, self.h, r, stroke=1, fill=0)
        for n, fx, fy in self.callouts:
            x = fx * self.w
            y = y0 + (1 - fy) * self.h
            rad = 8.5
            c.setFillColor(colors.Color(0, 0, 0, alpha=0.35))
            c.circle(x + 0.8, y - 1.0, rad, stroke=0, fill=1)
            c.setFillAlpha(1)
            c.setFillColor(self.accent)
            c.setStrokeColor(colors.white)
            c.setLineWidth(1.6)
            c.circle(x, y, rad, stroke=1, fill=1)
            c.setFillColor(colors.white)
            c.setFont(F["bold"], 9.5 if n < 10 else 8.2)
            c.drawCentredString(x, y - 3.3, str(n))
        if self.caption:
            c.setFillColor(MUTED)
            c.setFont(F["italic"], 8.5)
            c.drawCentredString(self.w / 2, 2, self.caption)


class Chip(Flowable):
    """A filled circle with a number, for legends and steps."""

    def __init__(self, n, color, size=17):
        super().__init__()
        self.n, self.color, self.size = n, color, size

    def wrap(self, aw, ah):
        return self.size, self.size

    def draw(self):
        c = self.canv
        s = self.size
        c.setFillColor(self.color)
        c.circle(s / 2, s / 2, s / 2, stroke=0, fill=1)
        c.setFillColor(colors.white)
        c.setFont(F["bold"], s * 0.55)
        c.drawCentredString(s / 2, s / 2 - s * 0.19, str(self.n))


class SectionTitle(Flowable):
    """A numbered chapter heading with a rule; registers itself for the contents and the PDF
    outline."""

    def __init__(self, number, title, accent):
        super().__init__()
        self.number, self.title, self.accent = number, title, accent
        self.key = f"sec{number}"

    def wrap(self, aw, ah):
        return aw, 44

    def draw(self):
        c = self.canv
        c.setFillColor(self.accent)
        c.roundRect(0, 12, 28, 28, 6, stroke=0, fill=1)
        c.setFillColor(colors.white)
        c.setFont(F["bold"], 15)
        c.drawCentredString(14, 20, str(self.number))
        c.setFillColor(INK)
        c.setFont(F["bold"], 21)
        c.drawString(40, 18, self.title)
        c.setStrokeColor(RULE)
        c.setLineWidth(1)
        c.line(0, 4, CONTENT_W, 4)
        c.bookmarkPage(self.key)
        c.addOutlineEntry(f"{self.number}  {self.title}", self.key, level=0)


class SubTitle(Flowable):
    """A second-level heading with a short accent bar."""

    def __init__(self, title, accent):
        super().__init__()
        self.title, self.accent = title, accent

    def wrap(self, aw, ah):
        return aw, 26

    def draw(self):
        c = self.canv
        c.setFillColor(self.accent)
        c.rect(0, 6, 4, 15, stroke=0, fill=1)
        c.setFillColor(INK)
        c.setFont(F["semi"], 13.5)
        c.drawString(12, 9, self.title)


# --- Styles ----------------------------------------------------------------------------------


def styles(accent):
    s = {}
    s["body"] = ParagraphStyle("body", fontName=F["body"], fontSize=10, leading=14.6, textColor=INK, spaceAfter=7)
    s["lead"] = ParagraphStyle("lead", parent=s["body"], fontName=F["light"], fontSize=12.5, leading=18, textColor=INK, spaceAfter=10)
    s["small"] = ParagraphStyle("small", parent=s["body"], fontSize=8.6, leading=11.8, spaceAfter=0)
    s["cell"] = ParagraphStyle("cell", parent=s["body"], fontSize=9, leading=12.2, spaceAfter=0)
    s["cellb"] = ParagraphStyle("cellb", parent=s["cell"], fontName=F["semi"])
    s["cellh"] = ParagraphStyle("cellh", parent=s["cell"], fontName=F["bold"], textColor=colors.white)
    s["range"] = ParagraphStyle("range", parent=s["cell"], fontName=F["body"], textColor=mix(accent, INK, 0.45))
    s["bullet"] = ParagraphStyle("bullet", parent=s["body"], leftIndent=14, bulletIndent=3, spaceAfter=4, bulletFontName=F["body"])
    s["card_t"] = ParagraphStyle("card_t", parent=s["body"], fontName=F["semi"], fontSize=10.5, leading=13.5, textColor=mix(accent, INK, 0.35), spaceAfter=3)
    s["card"] = ParagraphStyle("card", parent=s["body"], fontSize=9.2, leading=13, spaceAfter=0)
    s["tip_t"] = ParagraphStyle("tip_t", parent=s["body"], fontName=F["bold"], fontSize=8.5, leading=11, textColor=accent, spaceAfter=2)
    s["toc0"] = ParagraphStyle("toc0", fontName=F["body"], fontSize=11.5, leading=22, textColor=INK, leftIndent=0)
    return s


def para_text(t):
    """Light markup for the content files: **bold** and `value`."""
    t = t.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    t = re.sub(r"\*\*(.+?)\*\*", r"<b>\1</b>", t)
    t = re.sub(r"`(.+?)`", r"<font name='%s'>\1</font>" % F["mono"], t)
    return t


# --- Page decoration -------------------------------------------------------------------------


class Manual:
    def __init__(self, data, crate):
        self.d = data
        self.crate = crate
        self.suite = SUITES[data["suite"]]
        if data["suite"] == "breakers":
            self.series = SERIES[data["series"]]
            self.accent = self.series["color"]
        else:
            self.series = None
            self.accent = self.suite["accent"]
        self.tint = mix(self.accent, colors.white, 0.9)
        self.tint2 = mix(self.accent, colors.white, 0.95)
        self.st = styles(self.accent)

    # Cover --------------------------------------------------------------------------------
    def draw_cover(self, c, doc):
        d, suite = self.d, self.suite
        dark = suite["dark"]
        # Top band with the suite logo (its background matches the band)
        band_h = 2.1 * inch
        c.setFillColor(dark)
        c.rect(0, PAGE_H - band_h, PAGE_W, band_h, stroke=0, fill=1)
        logo = trimmed(suite["logo_dark"]) if suite.get("trim_logo") else suite["logo_dark"]
        lw, lh = image_size(logo)
        logo_h = 0.95 * inch if suite.get("trim_logo") else 1.25 * inch
        logo_w = logo_h * lw / lh
        x = MARGIN if suite.get("trim_logo") else MARGIN - 0.25 * inch
        c.drawImage(str(logo), x, PAGE_H - band_h + (band_h - logo_h) / 2, logo_w, logo_h, mask="auto")
        # Accent stripe
        c.setFillColor(self.accent)
        c.rect(0, PAGE_H - band_h - 7, PAGE_W, 7, stroke=0, fill=1)
        if suite.get("gold"):
            c.setFillColor(suite["gold"])
            c.rect(PAGE_W - 1.6 * inch, PAGE_H - band_h - 7, 1.6 * inch, 7, stroke=0, fill=1)
        # Title block
        y = PAGE_H - band_h - 0.85 * inch
        c.setFillColor(MUTED)
        c.setFont(F["semi"], 11)
        c.drawString(MARGIN, y + 6, "USER GUIDE")
        c.setFillColor(INK)
        c.setFont(F["bold"], 44)
        c.drawString(MARGIN, y - 44, d["name"])
        c.setFillColor(self.accent)
        c.setFont(F["semi"], 15)
        c.drawString(MARGIN, y - 72, d["subtitle"])
        # Series lockup on the right (Breakers)
        if self.series:
            lock = series_lockup(self.series["card"])
            sw, sh = image_size(lock)
            h = 0.62 * inch
            w = h * sw / sh
            c.drawImage(str(lock), PAGE_W - MARGIN - w, y - 58, w, h, mask="auto")
        # The plugin
        shot = SCREENS / d["cover"]
        iw, ih = image_size(shot)
        # The tagline and two rows of highlight tiles must fit under the picture
        st = ParagraphStyle("tag", fontName=F["light"], fontSize=13, leading=18, textColor=INK, alignment=TA_CENTER)
        tag = Paragraph(para_text(d["tagline"]), st)
        tw, th = tag.wrap(CONTENT_W - 0.6 * inch, 2 * inch)
        top = y - 1.25 * inch
        reserved = 0.35 * inch + th + 0.4 * inch + 2 * 0.48 * inch + 12 + 1.0 * inch
        w = CONTENT_W
        h = w * ih / iw
        max_h = min(4.7 * inch, top - reserved)
        if h > max_h:
            h = max_h
            w = h * iw / ih
        x = (PAGE_W - w) / 2
        yb = top - h
        c.setFillColor(colors.Color(0, 0, 0, alpha=0.18))
        c.roundRect(x + 3, yb - 5, w, h, 9, stroke=0, fill=1)
        c.setFillAlpha(1)
        c.setStrokeAlpha(1)
        c.saveState()
        p = c.beginPath()
        p.roundRect(x, yb, w, h, 9)
        c.clipPath(p, stroke=0, fill=0)
        c.drawImage(str(shot), x, yb, w, h)
        c.restoreState()
        c.setStrokeColor(colors.Color(0, 0, 0, alpha=0.4))
        c.setLineWidth(0.7)
        c.roundRect(x, yb, w, h, 9, stroke=1, fill=0)
        # Tagline under the picture
        tag.drawOn(c, MARGIN + 0.3 * inch, yb - 0.35 * inch - th)
        # Highlights: the first four features as tiles
        hl = [t for t, _ in d["unique"][:4]]
        gap = 12
        tw = (CONTENT_W - gap) / 2
        th2 = 0.48 * inch
        top2 = yb - 0.35 * inch - th - 0.4 * inch
        for i, title in enumerate(hl):
            col, row = i % 2, i // 2
            x0 = MARGIN + col * (tw + gap)
            y1 = top2 - row * (th2 + gap) - th2
            if y1 < 0.95 * inch:
                break
            c.setFillColor(self.tint2)
            c.roundRect(x0, y1, tw, th2, 7, stroke=0, fill=1)
            c.setFillColor(self.accent)
            c.circle(x0 + 0.27 * inch, y1 + th2 / 2, 8, stroke=0, fill=1)
            c.setStrokeColor(colors.white)
            c.setLineWidth(1.8)
            cx, cy = x0 + 0.27 * inch, y1 + th2 / 2
            c.line(cx - 3.6, cy + 0.2, cx - 1.0, cy - 2.6)
            c.line(cx - 1.0, cy - 2.6, cx + 3.8, cy + 2.8)
            c.setFillColor(INK)
            c.setFont(F["semi"], 11)
            c.drawString(x0 + 0.5 * inch, y1 + th2 / 2 - 4, title)
        # Footer band
        c.setFillColor(dark)
        c.rect(0, 0, PAGE_W, 0.62 * inch, stroke=0, fill=1)
        c.setFillColor(colors.white)
        c.setFont(F["semi"], 9.5)
        footer = suite["name"] + (f"  ·  {self.series['name']}" if self.series else "  ·  Audio Plug-in Suite")
        c.drawString(MARGIN, 0.25 * inch, footer)
        c.setFont(F["body"], 9.5)
        c.drawRightString(PAGE_W - MARGIN, 0.25 * inch, f"Version {VERSION}  ·  VST3 and CLAP")

    # Body pages ---------------------------------------------------------------------------
    def draw_page(self, c, doc):
        c.setFillColor(self.accent)
        c.rect(0, PAGE_H - 10, PAGE_W, 10, stroke=0, fill=1)
        if self.suite.get("gold"):
            c.setFillColor(self.suite["gold"])
            c.rect(PAGE_W - 1.2 * inch, PAGE_H - 10, 1.2 * inch, 10, stroke=0, fill=1)
        c.setFont(F["semi"], 8.5)
        c.setFillColor(MUTED)
        c.drawString(MARGIN, PAGE_H - 0.48 * inch, f"{self.d['name']}  User Guide")
        c.drawRightString(PAGE_W - MARGIN, PAGE_H - 0.48 * inch, self.suite["name"] + (f"  ·  {self.series['name']}" if self.series else ""))
        c.setStrokeColor(RULE)
        c.setLineWidth(0.6)
        c.line(MARGIN, 0.62 * inch, PAGE_W - MARGIN, 0.62 * inch)
        c.setFont(F["body"], 8.5)
        c.drawString(MARGIN, 0.42 * inch, f"{self.suite['name']}  ·  {self.d['name']}")
        c.setFont(F["bold"], 9)
        c.setFillColor(self.accent)
        c.drawRightString(PAGE_W - MARGIN, 0.42 * inch, str(doc.page))

    # Building blocks ----------------------------------------------------------------------
    def P(self, text, style="body"):
        return Paragraph(para_text(text), self.st[style])

    def paras(self, items, style="body"):
        out = []
        for t in items if isinstance(items, list) else [items]:
            out.append(self.P(t, style))
        return out

    def bullets(self, items):
        return [Paragraph(para_text(t), self.st["bullet"], bulletText="\u2022") for t in items]

    def tip(self, text, title="TIP"):
        t = Table([[[Paragraph(title, self.st["tip_t"]), self.P(text, "card")]]], colWidths=[CONTENT_W])
        t.setStyle(TableStyle([
            ("BACKGROUND", (0, 0), (-1, -1), self.tint2),
            ("LINEBEFORE", (0, 0), (0, -1), 3, self.accent),
            ("LEFTPADDING", (0, 0), (-1, -1), 12),
            ("RIGHTPADDING", (0, 0), (-1, -1), 12),
            ("TOPPADDING", (0, 0), (-1, -1), 8),
            ("BOTTOMPADDING", (0, 0), (-1, -1), 9),
        ]))
        return KeepTogether([Spacer(1, 2), t, Spacer(1, 10)])

    def cards(self, items, cols=2):
        """Feature cards, `cols` to a row; cards in a row share their height."""
        gap = 10
        w = (CONTENT_W - gap * (cols - 1)) / cols
        out = []
        for i in range(0, len(items), cols):
            row = items[i:i + cols]
            data, widths = [], []
            style = [("VALIGN", (0, 0), (-1, -1), "TOP"), ("LEFTPADDING", (0, 0), (-1, -1), 0), ("RIGHTPADDING", (0, 0), (-1, -1), 0)]
            for j in range(cols):
                col = len(data)
                if j < len(row):
                    title, text = row[j]
                    data.append([self.P(title, "card_t"), self.P(text, "card")])
                    style += [
                        ("BACKGROUND", (col, 0), (col, 0), self.tint2),
                        ("LINEABOVE", (col, 0), (col, 0), 2.5, self.accent),
                        ("LEFTPADDING", (col, 0), (col, 0), 11),
                        ("RIGHTPADDING", (col, 0), (col, 0), 11),
                        ("TOPPADDING", (col, 0), (col, 0), 10),
                        ("BOTTOMPADDING", (col, 0), (col, 0), 11),
                    ]
                else:
                    data.append("")
                widths.append(w)
                if j < cols - 1:
                    data.append("")
                    widths.append(gap)
            t = Table([data], colWidths=widths)
            t.setStyle(TableStyle(style))
            out += [t, Spacer(1, gap)]
        return out
    def steps(self, items):
        data = [[Chip(i + 1, self.accent), self.P(t, "cell")] for i, t in enumerate(items)]
        t = Table(data, colWidths=[28, CONTENT_W - 28])
        t.setStyle(TableStyle([
            ("VALIGN", (0, 0), (-1, -1), "TOP"),
            ("LEFTPADDING", (0, 0), (-1, -1), 0),
            ("TOPPADDING", (0, 0), (-1, -1), 4),
            ("BOTTOMPADDING", (0, 0), (-1, -1), 7),
        ]))
        return [t, Spacer(1, 6)]

    def legend(self, callouts):
        rows = []
        for n, _x, _y, name, text in callouts:
            rows.append([Chip(n, self.accent, 16), self.P(f"**{name}**", "cell"), self.P(text, "cell")])
        t = Table(rows, colWidths=[24, 1.45 * inch, CONTENT_W - 24 - 1.45 * inch])
        style = [
            ("VALIGN", (0, 0), (-1, -1), "TOP"),
            ("LEFTPADDING", (0, 0), (-1, -1), 4),
            ("TOPPADDING", (0, 0), (-1, -1), 5),
            ("BOTTOMPADDING", (0, 0), (-1, -1), 6),
            ("LINEBELOW", (0, 0), (-1, -2), 0.5, RULE),
        ]
        t.setStyle(TableStyle(style))
        return [t, Spacer(1, 8)]

    def controls(self, rows, titles=("Control", "Range / values", "What it does")):
        head = [Paragraph(t, self.st["cellh"]) for t in titles]
        data = [head]
        for name, rng, text in rows:
            data.append([self.P(name, "cellb"), self.P(rng, "range"), self.P(text, "cell")])
        t = Table(data, colWidths=[1.35 * inch, 1.45 * inch, CONTENT_W - 2.8 * inch], repeatRows=1)
        style = [
            ("BACKGROUND", (0, 0), (-1, 0), self.accent),
            ("VALIGN", (0, 0), (-1, -1), "TOP"),
            ("LEFTPADDING", (0, 0), (-1, -1), 7),
            ("RIGHTPADDING", (0, 0), (-1, -1), 7),
            ("TOPPADDING", (0, 0), (-1, -1), 5),
            ("BOTTOMPADDING", (0, 0), (-1, -1), 6),
            ("LINEBELOW", (0, 1), (-1, -1), 0.4, RULE),
        ]
        for i in range(1, len(data)):
            if i % 2 == 0:
                style.append(("BACKGROUND", (0, i), (-1, i), PAPER_TINT))
        t.setStyle(TableStyle(style))
        return [t, Spacer(1, 10)]

    def kv(self, rows):
        data = [[self.P(f"**{k}**", "cell"), self.P(v, "cell")] for k, v in rows]
        t = Table(data, colWidths=[1.9 * inch, CONTENT_W - 1.9 * inch])
        style = [
            ("VALIGN", (0, 0), (-1, -1), "TOP"),
            ("LEFTPADDING", (0, 0), (-1, -1), 7),
            ("TOPPADDING", (0, 0), (-1, -1), 5),
            ("BOTTOMPADDING", (0, 0), (-1, -1), 6),
            ("LINEBELOW", (0, 0), (-1, -2), 0.4, RULE),
            ("BACKGROUND", (0, 0), (0, -1), self.tint2),
        ]
        t.setStyle(TableStyle(style))
        return [t, Spacer(1, 10)]

    def picture(self, spec):
        """spec: {"image": file, "crop": (x0,y0,x1,y1), "width": fraction, "max_height": inches,
        "callouts": [(n, fx, fy), ...], "caption": text}"""
        path = crop(spec["image"], spec["crop"]) if spec.get("crop") else SCREENS / spec["image"]
        width = CONTENT_W * spec.get("width", 1.0)
        mh = spec.get("max_height", 3.6) * inch
        return [Picture(path, width, mh, spec.get("callouts", ()), self.accent, caption=spec.get("caption")), Spacer(1, 10)]

    # Presets ------------------------------------------------------------------------------
    def factory_presets(self):
        src_dir = self.suite["plugins_dir"] / self.crate / "src"
        if not (src_dir / "factory.rs").exists():
            # Plugins with their own preset system list `Factory { name, description, .. }` in presets.rs
            src = (src_dir / "presets.rs").read_text(encoding="utf-8")
            found = re.findall(r'Factory\s*\{\s*name:\s*"([^"]*)",\s*description:\s*"([^"]*)"', src)
            if found:
                return {self.d.get("presets_group", "General"): found}
            # Tuples `("Group - Name", "description", base(..))`, grouped by the part before " - "
            groups = {}
            for name, desc in re.findall(r'\(\s*"([^"]+)",\s*"([^"]+)",\s*base\(', src):
                folder, _, short = name.partition(" - ")
                if short:
                    groups.setdefault(folder, []).append((short, desc))
                else:
                    groups.setdefault(self.d.get("presets_group", "General"), []).append((name, desc))
            return groups
        src = (src_dir / "factory.rs").read_text(encoding="utf-8")
        found = re.findall(r'FactoryPreset\s*\{\s*folder:\s*"([^"]*)",\s*name:\s*"([^"]*)",\s*description:\s*"([^"]*)"', src)
        # A `preset!("Folder", "Name", "Description", [...])` macro
        found += re.findall(r'preset!\(\s*"([^"]*)",\s*"([^"]*)",\s*"([^"]*)"', src)
        if not found:
            # Older layout: fields on separate lines
            found = re.findall(r'folder:\s*"([^"]*)",\s*name:\s*"([^"]*)",\s*description:\s*"([^"]*)"', src, re.S)
        groups = {}
        for folder, name, desc in found:
            groups.setdefault(folder or "General", []).append((name, desc))
        return groups

    def presets_table(self):
        groups = self.factory_presets()
        data = []
        style = [
            ("VALIGN", (0, 0), (-1, -1), "TOP"),
            ("LEFTPADDING", (0, 0), (-1, -1), 7),
            ("TOPPADDING", (0, 0), (-1, -1), 4),
            ("BOTTOMPADDING", (0, 0), (-1, -1), 5),
        ]
        for folder, items in groups.items():
            style.append(("BACKGROUND", (0, len(data)), (-1, len(data)), self.tint))
            style.append(("SPAN", (0, len(data)), (-1, len(data))))
            data.append([self.P(f"**{folder}**  ({len(items)})", "cell"), ""])
            for name, desc in items:
                style.append(("LINEBELOW", (0, len(data)), (-1, len(data)), 0.3, RULE))
                data.append([self.P(name, "cellb"), self.P(desc, "cell")])
        t = Table(data, colWidths=[1.9 * inch, CONTENT_W - 1.9 * inch], repeatRows=0)
        t.setStyle(TableStyle(style))
        total = sum(len(v) for v in groups.values())
        return total, [t, Spacer(1, 10)]

    # Common chapters ----------------------------------------------------------------------
    def header_chapter(self):
        """Nucleon Audio plugins: the header bar instead of a toolbar."""
        d = self.d
        out = self.paras([d.get("header_intro", "The header bar runs across the top of the window. Besides the views and Source Focus, it holds the settings tools:")])
        tb = d.get("toolbar_crop")
        if tb:
            out += self.picture({"image": d["cover"], "crop": tb, "max_height": 0.5})
        # A plugin with a simpler header lists its own rows
        out += self.controls(d.get("header_rows") or [
            ("< and >", "Presets", "Step to the previous or next preset."),
            ("Preset name", "Click", "Opens the preset browser: search, categories, Save As, Save, Delete, Init, Save as Default, Open Folder and Restore Factory. A `*` after the name means you've changed the setting since loading it."),
            ("Undo / Redo", "Many steps", "Steps back and forward through your changes: control moves, module changes and preset loads all count."),
            ("A B C D", "Snapshots", "Four complete settings to compare. The current settings always live in the highlighted letter; click another letter to switch to it. An empty letter starts as a copy of the current settings."),
            ("Latency", "Readout", "The delay the current chain adds, reported to the host so it can compensate."),
            ("Options", "Window", "Spectrum, equalizer, crossover and metering preferences (see the Options chapter)."),
        ])
        out.append(SubTitle("Presets on disk", self.accent))
        doc = self.suite["documents"]
        out += self.paras([
            f"Presets are stored as small, readable files in your Documents folder, under `{doc}\\{d['name']}\\Presets`. Each subfolder is a category; type `Folder/Name` in Save As to create one. Factory presets live in the `Factory` folder and can be restored at any time with Restore Factory.",
            "**Save as Default** stores the current setting as the starting point for new instances. Projects saved in your host always restore their own settings.",
        ])
        if d.get("preset_note"):
            out += self.paras(d["preset_note"] if isinstance(d["preset_note"], list) else [d["preset_note"]])
        return out

    def toolbar_chapter(self):
        if self.d["suite"] == "nucleon":
            return self.header_chapter()
        out = []
        d = self.d
        # A plugin with its own top bar describes it itself
        if d.get("toolbar_rows"):
            out += self.paras(d.get("toolbar_intro", []))
            if d.get("toolbar_crop"):
                out += self.picture({"image": d["cover"], "crop": d["toolbar_crop"], "max_height": 0.5})
            out += self.controls(d["toolbar_rows"])
            out.append(SubTitle("Presets and files on disk", self.accent))
            out += self.paras(d["files_text"])
            return out
        if self.d["suite"] == "breakers":
            out += self.paras([
                "Every Breakers Audio plugin has the same thin toolbar above its front panel. It keeps the software conveniences out of the way of the hardware-style faceplate.",
            ])
        else:
            out += self.paras([
                "Every FantasticPlugins plugin shares the same top bar: the plugin name on the left, then Undo, Redo, A/B comparison and the preset bar.",
            ])
        tb = d.get("toolbar_crop")
        if tb:
            out += self.picture({"image": d["cover"], "crop": tb, "max_height": 0.5})
        out += self.controls([
            ("Undo / Redo", "Many steps", "Steps back and forward through your changes: knob moves, switches and preset loads all count."),
            ("A/B", "A or B", "Keeps two complete settings and switches between them, so you can compare two approaches at the press of a button."),
            ("Copy", "A to B", "Copies the setting you're on into the other slot, as a starting point for a variation." if self.d["suite"] == "fantastic" else "Copies the current setting into the other A/B slot, as a starting point for a variation."),
            ("< and >", "Presets", "Step to the previous or next preset."),
            ("Preset name", "Click", "Opens the preset browser: search, categories, Save As, Save, Delete, Init, Save as Default, Open Folder and Restore Factory. A `*` after the name means you've changed the setting since loading it."),
        ])
        out.append(SubTitle("Presets on disk", self.accent))
        doc = self.suite["documents"]
        out += self.paras([
            f"Presets are stored as small, readable files in your Documents folder, under `{doc}\\{d['name']}\\Presets`. Each subfolder is a category; type `Folder/Name` in Save As to create one. Factory presets live in the `Factory` folder and can be restored at any time with Restore Factory.",
            "**Save as Default** stores the current setting as the starting point for new instances. Projects saved in your host always restore their own settings.",
        ])
        if d.get("preset_note"):
            out += self.paras([d["preset_note"]])
        return out

    def controls_chapter(self):
        if self.d.get("controls_rows"):
            out = self.paras(["All controls respond to the mouse in the same way:"])
            out += self.kv(self.d["controls_rows"])
            if self.d.get("controls_extra"):
                out += self.paras(self.d["controls_extra"])
            return out
        if self.d["suite"] == "breakers":
            rows = [
                ("Drag up or down", "Turns a knob, moves a fader or steps a selector. Hold **Shift** for fine adjustment."),
                ("Mouse wheel", "Nudges the control under the pointer (one position per notch on stepped controls)."),
                ("Double-click", "Type an exact value."),
                ("Ctrl+click", "Returns the control to its default."),
                ("Hover", "Shows the control's current value."),
            ]
        elif self.d["suite"] == "nucleon":
            rows = [
                ("Drag up or down", "Turns a knob or moves a slider. Hold **Shift** for fine adjustment."),
                ("Mouse wheel", "Nudges the control under the pointer; hold **Shift** for finer steps."),
                ("Double-click", "Type an exact value."),
                ("Ctrl+click", "Returns the control to its default."),
                ("Hover", "Shows what the control does." if self.d.get("header_rows") else "Shows what the control does (tooltips can be switched off in Options)."),
            ]
        else:
            rows = [
                ("Drag up or down", "Turns a knob. Hold **Shift** for fine adjustment."),
                ("Mouse wheel", "Nudges the control under the pointer; hold **Shift** for finer steps."),
                ("Double-click", "Type an exact value."),
                ("Ctrl+click", "Returns the control to its default."),
                ("Hover", "Shows the control's name and value."),
            ]
        out = self.paras(["All controls respond to the mouse in the same way:"])
        out += self.kv(rows)
        if self.d.get("controls_extra"):
            out += self.paras(self.d["controls_extra"])
        if self.d["suite"] != "nucleon":
            out += self.paras(["The window can be resized from its lower-right corner; the whole panel scales, so every control stays where you expect it. Each instance remembers its size in your project, and a newly added instance opens at the size you last chose. Double-click the corner to return the window to its default size."])
        return out

    def install_chapter(self):
        rows = [
            ("VST3", "Copy `" + self.d["name"] + ".vst3` to `C:\\Program Files\\Common Files\\VST3`."),
            ("CLAP", "Copy `" + self.d["name"] + ".clap` to `C:\\Program Files\\Common Files\\CLAP`."),
            ("Then", "Rescan plugins in your host if it doesn't find the new one on its own."),
        ]
        return self.kv(rows)

    # Assembly -----------------------------------------------------------------------------
    def story(self):
        d = self.d
        st = []
        st.append(NextPageTemplate("body"))
        st.append(Spacer(1, 1))
        st.append(PageBreak())

        # Contents page with the welcome text
        st.append(Paragraph("Contents", ParagraphStyle("ct", fontName=F["bold"], fontSize=21, leading=26, textColor=INK, spaceAfter=10)))
        toc = TableOfContents()
        toc.levelStyles = [ParagraphStyle("toc0x", parent=self.st["toc0"], leading=d.get("toc_leading", 22))]
        toc.dotsMinLevel = 0
        st.append(toc)
        st.append(Spacer(1, 18))
        if d.get("welcome"):
            box = Table([[[Paragraph("Welcome", self.st["card_t"])] + self.paras(d["welcome"], "card")]], colWidths=[CONTENT_W])
            box.setStyle(TableStyle([
                ("BACKGROUND", (0, 0), (-1, -1), self.tint2),
                ("LINEABOVE", (0, 0), (-1, 0), 3, self.accent),
                ("LEFTPADDING", (0, 0), (-1, -1), 14),
                ("RIGHTPADDING", (0, 0), (-1, -1), 14),
                ("TOPPADDING", (0, 0), (-1, -1), 12),
                ("BOTTOMPADDING", (0, 0), (-1, -1), 12),
            ]))
            st.append(box)
        st.append(PageBreak())

        n = 0

        def chapter(title):
            nonlocal n
            n += 1
            return [CondPageBreak(2.2 * inch), SectionTitle(n, title, self.accent), Spacer(1, 6)]

        # Introduction
        st += chapter("Introduction")
        st += self.paras(d["intro"][:1], "lead")
        st += self.paras(d["intro"][1:])
        if d.get("intro_picture"):
            st += self.picture(d["intro_picture"])

        # What sets it apart
        st += chapter(d.get("unique_title", "What Makes It Different"))
        if d.get("unique_lead"):
            st += self.paras([d["unique_lead"]])
        st += self.cards(d["unique"])

        # Quick start
        st += chapter("Quick Start")
        st += self.paras(d.get("quickstart_lead", ["Five minutes from inserting the plugin to a useful result:"]))
        st += self.steps(d["quickstart"])
        for t in d.get("quickstart_tips", []):
            st.append(self.tip(t))

        # Interface tour: start on a fresh page unless the picture and most of its legend fit
        st.append(CondPageBreak(7.2 * inch))
        st += chapter("The Interface")
        ov = d["overview"]
        st += self.paras(ov.get("text", []))
        st.append(KeepTogether(self.picture({"image": ov["image"], "crop": ov.get("crop"), "callouts": [(c[0], c[1], c[2]) for c in ov["callouts"]], "max_height": ov.get("max_height", 4.4)})))
        st += self.legend(ov["callouts"])

        # Control chapters. A heading followed by a picture stays with it (and a chapter that
        # opens that way keeps its title with both), so headings never end a page alone.
        for sec in d["sections"]:
            head = chapter(sec["title"])
            if sec.get("lead"):
                head += self.paras([sec["lead"]], "lead")
            blocks = sec["blocks"]
            i = 0
            while i < len(blocks):
                b = blocks[i]
                if b[0] == "h" and i + 1 < len(blocks) and blocks[i + 1][0] == "img":
                    group = [SubTitle(b[1], self.accent)] + self.picture(blocks[i + 1][1])
                    if head:
                        st += [head[0], KeepTogether(head[1:] + group)]
                    else:
                        st += [CondPageBreak(1.4 * inch), KeepTogether(group)]
                    i += 2
                elif b[0] == "img" and head:
                    st += [head[0], KeepTogether(head[1:] + self.picture(b[1]))]
                    i += 1
                else:
                    st += head + self.block(b)
                    i += 1
                head = []
            st += head

        # Presets (a plugin with none, such as an analyzer, sets "no_presets")
        total = 0
        if not d.get("no_presets"):
            st += chapter("Factory Presets")
            total, table = self.presets_table()
            count = d.get("presets_count", "{name} comes with {total} factory presets, grouped by task. They are starting points: adjust the main level controls to your material first.")
            st += self.paras(d.get("presets_lead", []) + [count.format(name=d["name"], total=total)])
            st += table

        # Tips
        if d.get("tips"):
            st += chapter("Tips and Techniques")
            for title, text in d["tips"]:
                st.append(KeepTogether([SubTitle(title, self.accent)] + self.paras(text if isinstance(text, list) else [text])))

        # Common chapters
        st += chapter(d.get("toolbar_title", "Toolbar, Presets and Files"))
        st += self.toolbar_chapter()
        st += chapter("Working with the Controls")
        st += self.controls_chapter()
        st += chapter("Specifications")
        # The preset count comes from factory.rs, never from the content file
        specs = [(k, v) for k, v in d["specs"] if k != "Factory presets"] + ([] if d.get("no_presets") else [("Factory presets", f"{total}.")])
        st += self.kv(specs)
        st.append(KeepTogether([SubTitle("Installation", self.accent)] + self.install_chapter()))
        return st

    def block(self, b):
        kind = b[0]
        if kind == "p":
            return self.paras(b[1])
        if kind == "h":
            return [CondPageBreak(1.4 * inch), SubTitle(b[1], self.accent)]
        if kind == "img":
            return self.picture(b[1])
        if kind == "controls":
            # An optional third item names the columns
            return self.controls(b[1], *b[2:3])
        if kind == "bullets":
            return self.bullets(b[1]) + [Spacer(1, 6)]
        if kind == "tip":
            return [self.tip(b[1])]
        if kind == "note":
            return [self.tip(b[1], "NOTE")]
        if kind == "kv":
            return self.kv(b[1])
        if kind == "cards":
            return self.cards(b[1])
        if kind == "steps":
            return self.steps(b[1])
        raise ValueError(kind)

    def build(self):
        out_dir = ROOT / "manuals" / self.suite["folder"]
        out_dir.mkdir(parents=True, exist_ok=True)
        path = out_dir / f"{self.d['name']} User Guide.pdf"
        doc = ManualDoc(str(path), self)
        doc.multiBuild(self.story())
        return path


class ManualDoc(BaseDocTemplate):
    def __init__(self, filename, manual):
        super().__init__(
            filename,
            pagesize=letter,
            leftMargin=MARGIN,
            rightMargin=MARGIN,
            topMargin=0.85 * inch,
            bottomMargin=0.85 * inch,
            title=f"{manual.d['name']} User Guide",
            author=manual.suite["name"],
            subject=manual.d["subtitle"],
            creator=f"{manual.suite['name']} manual builder",
        )
        self.manual = manual
        frame = Frame(MARGIN, 0.85 * inch, CONTENT_W, PAGE_H - 1.7 * inch, id="body", leftPadding=0, rightPadding=0, topPadding=0, bottomPadding=0)
        cover_frame = Frame(MARGIN, MARGIN, CONTENT_W, PAGE_H - 2 * MARGIN, id="cover")
        self.addPageTemplates([
            PageTemplate("cover", [cover_frame], onPage=manual.draw_cover),
            PageTemplate("body", [frame], onPage=manual.draw_page),
        ])

    def afterFlowable(self, flowable):
        if isinstance(flowable, SectionTitle):
            self.notify("TOCEntry", (0, f"{flowable.number}   {flowable.title}", self.page, flowable.key))


# Names the manuals must never mention (one per line, # for comments). The list is kept out of
# the repository; without it the guides still build, unchecked.
BANNED_FILE = HERE / "banned_names.txt"


def load_banned():
    if not BANNED_FILE.exists():
        print(f"warning: {BANNED_FILE.name} not found, names are not checked")
        return []
    lines = (l.strip() for l in BANNED_FILE.read_text(encoding="utf-8").splitlines())
    return [l for l in lines if l and not l.startswith("#")]


BANNED = load_banned()


def check_names(manual, crate):
    """Fails the build if the manual (or a factory preset it lists) uses a name from BANNED_FILE."""
    text = repr(manual.d)
    for groups in manual.factory_presets().values():
        text += repr(groups)
    hits = sorted({w for w in BANNED if re.search(r"(?<![A-Za-z])" + re.escape(w) + r"(?![A-Za-z0-9])", text)})
    if hits:
        raise SystemExit(f"{crate}: mentions {', '.join(hits)}")


def load(path):
    spec = importlib.util.spec_from_file_location(path.stem, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod.MANUAL


def main():
    wanted = set(sys.argv[1:])
    files = sorted((HERE / "content").glob("*/*.py"))
    built = []
    for f in files:
        if f.stem.startswith("_") or (wanted and f.stem not in wanted):
            continue
        data = load(f)
        m = Manual(data, f.stem)
        check_names(m, f.stem)
        path = m.build()
        built.append(path)
        print(f"built {path.relative_to(ROOT)}")
    if not built:
        print("nothing built")


if __name__ == "__main__":
    main()
