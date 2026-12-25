"""Sculpts the ONDA dancer from the CC0 MakeHuman base mesh.

Garments are signed distance fields driven by the body, meshed and skinned to
the same skeleton as the body, so every piece deforms together.

usage: build_dancer.py <mpfb data dir> <out.npz> [part,part...]
With a part list only those are rebuilt; the rest is kept from out.npz.
"""
import gzip, json, sys, time
import numpy as np
from scipy.ndimage import gaussian_filter, map_coordinates
from scipy.spatial import cKDTree
from scipy.interpolate import CubicSpline
from skimage.measure import marching_cubes
import fast_simplification, trimesh

DATA, OUT = sys.argv[1], sys.argv[2]
ONLY = set(sys.argv[3].split(",")) if len(sys.argv) > 3 else None
def want(*n): return ONLY is None or bool(ONLY & set(n))
T0 = time.time()
def log(*a): print(f"[{time.time()-T0:5.1f}s]", *a, flush=True)

# ---------------------------------------------------------------- base body
V, groups, g = [], {}, None
for line in open(f"{DATA}/3dobjs/base.obj"):
    if line.startswith("v "): V.append([float(x) for x in line.split()[1:4]])
    elif line.startswith("g "): g = line.split()[1]
    elif line.startswith("f "):
        groups.setdefault(g, []).append([int(x.split("/")[0]) - 1 for x in line.split()[1:]])
V = np.array(V)

def target(path, w):
    with gzip.open(f"{DATA}/targets/{path}.target.gz", "rt") as f:
        for l in f:
            if l[0] == "#" or not l.strip(): continue
            i, x, y, z = l.split()
            V[int(i)] += w * np.array([float(x), float(y), float(z)])

for eth in ("caucasian", "asian", "african"):
    target(f"macrodetails/{eth}-female-young", 1/3)
target("macrodetails/universal-female-young-averagemuscle-averageweight", .7)
target("macrodetails/universal-female-young-averagemuscle-minweight", .3)
target("macrodetails/proportions/female-young-averagemuscle-averageweight-idealproportions", .8)
target("macrodetails/height/female-young-averagemuscle-averageweight-maxheight", .25)
for t, w in [("legs/upperlegs-height-incr", .55), ("legs/lowerlegs-height-incr", .7),
             ("neck/neck-scale-vert-incr", .5),
             ("head/head-oval", .4), ("head/head-scale-horiz-decr", .25)]:
    target(t, w)
for s in "lr":
    target(f"hands/{s}-hand-scale-incr", .45)

rig = json.load(open(f"{DATA}/rigs/standard/rig.mixamo.json"))["bones"]
wts = json.load(open(f"{DATA}/rigs/standard/weights.mixamo.json"))["weights"]
short = lambda n: n.split(":")[1]
def jpos(d):
    if d["strategy"] == "CUBE": return V[np.unique(np.concatenate(groups[d["cube_name"]]))].mean(0)
    return V[d["vertex_indices"]].mean(0)
J = {short(n): jpos(b["head"]) for n, b in rig.items()}
TAIL = {short(n): jpos(b["tail"]) for n, b in rig.items()}
PAR = {short(n): short(b["parent"]) if b["parent"] else None for n, b in rig.items()}

body_f = np.array([f if len(f) == 4 else f + f[-1:] for f in groups["body"]])
tri = np.concatenate([body_f[:, [0, 1, 2]], body_f[:, [0, 2, 3]]])
tri = tri[tri[:, 1] != tri[:, 2]]
used = np.unique(tri)
S = 0.1                                   # decimetres -> metres
floor = V[used, 1].min()
off = np.array([0, -floor, 0])
V = (V + off) * S
J = {k: (v + off) * S for k, v in J.items()}
TAIL = {k: (v + off) * S for k, v in TAIL.items()}
HEAD_SCALE = 1.13
def grow_head(v, w): return v + (v - J["Head"]) * ((HEAD_SCALE - 1) * w)[..., None]

# skeleton order: parents first, then the ponytail chain
order = []
def visit(n):
    order.append(n)
    for c in PAR:
        if PAR[c] == n: visit(c)
visit("Hips")
log("height", V[used, 1].max(), "bones", len(order))
W = np.zeros((len(V), len(order)), np.float32)
for n, lst in wts.items():
    n = short(n) if ":" in n else n
    if n not in order: continue
    for i, w in lst: W[int(i), order.index(n)] = w
W /= np.maximum(W.sum(1, keepdims=True), 1e-6)
hw_ = W[:, order.index("Head")].copy()
for nm in ("helper-l-eye", "helper-r-eye"): hw_[np.unique(np.concatenate(groups[nm]))] = 1
V = grow_head(V, hw_); TAIL["Head"] = grow_head(TAIL["Head"], np.array(1.))

def normals(v, f):
    n = np.zeros_like(v); a, b, c = v[f[:, 0]], v[f[:, 1]], v[f[:, 2]]
    fn = np.cross(b - a, c - a)
    for k in range(3): np.add.at(n, f[:, k], fn)
    return n / np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-12)

def sample_surface(v, f, density):
    a, b, c = v[f[:, 0]], v[f[:, 1]], v[f[:, 2]]
    ar = .5 * np.linalg.norm(np.cross(b - a, c - a), axis=1)
    rng = np.random.default_rng(1)
    k = rng.choice(len(f), int(ar.sum() * density), p=ar / ar.sum())
    r1, r2 = np.sqrt(rng.random(len(k))), rng.random(len(k))
    w = np.stack([1 - r1, r1 * (1 - r2), r1 * r2], 1)
    n = normals(v, f)
    p = (v[f[k]] * w[..., None]).sum(1); nn = (n[f[k]] * w[..., None]).sum(1)
    return p, nn / np.linalg.norm(nn, axis=1, keepdims=True)

class Grid:
    def __init__(s, lo, hi, h):
        s.lo, s.h = np.array(lo, float), h
        s.n = np.ceil((np.array(hi) - s.lo) / h).astype(int) + 1
        ax = [s.lo[i] + h * np.arange(s.n[i]) for i in range(3)]
        s.X, s.Y, s.Z = np.meshgrid(*ax, indexing="ij")
        s.P = np.stack([s.X, s.Y, s.Z], -1)
    def sdf(s, v, f, density=2.5e5, k=6):
        import hashlib, os, tempfile
        key = hashlib.md5(v.tobytes() + f.tobytes() + s.lo.tobytes() + s.n.tobytes() + np.array([s.h, density, k]).tobytes()).hexdigest()
        c = os.path.join(tempfile.gettempdir(), f"onda_sdf_{key}.npy")
        if os.path.exists(c): return np.load(c)
        p, n = sample_surface(v, f, density)
        q = s.P.reshape(-1, 3)
        d, i = cKDTree(p).query(q, k=k, workers=-1)
        sg = np.einsum("mkj,mkj->mk", q[:, None] - p[i], n[i]).sum(1)
        r = (d[:, 0] * np.where(sg < 0, -1, 1)).reshape(s.n); np.save(c, r); return r
    def mesh(s, F, faces, smooth=0):
        if smooth: F = gaussian_filter(F, smooth / s.h)
        F = F.copy()
        for ax in range(3):                 # close at the border
            for e in (0, -1):
                sl = [slice(None)] * 3; sl[ax] = e; F[tuple(sl)] = np.maximum(F[tuple(sl)], s.h)
        v, f, _, _ = marching_cubes(F, 0, spacing=(s.h,) * 3)
        v = v + s.lo; f = f[:, ::-1]
        a, b, c = v[f[:, 0]], v[f[:, 1]], v[f[:, 2]]
        if np.einsum("ij,ij->i", a, np.cross(b, c)).sum() < 0: f = f[:, ::-1]
        if len(f) > faces:
            v, f = fast_simplification.simplify(v.astype(np.float32), f.astype(np.int32),
                                                1 - faces / len(f), agg=3)
        G = np.gradient(F, s.h)
        c = ((v - s.lo) / s.h).T
        n = np.stack([map_coordinates(g, c, order=1) for g in G], 1)
        n /= np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-9)
        return v.astype(np.float64), f.astype(np.int64), n

def smin(a, b, k):
    h = np.clip(.5 + .5 * (b - a) / k, 0, 1); return b * (1 - h) + a * h - k * h * (1 - h)
def smax(a, b, k): return -smin(-a, -b, k)
def ss(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1); return t * t * (3 - 2 * t)
def mix(a, b, t): return a * (1 - t) + b * t
def seg(P, a, b):
    ab = b - a; L = np.linalg.norm(ab)
    t = np.clip(((P - a) @ ab) / L**2, 0, 1)
    return np.linalg.norm(P - a - t[..., None] * ab, axis=-1), t

parts = []       # name, V, F, N, W, loose
tree_body = cKDTree(V[used])
def skin(v, k=24, mask=None, power=2):
    src, tr = used, tree_body
    if mask is not None:
        src = used[mask[used]]; tr = cKDTree(V[src])
    d, i = tr.query(v, k=k, workers=-1)
    w = 1 / (d + .004)**power
    return (W[src[i]] * w[..., None]).sum(1) / w.sum(1)[:, None]
def smooth_attr(a, f, it):
    e = np.concatenate([f[:, [0, 1]], f[:, [1, 2]], f[:, [2, 0]]]); n = len(a)
    from scipy.sparse import coo_matrix, diags
    A = coo_matrix((np.ones(len(e) * 2), (np.r_[e[:, 0], e[:, 1]], np.r_[e[:, 1], e[:, 0]])), (n, n)).tocsr()
    A.data[:] = 1; A = diags(1 / np.maximum(np.asarray(A.sum(1)).ravel(), 1)) @ A
    for _ in range(it): a = .5 * a + .5 * (A @ a)
    return a
def rigid(n, bone):
    w = np.zeros((n, len(order)), np.float32); w[:, order.index(bone)] = 1; return w
def add(name, v, f, n, w, loose=None):
    parts.append((name, v, f, n, w / w.sum(1, keepdims=True), np.zeros(len(v)) if loose is None else loose))
    log(f"{name}: {len(v)} verts {len(f)} tris")
bi = {n: i for i, n in enumerate(order)}
wsum = lambda *names: sum(W[:, bi[n]] for n in names)

def tube(path, radii, sides, bones=None, ex=None):
    """Swept tube; radii (m,) or (m,2)."""
    path = np.asarray(path); m = len(path); radii = np.asarray(radii, float)
    if radii.ndim == 1: radii = np.stack([radii, radii], 1)
    tan = np.gradient(path, axis=0); tan /= np.linalg.norm(tan, axis=1, keepdims=True)
    x = np.array([1., 0, 0]) if ex is None else np.array(ex, float); vv = []
    for i in range(m):
        x = x - tan[i] * (x @ tan[i]); x /= np.linalg.norm(x); y = np.cross(tan[i], x)
        a = np.arange(sides) / sides * 2 * np.pi
        vv.append(path[i] + np.cos(a)[:, None] * x * radii[i, 0] + np.sin(a)[:, None] * y * radii[i, 1])
    vv = np.concatenate(vv + [path[:1], path[-1:]])
    ff = []
    for i in range(m - 1):
        for k in range(sides):
            a, b = i * sides + k, i * sides + (k + 1) % sides
            ff += [[a, b, b + sides], [a, b + sides, a + sides]]
    c0, c1 = m * sides, m * sides + 1
    for k in range(sides):
        ff += [[c0, (k + 1) % sides, k], [c1, (m - 1) * sides + k, (m - 1) * sides + (k + 1) % sides]]
    ff = np.array(ff)
    n = normals(vv, ff)
    if np.einsum("ij,ij->", n[:m * sides], vv[:m * sides] - np.repeat(path, sides, 0)) < 0: ff = ff[:, ::-1]; n = -n
    return vv, ff, n

# ---------------------------------------------------------------- head & neck
eye_f = np.array([f if len(f) == 4 else f + f[-1:] for f in groups["helper-l-eye"] + groups["helper-r-eye"]])
eye_t = np.concatenate([eye_f[:, [0, 1, 2]], eye_f[:, [0, 2, 3]]]); eye_t = eye_t[eye_t[:, 1] != eye_t[:, 2]]
headc = V[used[wsum("Head")[used] > .9]]
hlo, hhi = headc.min(0), headc.max(0); hc = (hlo + hhi) / 2
G = Grid([-.13, J["Neck"][1] - .05, hlo[2] - .05], [.13, hhi[1] + .04, hhi[2] + .05], .0028)
Fh = np.minimum(G.sdf(V, tri), G.sdf(V, eye_t))
def close_sdf(F, h, r):
    """Morphological closing: seals nostrils, lips and cavities up to 2r wide."""
    from scipy.ndimage import distance_transform_edt, binary_fill_holes
    fat = binary_fill_holes(F < r)
    inner = distance_transform_edt(fat) * h - r
    return np.where(inner > 0, np.minimum(F, -inner + h * .5), np.minimum(np.maximum(F, 0), -inner + h * .5))
head_sdf = gaussian_filter(close_sdf(Fh, G.h, .010), .0045 / G.h)       # mannequin-smooth, no pores or lids
neck_cut = smax(head_sdf, (J["Neck"][1] - .03) - G.Y, .01)
v, f, n = G.mesh(neck_cut, 9000)
add("head", v, f, n, skin(v))
top = hhi[1]
ear_y = J["Head"][1] + .055
log("head box", hlo.round(3), hhi.round(3), "Head joint", J["Head"].round(3))

# slicked-back hair: grooves converge on the ponytail base
pony = np.array([0, top - .022, hlo[2] + .035])
rel = G.P - pony
fwd = np.array([0, .25, 1.]); fwd /= np.linalg.norm(fwd)
up = np.array([0, 1, -.25]); up /= np.linalg.norm(up)
ang = np.arctan2(rel[..., 0], rel @ fwd)
dist = np.linalg.norm(rel, axis=-1)
groove = np.abs(np.sin(ang * 17 + 1.3 * np.sin(dist * 22) * np.sign(ang)))**.7
cap = head_sdf - (.0065 + .0032 * groove * ss(.0, .06, dist))
hair_line = (hhi[2] - G.Z) - .034 - .9 * np.clip(top - G.Y - .050, 0, 1)      # forehead
side = G.Y - (hc[1] + .012 - .35 * np.clip(hc[2] + .02 - G.Z, 0, .07))        # above the ear, dips to the nape
nape = G.Y - (hc[1] - .045)
keep = np.minimum(hair_line * .75, np.where(G.Z < hc[2] - .02, np.maximum(side, nape), side))
hair = smax(cap, -keep, .006)
bun = np.linalg.norm((G.P - (pony + [0, .004, -.012])) / [1, 1, 1], axis=-1) - .027
hair = smin(hair, bun, .02)
v, f, n = G.mesh(hair, 9000)
add("hair", v, f, n, rigid(len(v), "Head"))

# ---------------------------------------------------------------- hands
ank = {s: J[s + "Foot"] for s in ("Left", "Right")}
hm = sum(W[:, bi[b]] for b in order if "Hand" in b)
if want('hands'):
    for side_ in ("Left", "Right"):
        wr, el = J[side_ + "Hand"], J[side_ + "ForeArm"]
        ax = (el - wr) / np.linalg.norm(el - wr)
        sel = ((V - wr) @ ax < .075) & (np.sign(V[:, 0]) == np.sign(wr[0])) & (np.linalg.norm(V - wr, axis=1) < .26) \
              & (W[:, [bi[b] for b in order if side_ in b and ("Hand" in b or "ForeArm" in b)]].sum(1) > .9)
        ft = tri[sel[tri].all(1)]
        ids, inv = np.unique(ft, return_inverse=True)
        v, f = V[ids], inv.reshape(-1, 3)
        # one Loop-style split for smoother knuckles
        m = trimesh.Trimesh(v, f, process=False)
        v2, f2 = trimesh.remesh.subdivide_loop(m.vertices, m.faces, 1)
        add("hand" + side_[0], v2, f2, normals(v2, f2), skin(v2, 6, power=3))

# ---------------------------------------------------------------- puffer jacket
if want('jacket'):
    hem_y = J["Spine"][1] - .004
    ax_ = abs(J["LeftHand"][0]) + .05
    G = Grid([-ax_, min(hem_y, J["LeftHand"][1]) - .06, -.24], [ax_, J["Head"][1] + .10, .27], .0064)
    body = G.sdf(V, tri)
    soft = gaussian_filter(body, .020 / G.h)
    prof = lambda u: np.sqrt(np.clip(1 - (2 * (u - np.floor(u)) - 1)**2, 0, 1))
    sh = {s: J[s + "Arm"] for s in ("Left", "Right")}
    armw = np.zeros(G.n); us = np.zeros(G.n); hole = np.ones(G.n) * 9.
    cuff = np.ones(G.n) * -9.
    theta = np.zeros(G.n)
    for s in ("Left", "Right"):
        a, b = sh[s], J[s + "Hand"]
        ax = (b - a) / np.linalg.norm(b - a); L = np.linalg.norm(b - a)
        t = (G.P - a) @ ax + .012
        m = (np.sign(G.X) == np.sign(a[0]))
        cutn = np.array([np.sign(a[0]) * .98, -.14, 0]); cutn /= np.linalg.norm(cutn)
        ts = (G.P - a) @ cutn - .012
        armw = np.where(m, ss(-.003, .003, ts), armw)
        us = np.where(m, np.maximum(ts * .9 + .1 * t, 0) / (L - .03) * 6.0, us)
        hole = np.where(m, np.abs(ts), hole)
        cuff = np.where(m, t - (L - .005), cuff)
        e1 = np.cross(ax, [0, 0, 1.]); e1 /= np.linalg.norm(e1); e2 = np.cross(ax, e1)
        r = G.P - a
        theta = np.where(m & (armw > .5), np.arctan2(r @ e2, r @ e1), theta)
    theta = np.where(armw > .5, theta, np.arctan2(G.X, G.Z + .02))
    top_y = J["Neck"][1] - .005
    chev = G.Y - .42 * np.sqrt(G.X**2 + .0004)
    ub = (chev - hem_y) / (top_y - hem_y) * 5.2 + 1.0
    torso_p = prof(np.maximum(ub, 0)) * np.clip(hole / .030, 0, 1)**.5 * np.clip((G.Y - hem_y) / .035, 0, 1)**.5
    torso_p *= np.where(G.Z > 0, np.clip(np.abs(G.X) / .028, .0, 1)**.45, 1)       # zip
    sleeve_p = prof(np.clip(us, 0, 5.999)) * np.clip(hole / .030, 0, 1)**.4
    p = mix(torso_p, sleeve_p, armw)
    coord = mix(ub, us, armw)
    pucker = np.sin(theta * 23 + 2.1 * np.sin(np.floor(coord) * 5.1) + 1.7 * np.sin(theta * 5 + np.floor(coord)))
    pucker += .6 * np.sin(theta * 41 + np.floor(coord) * 1.7)
    offs = mix(.018, .020, armw) + mix(.036, .034, armw) * p**.85 + .0017 * pucker * (1 - p) * np.clip(p * 6, 0, 1)
    jk = soft - offs
    jk = smax(jk, np.where(np.abs(G.X) < .27, hem_y - G.Y, -9.) , .016)
    nk, hd = J["Neck"], J["Head"]
    jk = smax(jk, (G.P - nk) @ ((hd - nk) / np.linalg.norm(hd - nk)) - .012, .02)      # stop below the head
    jk = smax(jk, cuff, .020)
    # collar: two inflated rings, open at the throat
    nk, hd = J["Neck"], J["Head"]
    nax = (hd - nk) / np.linalg.norm(hd - nk)
    r = G.P - nk; h = r @ nax; rad = r - h[..., None] * nax
    front = ss(-.02, .10, rad[..., 2])
    R = np.linalg.norm(rad * [1, 1, .93], axis=-1)
    for h0, R0, tb in ((.002, .090, .030), (.043, .086, .025)):
        hh = h - (h0 - .040 * front)
        ring = np.sqrt((R - R0 - .006 * front)**2 + (hh * .92)**2) - tb
        ring = ring + .012 * np.exp(-(G.X / .012)**2) * (G.Z > 0)
        jk = smin(jk, ring, .008)
    # hollow throat so the neck is visible
    jk = smax(jk, -(np.maximum(R - .058, (.035 - h))), .012)
    v, f, n = G.mesh(jk, 28000, smooth=.0055)
    arm_mask = np.ones(len(V), bool) & ~(hm > .5) & (wsum("Head") < .5)
    w = smooth_attr(skin(v, 48, arm_mask), f, 25)
    hang = ss(hem_y + .16, hem_y, v[:, 1]) * .5 * (w[:, [bi["Spine"], bi["Spine1"], bi["Hips"]]].sum(1) > .5)
    add("jacket", v, f, n, w, smooth_attr(.18 + hang, f, 10))

# ---------------------------------------------------------------- parachute pants (draped later by cloth sim)
if want('pants'):
    waist = J["Hips"][1] + .150
    G = Grid([-.48, ank["Left"][1] - .03, -.29], [.48, waist + .04, .29], .0072)
    bodyL = gaussian_filter(G.sdf(V, tri), .014 / G.h)
    pt = bodyL - .016
    for s in ("Left", "Right"):
        hp, kn, an = J[s + "UpLeg"] + [0, .0, 0], J[s + "Leg"], ank[s]
        d1, t1 = seg(G.P, hp, kn); d2, t2 = seg(G.P, kn, an + [0, .02, 0])
        r1 = np.interp(t1, [0, .25, .6, 1], [.110, .138, .150, .150])
        r2 = np.interp(t2, [0, .35, .72, .9, 1], [.150, .158, .150, .112, .066])
        leg = smin(d1 - r1, d2 - r2, .03)
        leg = np.where(np.sign(G.X) == np.sign(hp[0]), leg, 9)
        leg = smax(leg, .030 - np.abs(G.X), .014)
        pt = smin(pt, leg, .035)
    arms_out = (np.abs(G.X) > .30) & (G.Y > J["LeftLeg"][1] + .1)
    crotch = J["LeftUpLeg"][1] - .070
    yr = np.interp(G.Y, [crotch, J["Hips"][1], J["Hips"][1] + .08, waist], [.200, .188, .158, .142])
    yoke = np.maximum(np.sqrt((G.X / yr)**2 + ((G.Z + .005) / (yr * .78))**2) * .16 - .16, crotch - G.Y)
    pt = smin(pt, yoke, .05)
    pt = np.where(arms_out, .05, pt)
    pt = smax(pt, G.Y - waist, .012)
    pt = smax(pt, ank["Left"][1] + .030 - G.Y, .012)
    leg_mask = wsum("Hips", "Spine", "LeftUpLeg", "RightUpLeg", "LeftLeg", "RightLeg", "LeftFoot", "RightFoot") > .6
    v, f, n = G.mesh(pt, 40000, smooth=.004)
    w = smooth_attr(skin(v, 48, leg_mask), f, 30)
    ly = J["LeftLeg"][1]
    loose = ss(waist - .12, ly, v[:, 1]) * ss(ank["Left"][1] + .02, ank["Left"][1] + .16, v[:, 1])
    add("pants", v, f, n, w, loose * .8)

# ---------------------------------------------------------------- shoes
if want('shoes'):
    for s in ("Left", "Right"):
        an, toe = ank[s], TAIL[s + "ToeBase"]
        fm = W[:, [bi[s + "Foot"], bi[s + "ToeBase"]]].sum(1) > .5
        fv = V[used[fm[used]]]; lo, hi = fv.min(0), fv.max(0)
        G = Grid([lo[0] - .05, -.055, lo[2] - .05], [hi[0] + .05, an[1] + .09, hi[2] + .06], .0036)
        ft = gaussian_filter(G.sdf(V, tri), .007 / G.h)
        upper = ft - .0125
        ln = (G.Z - lo[2]) / (hi[2] - lo[2])
        foot2 = cKDTree(fv[fv[:, 1] < lo[1] + .045][:, [0, 2]])
        q = np.stack([G.X[:, 0], G.Z[:, 0]], -1)
        d2 = gaussian_filter(foot2.query(q)[0] - .010, 2.2)[:, None, :]
        rock = .020 * ss(.72, 1.12, ln) + .008 * ss(.12, -.1, ln)
        thick = .044 + .012 * ss(.55, .0, ln)
        ys = G.Y + .040 - rock
        side_w = .0065 * np.sin(ln * 38)                         # sculpted sidewall
        sole = np.maximum(d2 - .016 - .010 * ss(.5, 0, ys / thick) - side_w * np.exp(-((ys - .02) / .012)**2), np.maximum(-ys, ys - thick))
        sole = smax(d2 - .017 - side_w * np.exp(-((ys - .024) / .011)**2), np.maximum(-ys, ys - thick), .012)
        groove = np.abs(ys - thick * .80) - .0022
        sole = smax(sole, -np.maximum(groove, -(d2 - .009)), .003)
        c = an + [0, .030, -.008]
        r = G.P - c; Rr = np.linalg.norm(r[..., [0, 2]] * [1, .86], axis=-1)
        collar = np.sqrt((Rr - .047)**2 + (r[..., 1])**2) - .0175
        upper = smax(upper, G.Y - c[1], .006)
        toe_cap = np.linalg.norm((G.P - [(lo[0] + hi[0]) / 2 + np.sign(an[0]) * -.004, .024, hi[2] - .045]) / [1.05, .82, 1.15], axis=-1) - .049
        shoe = smin(smin(upper, toe_cap, .016), collar, .012)
        lace = .0024 * np.abs(np.sin((G.Z - an[2]) * 235)) * ss(.03, .05, G.Z - an[2]) * ss(.145, .12, G.Z - an[2]) * (np.abs(G.X - an[0] - np.sign(an[0]) * .004) < .024)
        shoe = smin(shoe - lace, sole, .0035)
        v, f, n = G.mesh(shoe, 9000, smooth=.0012)
        w = np.zeros((len(v), len(order)))
        b = ss(J[s + "ToeBase"][2] - .03, J[s + "ToeBase"][2] + .03, v[:, 2])
        w[:, bi[s + "ToeBase"]] = b; w[:, bi[s + "Foot"]] = 1 - b
        big = 1.14; v = an + (v - an) * big
        add("shoe" + s[0], v, f, n, w)

# ---------------------------------------------------------------- headphones
ear = np.array([0, hc[1] - .006, hc[2] - .006]); hw = (hhi[0] - hlo[0]) / 2
G = Grid([0, ear[1] - .08, ear[2] - .085], [hw + .075, top + .07, ear[2] + .085], .0026)
cx = hw + .002
q = np.linalg.norm((G.P - ear)[..., [1, 2]] * [.88, 1.04], axis=-1)
def disc(x0, x1, rr, rd):
    a = np.abs(G.X - (x0 + x1) / 2) - (x1 - x0) / 2 + rd; b = q - rr + rd
    return np.minimum(np.maximum(a, b), 0) + np.sqrt(np.maximum(a, 0)**2 + np.maximum(b, 0)**2) - rd
cush = np.sqrt((q - .0315)**2 + ((G.X - cx) * .95)**2) - .0135
cup = disc(cx + .008, cx + .034, .0415, .0085)
dish = smax(cup, -disc(cx + .029, cx + .05, .028, .004), .003)
cap_ = disc(cx + .022, cx + .0325, .0225, .003)
hp = np.minimum(np.minimum(cush, dish), cap_)
by = ear[1]; bh = top + .024 - by; bw = cx + .016
ang = np.arctan2((G.Y - by) / bh, G.X / bw)
rr = np.sqrt((G.X / bw)**2 + ((G.Y - by) / bh)**2)
band_d = (rr - 1) * .5 * (bw + bh)
bwid = np.interp(ang, [0, .5, 1.1, 1.571], [.009, .010, .018, .021])
bth = np.interp(ang, [0, .55, .75, 1.571], [.0042, .0042, .0088, .0098])
zz = np.abs(G.Z - ear[2]) - bwid + .006; xx = np.abs(band_d) - bth + .004
band = np.where(G.Y > by, np.minimum(np.maximum(zz, xx), 0) + np.sqrt(np.maximum(zz, 0)**2 + np.maximum(xx, 0)**2) - .005, 9)
hp = smin(hp, band, .005)
G2F = np.concatenate([hp[::-1], hp[1:]], 0); G.lo[0] = -G.lo[0] - (G.n[0] - 1) * G.h; G.n = np.array(G2F.shape)
v, f, n = G.mesh(G2F, 13000, smooth=.0009)
add("phones", v, f, n, rigid(len(v), "Head"))

# ---------------------------------------------------------------- visor: one wrapped lens
eye_y = V[eye_f.ravel()][:, 1].mean()
nu, nv = 65, 13
lens = []
for i in range(nu):
    a = (i / (nu - 1) * 2 - 1) * 1.36
    r_front = []
    for j in range(nv):
        b = j / (nv - 1) * 2 - 1
        half = .0265 * (1 - .50 * abs(a / 1.36)**2.2) * (1 - (abs(a / 1.36))**14 * .6)
        y = eye_y + .004 + b * half + .007 * (abs(a) / 1.36)**2 - .004 * np.exp(-(a / .16)**2) * (b < 0) * -1.8
        ex, ez = hw + .0125, (hhi[2] - hc[2]) + .001
        x = np.sin(a) * ex; z = hc[2] - .004 + np.cos(a) * ez + .002 * (1 - b * b)
        lens.append([x, y, z])
lens = np.array(lens).reshape(nu, nv, 3)
ln = np.zeros_like(lens); du = np.gradient(lens, axis=0); dv = np.gradient(lens, axis=1)
ln = np.cross(du, dv); ln /= np.linalg.norm(ln, axis=-1, keepdims=True)
if ln[nu // 2, nv // 2, 2] < 0: ln = -ln
bv = np.sqrt(np.clip(1 - np.abs(np.linspace(-1, 1, nv))**6, 0, 1))[None] * np.sqrt(np.clip(1 - np.abs(np.linspace(-1, 1, nu))**20, 0, 1))[:, None]
out, inn = lens + ln * (.0032 * bv)[..., None], lens - ln * (.0022 * bv)[..., None]
vv = np.concatenate([out.reshape(-1, 3), inn.reshape(-1, 3)]); ff = []
for i in range(nu - 1):
    for j in range(nv - 1):
        a, b, c, d = i * nv + j, (i + 1) * nv + j, (i + 1) * nv + j + 1, i * nv + j + 1
        ff += [[a, b, c], [a, c, d]]; o = nu * nv; ff += [[o + a, o + c, o + b], [o + a, o + d, o + c]]
ff = np.array(ff); n = normals(vv, ff)
if n[(nu // 2) * nv + nv // 2, 2] < 0: ff = ff[:, ::-1]; n = -n
add("visor", vv, ff, n, rigid(len(vv), "Head"))

# ---------------------------------------------------------------- ponytail
CH = 9
ctrl = np.array([[0, .000, -.006], [0, .038, -.050], [0, .030, -.098], [0, -.040, -.135], [0, -.14, -.150],
                 [0, -.25, -.156], [0, -.36, -.158], [0, -.47, -.156], [0, -.58, -.150], [0, -.68, -.140]]) + pony
arc = np.r_[0, np.cumsum(np.linalg.norm(np.diff(ctrl, axis=0), axis=1))]
sp = CubicSpline(arc, ctrl); Ltail = arc[-1]
base = len(order)
for k in range(CH):
    nme = f"Tail{k}"; order.append(nme); PAR[nme] = "Head" if k == 0 else f"Tail{k-1}"
    J[nme] = sp(Ltail * k / CH); TAIL[nme] = sp(Ltail * (k + 1) / CH)
rng = np.random.default_rng(5)
SV, SF, SN, SW = [], [], [], []; o = 0
NS = 19
for i in range(NS):
    r0 = np.sqrt(i / NS); a0 = i * 2.39996
    end = 1 - .20 * rng.random() - .05 * r0
    m = 44; t = np.linspace(0.0, end, m)
    c = sp(t * Ltail); tan = sp(t * Ltail, 1); tan /= np.linalg.norm(tan, axis=1, keepdims=True)
    ex = np.tile([1., 0, 0], (m, 1)); ey = np.cross(tan, ex)
    spread = np.interp(t, [0, .06, .3, .62, 1], [.010, .015, .027, .030, .010])
    wob = a0 + .55 * np.sin(t * 5 + i) + t * 1.1
    pth = c + ex * (np.cos(wob) * r0 * spread)[:, None] + ey * (np.sin(wob) * r0 * spread * .8)[:, None]
    rad_ = np.interp(t / end, [0, .1, .45, .8, 1], [.0062, .0072, .0100, .0072, .0008]) * (.85 + .3 * rng.random())
    v, f, n = tube(pth, np.stack([rad_ * 1.25, rad_ * .8], 1), 9)
    w = np.zeros((len(v), CH)); tt = np.r_[np.repeat(t, 9), t[0], t[-1]] * CH - .5
    k0 = np.clip(np.floor(tt), 0, CH - 1).astype(int); k1 = np.clip(k0 + 1, 0, CH - 1); fr = np.clip(tt - k0, 0, 1); fr = fr * fr * (3 - 2 * fr)
    w[np.arange(len(v)), k0] += 1 - fr; w[np.arange(len(v)), k1] += fr
    SV.append(v); SF.append(f + o); SN.append(n); SW.append(w); o += len(v)
v, f, n = map(np.concatenate, (SV, SF, SN)); w = np.zeros((len(v), len(order))); w[:, base:] = np.concatenate(SW)
add("tail", v, f, n, w)
# tie ring
a = np.linspace(0, 2 * np.pi, 37)[:-1]
tdir = sp(.030, 1); tdir /= np.linalg.norm(tdir); e1 = np.array([1., 0, 0]); e2 = np.cross(tdir, e1)
cen = sp(.030); ring = []
for i, aa in enumerate(a):
    d = np.cos(aa) * e1 + np.sin(aa) * e2
    for b in np.linspace(0, 2 * np.pi, 13)[:-1]:
        ring.append(cen + d * (.0195 + .0068 * np.cos(b)) + tdir * .0105 * np.sin(b))
ring = np.array(ring); ff = []
for i in range(36):
    for k in range(12):
        A, B = i * 12 + k, i * 12 + (k + 1) % 12; C, D = ((i + 1) % 36) * 12 + (k + 1) % 12, ((i + 1) % 36) * 12 + k
        ff += [[A, B, C], [A, C, D]]
ff = np.array(ff); n = normals(ring, ff)
if np.einsum("ij,ij->", n, ring - cen) < 0: ff = ff[:, ::-1]; n = -n
add("tie", ring, ff, n, np.eye(len(order))[[base] * len(ring)])

nb = len(order)
PARTS = ["head", "hair", "handL", "handR", "jacket", "pants", "shoeL", "shoeR", "phones", "visor", "tail", "tie"]
out = dict(names=np.array(PARTS), bones=np.array(order),
           parents=np.array([order.index(PAR[b]) if PAR[b] else -1 for b in order]),
           joints=np.array([J[b] for b in order]), tails=np.array([TAIL[b] for b in order]))
for name, v, f, n, w, l in parts:
    ww = np.zeros((len(v), nb), np.float32); ww[:, :w.shape[1]] = w
    out |= {f"{name}_v": v, f"{name}_f": f, f"{name}_n": n, f"{name}_w": ww, f"{name}_l": l}
bw = np.zeros((len(V), nb), np.float32); bw[:, :W.shape[1]] = W
out |= dict(body_v=V, body_t=tri, body_w=bw)
if ONLY is not None:
    for k_, v_ in np.load(OUT).items(): out.setdefault(k_, v_)
np.savez(OUT, **out)
log("total tris", sum(len(p[2]) for p in parts))
