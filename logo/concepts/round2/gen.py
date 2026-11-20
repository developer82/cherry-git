import sys, os
sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "..", "src"))
from build_logo import *
os.chdir(os.path.dirname(os.path.abspath(__file__)))

def leaf_at(base, tip, k=0.36):
    axis = norm(sub(tip, base)); n = perp(axis); ln = math.dist(base, tip); b = ln*k
    u1 = add(add(base, mul(axis, ln*.28)), mul(n, -b)); u2 = add(add(base, mul(axis, ln*.72)), mul(n, -b*.75))
    d2 = add(add(base, mul(axis, ln*.72)), mul(n, b*.75)); d1 = add(add(base, mul(axis, ln*.28)), mul(n, b))
    return f"M{P(base)}C{P(u1)} {P(u2)} {P(tip)}C{P(d2)} {P(d1)} {P(base)}Z"

def paths(lst, c, rule=""):
    r = ' fill-rule="evenodd"' if rule else ""
    return "".join(f'<path fill="{c}"{r} d="{d}"/>' for d in lst)

def make(name, ink, red, sw, nodes, lines, curves, cherry, stem, leaf, extra_rings=()):
    body = paths(lines + curves, ink)
    body += paths([ring(c, ro, ro - rw) for c, ro, rw in nodes], ink, "eo")
    body += (paths([stem], ink) if stem else "") + paths([leaf], ink)
    body += paths([circle(*cherry)], red)
    open(name, "w").write(svg(body))

def build(suffix="", ink=INK, red=CHERRY, sw=16, nr=22, rw=13):
    # D — Branch head: the branch leaving the top commit is the cherry's stem
    X = 70
    make(f"d-branch-head{suffix}.svg", ink, red, sw,
         nodes=[((X, 50), nr, rw), ((X, 206), nr, rw)],
         lines=[capsule((X, 72), (X, 184), sw)],
         curves=[],
         cherry=((174, 178), 50),
         stem=curve_stroke(((X + nr - 2, 50), (140, 50), (172, 84), (174, 134)), sw),
         leaf=leaf_at((128, 56), (176, 22)))
    # E — Graph tree: horizontal branch with commits; the cherry hangs from the head commit
    Y = 56
    make(f"e-graph-tree{suffix}.svg", ink, red, sw,
         nodes=[((44, Y), nr, rw), ((128, Y), nr, rw)],
         lines=[capsule((66, Y), (106, Y), sw), capsule((150, Y), (212, Y), sw)],
         curves=[],
         cherry=((150, 180), 54),
         stem=curve_stroke(((128, Y + 22), (128, 92), (148, 104), (150, 126)), sw),
         leaf=leaf_at((206, Y), (240, 22)))
    # F — Picked across: a commit on main is picked onto the other lane, where it lands as the cherry
    L, R = 58, 186
    make(f"f-picked-across{suffix}.svg", ink, red, sw,
         nodes=[((L, 44), nr, rw), ((L, 128), nr, rw), ((L, 212), nr, rw), ((R, 44), nr, rw)],
         lines=[capsule((L, 66), (L, 106), sw), capsule((L, 150), (L, 190), sw),
                capsule((R, 66), (R, 150), sw)],
         curves=[curve_stroke(((L + nr - 2, 128), (112, 128), (140, 140), (152, 162)), sw)],
         cherry=((R, 194), 44),
         stem=None,
         leaf=leaf_at((112, 129), (140, 92)))

build()
build("-small", sw=24, nr=26, rw=18)
