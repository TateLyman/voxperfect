"""Bakes occlusion, builds a light LOD, retargets to the mocap skeleton and packs dancer.bin.
usage: pack_dancer.py <dancer.npz> <out.bin>

Layout (little endian)
  'ONDA' u32 version u32 bones u32 parts u32 verts u32 indices  f32 lo[3] f32 hi[3] f32 sole_y
  bones: i32 parent, i32 mocap_joint(-1), f32 rest[3], f32 align_quat[4]
  parts (LOD0 then LOD1): u32 slot, u32 first_index, u32 index_count
  verts: u16 pos[3], u16 loose | i16 normal[3], i16 slot*4096+occlusion | u8 joints[4] | u8 weights[4]   (24 bytes)
  indices: u32
"""
import sys, struct, numpy as np, fast_simplification, trimesh
from scipy.spatial import cKDTree
from scipy.spatial.transform import Rotation as R
d = np.load(sys.argv[1]); names = [str(x) for x in d["names"]]; bones = [str(b) for b in d["bones"]]
SLOT = dict(head=0, handL=0, handR=0, hair=1, tail=1, jacket=2, pants=3, shoeL=4, shoeR=4, phones=5, tie=5, visor=6)
allv = np.concatenate([d[n + "_v"] for n in names]); o = 0; af = []
for n in names: af.append(d[n + "_f"] + o); o += len(d[n + "_v"])
scene = trimesh.Trimesh(allv, np.concatenate(af), process=False)
from trimesh.ray.ray_pyembree import RayMeshIntersector
ray = RayMeshIntersector(scene)
rng = np.random.default_rng(0); K = 48
z = 1 - 2 * (np.arange(K) + .5) / K; ph = np.arange(K) * 2.39996; rr = np.sqrt(1 - z * z); sph = np.stack([rr * np.cos(ph), rr * np.sin(ph), z], 1)
def ao(v, n):
    hit = np.zeros(len(v)); wt = np.zeros(len(v))
    for s in sph:
        dd = n + s * .98; dd /= np.linalg.norm(dd, axis=1, keepdims=True)
        _, ir, loc = ray.intersects_id(v + n * .0025, dd, multiple_hits=False, return_locations=True)
        dist = np.linalg.norm(loc - v[ir], axis=1); hit[ir] += np.exp(-dist / .16)
    return 1 - hit / K
lo, hi = allv.min(0) - .01, allv.max(0) + .01
V, I, P = [], [], []; vo = 0; io = 0
def pack(n, v, f, nn, w, l, occ):
    global vo, io
    top = np.argsort(-w, 1)[:, :4]; tw = np.take_along_axis(w, top, 1); tw = tw / tw.sum(1, keepdims=True)
    q = np.round(tw * 255).astype(int); q[:, 0] += 255 - q.sum(1)
    a = np.zeros(len(v), np.dtype([("p", "<u2", 4), ("n", "<i2", 4), ("j", "u1", 4), ("w", "u1", 4)]))
    a["p"][:, :3] = np.round((v - lo) / (hi - lo) * 65535); a["p"][:, 3] = np.round(np.clip(l, 0, 1) * 65535)
    a["n"][:, :3] = np.round(nn * 32767); a["n"][:, 3] = SLOT[n] * 4096 + np.round(np.clip(occ, 0, 1) * 4095)      # material slot in the high bits
    a["j"], a["w"] = top, q
    V.append(a.tobytes()); I.append((f + vo).astype("<u4").tobytes()); P.append((SLOT[n], io, f.size)); vo += len(v); io += f.size
parts = {n: (d[n + "_v"], d[n + "_f"], d[n + "_n"] / np.linalg.norm(d[n + "_n"], axis=1, keepdims=True), d[n + "_w"], d[n + "_l"]) for n in names}
occ = {n: ao(p[0], p[2]) for n, p in parts.items()}
for n in names: pack(n, *parts[n], occ[n])
for n in names:                                             # LOD1 for echoes, crews and reflections
    v, f, nn, w, l = parts[n]
    v2, f2 = fast_simplification.simplify(v.astype(np.float32), f.astype(np.int32), .80 if n not in ("visor", "tie") else .5, agg=5)
    i = cKDTree(v).query(v2)[1]; pack(n, v2.astype(float), f2, nn[i], w[i], l[i], occ[n][i])

MAP = dict(Hips=0, LeftUpLeg=1, RightUpLeg=2, Spine=3, LeftLeg=4, RightLeg=5, Spine1=6, LeftFoot=7, RightFoot=8, Spine2=9, LeftToeBase=10,
           RightToeBase=11, Neck=12, LeftShoulder=13, RightShoulder=14, Head=15, LeftArm=16, RightArm=17, LeftForeArm=18, RightForeArm=19, LeftHand=20, RightHand=21)
jr, tl = d["joints"], d["tails"]; B = b""
def align(b):
    s = 1 if b.startswith("Left") else -1
    base = b.replace("Left", "").replace("Right", "")
    want = dict(Shoulder=[s * .93, .30, -.12], Arm=[s, -.03, -.06], ForeArm=[s, .01, 0], Hand=[s, -.02, 0.]).get(base)
    if want is None: return R.identity()
    i = bones.index(b); child = {"Shoulder": "Arm", "Arm": "ForeArm", "ForeArm": "Hand", "Hand": "HandMiddle1"}[base]
    a = jr[bones.index(b.replace(base, child))] - jr[i]; a /= np.linalg.norm(a); w = np.array(want, float); w /= np.linalg.norm(w)
    c = np.cross(a, w); sn = np.linalg.norm(c); return R.from_rotvec(c / max(sn, 1e-9) * np.arctan2(sn, a @ w))
for i, b in enumerate(bones):
    B += struct.pack("<ii3f4f", int(d["parents"][i]), MAP.get(b, -1), *jr[i], *align(b).as_quat())
sole = min(parts["shoeL"][0][:, 1].min(), parts["shoeR"][0][:, 1].min())
hdr = struct.pack("<4sIIIII7f", b"ONDA", 1, len(bones), len(P), vo, io, *lo, *hi, sole)
open(sys.argv[2], "wb").write(hdr + B + b"".join(struct.pack("<III", *p) for p in P) + b"".join(V) + b"".join(I))
import json
hipsL = jr[bones.index("Hips"), 1] - sole; print("bones", len(bones), "verts", vo, "tris", io // 3, "hip height above sole", round(hipsL, 3), "sole", round(sole, 3))
print("ao", {n: round(float(occ[n].mean()), 2) for n in names}); print(list(enumerate(bones)))
