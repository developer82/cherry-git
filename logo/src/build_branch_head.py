"""Cherry Git — 'Branch Head' logo kit generator. Reuses geometry helpers + wordmark from build_logo.py.

Run: python3 logo/src/build_branch_head.py   (writes into logo/branch-head/final/)
"""
import os, math
from build_logo import (CHERRY, INK, PAPER, fmt, P, add, sub, mul, norm, perp,
                        capsule, curve_stroke, circle, ring, svg, wordmark)

OUT = os.path.join(os.path.dirname(__file__), "..", "branch-head", "final")

def leaf_at(base, tip, k=0.36):
    axis = norm(sub(tip, base)); n = perp(axis); ln = math.dist(base, tip); b = ln*k
    u1 = add(add(base, mul(axis, ln*.28)), mul(n, -b)); u2 = add(add(base, mul(axis, ln*.72)), mul(n, -b*.75))
    d2 = add(add(base, mul(axis, ln*.72)), mul(n, b*.75)); d1 = add(add(base, mul(axis, ln*.28)), mul(n, b))
    return f"M{P(base)}C{P(u1)} {P(u2)} {P(tip)}C{P(d2)} {P(d1)} {P(base)}Z"

def parts(sw=16, nr=22, rw=13, cr=50, cut="regular"):
    """Two commits on a branch line; the branch leaving the top commit bends into the cherry's stem.
    256 grid, optically centred (x shifted +8)."""
    X = 78
    top, bot = (X, 50), (X, 206)
    if cut == "small":            # heavier strokes, bigger holes, fruit and leaf for 16-48 px
        top, bot = (X - 4, 44), (X - 4, 210)
        X -= 4
    stem = ((X + nr - 3, top[1]), (X + 74, top[1]), (X + 104, top[1] + 36), (X + 104, top[1] + 86))
    cherry_c = (X + 104, top[1] + 86 + cr - 4)
    leaf_base = (X + 56, top[1] + 4)
    leaf_tip = (X + 106, top[1] - 30) if cut == "regular" else (X + 112, top[1] - 34)
    return {
        "ink": [capsule((X, top[1] + nr), (X, bot[1] - nr), sw),
                curve_stroke(stem, sw),
                leaf_at(leaf_base, leaf_tip, 0.38 if cut == "small" else 0.36)],
        "rings": [ring(top, nr, nr - rw), ring(bot, nr, nr - rw)],
        "cherry": circle(cherry_c, cr),
    }

def body(p, ink, red, dx=0, dy=0, k=1):
    t = f' transform="translate({fmt(dx)} {fmt(dy)}) scale({k})"' if (dx or dy or k != 1) else ""
    return (f"<g{t}>" + "".join(f'<path fill="{ink}" d="{d}"/>' for d in p["ink"])
            + "".join(f'<path fill="{ink}" fill-rule="evenodd" d="{d}"/>' for d in p["rings"])
            + f'<path fill="{red}" d="{p["cherry"]}"/></g>')

def write(name, s):
    with open(os.path.join(OUT, name), "w") as f: f.write(s)

def main():
    reg = parts()
    small = parts(sw=24, nr=27, rw=18, cr=54, cut="small")
    rev = parts(sw=14, nr=22, rw=11.5)          # thinned for light-on-dark
    rev_small = parts(sw=22, nr=27, rw=16.5, cr=54, cut="small")

    T = "Cherry Git"
    write("cherry-git-symbol.svg", svg(body(reg, INK, CHERRY)))
    write("cherry-git-symbol-black.svg", svg(body(reg, "#000", "#000")))
    write("cherry-git-symbol-ink.svg", svg(body(reg, INK, INK)))
    write("cherry-git-symbol-white.svg", svg(body(rev, "#fff", "#fff")))
    write("cherry-git-symbol-reversed.svg", svg(body(rev, PAPER, CHERRY)))
    write("cherry-git-symbol-small.svg", svg(body(small, INK, CHERRY)))
    write("cherry-git-symbol-small-ink.svg", svg(body(small, INK, INK)))
    write("cherry-git-symbol-small-reversed.svg", svg(body(rev_small, PAPER, CHERRY)))

    # wordmark (same lettering as the first kit)
    wm, ww = wordmark(oy=150, dot=CHERRY)
    write("cherry-git-wordmark.svg", svg(wm, vb=f"0 0 {fmt(ww)} 198"))
    wm, ww = wordmark(oy=150, ink="#000")
    write("cherry-git-wordmark-black.svg", svg(wm, vb=f"0 0 {fmt(ww)} 198"))
    wm, ww = wordmark(oy=150, ink=PAPER, dot=CHERRY)
    write("cherry-git-wordmark-reversed.svg", svg(wm, vb=f"0 0 {fmt(ww)} 198"))

    # horizontal lockup: baseline sits on the bottom commit / cherry floor
    ws, gap, base, sx = 0.62, 40, 222, -22
    sym_w = 256 + sx - 24
    for suf, sym, ink, red, bg in [("", reg, INK, CHERRY, None), ("-black", reg, "#000", "#000", None),
                                   ("-on-dark", rev, PAPER, CHERRY, None), ("-reversed", rev, PAPER, CHERRY, INK)]:
        wm, ww = wordmark(scale=ws, ox=sym_w + gap, oy=base, ink=ink, dot=red)
        total = sym_w + gap + ww + 36
        b = f'<rect width="{fmt(total)}" height="256" fill="{bg}"/>' if bg else ""
        write(f"cherry-git-horizontal{suf}.svg", svg(b + body(sym, ink, red, dx=sx) + wm, vb=f"0 0 {fmt(total)} 256"))

    # stacked lockup
    ws2 = 0.56
    _, ww = wordmark(scale=ws2)
    width = max(ww, 256) + 48; h = 256 + 20 + 198*ws2 + 16
    for suf, sym, ink, red in [("", reg, INK, CHERRY), ("-reversed", rev, PAPER, CHERRY), ("-black", reg, "#000", "#000")]:
        wm, _ = wordmark(scale=ws2, ox=(width - ww)/2, oy=256 + 20 + 150*ws2, ink=ink, dot=red)
        write(f"cherry-git-stacked{suf}.svg", svg(body(sym, ink, red, dx=(width - 256)/2) + wm, vb=f"0 0 {fmt(width)} {fmt(h)}"))

    # app icons: small cut on Paper / Ink tile, scaled 0.70, raised 2 %
    k = 0.70; off = 256*(1 - k)/2
    write("cherry-git-app-icon.svg", svg('<rect width="256" height="256" rx="56" fill="%s"/>' % PAPER + body(small, INK, CHERRY, dx=off, dy=off - 5, k=k)))
    write("cherry-git-app-icon-dark.svg", svg('<rect width="256" height="256" rx="56" fill="%s"/>' % INK + body(rev_small, PAPER, CHERRY, dx=off, dy=off - 5, k=k)))
    print("ok")

if __name__ == "__main__":
    main()
