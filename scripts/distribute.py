"""Build a clean Windows distribution without collecting local avatars or profiles."""
from pathlib import Path
from shutil import copyfile
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile

from package import ROOT, build, collect

SAMPLES = ("nova-studio", "nova-motion", "orbit-step")


def main():
    engine = ROOT / "target/release/LumaStage.exe"
    release = ROOT / "release"
    models = release / "models"
    models.mkdir(exist_ok=True, parents=True)
    with TemporaryDirectory(dir=release) as temp:
        folder = Path(temp)
        bundle = folder / "LumaStage-avatar-v2-win64.zip"
        entries = {"release/LumaStage.exe": engine}
        for name in SAMPLES:
            source = ROOT / "examples/avatars" / name
            manifest, files = collect(source)
            if manifest["id"] != name:
                raise ValueError(f"Example id mismatch: {name}")
            package = build(source, folder / f"{name}.avatar", engine)
            entries["release/models/" + package.name] = package
            for filename, file in files.items():
                entries[f"examples/avatars/{name}/{filename}"] = file
        for filename in [
            "README.md", "AVATAR.md", "CONTROL.md",
            "scripts/send_pose.py", "scripts/check_contracts.py", "scripts/package.py",
            "scripts/make_samples.py", "ui/public/mediapipe/LICENSE.txt", "ui/public/mediapipe/NOTICE.txt",
        ]:
            entries[filename] = ROOT / filename
        for file in (ROOT / "schemas").glob("*.schema.json"):
            entries["schemas/" + file.name] = file
        with ZipFile(bundle, "w", ZIP_DEFLATED) as z:
            for filename, file in sorted(entries.items()):
                z.write(file, filename)
        with ZipFile(bundle) as z:
            if bad := z.testzip():
                raise ValueError(f"Distribution failed integrity check: {bad}")
        # Only replace generated targets after successful validation and zip creation.
        pending = folder / engine.name
        copyfile(engine, pending)
        pending.replace(release / engine.name)
        for name in SAMPLES:
            (folder / f"{name}.avatar").replace(models / f"{name}.avatar")
        bundle.replace(release / bundle.name)
        print(release / bundle.name)


if __name__ == "__main__":
    main()
