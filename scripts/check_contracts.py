"""Check schemas, packaging, runtime references, simulated input and optional GPU rendering."""
import argparse
from copy import deepcopy
import json
import math
from pathlib import Path
import struct
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from jsonschema import Draft202012Validator

from package import ROOT, build, read_json, validate
from send_pose import frame


def require(ok, reason):
    if not ok:
        raise AssertionError(reason)


def replace_glb(data, edit):
    length = struct.unpack_from("<I", data, 12)[0]
    gltf = json.loads(data[20:20 + length])
    edit(gltf)
    doc = json.dumps(gltf, separators=(",", ":")).encode()
    doc += b" " * (-len(doc) % 4)
    tail = data[20 + length:]
    return struct.pack("<4sIIII", b"glTF", 2, 20 + len(doc) + len(tail), len(doc), 0x4E4F534A) + doc + tail


def check_eyes(views, output, supported):
    from PIL import Image
    required = {"13_eyes_hands": "hand", "14_eyes_floor": "foot", "15_eyes_level": None,
                "16_eyes_rotation": "foot"}
    if not supported:
        require(not views, "unexpected first-person rendering")
        return
    require({v["name"] for v in views} == set(required), "missing first-person view")
    for view in views:
        name = view["name"]
        limb = required[name]
        with Image.open(output / (name + ".png")) as image:
            require(image.size == (1280, 720) and image.getchannel("A").getextrema() == (255, 255),
                    f"{name}: output should be opaque")
            image = image.convert("RGB")
        require(image.getpixel((640, 32)) == (0, 0, 0), f"{name}: toolbar or background is visible")
        if name != "16_eyes_rotation":
            require(len(view["error_m"]) >= 14 and max(view["error_m"].values()) < 1e-5,
                    f"{name}: incorrect metric targets")
        if limb:
            for side in ["left", "right"]:
                x, y = view["visible_px"][side + "_" + limb]
                require(0 < y < 720 and (0 < x < 640 if side == "left" else 640 < x < 1280),
                        f"{name}: wrong side")
                require(any(image.getpixel((round(x), round(y)))), f"{name}: missing {side} {limb}")
        else:
            require(image.getbbox() is None, "head or controls visible in neutral view")
    print(f"{output.name}: first-person hands, feet, rotations, level black and opaque background passed")


def exercise(engine, schemas, temp, gpu):
    count = 0
    for name in ["nova-motion", "nova-studio", "orbit-step"]:
        source = ROOT / "examples/avatars" / name
        if not source.is_dir():
            continue
        manifest = read_json(source / "manifest.json")
        schemas["manifest-v2"].validate(manifest)
        for field, kind in [("materials", "materials-v1"), ("physics", "physics-v1")]:
            if field in manifest and manifest[field].endswith(".json"):
                schemas[kind].validate(read_json(source / manifest[field]))
        package = build(source, temp / (source.name + ".avatar"), engine)
        check = build(source, temp / "copy.avatar", engine)
        require(check.read_bytes() == package.read_bytes(), "repeated build changed bytes")
        report = validate(package, engine, temp / (source.name + ".json"))
        require(report["id"] == manifest["id"] and report["kind"] == manifest["kind"], "incorrect identity")
        require(set(report["joints"]) == set(manifest["rig"]["humanoid"]), "incorrect roles")
        require(set(report["actions"]) >= {c["id"] for c in manifest["actions"]}, "missing actions")
        bind = report["bind_pose"]
        require(set(bind) == set(report["joints"]), "missing rest transforms")
        for role, rest in bind.items():
            require(rest["bone"] == manifest["rig"]["humanoid"][role], "rest pose role mismatch")
            for rotation in ["local_rotation", "world_rotation"]:
                require(abs(sum(x*x for x in rest[rotation]) - 1) < 1e-5, "invalid rotation")
        require(bind["head"]["parent_role"] == "neck", "missing mapped parent")
        caps = report["capabilities"]
        require(all(caps[k] for k in ("blink", "face", "body", "lean", "idle", "follow_cursor")), "missing shared capabilities")
        require(caps["sway"] == (source.name == "nova-motion"), "incorrect sway support")
        for key in ("arms", "legs", "position", "first_person"):
            require(caps[key] == (source.name != "nova-studio"), f"incorrect {key} support")
        first = report["first_person"]
        if caps["first_person"]:
            expected = [x+y for x, y in zip(bind["head"]["world_position"], manifest["first_person"]["eye_offset_m"])]
            require(math.dist(first["position_m"], expected) < 1e-5, "incorrect optical centre")
            require(first["forward"] == [0, 0, 1] and first["up"] == [0, 1, 0], "incorrect axes")
        else:
            require(first is None, "missing rig reports eyes")
        if "hips" in bind:
            left, right, hips = [bind[key]["world_position"] for key in ("left_upper_arm", "right_upper_arm", "hips")]
            span = math.dist(hips, [(a+b)/2 for a, b in zip(left, right)])
            require(math.isclose(report["screen_root_unit_m"], span, rel_tol=1e-5), "incorrect screen translation unit")
        else:
            require(report["screen_root_unit_m"] is None, "translation without hips")
        if source.name == "nova-motion":
            require(report["physics"]["chains"] == 1, "missing physics chain")
        if source.name == "nova-studio":
            require(not report["segments"] and "@wave" not in report["actions"], "bust claims arms")
        else:
            require(len(report["segments"]) >= 8 and "@wave" in report["actions"], "missing limbs")
        if gpu:
            from PIL import Image, ImageChops
            output = gpu / source.name
            output.mkdir(parents=True, exist_ok=True)
            subprocess.run([engine, "--model", package, "--verify-dir", output], check=True)
            base = Image.open(output / "01_front_studio.png").convert("RGB")
            for image in ["07_torso.png", "09_action.png"] + (["08_body.png", "10_wave.png"] if report["segments"] else []):
                other = Image.open(output / image).convert("RGB")
                require(ImageChops.difference(base, other).getbbox(), f"unchanged {source.name} {image}")
            if report["segments"]:
                checks = read_json(output / "verify_audit.json")["projections"]
                require(len(checks) == 3, "missing projection audit")
                for check in checks:
                    errors = check["error_deg"]
                    require(set(errors) == set(report["segments"]), "untested projected segments")
                    require(all(e is not None and e < .01 for e in errors.values()), f"incorrect projection {check}")
                    with Image.open(output / check["image"]) as rendered:
                        require(rendered.size == base.size and rendered.convert("RGB").getcolors(100) is None, "empty frame")
                    print(f"{name} {check['image']} max error {max(errors.values()):.6f} degrees")
                with Image.open(output / checks[1]["image"]) as a, Image.open(output / checks[2]["image"]) as b:
                    require(ImageChops.difference(a.convert("RGB"), b.convert("RGB")).getbbox(), "lens did not change")
            audit = read_json(output / "verify_audit.json")
            require(audit["hit_probes"] == 2, "missing transparent or solid hit test")
            check_eyes(audit["first_person"], output, caps["first_person"])
            for image in ["03_transparent.png", "04_pet.png"]:
                alpha = Image.open(output / image).getchannel("A")
                require(alpha.getextrema() == (0, 255), "incorrect transparent background")
        count += 1
    require(count >= 3, "missing sample packages")
    print(f"{count} deterministic packages and capability reports passed")
    with ZipFile(temp / "nova-motion.avatar") as z:
        original = {name: z.read(name) for name in z.namelist()}

    rejected = 0

    def attempt(name, key, edit, valid=False, source=original):
        nonlocal rejected
        files = source.copy()
        if key == "model.glb":
            files[key] = replace_glb(files[key], edit)
        elif isinstance(edit, bytes):
            files[key] = edit
        else:
            obj = json.loads(files[key])
            edit(obj)
            files[key] = json.dumps(obj).encode()
        package = temp / f"{name}.avatar"
        with ZipFile(package, "w") as archive:
            for path, data in files.items():
                archive.writestr(path, data)
        report = temp / f"{name}.json"
        result = subprocess.run([engine, "--validate", package, "--report", report], capture_output=True)
        info = read_json(report)
        require((result.returncode == 0) == valid and info["valid"] == valid,
                f"{name} unexpected result {info.get('error')}")
        if not valid:
            require(info.get("error"), f"{name}: missing reason")
            rejected += 1
        return info.get("package")

    basic = {"schema_version": 2, "kind": "glb", "id": "static",
             "name": "展示角色", "model": "model.glb", "version": "1.0.0"}
    schemas["manifest-v2"].validate(basic)
    static = attempt("static", "manifest.json", json.dumps(basic).encode(), valid=True)
    require(not static["joints"] and not static["actions"], "unmapped rig claims actions")
    require(not any(v for k, v in static["capabilities"].items() if k != "emission"),
            "static character claims tracking or sway")
    print("minimal unbound character passed")

    errors = {
        "duplicate": b'{"id":"first",' + original["manifest.json"].lstrip()[1:],
        "old": lambda m: m.update(schema_version=1),
        "missing_kind": lambda m: m.pop("kind"),
        "legacy": lambda m: m["rig"].update(head_bone="Head"),
        "bad_version": lambda m: m.update(version="01.0.0"),
        "bad_view": lambda m: m["views"].update(bust="unknown"),
        "bad_pet": lambda m: m["pet"].update(tap_action="unknown"),
        "bad_eye": lambda m: m["first_person"].update(eye_offset_m=[0, 100, 0]),
        "bad_axes": lambda m: m["first_person"].update(up=[0, 0, -1]),
        "bad_forward": lambda m: m["first_person"].update(forward=[0, 0, 0]),
        "missing_eyes": lambda m: m.update(first_person={}),
        "bad_hide": lambda m: m["first_person"].update(hide_meshes=["missing"]),
        "bad_keep": lambda m: m["first_person"].update(hide_meshes=["badge"], keep_meshes=["badge"]),
        "bad_role": lambda m: m["rig"]["humanoid"].update(head="unknown"),
        "dup_role": lambda m: m["rig"]["humanoid"].update(head=m["rig"]["humanoid"]["hips"]),
        "bad_torso": lambda m: m["rig"]["torso"].reverse(),
        "bad_face": lambda m: m["rig"]["face"][0].update(morph="missing"),
        "bad_mesh": lambda m: m["toggles"][0].update(meshes=["missing"]),
        "empty_expression": lambda m: m["expressions"][0].update(morphs={}),
        "missing_jaw": lambda m: m["expressions"][0].update(jaw_deg=0),
        "null_jaw": lambda m: m["expressions"][0].update(jaw_deg=None),
        "bad_expression": lambda m: m["expressions"][0].update(morphs={"missing": 0.3}),
        "bad_track": lambda m: m["actions"][0]["tracks"][0]["keys"][1].update(t=0),
        "bad_extension": lambda m: m.update(extensions={"custom": {}}),
    }
    for name, change in errors.items():
        attempt(name, "manifest.json", change)
    attempt("bad_material", "materials.json", lambda m: m[0].update(prefix="missing"))
    attempt("bad_collider", "physics.json", lambda p: p["colliders"][0].update(radius=0))
    attempt("unknown_collider", "physics.json", lambda p: p["phys_bones"][0].update(colliders=["none"]))
    attempt("duplicate_chain", "physics.json", lambda p: p["phys_bones"].append(deepcopy(p["phys_bones"][0])))
    attempt("missing_root", "physics.json", lambda p: p["phys_bones"][0].update(root_bone="unknown"))
    attempt("branch", "physics.json", lambda p: p["phys_bones"][0].update(root_bone="axis.02"))
    attempt("constraint_cycle", "physics.json", lambda p: p.update(constraints=[
        {"source": "axis.05", "target": "axis.11", "weight": 1},
        {"source": "axis.11", "target": "axis.05", "weight": 1}]))
    attempt("bad_skin", "model.glb", lambda g: g["meshes"][0]["primitives"][0]["attributes"].pop("WEIGHTS_0"))
    def multi_skin(doc):
        doc["skins"].append(deepcopy(doc["skins"][0]))
        next(n for n in doc["nodes"] if "mesh" in n)["skin"] = 1
    attempt("multi_skin", "model.glb", multi_skin, valid=True)
    with ZipFile(temp / "orbit-step.avatar") as z:
        second = {name: z.read(name) for name in z.namelist()}
    for name, change in {
        "unknown_kind": lambda m: m.update(kind="flat"),
        "wrong_model_type": lambda m: m.update(model="manifest.json"),
        "missing_model": lambda m: m.update(model="missing.glb"),
        "inverted_foot": lambda m: m["rig"]["humanoid"].update(left_toes=m["rig"]["humanoid"].pop("left_upper_leg")),
        "wrong_side": lambda m: m["rig"]["humanoid"].update(right_hand=m["rig"]["humanoid"].pop("left_hand")),
        "wrong_branch": lambda m: m["rig"]["humanoid"].update(left_foot=m["rig"]["humanoid"].pop("right_foot")),
        "bad_yaw": lambda m: m["camera_presets"][0].update(yaw=7),
        "bad_pitch": lambda m: m["camera_presets"][0].update(pitch=1.57),
        "bad_angle": lambda m: m["actions"][0]["tracks"][0]["keys"][0].update(degrees=[0, 181, 0]),
    }.items():
        attempt(name, "manifest.json", change, source=second)
    for name, change in {
        "singular_parent": lambda g: g["nodes"][0].update(scale=[1, 0, 1]),
        "same_pivot": lambda g: g["nodes"][6].update(translation=[0, 0, 0]),
        "duplicate_joint": lambda g: g["skins"][0].update(joints=[0] + g["skins"][0]["joints"][:-1]),
        "duplicate_bone_name": lambda g: g["nodes"][1].update(name=g["nodes"][0]["name"]),
    }.items():
        attempt(name, "model.glb", change, source=second)
    print(f"{rejected} invalid packages rejected, shared armature accepted")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--engine", type=Path, default=ROOT / "release/LumaStage.exe")
    cli.add_argument("--gpu", type=Path, help="Write render verification PNGs to this directory")
    args = cli.parse_args()
    schemas = {}
    for file in (ROOT / "schemas").glob("*.schema.json"):
        doc = read_json(file)
        Draft202012Validator.check_schema(doc)
        schemas[file.name.split(".")[0]] = Draft202012Validator(doc)
    control = schemas["control-v1"]
    require(control.schema["$defs"]["role"] == schemas["manifest-v2"].schema["$defs"]["role"], "role drift")
    for mode in ["directions", "joints", "eyes"]:
        for i in range(120):
            control.validate({"seq": i, **frame(i / 10, mode)})
    control.validate({"pose": None})
    control.validate({"control": {"action": "@nod"}, "smile": 0.5})
    control.validate({"pose": {"screen_root": [.25, -.5]}})
    for bad in [
        {"pose": {"root": [0, 0, 0], "screen_root": [0, 0]}},
        {"pose": {"screen_root": [2.1, 0]}},
        {"pose": {"screen_root": [1, 1, 0]}},
        {"control": {"toggles": {}}},
        {"seq": 1},
        {"yaw": 0.5, "unknown": 1},
        {"pose": {}},
        {"pose": {"directions": {"hips": [1, 1]}}},
        {"pose": {"joints": {"hips": [0, 0, 0, 1]}, "positions": {"head": [0, 1, 0]}}},
        {"pose": {"eye_center": [0, 1.5, 0]}},
        {"pose": {**frame(0, "eyes")["pose"], "directions": {"left_upper_arm": [1, 0]}}},
        {"pose": {**frame(0, "eyes")["pose"], "screen_root": [0, 0]}},
        {"pose": {**frame(0, "eyes")["pose"], "positions": {"left_hand": [0, 110, 0]}}},
        {"pose": {**frame(0, "eyes")["pose"], "eye_center": [0, 1.5]}},
    ]:
        require(not control.is_valid(bad), f"accepted invalid device frame {bad}")
    print(f"{len(schemas)} schemas and simulated device frames passed")
    with TemporaryDirectory() as temp:
        exercise(args.engine.resolve(strict=True), schemas, Path(temp), args.gpu)


if __name__ == "__main__":
    main()
