#!/usr/bin/env python3
"""
Author 8 original, high-impact paired unarmed combat finishers for Crimson Desert (Kliff)
using Blender 5.3.1 Bezier F-curves.

Outputs 100% original bone-local delta curves (zero copyrighted game assets) to:
  src-tauri/assets/finishers/{
    groin_punch, groin_kick, groin_stomp, groin_grab,
    knee_strike, back_kick, elbow_ground, elbow_standing
  }.json

Key rigging guarantees (verified against `phm_01.pab` bind matrices):
- Zero-twist orthonormal 2-bone IK basis for ALL 4 limbs (local +X along bone, local +Y =
  exact 1-DOF anatomical hinge `perp x fwd`, local +Z = `X x Y`). Eliminates twisted/pinched
  biceps, elbows, hips, and knees on both Brawler Kliff and Victim.
- Clavicle auto-follow for natural shoulder flow on raised/extended arms.
- Full 30-bone 5-finger curl (`l_grip` / `r_grip` around verified exact local `-Y` axis) so
  punches use tight clenched fists and grabs/clutches grip naturally.
- Forearm/wrist twist (`l_hand_roll` / `r_hand_roll`) split smoothly across `HandTwist`,
  `ForeTwist1`, and `Hand`.

Game coordinate frame: +Y = Up, -Z = Forward (character faces -Z), +X = Character's Left.
"""

import json
import math
import os
import sys
from pathlib import Path

import bpy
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
    "Bip01 L UpperArm",
    "Bip01 L Forearm",
    "Bip01 L Hand",
    "Bip01 L HandTwist",
    "Bip01 L ForeTwist1",
    "Bip01 R Clavicle",
    "Bip01 R UpperArm",
    "Bip01 R Forearm",
    "Bip01 R Hand",
    "Bip01 R HandTwist",
    "Bip01 R ForeTwist1",
    "Bip01 L Thigh",
    "Bip01 L Calf",
    "Bip01 L Foot",
    "Bip01 L Toe0",
    "Bip01 R Thigh",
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


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    pab_path = None
    out_dir = DEFAULT_OUT_DIR
    i = 0
    while i < len(argv):
        if argv[i] == "--pab-json" and i + 1 < len(argv):
            pab_path = Path(argv[i + 1])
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
    return pab_path, out_dir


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


def rot_from_axis_angle(axis, deg):
    return Quaternion(Vector(axis).normalized(), math.radians(deg)).to_matrix().to_3x3()


def rot_euler_world(rx=0.0, ry=0.0, rz=0.0):
    return (
        rot_from_axis_angle((0, 1, 0), ry)
        @ rot_from_axis_angle((1, 0, 0), rx)
        @ rot_from_axis_angle((0, 0, 1), rz)
    )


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


def quat_game_xyzw(q):
    qn = q.normalized()
    return [float(qn.x), float(qn.y), float(qn.z), float(qn.w)]


def solve_two_bone_ik(root_pos, target_pos, l1, l2, pole_dir):
    """Analytic 2-bone IK returning (mid_pos, end_pos, fwd, perp)."""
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


class RigPoseSolver:
    """Zero-twist anatomical pose solver for `phm_01.pab`."""

    def __init__(self, pab_data):
        self.bones = pab_data["bones"]
        self.by_name = {b["name"]: b for b in self.bones}
        self.bind_w = {b["name"]: row_to_col_mat(b["bindMatrix"]) for b in self.bones}
        self.local_bind = {b["name"]: row_to_col_mat(b["localMatrix"]) for b in self.bones}
        self.inv_local_bind = {b["name"]: self.local_bind[b["name"]].inverted() for b in self.bones}

        self.l_thigh = (self.bind_pos("Bip01 L Calf") - self.bind_pos("Bip01 L Thigh")).length
        self.l_calf = (self.bind_pos("Bip01 L Foot") - self.bind_pos("Bip01 L Calf")).length
        self.l_uarm = (self.bind_pos("Bip01 L Forearm") - self.bind_pos("Bip01 L UpperArm")).length
        self.l_farm = (self.bind_pos("Bip01 L Hand") - self.bind_pos("Bip01 L Forearm")).length

        pel = self.bind_pos("Bip01 Pelvis")
        self.hip_off_l = self.bind_pos("Bip01 L Thigh") - pel
        self.hip_off_r = self.bind_pos("Bip01 R Thigh") - pel
        self.hand_bind_rel = {
            side: col_rot3(self.bind_w[f"Bip01 {side} Forearm"]).transposed()
            @ col_rot3(self.bind_w[f"Bip01 {side} Hand"])
            for side in ("L", "R")
        }

    def bind_pos(self, name):
        return self.bind_w[name].to_translation()

    def build_pose(self, spec):
        world_m = {}
        local_override = {}

        def set_bone_delta(name, r_world_delta, world_pos):
            rb = col_rot3(self.bind_w[name])
            m = (r_world_delta @ rb).to_4x4()
            m.translation = world_pos
            world_m[name] = m
            return m

        def set_bone_basis(name, r_world, world_pos):
            m = r_world.to_4x4()
            m.translation = world_pos
            world_m[name] = m
            return m

        root_pos = Vector(spec.get("root_pos", (0.0, 0.972, 0.0)))
        root_yaw = spec.get("root_yaw", 0.0)
        r_root = rot_euler_world(0.0, root_yaw, 0.0)
        pel_rx, pel_ry, pel_rz = spec.get("pelvis_rot", (0.0, 0.0, 0.0))
        r_pel = r_root @ rot_euler_world(pel_rx, pel_ry, pel_rz)
        set_bone_delta("Bip01", r_root, Vector((root_pos.x, 0.97225, root_pos.z)))
        set_bone_delta("Bip01 Pelvis", r_pel, root_pos)

        # Spine chain
        prev_name = "Bip01 Pelvis"
        prev_r = r_pel
        for bn, key in [
            ("Bip01 Spine", "spine_rot"),
            ("Bip01 Spine1", "spine1_rot"),
            ("Bip01 Spine2", "spine2_rot"),
            ("Bip01 Neck", "neck_rot"),
            ("Bip01 Head", "head_rot"),
        ]:
            local_off = self.bind_pos(bn) - self.bind_pos(prev_name)
            pos = world_m[prev_name].to_translation() + prev_r @ local_off
            r_cur = prev_r @ rot_euler_world(*spec.get(key, (0.0, 0.0, 0.0)))
            set_bone_delta(bn, r_cur, pos)
            prev_name = bn
            prev_r = r_cur

        r_spine2 = col_rot3(world_m["Bip01 Spine2"]) @ col_rot3(self.bind_w["Bip01 Spine2"]).transposed()
        p_spine2 = world_m["Bip01 Spine2"].to_translation()

        # Legs — ZERO-TWIST orthonormal basis:
        # local +X = segment dir, local +Y = perp x fwd (exact Biped knee hinge), local +Z = X x Y
        for side, hip_off, foot_key, frot_key, knee_key in [
            ("L", self.hip_off_l, "l_foot", "l_foot_rot", "l_knee_pole"),
            ("R", self.hip_off_r, "r_foot", "r_foot_rot", "r_knee_pole"),
        ]:
            hip_pos = root_pos + r_pel @ hip_off
            def_foot = root_pos + r_root @ Vector((self.bind_pos(f"Bip01 {side} Foot").x, 0.088 - root_pos.y, self.bind_pos(f"Bip01 {side} Foot").z))
            target_f = Vector(spec.get(foot_key, def_foot))
            default_pole = r_pel @ Vector((0.06 if side == "L" else -0.06, 0.0, -1.0))
            pole = Vector(spec.get(knee_key, default_pole))
            knee_pos, foot_pos, fwd, perp = solve_two_bone_ik(
                hip_pos, target_f, self.l_thigh, self.l_calf, pole
            )
            hinge = perp.cross(fwd).normalized()

            d_thigh = (knee_pos - hip_pos).normalized()
            r_thigh = basis_mat3(d_thigh, hinge, d_thigh.cross(hinge))
            set_bone_basis(f"Bip01 {side} Thigh", r_thigh, hip_pos)

            d_calf = (foot_pos - knee_pos).normalized()
            r_calf = basis_mat3(d_calf, hinge, d_calf.cross(hinge))
            set_bone_basis(f"Bip01 {side} Calf", r_calf, knee_pos)

            frot = spec.get(frot_key, (0.0, root_yaw + pel_ry, 0.0))
            r_foot = rot_euler_world(*frot)
            set_bone_delta(f"Bip01 {side} Foot", r_foot, foot_pos)
            toe_off = self.bind_pos(f"Bip01 {side} Toe0") - self.bind_pos(f"Bip01 {side} Foot")
            set_bone_delta(f"Bip01 {side} Toe0", r_foot, foot_pos + r_foot @ toe_off)

        # Arms — ZERO-TWIST orthonormal basis + clavicle auto-follow + wrist roll + finger curl!
        for side, sign, hand_key, pole_key, clav_key, roll_key, grip_key in [
            ("L", 1.0, "l_hand", "l_elbow_pole", "l_clav_rot", "l_hand_roll", "l_grip"),
            ("R", -1.0, "r_hand", "r_elbow_pole", "r_clav_rot", "r_hand_roll", "r_grip"),
        ]:
            clav_bn = f"Bip01 {side} Clavicle"
            c_off = self.bind_pos(clav_bn) - self.bind_pos("Bip01 Spine2")
            c_pos = p_spine2 + r_spine2 @ c_off

            # Estimate shoulder-to-target lift/reach for subtle natural clavicle auto-follow
            u_off_rest = self.bind_pos(f"Bip01 {side} UpperArm") - self.bind_pos(clav_bn)
            approx_sh = c_pos + r_spine2 @ u_off_rest
            default_hand = approx_sh + r_spine2 @ Vector((0.06 * sign, -0.44, -0.22))
            target_h = Vector(spec.get(hand_key, default_hand))
            reach_vec = r_spine2.transposed() @ (target_h - approx_sh)
            auto_elev = max(-6.0, min(12.0, (reach_vec.y + 0.30) * 24.0)) * sign
            auto_prot = max(-8.0, min(12.0, (-reach_vec.z - 0.10) * 20.0)) * sign

            crx, cry, crz = spec.get(clav_key, (0.0, 0.0, 0.0))
            r_clav = r_spine2 @ rot_euler_world(crx, cry + auto_prot, crz + auto_elev)
            set_bone_delta(clav_bn, r_clav, c_pos)

            sh_pos = c_pos + r_clav @ u_off_rest
            # Natural outward/back elbow pole in torso space
            default_epole = r_spine2 @ Vector((0.85 * sign, -0.35, 0.45))
            epole = Vector(spec.get(pole_key, default_epole))
            elbow_pos, hand_pos, fwd, perp = solve_two_bone_ik(
                sh_pos, target_h, self.l_uarm, self.l_farm, epole
            )
            hinge = perp.cross(fwd).normalized()

            d_uarm = (elbow_pos - sh_pos).normalized()
            r_uarm = basis_mat3(d_uarm, hinge, d_uarm.cross(hinge))
            set_bone_basis(f"Bip01 {side} UpperArm", r_uarm, sh_pos)

            d_farm = (hand_pos - elbow_pos).normalized()
            r_farm = basis_mat3(d_farm, hinge, d_farm.cross(hinge))
            set_bone_basis(f"Bip01 {side} Forearm", r_farm, elbow_pos)

            # Split axial pronation/supination roll cleanly across ForearmTwist + Hand
            roll_deg = float(spec.get(roll_key, 0.0)) * sign
            r_twist_half = Quaternion(Vector((1, 0, 0)), math.radians(roll_deg * 0.5)).to_matrix().to_3x3()
            r_hand = r_farm @ rot_from_axis_angle((1, 0, 0), roll_deg) @ self.hand_bind_rel[side]
            set_bone_basis(f"Bip01 {side} Hand", r_hand, hand_pos)

            local_override[f"Bip01 {side} HandTwist"] = r_twist_half.to_quaternion()
            local_override[f"Bip01 {side} ForeTwist1"] = Quaternion((1, 0, 0, 0))

            # Full 5-finger curl around verified exact local -Y axis (0.0 open -> 1.0 tight fist)
            grip = max(0.0, min(1.0, float(spec.get(grip_key, 0.85))))
            curl_axis = Vector((0, -1, 0))
            for d in range(5):
                if d == 0:  # Thumb wraps across curled fingers
                    angles = (28.0 * grip, 38.0 * grip, 45.0 * grip)
                else:
                    splay = 1.0 + 0.04 * (d - 2)
                    angles = (72.0 * grip * splay, 88.0 * grip * splay, 65.0 * grip * splay)
                for seg, ang in enumerate(angles):
                    suffix = "" if seg == 0 else str(seg)
                    fbn = f"Bip01 {side} Finger{d}{suffix}"
                    local_override[fbn] = Quaternion(curl_axis, math.radians(ang))

        return world_m, local_override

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


def build_blender_curve_samples(keyframes, total_frames, use_smooth=True):
    channels = {}

    def walk(prefix, val, kf_idx):
        if isinstance(val, (tuple, list)):
            for i, elem in enumerate(val):
                walk(f"{prefix}[{i}]", elem, kf_idx)
        else:
            channels.setdefault(prefix, []).append((keyframes[kf_idx][0], float(val)))

    for ki, (fr, spec) in enumerate(keyframes):
        for k, v in spec.items():
            walk(k, v, ki)

    obj = bpy.data.objects.new("bks_kf_driver", None)
    bpy.context.scene.collection.objects.link(obj)
    obj.animation_data_create()
    action = bpy.data.actions.new("bks_action")
    obj.animation_data.action = action

    prop_keys = list(channels.keys())
    for pk in prop_keys:
        pts = channels[pk]
        obj[pk] = pts[0][1]
        for fr, val in pts:
            obj[pk] = val
            obj.keyframe_insert(data_path=f'["{pk}"]', frame=fr)

    fcurves = []
    if hasattr(action, "fcurves") and len(action.fcurves) > 0:
        fcurves = list(action.fcurves)
    elif hasattr(action, "layers"):
        for layer in action.layers:
            for strip in layer.strips:
                for cb in strip.channelbags:
                    fcurves.extend(cb.fcurves)

    interp = "BEZIER" if use_smooth else "LINEAR"
    for fc in fcurves:
        for kp in fc.keyframe_points:
            kp.interpolation = interp
            kp.handle_left_type = "AUTO_CLAMPED"
            kp.handle_right_type = "AUTO_CLAMPED"

    frames = []
    scene = bpy.context.scene
    for f in range(total_frames):
        scene.frame_set(f)
        spec = {}
        for pk in prop_keys:
            val = float(obj[pk])
            if "[" in pk:
                base, rest = pk.split("[", 1)
                idx = int(rest.rstrip("]"))
                spec.setdefault(base, [0.0, 0.0, 0.0])
                while len(spec[base]) <= idx:
                    spec[base].append(0.0)
                spec[base][idx] = val
            else:
                spec[pk] = val
        frames.append(spec)

    bpy.data.objects.remove(obj, do_unlink=True)
    bpy.data.actions.remove(action, do_unlink=True)
    return frames


def ensure_quat_continuity(quat_keys):
    out = []
    prev = None
    for fr, q in quat_keys:
        qc = list(q)
        if prev is not None:
            if sum(a * b for a, b in zip(prev, qc)) < 0.0:
                qc = [-x for x in qc]
        prev = qc
        out.append({"frame": fr, "value": [round(x, 5) for x in qc]})
    return out


def pack_role_clip(solver, kf_list, total_frames):
    specs = build_blender_curve_samples(kf_list, total_frames)
    bone_rots = {bn: [] for bn in ANIM_BONES}
    bone_poss = {bn: [] for bn in ANIM_BONES}
    world_poses = []

    for f, spec in enumerate(specs):
        wm, lo = solver.build_pose(spec)
        world_poses.append(wm)
        deltas = solver.to_local_deltas(wm, lo)
        for bn in ANIM_BONES:
            q, t = deltas[bn]
            bone_rots[bn].append((f, q))
            if bn in ("Bip01", "Bip01 Pelvis"):
                bone_poss[bn].append({"frame": f, "value": [round(x, 5) for x in t]})

    tracks = []
    for bn in ANIM_BONES:
        tracks.append(
            {
                "bone": bn,
                "scales": [],
                "rots": ensure_quat_continuity(bone_rots[bn]),
                "poss": bone_poss[bn],
            }
        )

    duration = round((total_frames - 1) / FPS, 5)
    return {
        "duration": duration,
        "frameCount": total_frames,
        "fps": FPS,
        "pelvisHeight": 0.97225,
        "startTrs": {"scale": [1, 1, 1], "rot": [0, 0, 0, 1], "pos": [0, 0, 0]},
        "endTrs": {"scale": [1, 1, 1], "rot": [0, 0, 0, 1], "pos": [0, 0, 0]},
        "tracks": tracks,
    }, world_poses


# ---------- Supine Victim Helper (natural floor-grounded elbows + heels!) ----------
SUPINE_L_ELBOW = (0.85, -0.55, 0.0)
SUPINE_R_ELBOW = (-0.85, -0.55, 0.0)
SUPINE_L_KNEE = (0.12, 1.0, 0.15)
SUPINE_R_KNEE = (-0.12, 1.0, 0.15)

STAND_L_ELBOW = (0.85, -0.35, 0.50)
STAND_R_ELBOW = (-0.85, -0.35, 0.50)
VIC_L_ELBOW = (-0.85, -0.35, -0.50)
VIC_R_ELBOW = (0.85, -0.35, -0.50)


# ---------- 8 High-Impact Paired Unarmed Finishers ----------


def make_groin_punch():
    # 48f (1.57s). Coiled windup -> explosive 3-frame rising uppercut punch -> 3f hit-stop -> heavy collapse!
    atk = [
        (0, dict(
            root_pos=(0.0, 0.93, 0.54), root_yaw=-14, pelvis_rot=(-4, 0, 0),
            spine_rot=(-8, 6, 0), spine1_rot=(-6, 6, 0), spine2_rot=(-4, 4, 0), neck_rot=(6, 4, 0), head_rot=(4, 4, 0),
            l_foot=(0.18, 0.088, 0.38), r_foot=(-0.20, 0.088, 0.68),
            l_hand=(0.28, 1.34, 0.22), r_hand=(-0.26, 1.28, 0.28),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=1.0, r_grip=1.0, l_hand_roll=10, r_hand_roll=15,
        )),
        (11, dict( # Deep coiled load: left guard tucked cleanly near chin, right fist drops LOW by right hip!
            root_pos=(0.04, 0.78, 0.48), root_yaw=-32, pelvis_rot=(-14, 0, 0),
            spine_rot=(-12, -8, 0), spine1_rot=(-10, -8, 0), spine2_rot=(-8, -8, 0), neck_rot=(12, 22, 0), head_rot=(8, 16, 0),
            l_foot=(0.22, 0.088, 0.26), r_foot=(-0.24, 0.088, 0.66),
            l_hand=(0.30, 1.32, 0.20), r_hand=(-0.44, 0.62, 0.54),
            l_elbow_pole=(0.85, -0.50, 0.40), r_elbow_pole=(-0.95, -0.25, 0.55),
            l_grip=1.0, r_grip=1.0, l_hand_roll=15, r_hand_roll=-75,
        )),
        (15, dict( # EXPLOSIVE IMPACT (3-4 frame snap!): clean unobstructed view of right rising uppercut smashing groin!
            root_pos=(0.02, 0.87, 0.38), root_yaw=16, pelvis_rot=(-10, 0, -4),
            spine_rot=(-6, 10, -2), spine1_rot=(-6, 10, -2), spine2_rot=(-4, 8, 0), neck_rot=(8, -20, 0), head_rot=(6, -14, 0),
            l_foot=(0.22, 0.088, 0.22), r_foot=(-0.20, 0.17, 0.58), r_foot_rot=(-30, 14, 0),
            l_hand=(0.36, 1.32, 0.28), r_hand=(-0.02, 0.92, -0.31),
            l_elbow_pole=(0.85, -0.55, 0.40), r_elbow_pole=(-0.55, -0.80, 0.45),
            l_grip=1.0, r_grip=1.0, l_hand_roll=15, r_hand_roll=-90,
        )),
        (18, dict( # 3-frame hit-stop peak push-through!
            root_pos=(0.02, 0.89, 0.36), root_yaw=18, pelvis_rot=(-12, 0, -4),
            spine_rot=(-6, 12, -2), spine1_rot=(-6, 12, -2), spine2_rot=(-4, 10, 0), neck_rot=(8, -22, 0), head_rot=(6, -16, 0),
            l_foot=(0.22, 0.088, 0.22), r_foot=(-0.20, 0.18, 0.58), r_foot_rot=(-32, 16, 0),
            l_hand=(0.36, 1.30, 0.30), r_hand=(-0.02, 0.96, -0.32),
            l_elbow_pole=(0.85, -0.55, 0.40), r_elbow_pole=(-0.55, -0.80, 0.45),
            l_grip=1.0, r_grip=1.0, l_hand_roll=15, r_hand_roll=-90,
        )),
        (28, dict( # Heavy follow-through release
            root_pos=(0.02, 0.89, 0.48), root_yaw=6, pelvis_rot=(-6, 0, 0),
            spine_rot=(-6, 4, 0), spine1_rot=(-4, 4, 0), spine2_rot=(-4, 4, 0), neck_rot=(6, -6, 0), head_rot=(4, -4, 0),
            l_foot=(0.20, 0.088, 0.32), r_foot=(-0.20, 0.088, 0.64),
            l_hand=(0.30, 1.30, 0.20), r_hand=(-0.18, 1.16, 0.16),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=0.95, r_grip=1.0,
        )),
        (47, dict(
            root_pos=(0.0, 0.93, 0.54), root_yaw=-14, pelvis_rot=(-4, 0, 0),
            spine_rot=(-8, 6, 0), spine1_rot=(-6, 6, 0), spine2_rot=(-4, 4, 0), neck_rot=(6, 4, 0), head_rot=(4, 4, 0),
            l_foot=(0.18, 0.088, 0.38), r_foot=(-0.20, 0.088, 0.68),
            l_hand=(0.28, 1.34, 0.22), r_hand=(-0.26, 1.28, 0.28),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=1.0, r_grip=1.0,
        )),
    ]
    vic = [
        (0, dict(
            root_pos=(0.0, 0.95, -0.38), root_yaw=180, pelvis_rot=(-2, 0, 0),
            l_foot=(-0.16, 0.088, -0.34), r_foot=(0.16, 0.088, -0.44),
            l_hand=(-0.26, 1.20, -0.14), r_hand=(0.26, 1.20, -0.14),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.5, r_grip=0.5,
        )),
        (14, dict(
            root_pos=(0.0, 0.94, -0.38), root_yaw=180, pelvis_rot=(-4, 0, 0),
            spine_rot=(-6, 0, 0), spine1_rot=(-4, 0, 0), spine2_rot=(-2, 0, 0), neck_rot=(6, 0, 0), head_rot=(4, 0, 0),
            l_foot=(-0.16, 0.088, -0.34), r_foot=(0.16, 0.088, -0.44),
            l_hand=(-0.24, 1.28, -0.06), r_hand=(0.24, 1.28, -0.06),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.4, r_grip=0.4,
        )),
        (17, dict( # VIOLENT LIFT: launches onto tiptoes, head snaps straight back!
            root_pos=(0.0, 1.06, -0.42), root_yaw=180, pelvis_rot=(-18, 0, 0),
            spine_rot=(14, 0, 0), spine1_rot=(12, 0, 0), spine2_rot=(10, 0, 0), neck_rot=(22, 0, 0), head_rot=(20, 0, 0),
            l_foot=(-0.16, 0.20, -0.34), r_foot=(0.16, 0.20, -0.42),
            l_hand=(-0.38, 1.12, -0.22), r_hand=(0.38, 1.12, -0.22),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.1, r_grip=0.1,
        )),
        (29, dict( # Folds violently clutching groin
            root_pos=(0.0, 0.72, -0.52), root_yaw=180, pelvis_rot=(-14, 0, 0),
            spine_rot=(-32, 0, 0), spine1_rot=(-28, 0, 0), spine2_rot=(-22, 0, 0), neck_rot=(-16, 0, 0), head_rot=(-12, 0, 0),
            l_foot=(-0.16, 0.088, -0.38), r_foot=(0.16, 0.088, -0.50),
            l_hand=(-0.06, 0.70, -0.34), r_hand=(0.06, 0.70, -0.34),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.7, r_grip=0.7,
        )),
        (47, dict( # Drops hard to knees
            root_pos=(0.0, 0.48, -0.56), root_yaw=180, pelvis_rot=(-18, 0, 0),
            spine_rot=(-34, 0, 0), spine1_rot=(-30, 0, 0), spine2_rot=(-24, 0, 0), neck_rot=(-16, 0, 0), head_rot=(-12, 0, 0),
            l_foot=(-0.14, 0.088, -0.88), r_foot=(0.14, 0.088, -0.88),
            l_hand=(-0.06, 0.48, -0.40), r_hand=(0.06, 0.48, -0.40),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.75, r_grip=0.75,
        )),
    ]
    return dict(
        id="groin_punch", name="Groin Punch", category="Clinch",
        description="Deep-coiled rising uppercut punch straight to the groin with heavy hit-stop and violent recoil.",
        impactFrame=15, frames=48, attacker_kf=atk, victim_kf=vic,
        contact_pair=("Bip01 R Hand", "Bip01 Pelvis"), max_dist=0.30,
    )


def make_groin_kick():
    # 52f (1.70s). Muay Thai front snap kick: whip counterbalance, deep hip thrust, 3f hit-stop!
    atk = [
        (0, dict(
            root_pos=(0.0, 0.94, 0.56), root_yaw=-14, pelvis_rot=(-4, 0, 0),
            spine_rot=(-6, 6, 0), spine1_rot=(-4, 4, 0), spine2_rot=(-2, 2, 0), neck_rot=(4, 4, 0), head_rot=(4, 4, 0),
            l_foot=(0.18, 0.088, 0.40), r_foot=(-0.20, 0.088, 0.68),
            l_hand=(0.24, 1.34, 0.18), r_hand=(-0.26, 1.28, 0.28),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=1.0, r_grip=1.0,
        )),
        (11, dict( # High tight knee chamber + weight onto planted left leg
            root_pos=(0.02, 0.96, 0.48), root_yaw=-16, pelvis_rot=(10, 0, 4),
            spine_rot=(4, 8, -4), spine1_rot=(2, 4, 0), spine2_rot=(0, 4, 0), neck_rot=(-6, 6, 0), head_rot=(-4, 6, 0),
            l_foot=(0.10, 0.088, 0.38), r_foot=(-0.08, 0.68, 0.30), r_foot_rot=(-45, -10, 0),
            l_hand=(0.28, 1.36, 0.16), r_hand=(-0.34, 1.22, 0.34),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            r_knee_pole=(-0.08, 0.70, -1.0), l_grip=1.0, r_grip=1.0,
        )),
        (17, dict( # EXPLOSIVE IMPACT: compact high guard + instep snap kick with slight posterior lean!
            root_pos=(0.0, 0.94, 0.42), root_yaw=-4, pelvis_rot=(18, 0, 4),
            spine_rot=(4, 6, -4), spine1_rot=(4, 4, -2), spine2_rot=(2, 4, 0), neck_rot=(-14, 0, 0), head_rot=(-10, 0, 0),
            l_foot=(0.10, 0.11, 0.40), l_foot_rot=(-14, -22, 0),
            r_foot=(0.0, 0.90, -0.32), r_foot_rot=(-70, 0, 0),
            l_hand=(0.24, 1.36, 0.22), r_hand=(-0.26, 1.28, 0.30),
            l_elbow_pole=(0.85, -0.45, 0.45), r_elbow_pole=(-0.85, -0.45, 0.40),
            r_knee_pole=(0.0, 0.35, -1.0), l_grip=1.0, r_grip=1.0,
        )),
        (20, dict( # 3-frame hit-stop peak extension
            root_pos=(0.0, 0.94, 0.41), root_yaw=-4, pelvis_rot=(20, 0, 4),
            spine_rot=(4, 8, -4), spine1_rot=(4, 4, -2), spine2_rot=(2, 4, 0), neck_rot=(-16, 0, 0), head_rot=(-10, 0, 0),
            l_foot=(0.10, 0.11, 0.40), l_foot_rot=(-14, -22, 0),
            r_foot=(0.0, 0.92, -0.33), r_foot_rot=(-72, 0, 0),
            l_hand=(0.24, 1.36, 0.22), r_hand=(-0.26, 1.28, 0.30),
            l_elbow_pole=(0.85, -0.45, 0.45), r_elbow_pole=(-0.85, -0.45, 0.40),
            r_knee_pole=(0.0, 0.35, -1.0), l_grip=1.0, r_grip=1.0,
        )),
        (31, dict( # Sharp chambered retraction
            root_pos=(0.02, 0.95, 0.50), root_yaw=-12, pelvis_rot=(8, 0, 2),
            spine_rot=(2, 4, 0), spine1_rot=(0, 4, 0), spine2_rot=(0, 2, 0), neck_rot=(-4, 0, 0), head_rot=(-2, 0, 0),
            l_foot=(0.14, 0.088, 0.42), r_foot=(-0.14, 0.50, 0.40), r_foot_rot=(-25, -6, 0),
            l_hand=(0.26, 1.32, 0.22), r_hand=(-0.30, 1.24, 0.34),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=1.0, r_grip=1.0,
        )),
        (51, dict(
            root_pos=(0.0, 0.94, 0.56), root_yaw=-14, pelvis_rot=(-4, 0, 0),
            spine_rot=(-6, 6, 0), spine1_rot=(-4, 4, 0), spine2_rot=(-2, 2, 0), neck_rot=(4, 4, 0), head_rot=(4, 4, 0),
            l_foot=(0.18, 0.088, 0.40), r_foot=(-0.20, 0.088, 0.68),
            l_hand=(0.24, 1.34, 0.18), r_hand=(-0.26, 1.28, 0.28),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=1.0, r_grip=1.0,
        )),
    ]
    vic = [
        (0, dict(
            root_pos=(0.0, 0.95, -0.44), root_yaw=180, pelvis_rot=(-2, 0, 0),
            l_foot=(-0.16, 0.088, -0.40), r_foot=(0.16, 0.088, -0.48),
            l_hand=(-0.28, 1.22, -0.22), r_hand=(0.28, 1.22, -0.22),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.5, r_grip=0.5,
        )),
        (16, dict(
            root_pos=(0.0, 0.94, -0.42), root_yaw=180, pelvis_rot=(-4, 0, 0),
            spine_rot=(-6, 0, 0), spine1_rot=(-4, 0, 0), spine2_rot=(-4, 0, 0),
            l_foot=(-0.16, 0.088, -0.40), r_foot=(0.16, 0.088, -0.48),
            l_hand=(-0.24, 1.12, -0.14), r_hand=(0.24, 1.12, -0.14),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.4, r_grip=0.4,
        )),
        (19, dict( # VIOLENT AIRBORNE JOLT: blasted off heels!
            root_pos=(0.0, 1.10, -0.52), root_yaw=180, pelvis_rot=(-22, 0, 0),
            spine_rot=(16, 0, 0), spine1_rot=(14, 0, 0), spine2_rot=(10, 0, 0), neck_rot=(22, 0, 0), head_rot=(20, 0, 0),
            l_foot=(-0.16, 0.24, -0.38), r_foot=(0.16, 0.24, -0.46),
            l_hand=(-0.42, 1.08, -0.22), r_hand=(0.42, 1.08, -0.22),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.1, r_grip=0.1,
        )),
        (34, dict( # Folds hard clutching groin (clear of attacker's retracting knee!)
            root_pos=(0.0, 0.70, -0.64), root_yaw=180, pelvis_rot=(-16, 0, 0),
            spine_rot=(-34, 0, 0), spine1_rot=(-30, 0, 0), spine2_rot=(-24, 0, 0), neck_rot=(-16, 0, 0), head_rot=(-14, 0, 0),
            l_foot=(-0.16, 0.088, -0.54), r_foot=(0.16, 0.088, -0.64),
            l_hand=(-0.06, 0.68, -0.44), r_hand=(0.06, 0.68, -0.44),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.75, r_grip=0.75,
        )),
        (51, dict( # Collapses onto knees
            root_pos=(0.0, 0.48, -0.68), root_yaw=180, pelvis_rot=(-18, 0, 0),
            spine_rot=(-36, 0, 0), spine1_rot=(-32, 0, 0), spine2_rot=(-24, 0, 0), neck_rot=(-16, 0, 0), head_rot=(-14, 0, 0),
            l_foot=(-0.14, 0.088, -1.00), r_foot=(0.14, 0.088, -1.00),
            l_hand=(-0.06, 0.48, -0.50), r_hand=(0.06, 0.48, -0.50),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.8, r_grip=0.8,
        )),
    ]
    return dict(
        id="groin_kick", name="Groin Kick", category="Standing",
        description="High-chambered Muay Thai front snap kick with full hip drive, whip counterbalance, and heavy hit-stop.",
        impactFrame=17, frames=52, attacker_kf=atk, victim_kf=vic,
        contact_pair=("Bip01 R Foot", "Bip01 Pelvis"), max_dist=0.28,
    )


def make_groin_stomp():
    # 68f (2.23s). Fixed supine victim arms/heels + brutal stomp (f21) + LEFT-RIGHT-LEFT HEEL GRIND (f23..46)!
    atk = [
        (0, dict(
            root_pos=(0.30, 0.94, 0.14), root_yaw=-26, pelvis_rot=(-6, 0, 0),
            spine_rot=(-8, 6, 0), spine1_rot=(-6, 6, 0), spine2_rot=(-4, 4, 0), neck_rot=(-12, 0, 0), head_rot=(-10, 0, 0),
            l_foot=(0.44, 0.088, 0.08), r_foot=(0.16, 0.088, 0.24),
            l_hand=(0.74, 1.18, 0.08), r_hand=(-0.26, 1.18, 0.22),
            l_elbow_pole=(0.90, -0.25, 0.35), r_elbow_pole=(-0.90, -0.25, 0.35),
            l_grip=1.0, r_grip=1.0,
        )),
        (16, dict( # High knee chamber, wide athletic balance arms clear of Brawler torso!
            root_pos=(0.28, 0.96, 0.06), root_yaw=-20, pelvis_rot=(-4, 0, 4),
            spine_rot=(-8, 4, -2), spine1_rot=(-6, 4, 0), spine2_rot=(-4, 4, 0), neck_rot=(-16, 0, 0), head_rot=(-12, 0, 0),
            l_foot=(0.42, 0.088, 0.02), r_foot=(0.0, 0.90, -0.20), r_foot_rot=(-16, -20, 0),
            l_hand=(0.78, 1.24, 0.04), r_hand=(-0.38, 1.22, 0.16),
            l_elbow_pole=(0.90, -0.20, 0.30), r_elbow_pole=(-0.90, -0.20, 0.30),
            r_knee_pole=(0.0, 0.72, -1.0), l_grip=1.0, r_grip=1.0,
        )),
        (21, dict( # EXPLOSIVE STOMP IMPACT squarely onto groin (arms wide & clear of torso)!
            root_pos=(0.24, 0.85, 0.04), root_yaw=-18, pelvis_rot=(-12, 0, 2),
            spine_rot=(-14, 4, 0), spine1_rot=(-10, 4, 0), spine2_rot=(-8, 4, 0), neck_rot=(-18, 0, 0), head_rot=(-14, 0, 0),
            l_foot=(0.40, 0.088, 0.04), r_foot=(0.0, 0.32, -0.28), r_foot_rot=(-4, -18, 0),
            l_hand=(0.74, 1.14, 0.04), r_hand=(-0.42, 1.14, 0.18),
            l_elbow_pole=(0.90, -0.25, 0.35), r_elbow_pole=(-0.90, -0.25, 0.35),
            r_knee_pole=(0.0, 0.42, -1.0), l_grip=1.0, r_grip=1.0,
        )),
        (29, dict( # HEEL GRIND 1: twists foot/hip hard RIGHT (+18 deg yaw) leaning weight down!
            root_pos=(0.22, 0.82, 0.02), root_yaw=-8, pelvis_rot=(-14, 0, 4),
            spine_rot=(-16, 10, 0), spine1_rot=(-12, 8, 0), spine2_rot=(-8, 6, 0), neck_rot=(-18, -6, 0), head_rot=(-14, -6, 0),
            l_foot=(0.40, 0.088, 0.04), r_foot=(0.02, 0.30, -0.28), r_foot_rot=(-2, 18, 6),
            l_hand=(0.72, 1.10, 0.00), r_hand=(-0.42, 1.12, 0.16),
            l_elbow_pole=(0.90, -0.25, 0.35), r_elbow_pole=(-0.90, -0.25, 0.35),
            r_knee_pole=(0.08, 0.42, -1.0), l_grip=1.0, r_grip=1.0,
        )),
        (37, dict( # HEEL GRIND 2: twists foot/hip hard LEFT (-46 deg yaw) grinding heel across groin!
            root_pos=(0.24, 0.82, 0.02), root_yaw=-30, pelvis_rot=(-14, 0, -2),
            spine_rot=(-16, -8, 0), spine1_rot=(-12, -8, 0), spine2_rot=(-8, -6, 0), neck_rot=(-18, 12, 0), head_rot=(-14, 10, 0),
            l_foot=(0.40, 0.088, 0.04), r_foot=(-0.02, 0.30, -0.28), r_foot_rot=(-2, -46, -6),
            l_hand=(0.74, 1.10, 0.08), r_hand=(-0.40, 1.12, 0.24),
            l_elbow_pole=(0.90, -0.25, 0.35), r_elbow_pole=(-0.90, -0.25, 0.35),
            r_knee_pole=(-0.10, 0.42, -1.0), l_grip=1.0, r_grip=1.0,
        )),
        (46, dict( # HEEL GRIND 3: final twist right + heavy press
            root_pos=(0.22, 0.83, 0.02), root_yaw=-10, pelvis_rot=(-14, 0, 4),
            spine_rot=(-14, 8, 0), spine1_rot=(-10, 6, 0), spine2_rot=(-8, 6, 0), neck_rot=(-16, -4, 0), head_rot=(-12, -4, 0),
            l_foot=(0.40, 0.088, 0.04), r_foot=(0.01, 0.31, -0.28), r_foot_rot=(-2, 14, 4),
            l_hand=(0.72, 1.12, 0.00), r_hand=(-0.42, 1.12, 0.16),
            l_elbow_pole=(0.90, -0.25, 0.35), r_elbow_pole=(-0.90, -0.25, 0.35),
            r_knee_pole=(0.06, 0.42, -1.0), l_grip=1.0, r_grip=1.0,
        )),
        (67, dict(
            root_pos=(0.30, 0.94, 0.14), root_yaw=-26, pelvis_rot=(-6, 0, 0),
            spine_rot=(-8, 6, 0), spine1_rot=(-6, 6, 0), spine2_rot=(-4, 4, 0), neck_rot=(-12, 0, 0), head_rot=(-10, 0, 0),
            l_foot=(0.44, 0.088, 0.08), r_foot=(0.16, 0.088, 0.24),
            l_hand=(0.74, 1.18, 0.08), r_hand=(-0.26, 1.18, 0.22),
            l_elbow_pole=(0.90, -0.25, 0.35), r_elbow_pole=(-0.90, -0.25, 0.35),
            l_grip=1.0, r_grip=1.0,
        )),
    ]
    # Victim lies SUPINE (FACE-UP) with elbows resting on floor beside ribs & heels grounded!
    vic = [
        (0, dict(
            root_pos=(0.0, 0.12, -0.28), root_yaw=0, pelvis_rot=(90, 0, 0),
            spine_rot=(0, 0, 0), spine1_rot=(0, 0, 0), spine2_rot=(0, 0, 0), neck_rot=(-8, 0, 0), head_rot=(-6, 0, 0),
            l_foot=(0.18, 0.09, -1.14), r_foot=(-0.18, 0.09, -1.14),
            l_hand=(0.24, 0.32, 0.08), r_hand=(-0.24, 0.32, 0.08),
            l_elbow_pole=SUPINE_L_ELBOW, r_elbow_pole=SUPINE_R_ELBOW,
            l_knee_pole=SUPINE_L_KNEE, r_knee_pole=SUPINE_R_KNEE,
            l_grip=0.35, r_grip=0.35,
        )),
        (20, dict(
            root_pos=(0.0, 0.12, -0.28), root_yaw=0, pelvis_rot=(90, 0, 0),
            spine_rot=(-4, 0, 0), spine1_rot=(-4, 0, 0), spine2_rot=(-4, 0, 0), neck_rot=(-10, 0, 0), head_rot=(-6, 0, 0),
            l_foot=(0.18, 0.09, -1.14), r_foot=(-0.18, 0.09, -1.14),
            l_hand=(0.20, 0.38, -0.02), r_hand=(-0.20, 0.38, -0.02),
            l_elbow_pole=SUPINE_L_ELBOW, r_elbow_pole=SUPINE_R_ELBOW,
            l_knee_pole=SUPINE_L_KNEE, r_knee_pole=SUPINE_R_KNEE,
            l_grip=0.5, r_grip=0.5,
        )),
        (23, dict( # IMPACT: supine torso curls up, knees draw up, elbows grounded beside ribs, hands reach toward groin!
            root_pos=(0.0, 0.14, -0.28), root_yaw=0, pelvis_rot=(86, 0, 0),
            spine_rot=(-18, 0, 0), spine1_rot=(-16, 0, 0), spine2_rot=(-14, 0, 0), neck_rot=(-14, 0, 0), head_rot=(-10, 0, 0),
            l_foot=(0.18, 0.10, -0.92), r_foot=(-0.18, 0.10, -0.92),
            l_hand=(0.14, 0.34, -0.18), r_hand=(-0.14, 0.34, -0.18),
            l_elbow_pole=SUPINE_L_ELBOW, r_elbow_pole=SUPINE_R_ELBOW,
            l_knee_pole=SUPINE_L_KNEE, r_knee_pole=SUPINE_R_KNEE,
            l_grip=0.8, r_grip=0.8,
        )),
        (33, dict( # Writhes right during heel grind!
            root_pos=(0.0, 0.13, -0.28), root_yaw=6, pelvis_rot=(84, 0, 0),
            spine_rot=(-22, 10, 0), spine1_rot=(-20, 8, 0), spine2_rot=(-14, 6, 0), neck_rot=(-14, -10, 0), head_rot=(-10, -10, 0),
            l_foot=(0.16, 0.10, -0.84), r_foot=(-0.16, 0.10, -0.88),
            l_hand=(0.14, 0.32, -0.18), r_hand=(-0.12, 0.32, -0.18),
            l_elbow_pole=SUPINE_L_ELBOW, r_elbow_pole=SUPINE_R_ELBOW,
            l_knee_pole=SUPINE_L_KNEE, r_knee_pole=SUPINE_R_KNEE,
            l_grip=0.95, r_grip=0.95,
        )),
        (43, dict( # Writhes left during heel grind!
            root_pos=(0.0, 0.13, -0.28), root_yaw=-6, pelvis_rot=(84, 0, 0),
            spine_rot=(-22, -10, 0), spine1_rot=(-20, -8, 0), spine2_rot=(-14, -6, 0), neck_rot=(-14, 10, 0), head_rot=(-10, 10, 0),
            l_foot=(0.16, 0.10, -0.88), r_foot=(-0.16, 0.10, -0.84),
            l_hand=(0.12, 0.32, -0.18), r_hand=(-0.14, 0.32, -0.18),
            l_elbow_pole=SUPINE_L_ELBOW, r_elbow_pole=SUPINE_R_ELBOW,
            l_knee_pole=SUPINE_L_KNEE, r_knee_pole=SUPINE_R_KNEE,
            l_grip=0.95, r_grip=0.95,
        )),
        (67, dict( # Curled clutching groin
            root_pos=(0.0, 0.12, -0.28), root_yaw=0, pelvis_rot=(86, 0, 0),
            spine_rot=(-20, 0, 0), spine1_rot=(-18, 0, 0), spine2_rot=(-14, 0, 0), neck_rot=(-10, 0, 0), head_rot=(-8, 0, 0),
            l_foot=(0.16, 0.09, -0.84), r_foot=(-0.16, 0.09, -0.84),
            l_hand=(0.10, 0.28, -0.24), r_hand=(-0.10, 0.28, -0.24),
            l_elbow_pole=SUPINE_L_ELBOW, r_elbow_pole=SUPINE_R_ELBOW,
            l_knee_pole=SUPINE_L_KNEE, r_knee_pole=SUPINE_R_KNEE,
            l_grip=0.8, r_grip=0.8,
        )),
    ]
    return dict(
        id="groin_stomp", name="Groin Stomp & Grind", category="Grounded",
        description="High-knee stomp crashing onto a downed opponent's groin, followed by a brutal left-right heel grind.",
        impactFrame=21, frames=68, attacker_kf=atk, victim_kf=vic,
        contact_pair=("Bip01 R Foot", "Bip01 Pelvis"), max_dist=0.28,
    )


def make_groin_grab():
    # 72f (2.37s). Diagonal clinch -> seize groin (f20) -> TWIST & SQUEEZE HOLD (f22..44) -> SLAM (f54)!
    atk = [
        (0, dict(
            root_pos=(0.04, 0.93, 0.56), root_yaw=-10, pelvis_rot=(-4, 0, 0),
            spine_rot=(-6, 4, 0), spine1_rot=(-4, 4, 0), spine2_rot=(-2, 2, 0),
            l_foot=(0.20, 0.088, 0.42), r_foot=(-0.18, 0.088, 0.68),
            l_hand=(0.26, 1.32, 0.20), r_hand=(-0.24, 1.24, 0.30),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=0.9, r_grip=0.8,
        )),
        (14, dict( # Diagonal brace onto shoulder, dips slightly
            root_pos=(0.16, 0.86, 0.46), root_yaw=-16, pelvis_rot=(-8, 0, 0),
            spine_rot=(-6, 6, 0), spine1_rot=(-4, 6, 0), spine2_rot=(-2, 4, 0), neck_rot=(8, 6, 0), head_rot=(4, 4, 0),
            l_foot=(0.30, 0.088, 0.30), r_foot=(-0.12, 0.088, 0.64),
            l_hand=(0.22, 1.38, -0.08), r_hand=(-0.08, 0.88, -0.06),
            l_elbow_pole=(0.90, -0.35, 0.35), r_elbow_pole=(-0.70, -0.55, 0.50),
            l_grip=0.85, r_grip=0.45,
        )),
        (20, dict( # GRAB: locks right hand squarely on groin, left hand braces shoulder!
            root_pos=(0.16, 0.84, 0.44), root_yaw=-12, pelvis_rot=(-8, 0, 0),
            spine_rot=(-4, 4, 0), spine1_rot=(-4, 4, 0), spine2_rot=(-2, 4, 0), neck_rot=(6, 4, 0), head_rot=(4, 2, 0),
            l_foot=(0.30, 0.088, 0.28), r_foot=(-0.12, 0.088, 0.62),
            l_hand=(0.22, 1.38, -0.08), r_hand=(0.0, 0.94, -0.22),
            l_elbow_pole=(0.90, -0.35, 0.35), r_elbow_pole=(-0.60, -0.70, 0.45),
            l_grip=0.9, r_grip=0.85, r_hand_roll=-20,
        )),
        (28, dict( # SQUEEZE 1: clenches HARD, twists wrist right (+40 deg), hoists onto tiptoes!
            root_pos=(0.16, 0.88, 0.44), root_yaw=-2, pelvis_rot=(-6, 0, 0),
            spine_rot=(-4, 8, -2), spine1_rot=(-2, 6, 0), spine2_rot=(-2, 4, 0), neck_rot=(4, -2, 0), head_rot=(4, -2, 0),
            l_foot=(0.30, 0.088, 0.28), r_foot=(-0.12, 0.088, 0.62),
            l_hand=(0.24, 1.38, -0.08), r_hand=(0.0, 1.00, -0.22),
            l_elbow_pole=(0.90, -0.35, 0.35), r_elbow_pole=(-0.65, -0.65, 0.45),
            l_grip=0.95, r_grip=1.0, r_hand_roll=40,
        )),
        (36, dict( # SQUEEZE 2: wrenches wrist hard LEFT (-50 deg), hoists higher!
            root_pos=(0.16, 0.90, 0.44), root_yaw=10, pelvis_rot=(-6, 0, -2),
            spine_rot=(-4, 10, -2), spine1_rot=(-2, 8, 0), spine2_rot=(-2, 6, 0), neck_rot=(4, -8, 0), head_rot=(4, -6, 0),
            l_foot=(0.30, 0.088, 0.28), r_foot=(-0.12, 0.088, 0.62),
            l_hand=(0.24, 1.40, -0.08), r_hand=(-0.02, 1.03, -0.22),
            l_elbow_pole=(0.90, -0.35, 0.35), r_elbow_pole=(-0.70, -0.60, 0.45),
            l_grip=0.95, r_grip=1.0, r_hand_roll=-50,
        )),
        (44, dict( # SQUEEZE PEAK: final upward crush!
            root_pos=(0.16, 0.92, 0.44), root_yaw=12, pelvis_rot=(-6, 0, -2),
            spine_rot=(-4, 10, -2), spine1_rot=(-2, 8, 0), spine2_rot=(-2, 6, 0), neck_rot=(4, -8, 0), head_rot=(4, -6, 0),
            l_foot=(0.30, 0.088, 0.28), r_foot=(-0.12, 0.088, 0.62),
            l_hand=(0.24, 1.40, -0.08), r_hand=(-0.02, 1.04, -0.22),
            l_elbow_pole=(0.90, -0.35, 0.35), r_elbow_pole=(-0.70, -0.60, 0.45),
            l_grip=0.95, r_grip=1.0, r_hand_roll=45,
        )),
        (55, dict( # Explosive twisting hip slam down!
            root_pos=(0.16, 0.78, 0.46), root_yaw=34, pelvis_rot=(-18, 0, 0),
            spine_rot=(-12, 12, 0), spine1_rot=(-10, 8, 0), spine2_rot=(-6, 6, 0), neck_rot=(8, -14, 0), head_rot=(6, -10, 0),
            l_foot=(0.30, 0.088, 0.28), r_foot=(-0.12, 0.088, 0.64),
            l_hand=(0.30, 0.80, -0.08), r_hand=(-0.16, 0.62, -0.08),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=0.4, r_grip=0.4,
        )),
        (71, dict(
            root_pos=(0.04, 0.93, 0.56), root_yaw=-10, pelvis_rot=(-4, 0, 0),
            spine_rot=(-6, 4, 0), spine1_rot=(-4, 4, 0), spine2_rot=(-2, 2, 0),
            l_foot=(0.20, 0.088, 0.42), r_foot=(-0.18, 0.088, 0.68),
            l_hand=(0.26, 1.32, 0.20), r_hand=(-0.24, 1.24, 0.30),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=0.9, r_grip=0.8,
        )),
    ]
    vic = [
        (0, dict(
            root_pos=(0.0, 0.95, -0.34), root_yaw=180, pelvis_rot=(-2, 0, 0),
            l_foot=(-0.16, 0.088, -0.30), r_foot=(0.16, 0.088, -0.38),
            l_hand=(-0.26, 1.20, -0.14), r_hand=(0.26, 1.20, -0.14),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.5, r_grip=0.5,
        )),
        (19, dict(
            root_pos=(0.0, 0.94, -0.34), root_yaw=180, pelvis_rot=(-4, 0, 0),
            l_foot=(-0.16, 0.088, -0.30), r_foot=(0.16, 0.088, -0.38),
            l_hand=(-0.22, 1.28, -0.06), r_hand=(0.22, 1.28, -0.06),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.4, r_grip=0.4,
        )),
        (28, dict( # Hoisted onto tiptoes during SQUEEZE 1, clutching attacker's wrist/groin!
            root_pos=(0.0, 1.00, -0.34), root_yaw=174, pelvis_rot=(-10, 0, 0),
            spine_rot=(10, -8, 0), spine1_rot=(8, -6, 0), spine2_rot=(6, 0, 0), neck_rot=(16, 0, 0), head_rot=(14, 0, 0),
            l_foot=(-0.14, 0.16, -0.32), r_foot=(0.14, 0.16, -0.36),
            l_hand=(-0.16, 1.02, -0.10), r_hand=(0.16, 1.02, -0.10),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.75, r_grip=0.75,
        )),
        (36, dict( # Writhes other way during SQUEEZE 2!
            root_pos=(0.0, 1.02, -0.34), root_yaw=188, pelvis_rot=(-12, 0, 0),
            spine_rot=(8, 10, 0), spine1_rot=(8, 8, 0), spine2_rot=(6, 0, 0), neck_rot=(16, 0, 0), head_rot=(14, 0, 0),
            l_foot=(-0.12, 0.18, -0.34), r_foot=(0.12, 0.18, -0.36),
            l_hand=(-0.16, 1.05, -0.10), r_hand=(0.16, 1.05, -0.10),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.85, r_grip=0.85,
        )),
        (44, dict( # Stretched highest right before slam
            root_pos=(0.0, 1.03, -0.34), root_yaw=182, pelvis_rot=(-12, 0, 0),
            spine_rot=(8, 0, 0), spine1_rot=(6, 0, 0), spine2_rot=(6, 0, 0), neck_rot=(16, 0, 0), head_rot=(14, 0, 0),
            l_foot=(-0.12, 0.19, -0.34), r_foot=(0.12, 0.19, -0.36),
            l_hand=(-0.16, 1.06, -0.10), r_hand=(0.16, 1.06, -0.10),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.85, r_grip=0.85,
        )),
        (56, dict( # Slammed sideways onto floor curled up
            root_pos=(-0.08, 0.32, -0.46), root_yaw=142, pelvis_rot=(-30, 0, 18),
            spine_rot=(-28, 0, 0), spine1_rot=(-24, 0, 0), spine2_rot=(-18, 0, 0), neck_rot=(-10, 0, 0), head_rot=(-8, 0, 0),
            l_foot=(-0.24, 0.11, -0.84), r_foot=(0.12, 0.11, -0.88),
            l_hand=(-0.10, 0.34, -0.34), r_hand=(0.06, 0.32, -0.34),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.8, r_grip=0.8,
        )),
        (71, dict(
            root_pos=(-0.10, 0.24, -0.48), root_yaw=132, pelvis_rot=(-36, 0, 22),
            spine_rot=(-30, 0, 0), spine1_rot=(-26, 0, 0), spine2_rot=(-20, 0, 0), neck_rot=(-12, 0, 0), head_rot=(-10, 0, 0),
            l_foot=(-0.26, 0.10, -0.86), r_foot=(0.10, 0.10, -0.90),
            l_hand=(-0.10, 0.28, -0.36), r_hand=(0.04, 0.26, -0.36),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.8, r_grip=0.8,
        )),
    ]
    return dict(
        id="groin_grab", name="Groin Grab & Squeeze", category="Grapple",
        description="Diagonal clinch seize into a brutal double-twist squeeze lifting the opponent onto tiptoes, finished with a slam.",
        impactFrame=28, frames=72, attacker_kf=atk, victim_kf=vic,
        contact_pair=("Bip01 R Hand", "Bip01 Pelvis"), max_dist=0.30,
    )


def make_knee_strike():
    # 54f (1.77s). NEW: Shoulder-Hold Knee Strike! Both hands clamp victim's shoulders and yank down onto rising knee!
    atk = [
        (0, dict(
            root_pos=(0.0, 0.94, 0.50), root_yaw=-8, pelvis_rot=(-4, 0, 0),
            spine_rot=(-6, 4, 0), spine1_rot=(-4, 4, 0), spine2_rot=(-2, 2, 0),
            l_foot=(0.18, 0.088, 0.36), r_foot=(-0.20, 0.088, 0.62),
            l_hand=(0.24, 1.34, 0.14), r_hand=(-0.26, 1.28, 0.24),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=0.9, r_grip=0.9,
        )),
        (12, dict( # Clamps BOTH hands firmly onto victim's shoulders/traps, steps lead foot in & lifts rear heel!
            root_pos=(0.0, 0.90, 0.38), root_yaw=-4, pelvis_rot=(-10, 0, 0),
            spine_rot=(-8, 0, 0), spine1_rot=(-6, 0, 0), spine2_rot=(-4, 0, 0), neck_rot=(6, 0, 0), head_rot=(4, 0, 0),
            l_foot=(0.18, 0.088, 0.22), r_foot=(-0.18, 0.14, 0.64), r_foot_rot=(-38, 0, 0),
            l_hand=(0.20, 1.44, -0.24), r_hand=(-0.20, 1.44, -0.24),
            l_elbow_pole=(0.88, -0.35, 0.35), r_elbow_pole=(-0.88, -0.35, 0.35),
            l_grip=0.85, r_grip=0.85,
        )),
        (18, dict( # EXPLOSIVE IMPACT: lead foot onto forefoot, hips forward, upper torso leans back, tightly folded knee drives into groin!
            root_pos=(0.0, 0.92, 0.34), root_yaw=0, pelvis_rot=(18, 0, 0),
            spine_rot=(4, 0, 0), spine1_rot=(4, 0, 0), spine2_rot=(2, 0, 0), neck_rot=(-10, 0, 0), head_rot=(-8, 0, 0),
            l_foot=(0.16, 0.11, 0.26), l_foot_rot=(-14, 0, 0),
            r_foot=(-0.02, 0.56, 0.14), r_foot_rot=(-68, 0, 0),
            l_hand=(0.26, 1.32, -0.22), r_hand=(-0.26, 1.32, -0.22),
            l_elbow_pole=(0.85, -0.55, 0.25), r_elbow_pole=(-0.85, -0.55, 0.25),
            r_knee_pole=(0.0, 0.45, -1.0), l_grip=0.95, r_grip=0.95,
        )),
        (21, dict( # 3-frame hit-stop knee drive!
            root_pos=(0.0, 0.92, 0.33), root_yaw=0, pelvis_rot=(20, 0, 0),
            spine_rot=(4, 0, 0), spine1_rot=(4, 0, 0), spine2_rot=(2, 0, 0), neck_rot=(-12, 0, 0), head_rot=(-8, 0, 0),
            l_foot=(0.16, 0.11, 0.26), l_foot_rot=(-14, 0, 0),
            r_foot=(-0.02, 0.58, 0.14), r_foot_rot=(-70, 0, 0),
            l_hand=(0.26, 1.28, -0.20), r_hand=(-0.26, 1.28, -0.20),
            l_elbow_pole=(0.85, -0.55, 0.25), r_elbow_pole=(-0.85, -0.55, 0.25),
            r_knee_pole=(0.0, 0.45, -1.0), l_grip=0.95, r_grip=0.95,
        )),
        (34, dict( # Plants right foot, shoves victim away
            root_pos=(0.0, 0.93, 0.44), root_yaw=-4, pelvis_rot=(-4, 0, 0),
            spine_rot=(-4, 0, 0), spine1_rot=(-4, 0, 0), spine2_rot=(-2, 0, 0),
            l_foot=(0.18, 0.088, 0.32), r_foot=(-0.18, 0.088, 0.54),
            l_hand=(0.24, 1.32, 0.06), r_hand=(-0.24, 1.32, 0.06),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=0.85, r_grip=0.85,
        )),
        (53, dict(
            root_pos=(0.0, 0.94, 0.50), root_yaw=-8, pelvis_rot=(-4, 0, 0),
            spine_rot=(-6, 4, 0), spine1_rot=(-4, 4, 0), spine2_rot=(-2, 2, 0),
            l_foot=(0.18, 0.088, 0.36), r_foot=(-0.20, 0.088, 0.62),
            l_hand=(0.24, 1.34, 0.14), r_hand=(-0.26, 1.28, 0.24),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=0.9, r_grip=0.9,
        )),
    ]
    vic = [
        (0, dict(
            root_pos=(0.0, 0.95, -0.34), root_yaw=180, pelvis_rot=(-2, 0, 0),
            l_foot=(-0.16, 0.088, -0.30), r_foot=(0.16, 0.088, -0.38),
            l_hand=(-0.26, 1.20, -0.14), r_hand=(0.26, 1.20, -0.14),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.5, r_grip=0.5,
        )),
        (13, dict( # Shoulders grabbed & yanked slightly forward/down
            root_pos=(0.0, 0.90, -0.28), root_yaw=180, pelvis_rot=(-8, 0, 0),
            spine_rot=(-12, 0, 0), spine1_rot=(-10, 0, 0), spine2_rot=(-8, 0, 0), neck_rot=(6, 0, 0), head_rot=(4, 0, 0),
            l_foot=(-0.16, 0.088, -0.30), r_foot=(0.16, 0.088, -0.38),
            l_hand=(-0.24, 1.30, -0.02), r_hand=(0.24, 1.30, -0.02),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.5, r_grip=0.5,
        )),
        (20, dict( # IMPACT: pulled down into ~60-deg forward fold right over rising knee!
            root_pos=(0.0, 0.90, -0.34), root_yaw=180, pelvis_rot=(-18, 0, 0),
            spine_rot=(-22, 0, 0), spine1_rot=(-18, 0, 0), spine2_rot=(-14, 0, 0), neck_rot=(-10, 0, 0), head_rot=(-8, 0, 0),
            l_foot=(-0.16, 0.12, -0.32), r_foot=(0.16, 0.12, -0.40),
            l_hand=(-0.20, 1.06, -0.16), r_hand=(0.20, 1.06, -0.16),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.3, r_grip=0.3,
        )),
        (36, dict( # Crumples holding groin
            root_pos=(0.0, 0.70, -0.44), root_yaw=180, pelvis_rot=(-14, 0, 0),
            spine_rot=(-32, 0, 0), spine1_rot=(-28, 0, 0), spine2_rot=(-22, 0, 0), neck_rot=(-14, 0, 0), head_rot=(-12, 0, 0),
            l_foot=(-0.16, 0.088, -0.34), r_foot=(0.16, 0.088, -0.44),
            l_hand=(-0.06, 0.68, -0.28), r_hand=(0.06, 0.68, -0.28),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.75, r_grip=0.75,
        )),
        (53, dict( # Collapses to knees
            root_pos=(0.0, 0.48, -0.48), root_yaw=180, pelvis_rot=(-18, 0, 0),
            spine_rot=(-34, 0, 0), spine1_rot=(-30, 0, 0), spine2_rot=(-24, 0, 0), neck_rot=(-14, 0, 0), head_rot=(-12, 0, 0),
            l_foot=(-0.14, 0.088, -0.80), r_foot=(0.14, 0.088, -0.80),
            l_hand=(-0.06, 0.48, -0.34), r_hand=(0.06, 0.48, -0.34),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.8, r_grip=0.8,
        )),
    ]
    return dict(
        id="knee_strike", name="Shoulder-Hold Knee", category="Clinch",
        description="Double-handed shoulder clamp yanking the opponent forward into a brutal rising knee strike to the groin.",
        impactFrame=18, frames=54, attacker_kf=atk, victim_kf=vic,
        contact_pair=("Bip01 R Calf", "Bip01 Pelvis"), max_dist=0.32,
    )


def make_back_kick():
    # 58f (1.90s). NEW: Spinning Rear Back Kick! 180-deg pivot over right shoulder -> piston heel kick backward into groin!
    atk = [
        (0, dict(
            root_pos=(0.0, 0.94, 0.56), root_yaw=-10, pelvis_rot=(-4, 0, 0),
            spine_rot=(-6, 4, 0), spine1_rot=(-4, 4, 0), spine2_rot=(-2, 2, 0),
            l_foot=(0.18, 0.088, 0.42), r_foot=(-0.20, 0.088, 0.68),
            l_hand=(0.24, 1.34, 0.20), r_hand=(-0.26, 1.28, 0.28),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=1.0, r_grip=1.0,
        )),
        (11, dict( # Pivots 180 deg clockwise (facing +Z, back toward victim!) looking over right shoulder!
            root_pos=(0.0, 0.92, 0.46), root_yaw=-170, pelvis_rot=(-10, 0, 0),
            spine_rot=(-10, -14, 0), spine1_rot=(-8, -14, 0), spine2_rot=(-6, -12, 0), neck_rot=(0, -32, 0), head_rot=(0, -28, 0),
            l_foot=(-0.10, 0.088, 0.40), r_foot=(0.10, 0.42, 0.36), r_foot_rot=(-25, -170, 0),
            l_hand=(-0.24, 1.28, 0.72), r_hand=(0.18, 1.26, 0.76),
            l_elbow_pole=(-0.85, -0.45, -0.40), r_elbow_pole=(0.85, -0.45, -0.40),
            l_grip=1.0, r_grip=1.0,
        )),
        (21, dict( # EXPLOSIVE BACK KICK: piston-straight right heel drives BACKWARD straight onto victim groin!
            root_pos=(0.0, 0.86, 0.46), root_yaw=-180, pelvis_rot=(-24, 0, 0),
            spine_rot=(-14, -10, 0), spine1_rot=(-12, -10, 0), spine2_rot=(-10, -10, 0), neck_rot=(6, -34, 0), head_rot=(4, -26, 0),
            l_foot=(-0.06, 0.088, 0.46), l_foot_rot=(0, -180, 0),
            r_foot=(0.0, 0.86, -0.26), r_foot_rot=(18, -180, 0),
            l_hand=(-0.28, 1.16, 0.88), r_hand=(0.24, 1.16, 0.84),
            l_elbow_pole=(-0.85, -0.35, -0.45), r_elbow_pole=(0.85, -0.35, -0.45),
            r_knee_pole=(0.0, -0.60, 0.80), l_grip=1.0, r_grip=1.0,
        )),
        (24, dict( # 3-frame hit-stop peak rear extension!
            root_pos=(0.0, 0.86, 0.45), root_yaw=-180, pelvis_rot=(-26, 0, 0),
            spine_rot=(-14, -10, 0), spine1_rot=(-12, -10, 0), spine2_rot=(-10, -10, 0), neck_rot=(6, -34, 0), head_rot=(4, -26, 0),
            l_foot=(-0.06, 0.088, 0.46), l_foot_rot=(0, -180, 0),
            r_foot=(0.0, 0.88, -0.28), r_foot_rot=(20, -180, 0),
            l_hand=(-0.28, 1.14, 0.90), r_hand=(0.24, 1.14, 0.86),
            l_elbow_pole=(-0.85, -0.35, -0.45), r_elbow_pole=(0.85, -0.35, -0.45),
            r_knee_pole=(0.0, -0.60, 0.80), l_grip=1.0, r_grip=1.0,
        )),
        (38, dict( # Unwinds back toward opponent
            root_pos=(0.0, 0.92, 0.48), root_yaw=-90, pelvis_rot=(-6, 0, 0),
            spine_rot=(-6, -8, 0), spine1_rot=(-4, -6, 0), spine2_rot=(-2, -4, 0),
            l_foot=(0.14, 0.088, 0.42), r_foot=(-0.10, 0.24, 0.56),
            l_hand=(0.26, 1.30, 0.36), r_hand=(-0.26, 1.24, 0.44),
            l_elbow_pole=(0.45, -0.45, 0.85), r_elbow_pole=(-0.45, -0.45, -0.85),
            l_grip=1.0, r_grip=1.0,
        )),
        (57, dict(
            root_pos=(0.0, 0.94, 0.56), root_yaw=-10, pelvis_rot=(-4, 0, 0),
            spine_rot=(-6, 4, 0), spine1_rot=(-4, 4, 0), spine2_rot=(-2, 2, 0),
            l_foot=(0.18, 0.088, 0.42), r_foot=(-0.20, 0.088, 0.68),
            l_hand=(0.24, 1.34, 0.20), r_hand=(-0.26, 1.28, 0.28),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=1.0, r_grip=1.0,
        )),
    ]
    vic = [
        (0, dict(
            root_pos=(0.0, 0.95, -0.44), root_yaw=180, pelvis_rot=(-2, 0, 0),
            l_foot=(-0.16, 0.088, -0.40), r_foot=(0.16, 0.088, -0.48),
            l_hand=(-0.28, 1.22, -0.22), r_hand=(0.28, 1.22, -0.22),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.5, r_grip=0.5,
        )),
        (20, dict(
            root_pos=(0.0, 0.94, -0.42), root_yaw=180, pelvis_rot=(-4, 0, 0),
            l_foot=(-0.16, 0.088, -0.40), r_foot=(0.16, 0.088, -0.48),
            l_hand=(-0.26, 1.18, -0.18), r_hand=(0.26, 1.18, -0.18),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.5, r_grip=0.5,
        )),
        (23, dict( # IMPACT: launched back slightly off heels!
            root_pos=(0.0, 1.04, -0.52), root_yaw=180, pelvis_rot=(-20, 0, 0),
            spine_rot=(14, 0, 0), spine1_rot=(12, 0, 0), spine2_rot=(10, 0, 0), neck_rot=(20, 0, 0), head_rot=(18, 0, 0),
            l_foot=(-0.16, 0.18, -0.42), r_foot=(0.16, 0.18, -0.50),
            l_hand=(-0.40, 1.08, -0.26), r_hand=(0.40, 1.08, -0.26),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.1, r_grip=0.1,
        )),
        (40, dict( # Doubles over stumbling back
            root_pos=(0.0, 0.72, -0.60), root_yaw=180, pelvis_rot=(-16, 0, 0),
            spine_rot=(-34, 0, 0), spine1_rot=(-30, 0, 0), spine2_rot=(-22, 0, 0), neck_rot=(-16, 0, 0), head_rot=(-12, 0, 0),
            l_foot=(-0.16, 0.088, -0.52), r_foot=(0.16, 0.088, -0.60),
            l_hand=(-0.06, 0.70, -0.42), r_hand=(0.06, 0.70, -0.42),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.75, r_grip=0.75,
        )),
        (57, dict( # Collapses to knees
            root_pos=(0.0, 0.48, -0.64), root_yaw=180, pelvis_rot=(-18, 0, 0),
            spine_rot=(-36, 0, 0), spine1_rot=(-32, 0, 0), spine2_rot=(-24, 0, 0), neck_rot=(-16, 0, 0), head_rot=(-12, 0, 0),
            l_foot=(-0.14, 0.088, -0.96), r_foot=(0.14, 0.088, -0.96),
            l_hand=(-0.06, 0.48, -0.46), r_hand=(0.06, 0.48, -0.46),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.8, r_grip=0.8,
        )),
    ]
    return dict(
        id="back_kick", name="Back Kick", category="Standing",
        description="Sharp 180-degree shoulder pivot firing a piston-straight rear heel kick straight into the groin.",
        impactFrame=21, frames=58, attacker_kf=atk, victim_kf=vic,
        contact_pair=("Bip01 R Foot", "Bip01 Pelvis"), max_dist=0.28,
    )


def make_elbow_ground():
    # 60f (1.97s). Ground Elbow Drop positioned on the FAR side facing camera so impact is 100% unobstructed!
    atk = [
        (0, dict(
            root_pos=(-0.44, 0.94, 0.02), root_yaw=-62, pelvis_rot=(-6, 0, 0),
            spine_rot=(-8, -6, 0), spine1_rot=(-6, -6, 0), spine2_rot=(-4, -4, 0), neck_rot=(-10, 0, 0), head_rot=(-8, 0, 0),
            l_foot=(-0.40, 0.088, 0.18), r_foot=(-0.50, 0.088, -0.14),
            l_hand=(-0.20, 1.24, 0.18), r_hand=(-0.24, 1.24, -0.22),
            l_elbow_pole=(-0.65, -0.35, 0.65), r_elbow_pole=(-0.65, -0.35, -0.65),
            l_grip=1.0, r_grip=1.0,
        )),
        (14, dict( # Raises left elbow high overhead on camera side, fist tucked near chest so ELBOW POINT aims straight down!
            root_pos=(-0.44, 0.88, -0.06), root_yaw=-72, pelvis_rot=(-10, 0, 0),
            spine_rot=(-8, -10, 8), spine1_rot=(-6, -8, 6), spine2_rot=(-4, -6, 4), neck_rot=(-14, 0, 0), head_rot=(-10, 0, 0),
            l_foot=(-0.40, 0.088, 0.12), r_foot=(-0.50, 0.088, -0.22),
            l_hand=(-0.12, 1.38, 0.08), r_hand=(-0.20, 1.18, -0.36),
            l_elbow_pole=(-0.30, 0.90, 0.35), r_elbow_pole=(-0.60, -0.40, -0.65),
            l_grip=1.0, r_grip=1.0,
        )),
        (22, dict( # IMPACT: full body-weight drop driving ELBOW point straight down onto supine victim's groin!
            root_pos=(-0.34, 0.40, -0.22), root_yaw=-84, pelvis_rot=(-26, 0, 0),
            spine_rot=(-22, -6, 0), spine1_rot=(-18, -4, 0), spine2_rot=(-14, -4, 0), neck_rot=(-12, 0, 0), head_rot=(-8, 0, 0),
            l_foot=(-0.44, 0.088, 0.18), r_foot=(-0.44, 0.088, -0.58),
            l_hand=(-0.10, 0.46, -0.24), r_hand=(-0.14, 0.34, -0.48),
            l_elbow_pole=(0.80, -0.55, 0.0), r_elbow_pole=(-0.60, 0.30, -0.70),
            l_grip=1.0, r_grip=1.0,
        )),
        (27, dict( # Heavy hit-stop + weight crush
            root_pos=(-0.33, 0.38, -0.23), root_yaw=-84, pelvis_rot=(-28, 0, 0),
            spine_rot=(-24, -6, 0), spine1_rot=(-20, -4, 0), spine2_rot=(-14, -4, 0), neck_rot=(-12, 0, 0), head_rot=(-8, 0, 0),
            l_foot=(-0.44, 0.088, 0.18), r_foot=(-0.44, 0.088, -0.58),
            l_hand=(-0.10, 0.44, -0.24), r_hand=(-0.14, 0.32, -0.48),
            l_elbow_pole=(0.80, -0.55, 0.0), r_elbow_pole=(-0.60, 0.30, -0.70),
            l_grip=1.0, r_grip=1.0,
        )),
        (44, dict( # Pushes up off victim
            root_pos=(-0.44, 0.80, -0.08), root_yaw=-72, pelvis_rot=(-12, 0, 0),
            spine_rot=(-10, -6, 0), spine1_rot=(-8, -4, 0), spine2_rot=(-4, -4, 0),
            l_foot=(-0.40, 0.088, 0.10), r_foot=(-0.50, 0.088, -0.24),
            l_hand=(-0.20, 1.08, 0.06), r_hand=(-0.24, 1.12, -0.28),
            l_elbow_pole=(-0.65, -0.35, 0.65), r_elbow_pole=(-0.65, -0.35, -0.65),
            l_grip=1.0, r_grip=1.0,
        )),
        (59, dict(
            root_pos=(-0.44, 0.94, 0.02), root_yaw=-62, pelvis_rot=(-6, 0, 0),
            spine_rot=(-8, -6, 0), spine1_rot=(-6, -6, 0), spine2_rot=(-4, -4, 0), neck_rot=(-10, 0, 0), head_rot=(-8, 0, 0),
            l_foot=(-0.40, 0.088, 0.18), r_foot=(-0.50, 0.088, -0.14),
            l_hand=(-0.20, 1.24, 0.18), r_hand=(-0.24, 1.24, -0.22),
            l_elbow_pole=(-0.65, -0.35, 0.65), r_elbow_pole=(-0.65, -0.35, -0.65),
            l_grip=1.0, r_grip=1.0,
        )),
    ]
    vic = [
        (0, dict(
            root_pos=(0.0, 0.12, -0.28), root_yaw=0, pelvis_rot=(90, 0, 0),
            neck_rot=(-8, 0, 0), head_rot=(-6, 0, 0),
            l_foot=(0.18, 0.09, -1.14), r_foot=(-0.18, 0.09, -1.14),
            l_hand=(0.24, 0.32, 0.08), r_hand=(-0.24, 0.32, 0.08),
            l_elbow_pole=SUPINE_L_ELBOW, r_elbow_pole=SUPINE_R_ELBOW,
            l_knee_pole=SUPINE_L_KNEE, r_knee_pole=SUPINE_R_KNEE,
            l_grip=0.35, r_grip=0.35,
        )),
        (21, dict(
            root_pos=(0.0, 0.12, -0.28), root_yaw=0, pelvis_rot=(90, 0, 0),
            neck_rot=(-10, 0, 0), head_rot=(-6, 0, 0),
            l_foot=(0.18, 0.09, -1.14), r_foot=(-0.18, 0.09, -1.14),
            l_hand=(0.20, 0.38, -0.02), r_hand=(-0.20, 0.38, -0.02),
            l_elbow_pole=SUPINE_L_ELBOW, r_elbow_pole=SUPINE_R_ELBOW,
            l_knee_pole=SUPINE_L_KNEE, r_knee_pole=SUPINE_R_KNEE,
            l_grip=0.5, r_grip=0.5,
        )),
        (25, dict( # IMPACT: knees snap up, torso curls violently clutching groin!
            root_pos=(0.0, 0.14, -0.28), root_yaw=0, pelvis_rot=(85, 0, 0),
            spine_rot=(-20, 0, 0), spine1_rot=(-18, 0, 0), spine2_rot=(-14, 0, 0), neck_rot=(-14, 0, 0), head_rot=(-10, 0, 0),
            l_foot=(0.16, 0.10, -0.84), r_foot=(-0.16, 0.10, -0.84),
            l_hand=(0.12, 0.34, -0.18), r_hand=(-0.12, 0.34, -0.18),
            l_elbow_pole=SUPINE_L_ELBOW, r_elbow_pole=SUPINE_R_ELBOW,
            l_knee_pole=SUPINE_L_KNEE, r_knee_pole=SUPINE_R_KNEE,
            l_grip=0.9, r_grip=0.9,
        )),
        (59, dict(
            root_pos=(0.0, 0.12, -0.28), root_yaw=0, pelvis_rot=(86, 0, 0),
            spine_rot=(-20, 0, 0), spine1_rot=(-18, 0, 0), spine2_rot=(-14, 0, 0), neck_rot=(-10, 0, 0), head_rot=(-8, 0, 0),
            l_foot=(0.16, 0.09, -0.84), r_foot=(-0.16, 0.09, -0.84),
            l_hand=(0.10, 0.28, -0.24), r_hand=(-0.10, 0.28, -0.24),
            l_elbow_pole=SUPINE_L_ELBOW, r_elbow_pole=SUPINE_R_ELBOW,
            l_knee_pole=SUPINE_L_KNEE, r_knee_pole=SUPINE_R_KNEE,
            l_grip=0.8, r_grip=0.8,
        )),
    ]
    return dict(
        id="elbow_ground", name="Ground Elbow Drop", category="Grounded",
        description="High-chambered body-weight drop driving the point of the elbow straight down onto a supine opponent's groin.",
        impactFrame=22, frames=60, attacker_kf=atk, victim_kf=vic,
        contact_pair=("Bip01 L Forearm", "Bip01 Pelvis"), max_dist=0.42,
    )


def make_elbow_standing():
    # 52f (1.70s). Standing Elbow Strike! Deep ducking lunge driving right elbow point straight INTO standing victim's groin!
    atk = [
        (0, dict(
            root_pos=(0.02, 0.93, 0.56), root_yaw=-12, pelvis_rot=(-4, 0, 0),
            spine_rot=(-6, 6, 0), spine1_rot=(-4, 4, 0), spine2_rot=(-2, 2, 0),
            l_foot=(0.20, 0.088, 0.42), r_foot=(-0.20, 0.088, 0.68),
            l_hand=(0.28, 1.34, 0.22), r_hand=(-0.26, 1.28, 0.28),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=1.0, r_grip=1.0,
        )),
        (11, dict( # Deep crouch windup: left fist stays in clean high guard, right elbow coils back low!
            root_pos=(0.06, 0.68, 0.46), root_yaw=-24, pelvis_rot=(-16, 0, 0),
            spine_rot=(-10, -8, 0), spine1_rot=(-8, -6, 0), spine2_rot=(-6, -6, 0), neck_rot=(10, 18, 0), head_rot=(6, 14, 0),
            l_foot=(0.24, 0.088, 0.28), r_foot=(-0.18, 0.088, 0.68),
            l_hand=(0.34, 1.18, 0.22), r_hand=(-0.26, 0.88, 0.36),
            l_elbow_pole=(0.85, -0.50, 0.35), r_elbow_pole=(-0.92, -0.35, 0.45),
            l_grip=1.0, r_grip=1.0,
        )),
        (17, dict( # EXPLOSIVE IMPACT: crouching twist driving RIGHT ELBOW straight into standing victim's groin!
            root_pos=(0.06, 0.66, 0.34), root_yaw=14, pelvis_rot=(-18, 0, 0),
            spine_rot=(-10, 10, 0), spine1_rot=(-8, 8, 0), spine2_rot=(-6, 8, 0), neck_rot=(10, -14, 0), head_rot=(8, -10, 0),
            l_foot=(0.24, 0.088, 0.18), r_foot=(-0.16, 0.14, 0.62), r_foot_rot=(-26, 12, 0),
            l_hand=(0.36, 1.12, 0.28), r_hand=(0.02, 1.00, 0.06),
            l_elbow_pole=(0.85, -0.55, 0.35), r_elbow_pole=(-0.35, -0.40, -0.85),
            l_grip=1.0, r_grip=1.0,
        )),
        (20, dict( # 3-frame hit-stop!
            root_pos=(0.06, 0.67, 0.33), root_yaw=16, pelvis_rot=(-18, 0, 0),
            spine_rot=(-10, 12, 0), spine1_rot=(-8, 10, 0), spine2_rot=(-6, 8, 0), neck_rot=(10, -16, 0), head_rot=(8, -12, 0),
            l_foot=(0.24, 0.088, 0.18), r_foot=(-0.16, 0.15, 0.62), r_foot_rot=(-28, 14, 0),
            l_hand=(0.36, 1.12, 0.28), r_hand=(0.02, 1.02, 0.04),
            l_elbow_pole=(0.85, -0.55, 0.35), r_elbow_pole=(-0.35, -0.40, -0.85),
            l_grip=1.0, r_grip=1.0,
        )),
        (34, dict(
            root_pos=(0.04, 0.89, 0.48), root_yaw=4, pelvis_rot=(-6, 0, 0),
            spine_rot=(-4, 4, 0), spine1_rot=(-4, 4, 0), spine2_rot=(-2, 2, 0),
            l_foot=(0.22, 0.088, 0.34), r_foot=(-0.18, 0.088, 0.62),
            l_hand=(0.30, 1.30, 0.20), r_hand=(-0.20, 1.20, 0.24),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=0.95, r_grip=1.0,
        )),
        (51, dict(
            root_pos=(0.02, 0.93, 0.56), root_yaw=-12, pelvis_rot=(-4, 0, 0),
            spine_rot=(-6, 6, 0), spine1_rot=(-4, 4, 0), spine2_rot=(-2, 2, 0),
            l_foot=(0.20, 0.088, 0.42), r_foot=(-0.20, 0.088, 0.68),
            l_hand=(0.28, 1.34, 0.22), r_hand=(-0.26, 1.28, 0.28),
            l_elbow_pole=(0.85, -0.45, 0.40), r_elbow_pole=(-0.85, -0.45, 0.40),
            l_grip=1.0, r_grip=1.0,
        )),
    ]
    vic = [
        (0, dict(
            root_pos=(0.0, 0.95, -0.34), root_yaw=180, pelvis_rot=(-2, 0, 0),
            l_foot=(-0.16, 0.088, -0.30), r_foot=(0.16, 0.088, -0.40),
            l_hand=(-0.26, 1.20, -0.10), r_hand=(0.26, 1.20, -0.10),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.5, r_grip=0.5,
        )),
        (16, dict(
            root_pos=(0.0, 0.94, -0.34), root_yaw=180, pelvis_rot=(-4, 0, 0),
            l_foot=(-0.16, 0.088, -0.30), r_foot=(0.16, 0.088, -0.40),
            l_hand=(-0.24, 1.28, -0.02), r_hand=(0.24, 1.28, -0.02),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.4, r_grip=0.4,
        )),
        (19, dict( # VIOLENT LIFT from elbow impact!
            root_pos=(0.0, 1.06, -0.40), root_yaw=180, pelvis_rot=(-18, 0, 0),
            spine_rot=(14, 0, 0), spine1_rot=(12, 0, 0), spine2_rot=(10, 0, 0), neck_rot=(20, 0, 0), head_rot=(18, 0, 0),
            l_foot=(-0.16, 0.20, -0.32), r_foot=(0.16, 0.20, -0.40),
            l_hand=(-0.38, 1.10, -0.18), r_hand=(0.38, 1.10, -0.18),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.1, r_grip=0.1,
        )),
        (34, dict(
            root_pos=(0.0, 0.72, -0.48), root_yaw=180, pelvis_rot=(-14, 0, 0),
            spine_rot=(-32, 0, 0), spine1_rot=(-28, 0, 0), spine2_rot=(-22, 0, 0), neck_rot=(-16, 0, 0), head_rot=(-12, 0, 0),
            l_foot=(-0.16, 0.088, -0.36), r_foot=(0.16, 0.088, -0.48),
            l_hand=(-0.06, 0.70, -0.30), r_hand=(0.06, 0.70, -0.30),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.75, r_grip=0.75,
        )),
        (51, dict(
            root_pos=(0.0, 0.48, -0.52), root_yaw=180, pelvis_rot=(-18, 0, 0),
            spine_rot=(-34, 0, 0), spine1_rot=(-30, 0, 0), spine2_rot=(-24, 0, 0), neck_rot=(-16, 0, 0), head_rot=(-12, 0, 0),
            l_foot=(-0.14, 0.088, -0.84), r_foot=(0.14, 0.088, -0.84),
            l_hand=(-0.06, 0.48, -0.36), r_hand=(0.06, 0.48, -0.36),
            l_elbow_pole=VIC_L_ELBOW, r_elbow_pole=VIC_R_ELBOW, l_grip=0.8, r_grip=0.8,
        )),
    ]
    return dict(
        id="elbow_standing", name="Standing Elbow Strike", category="Clinch",
        description="Deep crouching lunge driving an explosive rising right elbow point straight into the standing opponent's groin.",
        impactFrame=17, frames=52, attacker_kf=atk, victim_kf=vic,
        contact_pair=("Bip01 R Forearm", "Bip01 Pelvis"), max_dist=0.38,
    )


def main():
    pab_path, out_dir = parse_args()
    out_dir.mkdir(parents=True, exist_ok=True)
    with open(pab_path, "r", encoding="utf-8") as f:
        pab_data = json.load(f)

    solver = RigPoseSolver(pab_data)

    # Rest-pose round-trip sanity check: bind world pose MUST produce identity deltas!
    rest_deltas = solver.to_local_deltas(solver.bind_w, {})
    max_q_err = max(abs(rest_deltas[bn][0][3] - 1.0) for bn in ANIM_BONES)
    max_p_err = max(max(abs(x) for x in rest_deltas[bn][1]) for bn in ANIM_BONES)
    assert max_q_err < 1e-4 and max_p_err < 1e-4, f"Rest-pose delta non-identity: q={max_q_err}, p={max_p_err}"
    print(f"[OK] phm_01.pab rest-pose verified across {len(ANIM_BONES)} bones (max_q_err={max_q_err:.2e}, max_p_err={max_p_err:.2e})")

    finishers = [
        make_groin_punch(),
        make_groin_kick(),
        make_groin_stomp(),
        make_groin_grab(),
        make_knee_strike(),
        make_back_kick(),
        make_elbow_ground(),
        make_elbow_standing(),
    ]

    for fin in finishers:
        atk_clip, atk_wm = pack_role_clip(solver, fin["attacker_kf"], fin["frames"])
        vic_clip, vic_wm = pack_role_clip(solver, fin["victim_kf"], fin["frames"])

        imp = fin["impactFrame"]
        a_bn, v_bn = fin["contact_pair"]
        a_pos = atk_wm[imp][a_bn].to_translation()
        v_pos = vic_wm[imp][v_bn].to_translation()
        dist = (a_pos - v_pos).length
        print(f"  [{fin['id']}] frames={fin['frames']} dur={atk_clip['duration']:.2f}s impact@{imp}: {a_bn}->{v_bn} dist={dist:.3f}m")
        assert dist < fin["max_dist"], f"{fin['id']} impact contact too far: {dist:.3f}m (max {fin['max_dist']})"

        payload = {
            "id": fin["id"],
            "name": fin["name"],
            "category": fin["category"],
            "description": fin["description"],
            "impactFrame": imp,
            "attacker": atk_clip,
            "victim": vic_clip,
        }
        out_path = out_dir / f"{fin['id']}.json"
        with open(out_path, "w", encoding="utf-8") as f:
            json.dump(payload, f, separators=(",", ":"))
        print(f"    -> wrote {out_path} ({out_path.stat().st_size} B)")


if __name__ == "__main__":
    main()
