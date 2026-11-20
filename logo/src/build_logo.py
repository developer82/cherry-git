"""Cherry Git logo generator: builds every master SVG from geometry (all fills, no strokes, no text).

Run: python3 logo/src/build_logo.py   (writes into logo/final/)
"""
import math, os

OUT = os.path.join(os.path.dirname(__file__), "..", "final")
CHERRY, INK, PAPER = "#D0213D", "#1F1A1C", "#FBF7F4"

def fmt(v): return f"{v:.2f}".rstrip("0").rstrip(".")
def P(p): return f"{fmt(p[0])} {fmt(p[1])}"
def add(a, b): return (a[0]+b[0], a[1]+b[1])
def sub(a, b): return (a[0]-b[0], a[1]-b[1])
def mul(a, k): return (a[0]*k, a[1]*k)
def norm(v):
    l = math.hypot(*v); return (v[0]/l, v[1]/l)
def perp(v): return (-v[1], v[0])
def polar(c, r, deg):
    a = math.radians(deg); return (c[0]+r*math.cos(a), c[1]+r*math.sin(a))

# ---------- stroke -> outline primitives ----------
def capsule(p0, p1, w):
    """Straight stroke with round caps, as a filled outline."""
    h = w/2; n = mul(perp(norm(sub(p1, p0))), h)
    a, b, c, d = add(p0, n), add(p1, n), sub(p1, n), sub(p0, n)
    return f"M{P(a)}L{P(b)}A{fmt(h)} {fmt(h)} 0 0 0 {P(c)}L{P(d)}A{fmt(h)} {fmt(h)} 0 0 0 {P(a)}Z"

def arc_stroke(c, r, a0, a1, w):
    """Circular-arc stroke from angle a0 to a1 (degrees, SVG y-down; a1>a0 = clockwise) with round caps."""
    if a1 < a0: a0, a1 = a1, a0
    h = w/2
    if a1 - a0 >= 360: return ring(c, r+h, r-h)
    R, ri = r+h, r-h
    large = 1 if (a1-a0) > 180 else 0
    o0, o1 = polar(c, R, a0), polar(c, R, a1)
    i1, i0 = polar(c, ri, a1), polar(c, ri, a0)
    return (f"M{P(o0)}A{fmt(R)} {fmt(R)} 0 {large} 1 {P(o1)}"
            f"A{fmt(h)} {fmt(h)} 0 0 1 {P(i1)}"
            f"A{fmt(ri)} {fmt(ri)} 0 {large} 0 {P(i0)}"
            f"A{fmt(h)} {fmt(h)} 0 0 1 {P(o0)}Z")

def _isect(p, d, q, e):
    den = d[0]*e[1]-d[1]*e[0]
    if abs(den) < 1e-9: return None
    t = ((q[0]-p[0])*e[1]-(q[1]-p[1])*e[0])/den
    return add(p, mul(d, t))

def _offset_cubic(pts, h):
    """Tiller-Hanson offset of a cubic control polygon (good for gentle curves)."""
    p0, p1, p2, p3 = pts
    lines = []
    for a, b in ((p0, p1), (p1, p2), (p2, p3)):
        d = norm(sub(b, a)); n = mul(perp(d), h)
        lines.append((add(a, n), d))
    q0 = lines[0][0]
    q1 = _isect(*lines[0], *lines[1]) or add(p1, mul(perp(norm(sub(p1, p0))), h))
    q2 = _isect(*lines[1], *lines[2]) or add(p2, mul(perp(norm(sub(p3, p2))), h))
    q3 = add(p3, mul(perp(norm(sub(p3, p2))), h))
    return q0, q1, q2, q3

def _split(pts, t=0.5):
    p0, p1, p2, p3 = pts
    l = lambda a, b: add(mul(a, 1-t), mul(b, t))
    a, b, c = l(p0, p1), l(p1, p2), l(p2, p3)
    d, e = l(a, b), l(b, c); f = l(d, e)
    return (p0, a, d, f), (f, e, c, p3)

def curve_stroke(pts, w, splits=2):
    """Cubic stroke with round caps, outlined (curve split for accuracy)."""
    segs = [pts]
    for _ in range(splits):
        segs = [s for seg in segs for s in _split(seg)]
    h = w/2
    left = [_offset_cubic(s, h) for s in segs]
    right = [_offset_cubic(tuple(reversed(s)), h) for s in reversed(segs)]
    d = f"M{P(left[0][0])}" + "".join(f"C{P(a)} {P(b)} {P(c)}" for _, a, b, c in left)
    d += f"A{fmt(h)} {fmt(h)} 0 0 0 {P(right[0][0])}"
    d += "".join(f"C{P(a)} {P(b)} {P(c)}" for _, a, b, c in right)
    d += f"A{fmt(h)} {fmt(h)} 0 0 0 {P(left[0][0])}Z"
    return d

def circle(c, r):
    x, y = c
    return f"M{fmt(x-r)} {fmt(y)}A{fmt(r)} {fmt(r)} 0 1 0 {fmt(x+r)} {fmt(y)}A{fmt(r)} {fmt(r)} 0 1 0 {fmt(x-r)} {fmt(y)}Z"

def ring(c, ro, ri):
    x, y = c
    return circle(c, ro) + f"M{fmt(x-ri)} {fmt(y)}A{fmt(ri)} {fmt(ri)} 0 1 1 {fmt(x+ri)} {fmt(y)}A{fmt(ri)} {fmt(ri)} 0 1 1 {fmt(x-ri)} {fmt(y)}Z"

# ---------- the symbol ----------
def symbol_parts(stem=14, ring_w=14, r=45, leaf_scale=1.0, cut="regular"):
    """Returns dict of part -> path d. Geometry on a 256 grid.
    Original (left) = ring, picked copy (right) = solid; both the same outer size."""
    apex = (134, 40)
    if cut == "small":
        apex = (128, 30)
        L, Rr = (74, 178), (180, 186)
        left_stem = (apex, (112, 66), (90, 106), (79, 132))
        right_stem = (apex, (148, 70), (168, 112), (176, 146))
        leaf = (apex, (154, 4), (200, 2), (226, 22))
    else:
        L, Rr = (82, 178), (176, 186)
        left_stem = (apex, (112, 70), (96, 104), (88, 134))
        right_stem = (apex, (150, 74), (166, 108), (172, 142))
        leaf = (apex, (156, 16), (190, 14), (212, 30))
    # leaf: almond built from two mirrored cubics about the apex->tip axis
    a, c1, c2, tip = leaf
    tip = add(apex, mul(sub(tip, apex), leaf_scale))
    axis = norm(sub(tip, apex)); n = perp(axis); ln = math.dist(apex, tip)
    bulge = ln*0.36
    up1 = add(add(apex, mul(axis, ln*0.28)), mul(n, -bulge))
    up2 = add(add(apex, mul(axis, ln*0.72)), mul(n, -bulge*0.75))
    dn2 = add(add(apex, mul(axis, ln*0.72)), mul(n, bulge*0.75))
    dn1 = add(add(apex, mul(axis, ln*0.28)), mul(n, bulge))
    leaf_d = f"M{P(apex)}C{P(up1)} {P(up2)} {P(tip)}C{P(dn2)} {P(dn1)} {P(apex)}Z"
    return {
        "stems": [curve_stroke(left_stem, stem), curve_stroke(right_stem, stem)],
        "leaf": leaf_d,
        "original": ring(L, r, r-ring_w),
        "copy": circle(Rr, r),
    }

def svg(body, vb="0 0 256 256", title="Cherry Git"):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vb}" role="img" aria-label="{title}">'
            f"<title>{title}</title>{body}</svg>\n")

def symbol_body(parts, stem_c, ring_c, copy_c, leaf_c=None, dx=0, dy=0):
    leaf_c = leaf_c or stem_c
    g = f'<g transform="translate({fmt(dx)} {fmt(dy)})">' if (dx or dy) else "<g>"
    return (g + "".join(f'<path fill="{stem_c}" d="{d}"/>' for d in parts["stems"]) +
            f'<path fill="{leaf_c}" d="{parts["leaf"]}"/>'
            f'<path fill="{ring_c}" fill-rule="evenodd" d="{parts["original"]}"/>'
            f'<path fill="{copy_c}" d="{parts["copy"]}"/></g>')

# ---------- wordmark: rounded monoline, stroke matches the symbol's stems ----------
# Units: baseline y=0, x-height 100, ascender 140, descender -46 (y-down => negative is up).
W = 19          # letter stroke (units)
O = 2           # overshoot for round forms
XC = -50        # bowl centre y
BR = 50 - W/2 + O/2  # bowl centreline radius

def glyphs():
    g = {}
    # c
    g["c"] = (100, [("arc", (50, XC), BR, 40, 320)])
    # h
    g["h"] = (100, [("line", (W/2, -140), (W/2, 0)),
                    ("arc", (50, XC), 50-W/2, 180, 360),
                    ("line", (100-W/2, XC), (100-W/2, 0))])
    # e: bar + arc from 0deg round the top to lower-right terminal
    g["e"] = (100, [("line", (W/2+1, XC), (100-W/2, XC)),
                    ("arc", (50, XC), BR, 40, 360)])
    # r
    g["r"] = (70, [("line", (W/2, -100), (W/2, 0)),
                   ("arc", (W/2+40, XC), 40, 180, 285)])
    # y: u + shared descender hook
    tail = [("arc", (50, -4), 50-W/2, 0, 140)]
    g["y"] = (100, [("line", (W/2, -100), (W/2, XC)),
                    ("arc", (50, XC), 50-W/2, 0, 180),
                    ("line", (100-W/2, -100), (100-W/2, -4))] + tail)
    # g: bowl + stem + same hook
    g["g"] = (100, [("arc", (50, XC), BR, 0, 360),
                    ("line", (100-W/2, -100), (100-W/2, -4))] + tail)
    # i: stem + dot (the dot can take the cherry colour)
    g["i"] = (W, [("line", (W/2, -100), (W/2, 0)), ("dot", (W/2, -128), W/2+3)])
    # t
    g["t"] = (62, [("line", (22, -132), (22, -20)),
                   ("arc", (52, -20), 30, 90, 180),
                   ("line", (2+W/2, -100), (62-W/2, -100))])
    g[" "] = (46, [])
    return g

# sidebearings (units) - optical: straight sides get more room than round sides
SB = {"c": (12, 8), "h": (14, 14), "e": (12, 10), "r": (14, 2), "y": (8, 10),
      "g": (12, 14), "i": (14, 14), "t": (4, 6), " ": (0, 0)}
KERN = {("r", "r"): 6, ("r", "y"): -10, ("e", "r"): 0, ("g", "i"): 0, ("i", "t"): -2}

def wordmark(text="cherry git", scale=1.0, ox=0, oy=0, ink=INK, dot=None):
    gl = glyphs(); x = 0; ink_paths, dot_paths = [], []
    prev = None
    for ch in text:
        adv, strokes = gl[ch]; l, r = SB[ch]
        x += l + KERN.get((prev, ch), 0)
        for s in strokes:
            T = lambda p: (ox + (x + p[0])*scale, oy + p[1]*scale)
            if s[0] == "line":
                ink_paths.append(capsule(T(s[1]), T(s[2]), W*scale))
            elif s[0] == "arc":
                c = T(s[1]); ink_paths.append(arc_stroke(c, s[2]*scale, s[3], s[4], W*scale))
            elif s[0] == "dot":
                dot_paths.append(circle(T(s[1]), s[2]*scale))
        x += adv + r; prev = ch
    width = x*scale
    body = f'<g fill="{ink}">' + "".join(f'<path fill-rule="evenodd" d="{d}"/>' for d in ink_paths) + "</g>"
    body += "".join(f'<path fill="{dot or ink}" d="{d}"/>' for d in dot_paths)
    return body, width

# ---------- build ----------
def write(name, content):
    with open(os.path.join(OUT, name), "w") as f: f.write(content)

def main():
    reg = symbol_parts()
    small = symbol_parts(stem=24, ring_w=22, r=50, leaf_scale=1.1, cut="small")
    rev = symbol_parts(stem=12, ring_w=12)  # thinned for light-on-dark (irradiation)

    write("cherry-git-symbol.svg", svg(symbol_body(reg, INK, INK, CHERRY)))
    write("cherry-git-symbol-black.svg", svg(symbol_body(reg, "#000", "#000", "#000")))
    write("cherry-git-symbol-ink.svg", svg(symbol_body(reg, INK, INK, INK)))
    write("cherry-git-symbol-reversed.svg", svg(symbol_body(rev, PAPER, PAPER, CHERRY)))
    write("cherry-git-symbol-white.svg", svg(symbol_body(rev, "#fff", "#fff", "#fff")))
    write("cherry-git-symbol-small.svg", svg(symbol_body(small, INK, INK, CHERRY)))
    write("cherry-git-symbol-small-ink.svg", svg(symbol_body(small, INK, INK, INK)))

    # wordmark alone (ascender 140 + descender 46 units)
    s = 1.0
    wm, ww = wordmark(scale=s, oy=150*s, dot=CHERRY)
    write("cherry-git-wordmark.svg", svg(wm, vb=f"0 0 {fmt(ww)} {fmt(198*s)}"))
    wm_k, _ = wordmark(scale=s, oy=150*s, ink="#000")
    write("cherry-git-wordmark-black.svg", svg(wm_k, vb=f"0 0 {fmt(ww)} {fmt(198*s)}"))

    # horizontal lockup: symbol 256 tall; wordmark stroke == stem width (14)
    ws = 0.62
    gap = 44
    base = 222                       # baseline aligns with the cherries' optical bottom zone
    for suffix, sym, inkc, dotc, bg in [("", reg, INK, CHERRY, None),
                                        ("-black", reg, "#000", "#000", None),
                                        ("-reversed", rev, PAPER, CHERRY, INK)]:
        stem_c = inkc
        copy_c = "#000" if suffix == "-black" else CHERRY
        wm, ww = wordmark(scale=ws, ox=256 - 30 + gap, oy=base, ink=inkc, dot=dotc)
        total = 256 - 30 + gap + ww + 36
        body = (f'<rect width="{fmt(total)}" height="256" fill="{bg}"/>' if bg else "")
        body += symbol_body(sym, stem_c, stem_c, copy_c, dx=-14) + wm
        write(f"cherry-git-horizontal{suffix}.svg", svg(body, vb=f"0 0 {fmt(total)} 256"))

    # stacked lockup
    ws2 = 0.56
    wm, ww = wordmark(scale=ws2)
    width = max(ww, 256) + 48
    sx = (width - 256) / 2
    wm, ww = wordmark(scale=ws2, ox=(width - ww)/2, oy=256 + 20 + 140*ws2, dot=CHERRY)
    h = 256 + 20 + 186*ws2 + 24
    write("cherry-git-stacked.svg",
          svg(symbol_body(reg, INK, INK, CHERRY, dx=sx) + wm, vb=f"0 0 {fmt(width)} {fmt(h)}"))
    wm_r, _ = wordmark(scale=ws2, ox=(width - ww)/2, oy=256 + 20 + 140*ws2, ink=PAPER, dot=CHERRY)
    write("cherry-git-stacked-reversed.svg",
          svg(symbol_body(rev, PAPER, PAPER, CHERRY, dx=sx) + wm_r, vb=f"0 0 {fmt(width)} {fmt(h)}"))
    wm_t, wwt = wordmark(scale=ws, ox=256 - 30 + gap, oy=base, ink=PAPER, dot=CHERRY)
    write("cherry-git-horizontal-on-dark.svg",
          svg(symbol_body(rev, PAPER, PAPER, CHERRY, dx=-14) + wm_t, vb=f"0 0 {fmt(256 - 30 + gap + wwt + 36)} 256"))
    # app icons (full colour, small cut, optically raised 2 %)
    k = 0.70; off = (256 - 256*k)/2
    def tile(bg, parts, stem_c, copy_c):
        return (f'<rect width="256" height="256" rx="56" fill="{bg}"/>'
                f'<g transform="translate({fmt(off)} {fmt(off-5)}) scale({k})">'
                + symbol_body(parts, stem_c, stem_c, copy_c) + "</g>")
    write("cherry-git-app-icon.svg", svg(tile(PAPER, small, INK, CHERRY)))
    write("cherry-git-app-icon-dark.svg", svg(tile(INK, symbol_parts(stem=22, ring_w=20, r=50, leaf_scale=1.1, cut="small"), PAPER, CHERRY)))
    print("ok")

if __name__ == "__main__":
    main()
