"""Package a manifest directory or the optional local Blender export."""
import argparse
import json
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]


def build(source, output):
    sample = source == ROOT / "assets" and (source / "avatar.json").is_file()
    manifest = source / ("avatar.json" if sample else "manifest.json")
    data = json.loads(manifest.read_text(encoding="utf-8"))
    stem = data["name"] if sample else source.name
    if not stem or stem in (".", "..") or any(c in stem for c in "/\\:"):
        raise ValueError("Invalid package file name")
    if output is None:
        output = ROOT / "release" / "models" / (stem + ".avatar")
    files = {"manifest.json": manifest}
    model = data.get("model", "model.glb")
    files[model] = source / (f"{stem}.glb" if sample else model)
    for key in ("preview", "physics", "materials"):
        if name := data.get(key):
            files[name] = source / (f"{stem}.physics.json" if sample and key == "physics" else name)
    for item in (source / data.get("textures_dir", "textures")).rglob("*.png"):
        files[item.relative_to(source).as_posix()] = item
    output.parent.mkdir(parents=True, exist_ok=True)
    tmp = output.with_suffix(".avatar.tmp")
    try:
        with ZipFile(tmp, "w", compression=ZIP_DEFLATED, compresslevel=2) as archive:
            for name, item in files.items():
                if not item.resolve().is_relative_to(source) or "\\" in name or ".." in name.split("/"):
                    raise ValueError(name)
                archive.write(item, name)
        tmp.replace(output)
    finally:
        tmp.unlink(missing_ok=True)
    print(output, output.stat().st_size)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("source", nargs="?", type=Path, default=ROOT / "assets")
    parser.add_argument("output", nargs="?", type=Path)
    args = parser.parse_args()
    build(args.source.resolve(), args.output.resolve() if args.output else None)
