"""Build a self-contained .avatar v2 from a manifest directory, then validate before replacing."""
import argparse
import json
import re
import shutil
import subprocess
import tempfile
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED, ZipInfo

ROOT = Path(__file__).resolve().parents[1]


def read_json(path):
    def unique(pairs):
        obj = {}
        for key, value in pairs:
            if key in obj:
                raise ValueError(f"{path}: duplicate key {key}")
            obj[key] = value
        return obj

    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)


def collect(source):
    source = source.resolve(strict=True)
    paths = {}

    def add(name):
        if not isinstance(name, str) or not name or len(name.encode()) > 240 or any(
            c in name for c in "\\:\x00"
        ) or any(part in ("", ".", "..") for part in name.split("/")):
            raise ValueError(f"Invalid relative path {name!r}")
        path = (source / name).resolve(strict=True)
        if not path.is_relative_to(source) or not path.is_file():
            raise ValueError(f"Not a file under {source}: {name}")
        paths[name] = path
        return path

    data = read_json(add("manifest.json"))
    if data.get("schema_version") != 2 or data.get("kind") != "glb":
        raise ValueError("Expected .avatar v2 manifest and kind glb")
    if not re.fullmatch(r"[a-z0-9_-]{1,64}", data["id"]):
        raise ValueError("Invalid package id")
    if not data["model"].endswith(".glb"):
        raise ValueError("Expected a .glb model")
    add(data["model"])
    for key in ("preview", "physics", "materials"):
        if name := data.get(key):
            path = add(name)
            if key != "preview":
                read_json(path)
    folder = (source / data.get("textures_dir", "textures")).resolve()
    if not folder.is_relative_to(source) or folder == source:
        raise ValueError("Invalid textures directory")
    for item in folder.rglob("*.png"):
        add(item.relative_to(source).as_posix())
    if len(set(name.casefold() for name in paths)) != len(paths):
        raise ValueError("Case-insensitive name collision")
    if len(paths) > 2048 or sum(p.stat().st_size for p in paths.values()) > 768 << 20:
        raise ValueError("Package size or file count exceeded")
    return data, paths


def validate(package, engine, report_path):
    result = subprocess.run([engine, "--validate", package, "--report", report_path],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if not report_path.exists():
        raise RuntimeError(result.stderr.decode(errors="replace") or "No validation report from engine")
    report = read_json(report_path)
    if result.returncode or not report["valid"]:
        raise ValueError(report.get("error", "Validation failed"))
    return report["package"]


def build(source, output=None, engine=None, *, archive_only=False):
    data, files = collect(source)
    if output is None:
        output = ROOT / "release" / "models" / (data["id"] + ".avatar")
    output = output.resolve()
    if output.suffix.lower() != ".avatar" or output in files.values():
        raise ValueError("Choose a separate .avatar output")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        pending = Path(temp) / "package.avatar"
        with ZipFile(pending, "w") as archive:
            for name, path in sorted(files.items()):
                info = ZipInfo(name)
                info.compress_type = ZIP_DEFLATED
                info.create_system = 3
                info.external_attr = 0o100644 << 16
                with path.open("rb") as src, archive.open(info, "w") as dst:
                    shutil.copyfileobj(src, dst)
        if pending.stat().st_size > 512 << 20:
            raise ValueError("Archive exceeds 512 MiB")
        if not archive_only:
            info = validate(pending, engine or ROOT / "release" / "LumaStage.exe", Path(temp) / "report.json")
            print(f"{info['kind']} | {len(info['joints'])} roles | {len(info['segments'])} segments | {len(info['actions'])} actions")
        pending.replace(output)
    print(output, output.stat().st_size)
    return output


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", nargs="?", type=Path)
    parser.add_argument("--engine", type=Path, help="LumaStage.exe used for runtime validation")
    parser.add_argument("--archive-only", action="store_true", help="Pack without runtime validation")
    args = parser.parse_args()
    try:
        build(args.source, args.output, args.engine, archive_only=args.archive_only)
    except (OSError, KeyError, ValueError, TypeError, RuntimeError) as error:
        parser.error(str(error))
