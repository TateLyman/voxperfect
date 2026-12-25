"""Packs AIST++ dance clips (CC BY 4.0) into ONDA's beat-locked move library.

Every AIST++ basic clip is exactly 16 beats long at a known tempo, so a clip is
stored as 16 beats rather than seconds and can lock to any project tempo.

usage: build_moves.py <motions dir> <out.bin> [preview.npz]

Layout (little endian): 'ONMV' u32 version u32 clips u32 frames_per_beat, then per clip:
  u8 genre, u8 energy, u16 bpm, u32 frames, then frames * (3*i16 root, 24*4*i16 quat xyzw)
"""
import glob, pickle, re, struct, sys, collections
import numpy as np
from scipy.spatial.transform import Rotation as R, Slerp
from scipy.ndimage import gaussian_filter1d

class U(pickle.Unpickler):               # dataset files are data; refuse any code
    OK = {("numpy.core.multiarray", "_reconstruct"), ("numpy", "ndarray"), ("numpy", "dtype"),
          ("numpy.core.multiarray", "scalar"), ("_codecs", "encode")}
    def find_class(s, m, n):
        if (m, n) in s.OK: return super().find_class(m, n)
        raise pickle.UnpicklingError(f"blocked {m}.{n}")
def load(p):
    with open(p, "rb") as f: return U(f, encoding="latin1").load()

BPM = [80, 90, 100, 110, 120, 130]; HOUSE = [110, 115, 120, 125, 130, 135]
GEN = "BR PO LO WA MH LH HO KR JS JB".split()
FPB = 16                                   # frames per beat
BONES = dict(l=[(16, 18, .26), (18, 20, .25), (17, 19, .26), (19, 21, .25)])
src, out = sys.argv[1], sys.argv[2]

# mean SMPL offsets (metres), enough for scoring and ground contact
PAR = [-1, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9, 9, 12, 13, 14, 16, 17, 18, 19, 20, 21]
OFF = np.array([[0, 0, 0], [.06, -.09, 0], [-.06, -.09, 0], [0, .12, -.03], [.04, -.38, 0], [-.04, -.38, 0], [0, .13, 0],
                [-.01, -.40, -.04], [.01, -.40, -.04], [0, .05, .03], [.04, -.06, .12], [-.04, -.06, .12], [0, .21, -.03],
                [.08, .11, -.02], [-.08, .11, -.02], [0, .09, .05], [.12, .04, -.02], [-.12, .04, -.02], [.26, -.01, -.03],
                [-.26, -.01, -.03], [.25, .01, 0], [-.25, .01, 0], [.08, -.01, -.01], [-.08, -.01, -.01]])
def fk(q, root):
    T = len(q); G = [None] * 24; P = np.zeros((T, 24, 3))
    for j in range(24):
        r = R.from_quat(q[:, j])
        if PAR[j] < 0: G[j], P[:, j] = r, root
        else: G[j], P[:, j] = G[PAR[j]] * r, P[:, PAR[j]] + G[PAR[j]].apply(OFF[j])
    return P

clips = []
for f in sorted(glob.glob(src + "/**/*.pkl", recursive=True)):
    m = re.search(r"g(..)_s(..)_c..._d(..)_m(..)(\d)_ch(..)", f)
    g, kind, dn, _, mi, ch = m.groups()
    if kind != "BM": continue
    bpm = (HOUSE if g == "HO" else BPM)[int(mi)]
    d = load(f); poses = d["smpl_poses"].reshape(-1, 24, 3).astype(float); tr = d["smpl_trans"] / d["smpl_scaling"]
    n = len(poses); N = 16 * FPB
    if abs(n / 60 - 16 * 60 / bpm) > .06: continue
    ts, t = np.arange(n), np.linspace(0, n - 1, N, endpoint=False)
    q = np.zeros((N, 24, 4))
    for j in range(24):
        r = Slerp(ts, R.from_rotvec(poses[:, j]))(t).as_quat()
        for i in range(1, N):
            if r[i] @ r[i - 1] < 0: r[i] *= -1
        r = gaussian_filter1d(r, .8, axis=0); q[:, j] = r / np.linalg.norm(r, axis=1, keepdims=True)
    root = np.stack([np.interp(t, ts, tr[:, k]) for k in range(3)], 1); root = gaussian_filter1d(root, 1.0, axis=0)
    # face the viewer on average, stay near the mark
    fw = R.from_quat(q[:, 0]).apply([0, 0, 1]); yaw = np.arctan2(fw[:, 0].mean(), fw[:, 2].mean())
    ry = R.from_euler("y", -yaw); root = ry.apply(root); q[:, 0] = (ry * R.from_quat(q[:, 0])).as_quat()
    root[:, [0, 2]] -= np.median(root[:, [0, 2]], 0)
    P = fk(q, root); feet = P[:, [7, 8, 10, 11], 1].min(1)
    root[:, 1] -= np.percentile(feet, 12) - .06
    P = fk(q, root)
    v = np.linalg.norm(np.diff(P, axis=0), axis=2) * FPB * bpm / 60            # m/s at native tempo
    facing = R.from_quat(q[:, 0]).apply([0, 0, 1])[:, 2]
    head_up = R.from_quat(q[:, 0]).apply([0, 1, 0])[:, 1]
    jerk = np.linalg.norm(np.diff(P, n=3, axis=0), axis=2).max()
    # beat alignment: energy of joint speed minima near beats
    sp = gaussian_filter1d(v[:, [20, 21, 7, 8, 15]].mean(1), 1.5); ph = np.arange(len(sp)) % FPB
    prof = np.array([sp[ph == k].mean() for k in range(FPB)]); shift = int(np.argmin(gaussian_filter1d(prof, 1.2, mode="wrap")))
    clips.append(dict(f=f, g=g, d=dn, ch=ch, bpm=bpm, q=q, root=root, energy=v[:, [4, 5, 18, 19, 20, 21, 15]].mean(),
        up=head_up.min(), upm=head_up.mean(), face=(facing > .2).mean(), travel=np.abs(root[:, [0, 2]] - root[:, [0, 2]].mean(0)).max(), low=root[:, 1].min(),
        jerk=jerk, shift=(shift + FPB // 2) % FPB - FPB // 2, depth=prof.min() / prof.mean(), P=P))
print(len(clips), "clips")
ok = [c for c in clips if c["up"] > .72 and c["face"] > .72 and c["travel"] < .75 and c["low"] > .62 and c["jerk"] < .10 * (24 / FPB)**3]
print(len(ok), "upright, camera-facing, on the mark:", collections.Counter(c["g"] for c in ok))
# best variants per genre: beat clarity, one per choreography
pick = []
for g in GEN:
    best = {}
    for c in ok:
        if c["g"] != g: continue
        s = -c["depth"] * 1.2 - c["travel"] * .6 - c["jerk"] * 5 * (FPB / 24)**3 + .25 * c["energy"]
        k = (c["d"], c["ch"]); c["score"] = s
        if k not in best or s > best[k]["score"]: best[k] = c
    pick += sorted(best.values(), key=lambda c: -c["score"])[:7]
e = np.array([c["energy"] for c in pick]); lo, hi = np.percentile(e, [5, 95])
buf = struct.pack("<4sIII", b"ONMV", 1, len(pick), FPB)
for c in pick:
    en = int(np.clip((c["energy"] - lo) / (hi - lo), 0, 1) * 255)
    q = np.roll(c["q"], -c["shift"], axis=0) if 0 else c["q"]
    buf += struct.pack("<BBHI", GEN.index(c["g"]), en, c["bpm"], len(q))
    buf += np.concatenate([np.round(np.clip(c["root"], -3.9, 3.9) * 8192).astype("<i2"), np.round(q.reshape(len(q), -1) * 32767).astype("<i2")], 1).astype("<i2").tobytes()
open(out, "wb").write(buf)
print(len(pick), "moves,", len(buf) // 1024, "KB", collections.Counter(c["g"] for c in pick), "beat offsets", sorted(c["shift"] for c in pick))
if len(sys.argv) > 3: np.savez(sys.argv[3], q=np.array([c["q"] for c in pick]), root=np.array([c["root"] for c in pick]), P=np.array([c["P"] for c in pick]), g=np.array([c["g"] for c in pick]), e=e)
