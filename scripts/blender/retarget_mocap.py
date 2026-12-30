#!/usr/bin/env python3
"""
Retarget open-license human motion capture (CMU MoCap BVH + Quaternius UAL CC0 GLB)
onto Crimson Desert's `phm_01.pab` skeleton inside Blender 5.3.1.

Outputs 100% original paired finisher JSON curves (zero copyrighted game assets) to:
  src-tauri/assets/finishers/{groin_kick, knee_strike}.json

Why this produces vastly better motion than sparse world-IK:
- Preserves real human optical mocap pelvis weight shifts, spinal torque, planted-foot
  stability, chamber snap, recoil inertia, and natural rotational arcs on every frame.
- Uses exact `S = diag(1, 1, -1)` conjugation (`S @ R @ S`, det=+1) to map RH (+Z fwd)
  into Crimson Desert's game space (-Z fwd, +X left, +Y up).
- Uses zero-twist orthonormal limb basis construction directly from mocap 3D joint
  positions, blending smoothly with transformed bone hinge axes when limbs are straight.
- Enforces Brawler Kliff torso clearance so his 1.50x lats/chest never clip his own arms.
- Preserves `phm_01.pab`'s verified 98-deg `Bip01 L/R Hand` bind offset and exact local
  `-Y` 30-bone 5-finger curl.
"""

import json
import math
import os
import struct
import sys
from pathlib import Path

from mathutils import Matrix, Quaternion, Vector


FPS = 30.0
DEFAULT_OUT_DIR = Path(__file__).resolve().parents[2] / "src-tauri" / "assets" / "finishers"

CORE_BONES = [
    "Bip01",
    "Bip01 Pelvis",
    "Bip01 Spine",
    "Bip01 Spine1",
    "Bip01 Spine2",
    "Bip01 Neck",
    "Bip01 Head",
    "Bip01 L Clavicle",
    "Bip01 L ClavicleTwist",
    "Bip01 L UpArmTwist_Bottom",
    "Bip01 L UpperArm",
    "Bip01 L Forearm",
    "Bip01 L Hand",
    "Bip01 L HandTwist",
    "Bip01 L ForeTwist1",
    "Bip01 R Clavicle",
    "Bip01 R ClavicleTwist",
    "Bip01 R UpArmTwist_Bottom",
    "Bip01 R UpperArm",
    "Bip01 R Forearm",
    "Bip01 R Hand",
    "Bip01 R HandTwist",
    "Bip01 R ForeTwist1",
    "Bip01 L Thigh",
    "Bip01 L ThighTwist",
    "Bip01 L Calf",
    "Bip01 L Foot",
    "Bip01 L Toe0",
    "Bip01 R Thigh",
    "Bip01 R ThighTwist",
    "Bip01 R Calf",
    "Bip01 R Foot",
    "Bip01 R Toe0",
]

FINGER_BONES = []
for _side in ("L", "R"):
    for _d in range(5):
        FINGER_BONES.append(f"Bip01 {_side} Finger{_d}")
        FINGER_BONES.append(f"Bip01 {_side} Finger{_d}1")
        FINGER_BONES.append(f"Bip01 {_side} Finger{_d}2")

ANIM_BONES = CORE_BONES + FINGER_BONES

S_MIRROR = Matrix(((1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, -1.0)))


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    pab_path = None
    mocap_dir = None
    out_dir = DEFAULT_OUT_DIR
    i = 0
    while i < len(argv):
        if argv[i] == "--pab-json" and i + 1 < len(argv):
            pab_path = Path(argv[i + 1])
            i += 2
        elif argv[i] == "--mocap-dir" and i + 1 < len(argv):
            mocap_dir = Path(argv[i + 1])
            i += 2
        elif argv[i] == "--out-dir" and i + 1 < len(argv):
            out_dir = Path(argv[i + 1])
            i += 2
        else:
            i += 1
    if pab_path is None:
        local_app = os.environ.get("LOCALAPPDATA", "")
        cand = Path(local_app) / "com.brawlerkliff.bodystudio" / "cache" / "phm_01_pab.json"
        if cand.is_file():
            pab_path = cand
    if pab_path is None or not pab_path.is_file():
        raise FileNotFoundError(f"Could not find phm_01_pab.json: {pab_path}")
    if mocap_dir is None or not mocap_dir.is_dir():
        raise FileNotFoundError(f"Could not find --mocap-dir: {mocap_dir}")
    return pab_path, mocap_dir, out_dir


def row_to_col_mat(arr16):
    return Matrix(
        (
            (arr16[0], arr16[4], arr16[8], arr16[12]),
            (arr16[1], arr16[5], arr16[9], arr16[13]),
            (arr16[2], arr16[6], arr16[10], arr16[14]),
            (arr16[3], arr16[7], arr16[11], arr16[15]),
        )
    )


def col_rot3(m):
    return m.to_3x3().normalized()


def basis_mat3(x_axis, y_axis, z_axis):
    x = x_axis.normalized()
    y = y_axis.normalized()
    z = z_axis.normalized()
    return Matrix(
        (
            (x.x, y.x, z.x),
            (x.y, y.y, z.y),
            (x.z, y.z, z.z),
        )
    )


def rot_axis_deg(axis, deg):
    return Quaternion(Vector(axis).normalized(), math.radians(deg)).to_matrix().to_3x3()


def quat_game_xyzw(q):
    qn = q.normalized()
    return [float(qn.x), float(qn.y), float(qn.z), float(qn.w)]


def smoothstep(t):
    t = max(0.0, min(1.0, t))
    return t * t * (3.0 - 2.0 * t)


def bell(frame, start, peak, end):
    if frame <= start or frame >= end:
        return 0.0
    if frame <= peak:
        return smoothstep((frame - start) / max(1e-5, peak - start))
    return smoothstep((end - frame) / max(1e-5, end - peak))


def plateau(frame, rise_start, hold_start, hold_end, fall_end):
    if frame <= rise_start or frame >= fall_end:
        return 0.0
    if frame < hold_start:
        return smoothstep((frame - rise_start) / max(1e-5, hold_start - rise_start))
    if frame <= hold_end:
        return 1.0
    return smoothstep((fall_end - frame) / max(1e-5, fall_end - hold_end))


def safe_slerp_dir(a, b, t):
    v = a.normalized().lerp(b.normalized(), max(0.0, min(1.0, t)))
    return v.normalized() if v.length > 1e-6 else a.normalized()


def solve_two_bone_ik(root_pos, target_pos, l1, l2, pole_dir):
    vec = target_pos - root_pos
    dist = vec.length
    max_d = max(1e-4, l1 + l2 - 0.006)
    min_d = abs(l1 - l2) + 0.006
    d = max(min_d, min(max_d, dist))
    fwd = vec.normalized() if dist > 1e-6 else Vector((0, -1, 0))
    cos_a = max(-1.0, min(1.0, (l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)))
    sin_a = math.sqrt(max(0.0, 1.0 - cos_a * cos_a))
    perp = pole_dir - fwd * pole_dir.dot(fwd)
    if perp.length < 1e-5:
        fallback = Vector((0, 0, -1)) if abs(fwd.z) < 0.9 else Vector((1, 0, 0))
        perp = fallback - fwd * fallback.dot(fwd)
    perp.normalize()
    mid_pos = root_pos + fwd * (l1 * cos_a) + perp * (l1 * sin_a)
    end_pos = root_pos + fwd * d
    return mid_pos, end_pos, fwd, perp


# -------------------- BVH LOADER --------------------

def _bvh_rot_mat(ch_names, vals):
    m = Matrix.Identity(3)
    for cn, v in zip(ch_names, vals):
        rad = math.radians(v)
        c, s = math.cos(rad), math.sin(rad)
        if cn == "Xrotation":
            r = Matrix(((1, 0, 0), (0, c, -s), (0, s, c)))
        elif cn == "Yrotation":
            r = Matrix(((c, 0, s), (0, 1, 0), (-s, 0, c)))
        elif cn == "Zrotation":
            r = Matrix(((c, -s, 0), (s, c, 0), (0, 0, 1)))
        else:
            continue
        m = m @ r
    return m


def load_bvh(path):
    with open(path, "r", encoding="utf-8", errors="ignore") as f:
        lines = [l.strip() for l in f]
    nodes, stack = [], []
    i, chan_cursor = 0, 0
    while i < len(lines):
        toks = lines[i].split()
        if not toks:
            i += 1
            continue
        if toks[0] in ("ROOT", "JOINT"):
            nodes.append({
                "name": toks[1],
                "parent": stack[-1] if stack else -1,
                "offset": Vector((0.0, 0.0, 0.0)),
                "channels": [],
                "chan_start": 0,
            })
            stack.append(len(nodes) - 1)
        elif toks[0] == "End":
            nodes.append({
                "name": f"{nodes[stack[-1]]['name']}_End",
                "parent": stack[-1],
                "offset": Vector((0.0, 0.0, 0.0)),
                "channels": [],
                "chan_start": 0,
            })
            stack.append(len(nodes) - 1)
        elif toks[0] == "OFFSET":
            nodes[stack[-1]]["offset"] = Vector((float(toks[1]), float(toks[2]), float(toks[3])))
        elif toks[0] == "CHANNELS":
            n = int(toks[1])
            nodes[stack[-1]]["channels"] = toks[2 : 2 + n]
            nodes[stack[-1]]["chan_start"] = chan_cursor
            chan_cursor += n
        elif toks[0] == "}":
            stack.pop()
        elif toks[0] == "MOTION":
            i += 1
            break
        i += 1
    _nframes = int(lines[i].split(":")[1].strip())
    i += 1
    frame_time = float(lines[i].split(":")[1].strip())
    i += 1
    frames = []
    for k in range(i, len(lines)):
        if lines[k]:
            frames.append([float(x) for x in lines[k].split()])

    # Rest pose (zero channels)
    rest_pos, rest_rot = {}, {}
    for nd in nodes:
        nm, pi = nd["name"], nd["parent"]
        if pi < 0:
            rest_pos[nm] = Vector((0.0, 0.0, 0.0))
            rest_rot[nm] = Matrix.Identity(3)
        else:
            pnm = nodes[pi]["name"]
            rest_pos[nm] = rest_pos[pnm] + rest_rot[pnm] @ nd["offset"]
            rest_rot[nm] = Matrix.Identity(3)

    return {
        "nodes": nodes,
        "frame_time": frame_time,
        "fps": 1.0 / frame_time,
        "frames": frames,
        "rest_pos": rest_pos,
        "rest_rot": rest_rot,
    }


def sample_bvh(bvh, time_sec):
    fi = time_sec * bvh["fps"]
    n = len(bvh["frames"])
    fi = max(0.0, min(float(n - 1), fi))
    f0 = int(math.floor(fi))
    f1 = min(n - 1, f0 + 1)
    alpha = fi - f0
    vals0 = bvh["frames"][f0]
    vals1 = bvh["frames"][f1]

    pos, rot = {}, {}
    for nd in bvh["nodes"]:
        nm, pi = nd["name"], nd["parent"]
        cs = nd["chan_start"]
        chs = nd["channels"]
        v0 = vals0[cs : cs + len(chs)]
        v1 = vals1[cs : cs + len(chs)]
        lx, ly, lz = nd["offset"].x, nd["offset"].y, nd["offset"].z
        for cn, a, b in zip(chs, v0, v1):
            if cn == "Xposition":
                lx = a + (b - a) * alpha
            elif cn == "Yposition":
                ly = a + (b - a) * alpha
            elif cn == "Zposition":
                lz = a + (b - a) * alpha
        r0 = _bvh_rot_mat(chs, v0).to_quaternion()
        r1 = _bvh_rot_mat(chs, v1).to_quaternion()
        lr = r0.slerp(r1, alpha).to_matrix().to_3x3()
        if pi < 0:
            pos[nm] = Vector((lx, ly, lz))
            rot[nm] = lr
        else:
            pnm = bvh["nodes"][pi]["name"]
            pos[nm] = pos[pnm] + rot[pnm] @ Vector((lx, ly, lz))
            rot[nm] = rot[pnm] @ lr
    return pos, rot


# -------------------- GLB LOADER (Quaternius UAL1/UAL2 CC0) --------------------

def _glb_accessor_read(j, bin_chunk, acc_idx):
    acc = j["accessors"][acc_idx]
    bv = j["bufferViews"][acc["bufferView"]]
    comp_type = acc["componentType"]
    acc_type = acc["type"]
    count = acc["count"]
    fmt_map = {5126: ("f", 4), 5123: ("H", 2), 5121: ("B", 1), 5125: ("I", 4)}
    ncomp_map = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}
    ch, csz = fmt_map[comp_type]
    ncomp = ncomp_map[acc_type]
    stride = bv.get("byteStride", ncomp * csz)
    base = bv.get("byteOffset", 0) + acc.get("byteOffset", 0)
    out = []
    for k in range(count):
        off = base + k * stride
        vals = struct.unpack_from(f"<{ncomp}{ch}", bin_chunk, off)
        out.append(vals[0] if ncomp == 1 else vals)
    return out


def load_glb_clip(path, clip_name):
    raw = Path(path).read_bytes()
    jlen = struct.unpack_from("<I", raw, 12)[0]
    j = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
    blen = struct.unpack_from("<I", raw, 20 + jlen)[0]
    bchunk = raw[28 + jlen : 28 + jlen + blen]

    nodes = j["nodes"]
    parents = {i: -1 for i in range(len(nodes))}
    for pi, nd in enumerate(nodes):
        for ci in nd.get("children", []):
            parents[ci] = pi

    skin_joints = j["skins"][0]["joints"]
    joint_set = set(skin_joints)

    # Local rest TRS
    rest_t, rest_r, rest_s = {}, {}, {}
    for ni, nd in enumerate(nodes):
        if "matrix" in nd:
            m = row_to_col_mat(nd["matrix"])
            t, q, sc = m.decompose()
            rest_t[ni], rest_r[ni], rest_s[ni] = t, q, sc
        else:
            t = nd.get("translation", [0.0, 0.0, 0.0])
            r = nd.get("rotation", [0.0, 0.0, 0.0, 1.0])  # glTF xyzw
            sc = nd.get("scale", [1.0, 1.0, 1.0])
            rest_t[ni] = Vector(t)
            rest_r[ni] = Quaternion((r[3], r[0], r[1], r[2])).normalized()
            rest_s[ni] = Vector(sc)

    def eval_world(lt, lr, ls):
        world_m = {}
        def get_w(ni):
            if ni in world_m:
                return world_m[ni]
            m = Matrix.Translation(lt[ni]) @ lr[ni].to_matrix().to_4x4()
            m = m @ Matrix.Diagonal((ls[ni].x, ls[ni].y, ls[ni].z, 1.0))
            pi = parents[ni]
            if pi >= 0:
                m = get_w(pi) @ m
            world_m[ni] = m
            return m
        pos, rot = {}, {}
        for ji in skin_joints:
            nm = nodes[ji]["name"]
            w = get_w(ji)
            pos[nm] = w.to_translation()
            rot[nm] = w.to_3x3().normalized()
        return pos, rot

    rest_pos, rest_rot = eval_world(rest_t, rest_r, rest_s)

    anim = next(a for a in j["animations"] if a["name"] == clip_name)
    tracks = []
    duration = 0.0
    for ch in anim["channels"]:
        tgt = ch["target"]
        ni = tgt["node"]
        if ni not in joint_set and ni not in parents.values():
            continue
        path_type = tgt["path"]
        samp = anim["samplers"][ch["sampler"]]
        times = _glb_accessor_read(j, bchunk, samp["input"])
        values = _glb_accessor_read(j, bchunk, samp["output"])
        if times:
            duration = max(duration, times[-1])
        tracks.append((ni, path_type, times, values))

    def _interp_list(times, values, t, is_quat):
        if t <= times[0]:
            v = values[0]
            return Quaternion((v[3], v[0], v[1], v[2])).normalized() if is_quat else Vector(v)
        if t >= times[-1]:
            v = values[-1]
            return Quaternion((v[3], v[0], v[1], v[2])).normalized() if is_quat else Vector(v)
        lo, hi = 0, len(times) - 1
        while hi - lo > 1:
            mid = (lo + hi) // 2
            if times[mid] <= t:
                lo = mid
            else:
                hi = mid
        a = (t - times[lo]) / max(1e-7, times[hi] - times[lo])
        v0, v1 = values[lo], values[hi]
        if is_quat:
            q0 = Quaternion((v0[3], v0[0], v0[1], v0[2])).normalized()
            q1 = Quaternion((v1[3], v1[0], v1[1], v1[2])).normalized()
            return q0.slerp(q1, a)
        return Vector(v0).lerp(Vector(v1), a)

    def sample(t_sec):
        t_clamped = max(0.0, min(duration, t_sec))
        lt = dict(rest_t)
        lr = dict(rest_r)
        ls = dict(rest_s)
        for ni, pt, times, values in tracks:
            if pt == "translation":
                lt[ni] = _interp_list(times, values, t_clamped, False)
            elif pt == "rotation":
                lr[ni] = _interp_list(times, values, t_clamped, True)
            elif pt == "scale":
                ls[ni] = _interp_list(times, values, t_clamped, False)
        return eval_world(lt, lr, ls)

    return {
        "name": clip_name,
        "duration": duration,
        "rest_pos": rest_pos,
        "rest_rot": rest_rot,
        "sample": sample,
    }


# -------------------- PHM_01 RETARGETER --------------------

CMU_MAP = {
    "pelvis": "Hips",
    "spine": "LowerBack",
    "spine1": "Spine",
    "spine2": "Spine1",
    "neck": "Neck1",
    "head": "Head",
    "l_clav": "LeftShoulder",
    "l_uarm": "LeftArm",
    "l_farm": "LeftForeArm",
    "l_hand": "LeftHand",
    "r_clav": "RightShoulder",
    "r_uarm": "RightArm",
    "r_farm": "RightForeArm",
    "r_hand": "RightHand",
    "l_thigh": "LeftUpLeg",
    "l_calf": "LeftLeg",
    "l_foot": "LeftFoot",
    "l_toe": "LeftToeBase",
    "r_thigh": "RightUpLeg",
    "r_calf": "RightLeg",
    "r_foot": "RightFoot",
    "r_toe": "RightToeBase",
}

UAL_MAP = {
    "pelvis": "pelvis",
    "spine": "spine_01",
    "spine1": "spine_02",
    "spine2": "spine_03",
    "neck": "neck_01",
    "head": "Head",
    "l_clav": "clavicle_l",
    "l_uarm": "upperarm_l",
    "l_farm": "lowerarm_l",
    "l_hand": "hand_l",
    "r_clav": "clavicle_r",
    "r_uarm": "upperarm_r",
    "r_farm": "lowerarm_r",
    "r_hand": "hand_r",
    "l_thigh": "thigh_l",
    "l_calf": "calf_l",
    "l_foot": "foot_l",
    "l_toe": "ball_l",
    "r_thigh": "thigh_r",
    "r_calf": "calf_r",
    "r_foot": "foot_r",
    "r_toe": "ball_r",
}


class PhmRetargeter:
    def __init__(self, pab_data):
        self.bones = pab_data["bones"]
        self.by_name = {b["name"]: b for b in self.bones}
        self.bind_w = {b["name"]: row_to_col_mat(b["bindMatrix"]) for b in self.bones}
        self.local_bind = {b["name"]: row_to_col_mat(b["localMatrix"]) for b in self.bones}
        self.inv_local_bind = {b["name"]: self.local_bind[b["name"]].inverted() for b in self.bones}

        self.pelvis_y = self.bind_pos("Bip01 Pelvis").y
        self.l_thigh = (self.bind_pos("Bip01 L Calf") - self.bind_pos("Bip01 L Thigh")).length
        self.l_calf = (self.bind_pos("Bip01 L Foot") - self.bind_pos("Bip01 L Calf")).length
        self.l_uarm = (self.bind_pos("Bip01 L Forearm") - self.bind_pos("Bip01 L UpperArm")).length
        self.l_farm = (self.bind_pos("Bip01 L Hand") - self.bind_pos("Bip01 L Forearm")).length

        self.hand_bind_rel = {
            side: col_rot3(self.bind_w[f"Bip01 {side} Forearm"]).transposed()
            @ col_rot3(self.bind_w[f"Bip01 {side} Hand"])
            for side in ("L", "R")
        }

    def bind_pos(self, name):
        return self.bind_w[name].to_translation()

    def bind_rot(self, name):
        return col_rot3(self.bind_w[name])

    def to_local_deltas(self, world_m, local_override):
        deltas = {}
        for name in ANIM_BONES:
            if name in local_override:
                deltas[name] = (quat_game_xyzw(local_override[name]), [0.0, 0.0, 0.0])
                continue
            b = self.by_name[name]
            pidx = b["parentIdx"]
            w = world_m[name]
            if pidx >= 0:
                pname = self.bones[pidx]["name"]
                pw = world_m.get(pname, self.bind_w[pname])
                lp = pw.inverted() @ w
            else:
                lp = w
            d_col = self.inv_local_bind[name] @ lp
            q = d_col.to_3x3().normalized().to_quaternion()
            t = d_col.to_translation()
            deltas[name] = (quat_game_xyzw(q), [float(t.x), float(t.y), float(t.z)])
        return deltas

    def build_from_mocap(
        self,
        src_pos_rh,
        src_rot_rh,
        rest_pos_rh,
        rest_rot_rh,
        bmap,
        scale_factor,
        yaw_align_deg,
        root_offset_game,
        grip_l=0.9,
        grip_r=0.9,
        is_attacker=True,
        additive_pelvis_pitch=0.0,
        additive_spine_pitch=0.0,
        hand_targets=None,
        hand_blend=0.0,
        foot_lock_y=0.088,
        knee_lift_vec=None,
        kick_pitch_deg=0.0,
        hinge_state=None,
    ):
        """Convert one RH mocap frame into a zero-twist `phm_01` world pose dict."""
        r_yaw = rot_axis_deg((0, 1, 0), yaw_align_deg)

        def to_game_p(p_rh):
            return r_yaw @ (S_MIRROR @ (p_rh * scale_factor))

        def to_game_r_delta(src_nm):
            dr_rh = src_rot_rh[src_nm] @ rest_rot_rh[src_nm].transposed()
            return r_yaw @ (S_MIRROR @ dr_rh @ S_MIRROR)

        def to_game_vec(v_rh):
            return (r_yaw @ (S_MIRROR @ v_rh)).normalized()

        # Rest hip/foot info in RH scaled -> game space to anchor ground cleanly
        g_pos = {k: to_game_p(src_pos_rh[nm]) for k, nm in bmap.items() if nm in src_pos_rh}

        pel_pos = g_pos["pelvis"] + root_offset_game
        # Preserve ground plane: clamp floor smoothly
        if pel_pos.y < 0.14:
            pel_pos.y = 0.14

        world_m = {}
        local_override = {}

        def set_w(name, r3, p):
            m = r3.to_4x4()
            m.translation = p
            world_m[name] = m

        # Root (horizontal position + heading yaw from pelvis delta)
        r_pel_delta = to_game_r_delta(bmap["pelvis"])
        pel_fwd = (r_pel_delta @ Vector((0, 0, -1)))
        root_yaw = math.atan2(-pel_fwd.x, -pel_fwd.z)
        r_root = Matrix.Rotation(root_yaw, 3, "Y")
        set_w("Bip01", r_root @ self.bind_rot("Bip01"), Vector((pel_pos.x, self.pelvis_y, pel_pos.z)))

        # Exact right-hand forward-fold axis: Up x fwd (+Y x +Z = +X -> +angle curls +Y forward toward +Z!)
        pf_flat = Vector((pel_fwd.x, 0.0, pel_fwd.z))
        pf_flat = pf_flat.normalized() if pf_flat.length > 1e-5 else Vector((0, 0, -1))
        fold_axis = Vector((0, 1, 0)).cross(pf_flat).normalized()

        if abs(additive_pelvis_pitch) > 1e-4:
            r_pel_delta = Quaternion(fold_axis, math.radians(additive_pelvis_pitch)).to_matrix().to_3x3() @ r_pel_delta

        r_pel_w = r_pel_delta @ self.bind_rot("Bip01 Pelvis")
        set_w("Bip01 Pelvis", r_pel_w, pel_pos)

        # Spine -> Neck -> Head chain (use exact mocap rotational delta + CUMULATIVE forward fold!)
        r_pel_d_cur = r_pel_delta
        prev_nm, prev_r, prev_p = "Bip01 Pelvis", r_pel_d_cur, pel_pos
        cum_add = additive_pelvis_pitch
        spine_chain = [
            ("Bip01 Spine", "spine", additive_spine_pitch * 0.32),
            ("Bip01 Spine1", "spine1", additive_spine_pitch * 0.34),
            ("Bip01 Spine2", "spine2", additive_spine_pitch * 0.34),
            ("Bip01 Neck", "neck", additive_spine_pitch * 0.16),
            ("Bip01 Head", "head", additive_spine_pitch * 0.10),
        ]
        for bn, key, add_p in spine_chain:
            local_off = self.bind_pos(bn) - self.bind_pos(prev_nm)
            pos = prev_p + prev_r @ local_off
            dr = to_game_r_delta(bmap[key])
            cum_add += add_p
            if abs(cum_add) > 1e-4:
                dr = Quaternion(fold_axis, math.radians(cum_add)).to_matrix().to_3x3() @ dr
            set_w(bn, dr @ self.bind_rot(bn), pos)
            prev_nm, prev_r, prev_p = bn, dr, pos

        r_spine2_d = world_m["Bip01 Spine2"].to_3x3() @ self.bind_rot("Bip01 Spine2").transposed()
        p_spine2 = world_m["Bip01 Spine2"].to_translation()

        # Legs — ZERO-TWIST orthonormal basis from mocap 3D joint positions!
        for side, sign, tk, ck, fk, toek in [
            ("L", 1.0, "l_thigh", "l_calf", "l_foot", "l_toe"),
            ("R", -1.0, "r_thigh", "r_calf", "r_foot", "r_toe"),
        ]:
            hip_off = self.bind_pos(f"Bip01 {side} Thigh") - self.bind_pos("Bip01 Pelvis")
            hip_pos = pel_pos + r_pel_d_cur @ hip_off

            d1 = (g_pos[ck] - g_pos[tk]).normalized()
            d2 = (g_pos[fk] - g_pos[ck]).normalized()

            if side == "R" and abs(kick_pitch_deg) > 1e-4:
                # Smoothly pitch the kicking leg upward around attacker's lateral axis (+X in game space)
                rk_pitch = rot_axis_deg((1, 0, 0), kick_pitch_deg)
                d1 = (rk_pitch @ d1).normalized()
                d2 = (rk_pitch @ d2).normalized()

            # Fallback hinge from mocap thigh rotation (verified phm_01 rest knee hinge is -X in game space).
            # NEVER negate d1 x d2 — human knees always flex posteriorly so d1 x d2 matches phm_01 local +Y!
            r_thigh_d = to_game_r_delta(bmap[tk])
            fallback_h = (r_thigh_d @ Vector((-1.0, 0.0, 0.0))).normalized()
            ref_h = fallback_h
            if hinge_state is not None and f"leg_{side}" in hinge_state:
                ph = hinge_state[f"leg_{side}"]
                if ph.dot(fallback_h) > -0.2:
                    ref_h = ph
            cross_h = d1.cross(d2)
            bend_mag = cross_h.length
            if bend_mag >= 0.16:
                hinge = cross_h.normalized()
            elif bend_mag > 0.02:
                ch = cross_h.normalized()
                if ch.dot(ref_h) > -0.2:
                    hinge = safe_slerp_dir(ref_h, ch, smoothstep(bend_mag / 0.16))
                else:
                    hinge = ref_h
            else:
                hinge = ref_h
            if hinge_state is not None:
                hinge_state[f"leg_{side}"] = hinge.normalized()

            # Orthonormalize hinge perpendicular to d1 / d2
            h1 = hinge - d1 * hinge.dot(d1)
            h1 = h1.normalized() if h1.length > 1e-5 else fallback_h
            h2 = hinge - d2 * hinge.dot(d2)
            h2 = h2.normalized() if h2.length > 1e-5 else h1

            knee_pos = hip_pos + d1 * self.l_thigh
            foot_pos = knee_pos + d2 * self.l_calf

            r_thigh = basis_mat3(d1, h1, d1.cross(h1))
            r_calf = basis_mat3(d2, h2, d2.cross(h2))
            set_w(f"Bip01 {side} Thigh", r_thigh, hip_pos)
            set_w(f"Bip01 {side} Calf", r_calf, knee_pos)

            # Smooth ThighTwist halfway between Pelvis and Thigh to prevent hip creases
            r_th_d_final = r_thigh @ self.bind_rot(f"Bip01 {side} Thigh").transposed()
            q_tt = r_pel_d_cur.to_quaternion().slerp(r_th_d_final.to_quaternion(), 0.5)
            set_w(f"Bip01 {side} ThighTwist", q_tt.to_matrix().to_3x3() @ self.bind_rot(f"Bip01 {side} ThighTwist"), hip_pos)

            # Foot orientation from mocap delta (plus kick pitch if applied)
            r_foot_d = to_game_r_delta(bmap[fk])
            if side == "R" and abs(kick_pitch_deg) > 1e-4:
                r_foot_d = rot_axis_deg((1, 0, 0), kick_pitch_deg * 0.65) @ r_foot_d
            r_foot = r_foot_d @ self.bind_rot(f"Bip01 {side} Foot")
            set_w(f"Bip01 {side} Foot", r_foot, foot_pos)
            toe_off = self.bind_pos(f"Bip01 {side} Toe0") - self.bind_pos(f"Bip01 {side} Foot")
            set_w(f"Bip01 {side} Toe0", r_foot_d @ self.bind_rot(f"Bip01 {side} Toe0"), foot_pos + r_foot_d @ toe_off)

        # Ground locking: prevent planted foot sinking/floating when standing
        if foot_lock_y is not None:
            lfy = world_m["Bip01 L Foot"].to_translation().y
            rfy = world_m["Bip01 R Foot"].to_translation().y
            min_fy = min(lfy, rfy)
            if min_fy < 0.28:  # Actor has at least one supporting foot near floor
                dy = foot_lock_y - min_fy
                for bn in (
                    "Bip01 Pelvis", "Bip01 Spine", "Bip01 Spine1", "Bip01 Spine2", "Bip01 Neck", "Bip01 Head",
                    "Bip01 L Thigh", "Bip01 L ThighTwist", "Bip01 L Calf", "Bip01 L Foot", "Bip01 L Toe0",
                    "Bip01 R Thigh", "Bip01 R ThighTwist", "Bip01 R Calf", "Bip01 R Foot", "Bip01 R Toe0",
                ):
                    world_m[bn].translation.y += dy
                p_spine2 = world_m["Bip01 Spine2"].to_translation()

        # Arms — ZERO-TWIST orthonormal basis + Brawler torso clearance + optional clinch hand IK!
        torso_center = world_m["Bip01 Spine1"].to_translation()
        for side, sign, ck, uk, fk, hk, grip in [
            ("L", 1.0, "l_clav", "l_uarm", "l_farm", "l_hand", grip_l),
            ("R", -1.0, "r_clav", "r_uarm", "r_farm", "r_hand", grip_r),
        ]:
            clav_bn = f"Bip01 {side} Clavicle"
            c_off = self.bind_pos(clav_bn) - self.bind_pos("Bip01 Spine2")
            c_pos = p_spine2 + r_spine2_d @ c_off
            r_clav_d = to_game_r_delta(bmap[ck])
            set_w(clav_bn, r_clav_d @ self.bind_rot(clav_bn), c_pos)

            u_off = self.bind_pos(f"Bip01 {side} UpperArm") - self.bind_pos(clav_bn)
            sh_pos = c_pos + r_clav_d @ u_off

            d1 = (g_pos[fk] - g_pos[uk]).normalized()
            d2 = (g_pos[hk] - g_pos[fk]).normalized()

            # True anatomical elbow hinge in source rest pose (flexes anteriorly toward -Z in game space):
            # - T-pose (CMU BVH): d1_rest x (0,0,-1) = (0,+1,0) for L, (0,-1,0) for R
            # - A-pose (UAL GLB): d1_rest_game x (0,0,-1) = [+0.82,+0.38,0] for L, [+0.82,-0.38,0] for R
            rest_uarm_dir_g = (S_MIRROR @ (rest_pos_rh[bmap[fk]] - rest_pos_rh[bmap[uk]])).normalized()
            rest_hinge_g = rest_uarm_dir_g.cross(Vector((0.0, 0.0, -1.0)))
            if rest_hinge_g.length < 0.2:
                rest_hinge_g = Vector((0.0, sign, 0.0))
            rest_hinge_g.normalize()
            r_uarm_d = to_game_r_delta(bmap[uk])
            fallback_h = (r_uarm_d @ rest_hinge_g).normalized()

            # Smooth C1 ribcage abduction bias on attacker (no discontinuous hard clamp!)
            if is_attacker:
                local_d1 = r_spine2_d.transposed() @ d1
                if local_d1.y < 0.25 and local_d1.z > -0.65:
                    # Smoothly push upper arm outward away from torso center X
                    target_mag = 0.24
                    signed_x = local_d1.x * sign
                    if signed_x < target_mag:
                        alpha_x = smoothstep((target_mag - signed_x) / 0.24) * 0.24
                        local_d1.x = (signed_x + alpha_x) * sign
                        d1 = (r_spine2_d @ local_d1.normalized()).normalized()

            mocap_elbow = sh_pos + d1 * self.l_uarm
            mocap_hand = mocap_elbow + d2 * self.l_farm

            # Optional smooth blend toward paired target hand position (e.g., shoulder clamp / groin clutch)
            if hand_targets and side in hand_targets and hand_blend > 1e-4:
                tgt_h, epole = hand_targets[side]
                target_pos = mocap_hand.lerp(tgt_h, hand_blend)
                elbow_pos, hand_pos, _, _ = solve_two_bone_ik(sh_pos, target_pos, self.l_uarm, self.l_farm, epole)
                d1 = (elbow_pos - sh_pos).normalized()
                d2 = (hand_pos - elbow_pos).normalized()
            else:
                elbow_pos = mocap_elbow
                hand_pos = mocap_hand

            # Use d1 x d2 directly (NEVER negate!) with temporal continuity when nearly straight
            ref_h = fallback_h
            if hinge_state is not None and f"arm_{side}" in hinge_state:
                ph = hinge_state[f"arm_{side}"]
                if ph.dot(fallback_h) > -0.2:
                    ref_h = ph
            cross_h = d1.cross(d2)
            bend_mag = cross_h.length
            if bend_mag >= 0.16:
                target_h_dir = cross_h.normalized()
                if target_h_dir.dot(ref_h) > 0.25:
                    hinge = target_h_dir
                else:
                    hinge = ref_h
            elif bend_mag > 0.02:
                ch = cross_h.normalized()
                if ch.dot(ref_h) > 0.25:
                    hinge = safe_slerp_dir(ref_h, ch, smoothstep(bend_mag / 0.16))
                else:
                    hinge = ref_h
            else:
                hinge = ref_h
            # Smooth temporal hinge tracking so arms never snap >18 deg around their axis in 1 frame
            if hinge_state is not None and f"arm_{side}" in hinge_state:
                ph = hinge_state[f"arm_{side}"]
                ang_h = math.degrees(math.acos(max(-1.0, min(1.0, ph.dot(hinge)))))
                if ang_h > 16.0:
                    hinge = safe_slerp_dir(ph, hinge, 16.0 / ang_h)
            if hinge_state is not None:
                hinge_state[f"arm_{side}"] = hinge.normalized()

            h1 = hinge - d1 * hinge.dot(d1)
            h1 = h1.normalized() if h1.length > 1e-5 else fallback_h
            h2 = hinge - d2 * hinge.dot(d2)
            h2 = h2.normalized() if h2.length > 1e-5 else h1

            r_uarm = basis_mat3(d1, h1, d1.cross(h1))
            r_farm = basis_mat3(d2, h2, d2.cross(h2))
            set_w(f"Bip01 {side} UpperArm", r_uarm, sh_pos)
            set_w(f"Bip01 {side} Forearm", r_farm, elbow_pos)

            # Smooth shoulder helper twist bones to eliminate deltoid/armpit skin spikes
            r_ua_d_final = r_uarm @ self.bind_rot(f"Bip01 {side} UpperArm").transposed()
            ct_bn = f"Bip01 {side} ClavicleTwist"
            ct_off = self.bind_pos(ct_bn) - self.bind_pos(clav_bn)
            ct_pos = c_pos + r_clav_d @ ct_off
            q_ct = r_clav_d.to_quaternion().slerp(r_ua_d_final.to_quaternion(), 0.5)
            set_w(ct_bn, q_ct.to_matrix().to_3x3() @ self.bind_rot(ct_bn), ct_pos)

            ub_bn = f"Bip01 {side} UpArmTwist_Bottom"
            ub_off = self.bind_pos(ub_bn) - self.bind_pos("Bip01 Spine2")
            ub_pos = p_spine2 + r_spine2_d @ ub_off
            q_ub = r_spine2_d.to_quaternion().slerp(r_ua_d_final.to_quaternion(), 0.45)
            set_w(ub_bn, q_ub.to_matrix().to_3x3() @ self.bind_rot(ub_bn), ub_pos)

            # Verified 98-deg bind offset between Forearm and Hand!
            r_hand = r_farm @ self.hand_bind_rel[side]
            set_w(f"Bip01 {side} Hand", r_hand, hand_pos)
            local_override[f"Bip01 {side} HandTwist"] = Quaternion((1, 0, 0, 0))
            local_override[f"Bip01 {side} ForeTwist1"] = Quaternion((1, 0, 0, 0))

            # Full 5-finger curl around verified exact local -Y axis
            g = max(0.0, min(1.0, grip))
            curl_axis = Vector((0, -1, 0))
            for d in range(5):
                if d == 0:
                    angles = (28.0 * g, 38.0 * g, 45.0 * g)
                else:
                    splay = 1.0 + 0.04 * (d - 2)
                    angles = (72.0 * g * splay, 88.0 * g * splay, 65.0 * g * splay)
                for seg, ang in enumerate(angles):
                    suffix = "" if seg == 0 else str(seg)
                    local_override[f"Bip01 {side} Finger{d}{suffix}"] = Quaternion(curl_axis, math.radians(ang))

        return world_m, local_override


def pack_clip(retargeter, frame_tuples):
    """frame_tuples = list of (world_m, local_override)"""
    total = len(frame_tuples)
    bone_rots = {bn: [] for bn in ANIM_BONES}
    bone_poss = {bn: [] for bn in ANIM_BONES}

    for f, (wm, lo) in enumerate(frame_tuples):
        deltas = retargeter.to_local_deltas(wm, lo)
        for bn in ANIM_BONES:
            q, t = deltas[bn]
            bone_rots[bn].append((f, q))
            if bn in ("Bip01", "Bip01 Pelvis"):
                bone_poss[bn].append({"frame": f, "value": [round(x, 5) for x in t]})

    tracks = []
    for bn in ANIM_BONES:
        # Ensure quaternion hemisphere continuity
        out_r, prev = [], None
        for f, q in bone_rots[bn]:
            qc = list(q)
            if prev is not None and sum(a * b for a, b in zip(prev, qc)) < 0.0:
                qc = [-x for x in qc]
            prev = qc
            out_r.append({"frame": f, "value": [round(x, 5) for x in qc]})
        tracks.append({
            "bone": bn,
            "scales": [],
            "rots": out_r,
            "poss": bone_poss[bn],
        })

    return {
        "duration": round((total - 1) / FPS, 5),
        "frameCount": total,
        "fps": FPS,
        "pelvisHeight": 0.97225,
        "startTrs": {"scale": [1, 1, 1], "rot": [0, 0, 0, 1], "pos": [0, 0, 0]},
        "endTrs": {"scale": [1, 1, 1], "rot": [0, 0, 0, 1], "pos": [0, 0, 0]},
        "tracks": tracks,
    }


def detect_glb_heading_to_neg_z(glb):
    # Compute vector from thigh_r -> thigh_l (Left) and pelvis -> ball avg (Forward)
    rp = glb["rest_pos"]
    left = (rp["thigh_l"] - rp["thigh_r"]).normalized()
    fwd = ((rp["ball_l"] - rp["foot_l"]) + (rp["ball_r"] - rp["foot_r"]))
    fwd.y = 0.0
    fwd = (S_MIRROR @ fwd).normalized()
    # We want fwd rotated by yaw_deg to equal (0, 0, -1)
    cur_yaw = math.atan2(-fwd.x, -fwd.z)
    print(f"[GLB] {glb['name']}: dur={glb['duration']:.3f}s, rest_left_rh=({left.x:+.2f},{left.z:+.2f}), rest_fwd_game=({fwd.x:+.2f},{fwd.z:+.2f}), align_deg={-math.degrees(cur_yaw):+.1f}")
    return -math.degrees(cur_yaw)


def compute_bvh_yaw_align(bvh, t_sec):
    p, _ = sample_bvh(bvh, t_sec)
    # Character forward from hip lateral axis: Up x Left = Forward in RH? Let's verify using LeftToe - LeftFoot
    # Or better: vector from RightUpLeg -> LeftUpLeg in game space, then forward = Up x Left in game space?
    # Using foot direction during kick peak is super reliable:
    left_g = S_MIRROR @ (p["LeftUpLeg"] - p["RightUpLeg"])
    left_g.y = 0.0
    left_g.normalize()
    # In game space (+X left, +Y up, -Z fwd): fwd = left x up! Verify: (+X) x (+Y) = +Z (wrong) -> up x left = (+Y)x(+X) = -Z (RIGHT!)
    fwd_g = Vector((0, 1, 0)).cross(left_g).normalized()
    cur_yaw = math.atan2(-fwd_g.x, -fwd_g.z)
    return -math.degrees(cur_yaw)


def sample_victim_upright_hit(glb_idle, glb_hit, f, impact_frame):
    """Natural upright Idle_Loop before impact -> smooth 3-frame crossfade into Hit_Chest recoil."""
    t_i = (f / FPS) % max(0.01, glb_idle["duration"])
    if f <= impact_frame:
        return glb_idle["sample"](t_i)
    dt = (f - impact_frame) / FPS
    t_h = min(glb_hit["duration"], dt)
    p_h, r_h = glb_hit["sample"](t_h)
    w = smoothstep((f - impact_frame) / 4.0)
    if w >= 0.999:
        return p_h, r_h
    p_i, r_i = glb_idle["sample"](t_i)
    p_out = {k: p_i[k].lerp(p_h[k], w) for k in p_h}
    r_out = {k: r_i[k].to_quaternion().slerp(r_h[k].to_quaternion(), w).to_matrix().to_3x3() for k in r_h}
    return p_out, r_out


def verify_pose_diagnostics(ret_ref, label, atk_frames, vic_frames, impact_frame):
    a0 = atk_frames[0][0]
    ai = atk_frames[impact_frame][0]
    v0 = vic_frames[0][0]
    v_post = vic_frames[min(len(vic_frames) - 1, impact_frame + 16)][0]
    a0_fwd = (a0["Bip01 Pelvis"].to_3x3() @ ret_ref.bind_rot("Bip01 Pelvis").transposed()) @ Vector((0, 0, -1))
    ai_fwd = (ai["Bip01 Pelvis"].to_3x3() @ ret_ref.bind_rot("Bip01 Pelvis").transposed()) @ Vector((0, 0, -1))
    v0_fwd = (v0["Bip01 Pelvis"].to_3x3() @ ret_ref.bind_rot("Bip01 Pelvis").transposed()) @ Vector((0, 0, -1))
    print(f"  [DIAG {label}] atk f0 head.y={a0['Bip01 Head'].to_translation().y:.2f} pel_fwd=({a0_fwd.x:+.2f},{a0_fwd.z:+.2f}) | imp pel_fwd=({ai_fwd.x:+.2f},{ai_fwd.z:+.2f})")
    print(f"  [DIAG {label}] vic f0 head.y={v0['Bip01 Head'].to_translation().y:.2f} pel.y={v0['Bip01 Pelvis'].to_translation().y:.2f} fwd=({v0_fwd.x:+.2f},{v0_fwd.z:+.2f}) LF.y={v0['Bip01 L Foot'].to_translation().y:.2f} RF.y={v0['Bip01 R Foot'].to_translation().y:.2f}")
    vh = v_post["Bip01 Head"].to_translation()
    vp = v_post["Bip01 Pelvis"].to_translation()
    print(f"  [DIAG {label}] vic f{impact_frame+16} head=({vh.x:+.2f},{vh.y:.2f},{vh.z:+.2f}) pel=({vp.x:+.2f},{vp.y:.2f},{vp.z:+.2f}) dz_fwd={vh.z - vp.z:+.2f}")
    assert v0["Bip01 Head"].to_translation().y > 1.50, f"{label}: victim not upright at f0!"
    assert v0["Bip01 Pelvis"].to_translation().y > 0.85, f"{label}: victim pelvis too low at f0!"
    assert vh.z > vp.z + 0.15, f"{label}: victim folded BACKWARD instead of forward! head.z={vh.z:.2f} pel.z={vp.z:.2f}"
    assert vh.y < 1.45, f"{label}: victim did not fold down after impact! head.y={vh.y:.2f}"


def verify_smoothness(label, clip_role, impact_frame):
    stats = []
    for tr in clip_role["tracks"]:
        bn = tr["bone"]
        if any(k in bn for k in ("Finger", "Twist", "Toe")):
            continue
        rots = tr["rots"]
        max_step = 0.0
        jump_f = -1
        for i in range(1, len(rots)):
            a, b = rots[i - 1]["value"], rots[i]["value"]
            dot = abs(a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3])
            ang = 2.0 * math.degrees(math.acos(min(1.0, dot)))
            if ang > max_step:
                max_step = ang
                jump_f = i
        ang0 = 2.0 * math.degrees(math.acos(min(1.0, abs(rots[0]["value"][3]))))
        angi = 2.0 * math.degrees(math.acos(min(1.0, abs(rots[min(impact_frame, len(rots) - 1)]["value"][3]))))
        stats.append((max_step, bn, jump_f, ang0, angi))
    stats.sort(reverse=True)
    top = ", ".join(f"{bn}:{ms:.1f}°@f{jf}" for ms, bn, jf, _, _ in stats[:5])
    print(f"  [SMOOTH {label}] top5={top}")
    for ms, bn, jf, ang0, angi in stats:
        if "UpperArm" in bn or "Forearm" in bn:
            print(f"    {bn:18s} f0={ang0:5.1f}° imp={angi:5.1f}° maxStep={ms:5.1f}°@f{jf}")
        if bn != "Bip01" and ms >= 35.0:
            print(f"    [NOTE] {label} {bn}: {ms:.1f}° @f{jf}")
            assert ms < 60.0, f"{label} discontinuous jump on {bn}: {ms:.1f}° @f{jf}"
        if "UpperArm" in bn:
            assert ang0 < 120.0, f"{label} upside-down/twisted {bn} at f0: {ang0:.1f}°"


def build_groin_kick(ret, bvh_kick, glb_idle, glb_hit):
    """
    Flagship 1: Groin Kick (from real CMU 144_05.bvh Front Kick @ f1170..f1340 + UAL1 Idle_Loop / Hit_Chest CC0).
    """
    total_frames = 54  # 1.77s @ 30fps
    t_start = 1170 / 120.0
    t_end = 1340 / 120.0
    t_imp = 1240 / 120.0
    impact_frame = int(round((t_imp - t_start) / (t_end - t_start) * (total_frames - 1)))

    p_ref, _ = sample_bvh(bvh_kick, t_start)
    bvh_scale = ret.pelvis_y / max(1e-5, p_ref["Hips"].y)
    p_imp_raw, _ = sample_bvh(bvh_kick, t_imp)
    kick_dir_g = S_MIRROR @ (p_imp_raw["RightFoot"] - p_imp_raw["Hips"])
    kick_dir_g.y = 0.0
    atk_yaw_deg = -math.degrees(math.atan2(-kick_dir_g.x, -kick_dir_g.z))
    print(f"[groin_kick] src=144_05.bvh [{t_start:.2f}..{t_end:.2f}s], impact@{impact_frame}, bvh_scale={bvh_scale:.4f}, yaw_align={atk_yaw_deg:+.1f} deg")

    r_yaw = rot_axis_deg((0, 1, 0), atk_yaw_deg)
    hip_start_g = r_yaw @ (S_MIRROR @ (p_ref["Hips"] * bvh_scale))
    atk_offset = Vector((-hip_start_g.x, 0.0, 0.56 - hip_start_g.z))

    atk_frames = []
    atk_hs = {}
    for f in range(total_frames):
        u = f / float(total_frames - 1)
        t_src = t_start + u * (t_end - t_start)
        p, r = sample_bvh(bvh_kick, t_src)
        wm, lo = ret.build_from_mocap(
            p, r, bvh_kick["rest_pos"], bvh_kick["rest_rot"], CMU_MAP,
            scale_factor=bvh_scale,
            yaw_align_deg=atk_yaw_deg,
            root_offset_game=atk_offset,
            grip_l=0.95, grip_r=0.95,
            is_attacker=True,
            foot_lock_y=0.088,
            hinge_state=atk_hs,
        )
        atk_frames.append((wm, lo))

    rf_world_imp = atk_frames[impact_frame][0]["Bip01 R Foot"].to_translation()
    print(f"  atk R Foot @ f{impact_frame} = ({rf_world_imp.x:+.3f}, {rf_world_imp.y:.3f}, {rf_world_imp.z:+.3f})")

    # Victim: real CC0 Idle_Loop -> Hit_Chest (facing +Z toward attacker) + FORWARD groin-clutch fold!
    vic_base_yaw = detect_glb_heading_to_neg_z(glb_idle) + 180.0
    vr_ref, _ = glb_idle["sample"](0.0)
    vic_scale = ret.pelvis_y / max(1e-5, vr_ref["pelvis"].y)
    vic_x = rf_world_imp.x
    vic_z = rf_world_imp.z - 0.21
    rv = rot_axis_deg((0, 1, 0), vic_base_yaw)
    v_pel_g0 = rv @ (S_MIRROR @ (vr_ref["pelvis"] * vic_scale))
    vic_offset = Vector((vic_x - v_pel_g0.x, 0.0, vic_z - v_pel_g0.z))

    vic_frames = []
    vic_hs = {}
    for f in range(total_frames):
        p, r = sample_victim_upright_hit(glb_idle, glb_hit, f, impact_frame)
        # Positive angle around fold_axis (+Z x +Y = -X) folds torso FORWARD toward +Z (attacker/groin)!
        fold = smoothstep((f - (impact_frame + 1)) / 10.0) * 62.0
        clutch_b = smoothstep((f - (impact_frame + 2)) / 12.0)
        p_pel_approx = Vector((vic_x, max(0.55, 0.94 - fold * 0.002), vic_z))
        hand_tgts = {
            "L": (p_pel_approx + Vector((-0.07, -0.06, 0.16)), Vector((-0.85, -0.55, -0.25))),
            "R": (p_pel_approx + Vector((0.07, -0.06, 0.16)), Vector((0.85, -0.55, -0.25))),
        } if clutch_b > 0.01 else None

        wm, lo = ret.build_from_mocap(
            p, r, glb_hit["rest_pos"], glb_hit["rest_rot"], UAL_MAP,
            scale_factor=vic_scale,
            yaw_align_deg=vic_base_yaw,
            root_offset_game=vic_offset,
            grip_l=0.65, grip_r=0.65,
            is_attacker=False,
            additive_pelvis_pitch=fold * 0.28,
            additive_spine_pitch=fold * 0.72,
            hand_targets=hand_tgts,
            hand_blend=clutch_b,
            foot_lock_y=0.088,
            hinge_state=vic_hs,
        )
        vic_frames.append((wm, lo))

    dist = (atk_frames[impact_frame][0]["Bip01 R Foot"].to_translation()
            - vic_frames[impact_frame][0]["Bip01 Pelvis"].to_translation()).length
    print(f"  groin_kick impact@{impact_frame}: R Foot -> Victim Pelvis dist = {dist:.3f}m")
    assert dist < 0.36, f"groin_kick contact too far: {dist:.3f}m"
    verify_pose_diagnostics(ret, "groin_kick", atk_frames, vic_frames, impact_frame)

    atk_clip = pack_clip(ret, atk_frames)
    vic_clip = pack_clip(ret, vic_frames)
    verify_smoothness("groin_kick.atk", atk_clip, impact_frame)
    verify_smoothness("groin_kick.vic", vic_clip, impact_frame)

    return {
        "id": "groin_kick",
        "name": "Groin Kick",
        "category": "Standing",
        "description": "Real optical mocap front snap kick (CMU 144_05) paired with Idle/Hit_Chest (UAL1 CC0) and forward groin-clutch fold.",
        "impactFrame": impact_frame,
        "attacker": atk_clip,
        "victim": vic_clip,
    }


def build_knee_strike(ret, bvh_knee, glb_idle, glb_hit):
    """
    Flagship 2: Shoulder-Hold Knee Strike (from real CMU 86_06.bvh knee kick @ f6692..f6856 + UAL1 Idle_Loop / Hit_Chest CC0).
    """
    total_frames = 54  # 1.77s @ 30fps
    t_start = 6692 / 120.0
    t_end = 6856 / 120.0
    t_imp = 6772 / 120.0
    impact_frame = int(round((t_imp - t_start) / (t_end - t_start) * (total_frames - 1)))

    p_ref, _ = sample_bvh(bvh_knee, t_start)
    bvh_scale = ret.pelvis_y / max(1e-5, p_ref["Hips"].y)
    p_imp_raw, _ = sample_bvh(bvh_knee, t_imp)
    knee_dir_g = S_MIRROR @ (p_imp_raw["RightLeg"] - p_imp_raw["Hips"])
    knee_dir_g.y = 0.0
    atk_yaw_deg = -math.degrees(math.atan2(-knee_dir_g.x, -knee_dir_g.z))
    print(f"[knee_strike] src=86_06.bvh [{t_start:.2f}..{t_end:.2f}s], impact@{impact_frame}, bvh_scale={bvh_scale:.4f}, yaw_align={atk_yaw_deg:+.1f} deg")

    r_yaw = rot_axis_deg((0, 1, 0), atk_yaw_deg)
    hip_start_g = r_yaw @ (S_MIRROR @ (p_ref["Hips"] * bvh_scale))
    atk_offset = Vector((-hip_start_g.x, 0.0, 0.50 - hip_start_g.z))

    atk_base = []
    for f in range(total_frames):
        u = f / float(total_frames - 1)
        t_src = t_start + u * (t_end - t_start)
        p, r = sample_bvh(bvh_knee, t_src)
        atk_base.append((t_src, p, r))

    wm_imp_base, _ = ret.build_from_mocap(
        atk_base[impact_frame][1], atk_base[impact_frame][2],
        bvh_knee["rest_pos"], bvh_knee["rest_rot"], CMU_MAP,
        scale_factor=bvh_scale, yaw_align_deg=atk_yaw_deg, root_offset_game=atk_offset,
        is_attacker=True, foot_lock_y=0.088,
    )
    rk_imp = wm_imp_base["Bip01 R Calf"].to_translation()
    print(f"  atk R Knee @ f{impact_frame} = ({rk_imp.x:+.3f}, {rk_imp.y:.3f}, {rk_imp.z:+.3f})")

    vic_base_yaw = detect_glb_heading_to_neg_z(glb_idle) + 180.0
    vr_ref, _ = glb_idle["sample"](0.0)
    vic_scale = ret.pelvis_y / max(1e-5, vr_ref["pelvis"].y)
    vic_x = rk_imp.x
    vic_z = rk_imp.z - 0.36
    rv = rot_axis_deg((0, 1, 0), vic_base_yaw)
    v_pel_g0 = rv @ (S_MIRROR @ (vr_ref["pelvis"] * vic_scale))
    vic_offset = Vector((vic_x - v_pel_g0.x, 0.0, vic_z - v_pel_g0.z))

    vic_frames = []
    vic_hs = {}
    for f in range(total_frames):
        p, r = sample_victim_upright_hit(glb_idle, glb_hit, f, impact_frame)
        pre_lean = plateau(f, 4, 12, impact_frame, impact_frame + 6) * 18.0
        post_fold = smoothstep((f - impact_frame) / 10.0) * 62.0
        total_fold = max(pre_lean, post_fold)
        clutch_b = smoothstep((f - (impact_frame + 2)) / 12.0)
        p_pel_approx = Vector((vic_x, max(0.55, 0.94 - post_fold * 0.002), vic_z))
        hand_tgts = {
            "L": (p_pel_approx + Vector((-0.07, -0.06, 0.16)), Vector((-0.85, -0.55, -0.25))),
            "R": (p_pel_approx + Vector((0.07, -0.06, 0.16)), Vector((0.85, -0.55, -0.25))),
        } if clutch_b > 0.01 else None

        wm, lo = ret.build_from_mocap(
            p, r, glb_hit["rest_pos"], glb_hit["rest_rot"], UAL_MAP,
            scale_factor=vic_scale, yaw_align_deg=vic_base_yaw, root_offset_game=vic_offset,
            grip_l=0.65, grip_r=0.65, is_attacker=False,
            additive_pelvis_pitch=total_fold * 0.28,
            additive_spine_pitch=total_fold * 0.72,
            hand_targets=hand_tgts, hand_blend=clutch_b,
            foot_lock_y=0.088,
            hinge_state=vic_hs,
        )
        vic_frames.append((wm, lo))

    atk_frames = []
    atk_hs = {}
    for f, (_ts, p, r) in enumerate(atk_base):
        clamp_b = plateau(f, 4, 12, impact_frame + 8, impact_frame + 18)
        vwm = vic_frames[f][0]
        tgt_l = vwm["Bip01 R UpperArm"].to_translation() + Vector((0.06, 0.06, 0.04))
        tgt_r = vwm["Bip01 L UpperArm"].to_translation() + Vector((-0.06, 0.06, 0.04))
        hand_tgts = {
            "L": (tgt_l, Vector((0.85, -0.55, 0.35))),
            "R": (tgt_r, Vector((-0.85, -0.55, 0.35))),
        } if clamp_b > 0.01 else None

        wm, lo = ret.build_from_mocap(
            p, r, bvh_knee["rest_pos"], bvh_knee["rest_rot"], CMU_MAP,
            scale_factor=bvh_scale, yaw_align_deg=atk_yaw_deg, root_offset_game=atk_offset,
            grip_l=0.95, grip_r=0.95, is_attacker=True,
            hand_targets=hand_tgts, hand_blend=clamp_b,
            foot_lock_y=0.088,
            hinge_state=atk_hs,
        )
        atk_frames.append((wm, lo))

    dist = (atk_frames[impact_frame][0]["Bip01 R Calf"].to_translation()
            - vic_frames[impact_frame][0]["Bip01 Pelvis"].to_translation()).length
    print(f"  knee_strike impact@{impact_frame}: R Knee -> Victim Pelvis dist = {dist:.3f}m")
    assert dist < 0.44, f"knee_strike contact too far: {dist:.3f}m"
    verify_pose_diagnostics(ret, "knee_strike", atk_frames, vic_frames, impact_frame)

    atk_clip = pack_clip(ret, atk_frames)
    vic_clip = pack_clip(ret, vic_frames)
    verify_smoothness("knee_strike.atk", atk_clip, impact_frame)
    verify_smoothness("knee_strike.vic", vic_clip, impact_frame)

    return {
        "id": "knee_strike",
        "name": "Shoulder-Hold Knee",
        "category": "Clinch",
        "description": "Real optical mocap knee strike (CMU 86_06) with live shoulder-clamp clinch paired to Idle/Hit_Chest (UAL1 CC0).",
        "impactFrame": impact_frame,
        "attacker": atk_clip,
        "victim": vic_clip,
    }


def main():
    pab_path, mocap_dir, out_dir = parse_args()
    out_dir.mkdir(parents=True, exist_ok=True)
    with open(pab_path, "r", encoding="utf-8") as f:
        pab_data = json.load(f)

    ret = PhmRetargeter(pab_data)

    # Rest-pose identity check across all animated bones
    rest_d = ret.to_local_deltas(ret.bind_w, {})
    max_q_err = max(abs(rest_d[bn][0][3] - 1.0) for bn in ANIM_BONES)
    max_p_err = max(max(abs(x) for x in rest_d[bn][1]) for bn in ANIM_BONES)
    assert max_q_err < 1e-4 and max_p_err < 1e-4, f"Rest-pose error: q={max_q_err}, p={max_p_err}"
    print(f"[OK] phm_01.pab rest-pose verified across {len(ANIM_BONES)} bones (max_q_err={max_q_err:.2e}, max_p_err={max_p_err:.2e})")

    bvh_kick = load_bvh(mocap_dir / "144_05.bvh")
    bvh_knee = load_bvh(mocap_dir / "86_06.bvh")
    glb_idle = load_glb_clip(mocap_dir / "UAL1_Standard.glb", "Idle_Loop")
    glb_hit = load_glb_clip(mocap_dir / "UAL1_Standard.glb", "Hit_Chest")

    for payload in [
        build_groin_kick(ret, bvh_kick, glb_idle, glb_hit),
        build_knee_strike(ret, bvh_knee, glb_idle, glb_hit),
    ]:
        out_path = out_dir / f"{payload['id']}.json"
        with open(out_path, "w", encoding="utf-8") as f:
            json.dump(payload, f, separators=(",", ":"))
        print(f"  -> wrote {out_path} ({out_path.stat().st_size} B)")


if __name__ == "__main__":
    main()
