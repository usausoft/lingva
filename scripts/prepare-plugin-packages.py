"""Assemble offline directory bundles from Lingva's verified native build archives."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import shutil
import stat
import tarfile
import tempfile
from zipfile import BadZipFile, ZIP_DEFLATED, ZipFile, ZipInfo


ROOT = Path(__file__).resolve().parent.parent
TEMPLATES = ROOT / "packaging/plugins"
MANIFESTS = {"openai": "plugin.json", "claude": ".claude-plugin/plugin.json"}
TARGETS = {
    "darwin-arm64": "aarch64-apple-darwin",
    "darwin-x64": "x86_64-apple-darwin",
    "linux-arm64": "aarch64-unknown-linux-gnu",
    "linux-x64": "x86_64-unknown-linux-musl",
    "win32-x64": "x86_64-pc-windows-msvc",
}
MAX_MEMBER_BYTES = 100 * 1024 * 1024
MAX_ARCHIVE_BYTES = 100_000_000


def native_member(archive, executable):
    # Read the one expected regular file. The package builder never extracts
    # paths from an incoming archive or preserves its executable permissions.
    if archive.suffix == ".zip":
        with ZipFile(archive) as source:
            entries = source.infolist()
            if len(entries) == 1:
                member = entries[0]
                kind = stat.S_IFMT(member.external_attr >> 16)
                if (
                    member.filename == executable
                    and kind in (0, stat.S_IFREG)
                    and 0 < member.file_size <= MAX_MEMBER_BYTES
                ):
                    return source.read(member)
    else:
        with tarfile.open(archive, "r:gz") as source:
            member = source.next()
            if (
                member
                and member.name == executable
                and member.isreg()
                and 0 < member.size <= MAX_MEMBER_BYTES
            ):
                with source.extractfile(member) as binary:
                    content = binary.read()
                if source.next() is None:
                    return content
    raise ValueError(f"{archive.name} must contain one regular {executable} executable.")


def copy_engines(archives, server):
    for platform, target in TARGETS.items():
        windows = platform == "win32-x64"
        asset = f"lingva-{target}"
        filename = f"{asset}.zip" if windows else f"{asset}.tar.gz"
        # gh run download groups artifacts by target. Published assets are flat.
        archive = archives / asset / filename if (archives / asset).is_dir() else archives / filename
        if not archive.is_file() or archive.is_symlink():
            raise ValueError(f"Missing verified native archive {archive}.")
        binary = server / platform / ("lingva.exe" if windows else "lingva")
        binary.parent.mkdir()
        binary.write_bytes(native_member(archive, binary.name))
        binary.chmod(0o755)
    shutil.copyfile(ROOT / "crates/lingva-cli/LICENSE.md", server / "LICENSE.md")


def write_zip(folder, output):
    with ZipFile(output, "w", compression=ZIP_DEFLATED) as archive:
        for file in sorted(folder.rglob("*")):
            if file.is_file():
                entry = ZipInfo(file.relative_to(folder).as_posix())
                entry.create_system = 3
                entry.external_attr = (stat.S_IFREG | stat.S_IMODE(file.stat().st_mode)) << 16
                archive.writestr(entry, file.read_bytes(), compress_type=ZIP_DEFLATED)
    if output.stat().st_size > MAX_ARCHIVE_BYTES:
        raise ValueError(f"{output.name} exceeds the directory upload size limit.")


def prepare(archives, output):
    version = json.loads((ROOT / "packages/cli/package.json").read_text(encoding="utf-8"))["lingvaEngineVersion"]
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError(f"Expected a stable engine version, got {version!r}.")
    if output.exists() or output.is_symlink():
        raise FileExistsError(f"Choose a new output directory. {output} already exists.")

    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent, prefix="lingva-plugin-packages-") as temp:
        stage = Path(temp)
        common = stage / "common"
        common.mkdir()
        server = common / "server"
        server.mkdir()
        copy_engines(archives, server)
        shutil.copyfile(TEMPLATES / "listing.md", common / "README.md")
        shutil.copyfile(ROOT / "LICENSE.md", common / "LICENSE")
        shutil.copyfile(TEMPLATES / "launch.cjs", common / "launch.cjs")
        shutil.copytree(TEMPLATES / "assets", common / "assets")
        shutil.copytree(TEMPLATES / "example", common / "example")
        shutil.copytree(ROOT / "plugins/lingva/skills", common / "skills")

        release = stage / "release"
        release.mkdir()
        checksums = []
        for directory, manifest in MANIFESTS.items():
            name = f"lingva-{directory}"
            bundle = release / name
            shutil.copytree(common, bundle)
            shutil.copytree(TEMPLATES / directory, bundle, dirs_exist_ok=True)
            manifest_file = bundle / manifest
            metadata = json.loads(manifest_file.read_text(encoding="utf-8"))
            metadata["version"] = version
            manifest_file.write_text(json.dumps(metadata, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
            archive = release / f"{name}-{version}.zip"
            write_zip(bundle, archive)
            checksums.append(f"{sha256(archive.read_bytes()).hexdigest()}  {archive.name}")
        (release / "SHA256SUMS").write_text("\n".join(checksums) + "\n")
        release.rename(output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archives", type=Path, required=True, help="Directory with verified native CLI archives")
    parser.add_argument("--output", type=Path, required=True, help="New directory for the staging trees and ZIPs")
    args = parser.parse_args()
    try:
        prepare(args.archives.resolve(), args.output.absolute())
    except (OSError, ValueError, tarfile.TarError, BadZipFile) as error:
        parser.exit(1, f"{error}\n")
    print(f"Lingva directory packages and checksums are ready in {args.output}.")


if __name__ == "__main__":
    main()
