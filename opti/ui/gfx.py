"""Згладжена графіка через Pillow: Tk-канвас на Windows малює без антиаліасингу,
тому заокруглені форми, кільця та іконки рендеримо в зображення з суперсемплінгом.
"""

import hashlib
import math
import os

import tkinter as tk

from PIL import Image, ImageChops, ImageDraw, ImageFont, ImageTk

SS = 4  # суперсемплінг: малюємо вчетверо більше і зменшуємо — краї стають гладкими
FONTS_DIR = os.path.join(os.environ.get("SystemRoot", r"C:\Windows"), "Fonts")
ICON_FONT_FILES = ("SegoeIcons.ttf", "segmdl2.ttf")

_cache = {}
_fonts = {}


MAX_CACHE = 4000

# Кеш масок градієнтів (за розміром). Маски важать у пам'яті, тому їх
# небагато: у програмі трапляється близько 23 унікальних розмірів.
_masks = {}
MAX_MASKS = 64


def clear_cache():
    _cache.clear()


def _cached(key, render):
    img = _cache.get(key)
    curr_tk = getattr(getattr(tk, "_default_root", None), "tk", None)
    if img is not None and curr_tk is not None and getattr(img, "tk", None) != curr_tk:
        _cache.clear()
        img = None
    if img is None:
        if len(_cache) > MAX_CACHE:
            # Видаляємо лише найстаріші 20% записів, зберігаючи 80% кешу
            keys_to_remove = list(_cache.keys())[:800]
            for k in keys_to_remove:
                _cache.pop(k, None)
        img = _cache[key] = ImageTk.PhotoImage(render())
    return img


def rgb(color):
    """(R, G, B) кольору #rrggbb. None — якщо це не шістнадцятковий колір.

    Tk у відповідь на cget("bg") може повернути й іменовану системну назву
    («SystemButtonFace»), тоді розбирати її як шістнадцяткову не можна.
    """
    text = str(color).lstrip("#")
    if len(text) != 6:
        return None
    try:
        return tuple(int(text[i:i + 2], 16) for i in (0, 2, 4))
    except ValueError:
        return None


def lerp_color(a, b, t):
    """Колір на відрізку a→b. Якщо один із кольорів не шестизначний, повертаємо інший:
    краще показати колір як є, ніж впасти з ValueError на іменованому кольорі Tk."""
    ca, cb = rgb(a), rgb(b)
    if ca is None:
        return b
    if cb is None:
        return a
    return "#%02x%02x%02x" % tuple(round(x + (y - x) * t) for x, y in zip(ca, cb))


def _gradient_mask(w, h):
    """Маска діагонального градієнта для розміру (w, h).

    Маска залежить ЛИШЕ від розміру — колір gradient'а до неї не входить.
    Тому вона кешується за (w, h): під час створення сторінок маска
    рахується 123 рази, але унікальних розмірів лише 23. Сама маска — це
    два LANCZOS-ресайзи з бази 256x256, тож кеш економить майже
    три чверті часу на gradients.

    Кеш обмежено: маски важать у пам'яті (w*h байт кожна).
    """
    key = (w, h)
    mask = _masks.get(key)
    if mask is not None:
        return mask
    base = Image.linear_gradient("L")
    gx = base.transpose(Image.Transpose.ROTATE_90).resize((w, h))
    gy = base.resize((w, h))
    mask = ImageChops.add(gx, gy, scale=2)
    if len(_masks) >= MAX_MASKS:
        _masks.clear()   # старе звільняємо повністю — маски невеликі
    _masks[key] = mask
    return mask


def _gradient(w, h, colors):
    """Діагональний градієнт: colors[0] у лівому верхньому куті, colors[1] — у правому нижньому."""
    mask = _gradient_mask(w, h)
    return Image.composite(Image.new("RGBA", (w, h), rgb(colors[1]) + (255,)),
                           Image.new("RGBA", (w, h), rgb(colors[0]) + (255,)), mask)


def _fill(w, h, fill):
    if isinstance(fill, (tuple, list)):
        return _gradient(w, h, fill)
    return Image.new("RGBA", (w, h), rgb(fill) + (255,))


def icon_font(px):
    if px not in _fonts:
        for name in ICON_FONT_FILES:
            path = os.path.join(FONTS_DIR, name)
            if os.path.exists(path):
                _fonts[px] = ImageFont.truetype(path, px)
                break
        else:
            _fonts[px] = ImageFont.load_default()
    return _fonts[px]


# ---------------------------------------------------------------- форми

def rounded(w, h, r, fill, outline=None):
    """Заокруглений прямокутник; fill — колір або (колір1, колір2) для градієнта."""
    w, h = max(int(w), 2), max(int(h), 2)
    r = min(r, w // 2, h // 2)

    def render():
        # Для тонких елементів (прогрес-бари, чіпи) 2x + Bilinear достатньо і в 10 разів швидше
        ss = 2 if h <= 14 else SS
        resample = Image.BILINEAR if h <= 14 else Image.LANCZOS
        W, H = w * ss, h * ss
        mask = Image.new("L", (W, H), 0)
        ImageDraw.Draw(mask).rounded_rectangle([0, 0, W - 1, H - 1], radius=r * ss, fill=255)
        img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        img.paste(_fill(W, H, fill), (0, 0), mask)
        if outline:
            ImageDraw.Draw(img).rounded_rectangle([ss // 2, ss // 2, W - 1 - ss // 2, H - 1 - ss // 2],
                                                  radius=r * ss, outline=rgb(outline) + (255,), width=ss)
        return img.resize((w, h), resample)

    return _cached(("rounded", w, h, r, str(fill), outline), render)


def corners(r, fill, outline):
    """Чотири кути заокругленої картки (лв, пв, лн, пн) — решту картки малює канвас."""
    size = 2 * r + 2

    def piece(box):
        def render():
            S = size * SS
            img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
            d = ImageDraw.Draw(img)
            d.rounded_rectangle([SS // 2, SS // 2, S - 1 - SS // 2, S - 1 - SS // 2], radius=r * SS,
                                fill=rgb(fill) + (255,), outline=rgb(outline) + (255,), width=SS)
            return img.resize((size, size), Image.LANCZOS).crop(box)
        return render

    boxes = [(0, 0, r + 1, r + 1), (size - r - 1, 0, size, r + 1),
             (0, size - r - 1, r + 1, size), (size - r - 1, size - r - 1, size, size)]
    return [_cached(("corner", r, fill, outline, i), piece(b)) for i, b in enumerate(boxes)]


def tile(size, glyph, colors, radius=None, glyph_scale=0.5):
    """Іконка-плитка: градієнтний квадрат із білим символом."""
    radius = radius if radius is not None else round(size * 0.28)

    def render():
        S = size * SS
        mask = Image.new("L", (S, S), 0)
        ImageDraw.Draw(mask).rounded_rectangle([0, 0, S - 1, S - 1], radius=radius * SS, fill=255)
        img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        img.paste(_fill(S, S, colors), (0, 0), mask)
        # м'який відблиск зверху
        shine = Image.new("L", (S, S), 0)
        ImageDraw.Draw(shine).ellipse([-S * 0.3, -S * 0.9, S * 1.3, S * 0.45], fill=38)
        white = Image.new("RGBA", (S, S), (255, 255, 255, 255))
        img.paste(white, (0, 0), Image.composite(shine, Image.new("L", (S, S), 0), mask))
        d = ImageDraw.Draw(img)
        d.text((S / 2, S / 2), glyph, font=icon_font(int(S * glyph_scale)), fill=(255, 255, 255, 255), anchor="mm")
        return img.resize((size, size), Image.LANCZOS)

    return _cached(("tile", size, glyph, str(colors), radius, glyph_scale), render)


def letter_tile(size, letter, colors):
    """Плитка з першою літерою назви (для програм в автозапуску)."""
    def render():
        S = size * SS
        mask = Image.new("L", (S, S), 0)
        ImageDraw.Draw(mask).rounded_rectangle([0, 0, S - 1, S - 1], radius=round(size * 0.28) * SS, fill=255)
        img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        img.paste(_fill(S, S, colors), (0, 0), mask)
        try:
            font = ImageFont.truetype(os.path.join(FONTS_DIR, "seguisb.ttf"), int(S * 0.5))
        except OSError:
            font = ImageFont.load_default()
        ImageDraw.Draw(img).text((S / 2, S / 2 + S * 0.02), letter, font=font, fill=(255, 255, 255, 255),
                                 anchor="mm")
        return img.resize((size, size), Image.LANCZOS)

    return _cached(("letter", size, letter, str(colors)), render)


def ring(size, pct, color, track, thickness):
    """Кільцевий індикатор із заокругленими кінцями."""
    pct = max(0, min(100, int(round(pct))))  # цілі відсотки 0..100 для ефективного кешування

    def render():
        r_ss = 2
        S = size * r_ss
        th = thickness * r_ss
        img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        d = ImageDraw.Draw(img)
        pad = th / 2 + r_ss
        box = [pad, pad, S - pad, S - pad]
        d.ellipse(box, outline=rgb(track) + (255,), width=int(th))
        if pct > 0:
            start = -90
            end = start + 360 * pct / 100
            fill = rgb(color) + (255,)
            d.arc(box, start=start, end=end, fill=fill, width=int(th))
            mid = (S - 2 * pad) / 2 - th / 2  # PIL малює товщину дуги всередину рамки
            c = S / 2
            for angle in (start, end):  # круглі кінці дуги
                a = math.radians(angle)
                x, y = c + mid * math.cos(a), c + mid * math.sin(a)
                d.ellipse([x - th / 2, y - th / 2, x + th / 2, y + th / 2], fill=fill)
        return img.resize((size, size), Image.BILINEAR)

    return _cached(("ring", size, pct, color, track, thickness), render)


def toggle(w, h, t, on_colors, off_color, knob="#ffffff"):
    """Перемикач у проміжному стані t (0 — вимкнено, 1 — увімкнено)."""
    t = round(t * 16) / 16

    def render():
        W, H = w * SS, h * SS
        img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        mask = Image.new("L", (W, H), 0)
        ImageDraw.Draw(mask).rounded_rectangle([0, 0, W - 1, H - 1], radius=H // 2, fill=255)
        off = _fill(W, H, off_color)
        on = _fill(W, H, on_colors)
        img.paste(Image.blend(off, on, t), (0, 0), mask)
        pad = 3 * SS
        k = H - 2 * pad
        x = pad + (W - 2 * pad - k) * t
        d = ImageDraw.Draw(img)
        d.ellipse([x, pad + SS * 0.6, x + k, pad + k + SS * 0.6], fill=(0, 0, 0, 50))  # тінь
        d.ellipse([x, pad, x + k, pad + k], fill=rgb(knob) + (255,))
        return img.resize((w, h), Image.LANCZOS)

    return _cached(("toggle", w, h, t, str(on_colors), off_color, knob), render)


def spinner_frames(size, color, track, thickness=3, count=36):
    """Кадри обертового індикатора завантаження: 36 кадрів по 10 градусів для шовковистого обертання."""
    frames = []
    s_ss = 2  # для невеликого спінера 2x суперсемплінгу достатньо, малює за мілісекунди
    for i in range(count):
        def render(i=i):
            S = size * s_ss
            img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
            d = ImageDraw.Draw(img)
            pad = thickness * s_ss
            d.ellipse([pad, pad, S - pad, S - pad], outline=rgb(track) + (255,), width=thickness * s_ss)
            start = i * 360 / count - 90
            d.arc([pad, pad, S - pad, S - pad], start=start, end=start + 100, fill=rgb(color) + (255,),
                  width=thickness * s_ss)
            return img.resize((size, size), Image.LANCZOS)
        frames.append(_cached(("spin", size, color, track, thickness, i, count), render))
    return frames


def sparkline(w, h, values, color, maxv=None, line=2):
    """Графік-«хвилька» із заливкою, що згасає донизу. values — від старих до нових."""
    w, h = max(int(w), 4), max(int(h), 4)
    vals = list(values)
    top = maxv if maxv else max(vals + [1e-9])
    key = ("spark", w, h, tuple(round(v / top * 200) for v in vals) if top else (), color, line)

    def render():
        S2 = 3  # менший суперсемплінг: графіки оновлюються щосекунди
        W, H = w * S2, h * S2
        img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        if len(vals) < 2:
            return img.resize((w, h))
        n = len(vals)
        pad = line * S2
        pts = [(W * i / (n - 1), H - pad - (H - 2 * pad) * min(v / top, 1.0) if top else H - pad)
               for i, v in enumerate(vals)]
        r, g, b = rgb(color)
        fill = Image.new("RGBA", (W, H), (r, g, b, 0))
        alpha = Image.linear_gradient("L").resize((W, H)).point(lambda v: int((255 - v) * 0.42))
        mask = Image.new("L", (W, H), 0)
        ImageDraw.Draw(mask).polygon(pts + [(W, H), (0, H)], fill=255)
        fill.putalpha(ImageChops.multiply(alpha, mask))
        img.alpha_composite(fill)
        ImageDraw.Draw(img).line(pts, fill=(r, g, b, 255), width=line * S2, joint="curve")
        return img.resize((w, h), Image.LANCZOS)

    return _cached(key, render)


def app_icon(size, pil_icon, bg):
    """Іконка програми на заокругленій підкладці."""
    def render():
        S = size * SS
        img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        ImageDraw.Draw(img).rounded_rectangle([0, 0, S - 1, S - 1], radius=round(size * 0.28) * SS,
                                              fill=rgb(bg) + (255,))
        inner = int(S * 0.66)
        icon = pil_icon.convert("RGBA").resize((inner, inner), Image.LANCZOS)
        img.alpha_composite(icon, ((S - inner) // 2, (S - inner) // 2))
        return img.resize((size, size), Image.LANCZOS)

    icon_key = hashlib.md5(pil_icon.tobytes()).digest()
    return _cached(("appicon", size, icon_key, bg), render)


def circle(size, color, ring=None):
    """Кружечок (для вибору кольору); ring — колір обвідки вибраного."""
    def render():
        S = size * SS
        img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        d = ImageDraw.Draw(img)
        if ring:
            d.ellipse([0, 0, S - 1, S - 1], outline=rgb(ring) + (255,), width=2 * SS)
            pad = 5 * SS
        else:
            pad = 3 * SS
        mask = Image.new("L", (S, S), 0)
        ImageDraw.Draw(mask).ellipse([pad, pad, S - 1 - pad, S - 1 - pad], fill=255)
        img.paste(_fill(S, S, color), (0, 0), mask)
        return img.resize((size, size), Image.LANCZOS)

    return _cached(("circle", size, str(color), ring), render)


def ripple(w, h, r, fill, border, cx, cy, radius, strength, glow="#ffffff"):
    """Кнопка з «хвилею» від точки натискання (не кешується — кожен кадр унікальний)."""
    return ImageTk.PhotoImage(ripple_image(w, h, r, fill, border, cx, cy, radius, strength, glow))


def ripple_image(w, h, r, fill, border, cx, cy, radius, strength, glow="#ffffff"):
    R_SS = 2  # оптимізація динамічної анімації: 4x менше пікселів на кадр
    W, H = w * R_SS, h * R_SS
    base = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    mask = Image.new("L", (W, H), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, W - 1, H - 1], radius=r * R_SS, fill=255)
    base.paste(_fill(W, H, fill), (0, 0), mask)
    wave = Image.new("L", (W, H), 0)
    R = radius * R_SS
    ImageDraw.Draw(wave).ellipse([cx * R_SS - R, cy * R_SS - R, cx * R_SS + R, cy * R_SS + R], fill=int(255 * strength))
    layer = Image.new("RGBA", (W, H), rgb(glow) + (0,))
    layer.putalpha(ImageChops.multiply(wave, mask))
    base.alpha_composite(layer)
    if border:
        ImageDraw.Draw(base).rounded_rectangle([R_SS // 2, R_SS // 2, W - 1 - R_SS // 2, H - 1 - R_SS // 2], radius=r * R_SS,
                                               outline=rgb(border) + (255,), width=R_SS)
    return base.resize((w, h), Image.LANCZOS)
