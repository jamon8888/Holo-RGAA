#!/usr/bin/env python3
"""Assemble deterministic MCPB archives from the release and pinned Obscura assets."""

import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import tarfile
import re
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "manifest.json"
OBSCURA_SHA256 = {
    "obscura-x86_64-linux.tar.gz": "757e7b597ba5cdd53af9fc701e0a9b80f0a8d788f545d4f82ec9ad32db77f000",
    "obscura-x86_64-macos.tar.gz": "91b1b5e1f581e7572bdffd289195ad112cd5cf33069019e892b251c099bef015",
    "obscura-aarch64-macos.tar.gz": "456210fe48e77324a064477fe450452a58709940a50e71678ae6638a3e5095ec",
    "obscura-x86_64-windows.zip": "8e5428bf8c101f1439c53a9dcb52d7d09bb22599206b49f6420028d93d01189b",
}
TARGETS = {
    "x86_64-unknown-linux-gnu": ("tar.gz", "obscura-x86_64-linux.tar.gz", False),
    "x86_64-apple-darwin": ("tar.gz", "obscura-x86_64-macos.tar.gz", False),
    "aarch64-apple-darwin": ("tar.gz", "obscura-aarch64-macos.tar.gz", False),
    "x86_64-pc-windows-msvc": ("zip", "obscura-x86_64-windows.zip", True),
}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def archive_members(path, windows):
    wanted = {"rgaa-mcp.exe" if windows else "rgaa-mcp"}
    opener = zipfile.ZipFile if windows else tarfile.open
    with opener(path) as archive:
        files = {}
        for member in archive.infolist() if windows else archive.getmembers():
            name = member.filename if windows else member.name
            pure = PurePosixPath(name)
            if pure.name not in wanted or len(pure.parts) != 1:
                continue
            if windows:
                if member.is_dir():
                    continue
                files[pure.name] = archive.read(member)
            elif member.isfile():
                files[pure.name] = archive.extractfile(member).read()
        if set(files) != wanted:
            raise ValueError(f"{path.name} does not contain {', '.join(sorted(wanted))} at archive root")
        return files


def obscura_members(path, windows):
    wanted = {"obscura.exe", "obscura-worker.exe"} if windows else {"obscura", "obscura-worker"}
    opener = zipfile.ZipFile if windows else tarfile.open
    with opener(path) as archive:
        files = {}
        for member in archive.infolist() if windows else archive.getmembers():
            name = member.filename if windows else member.name
            pure = PurePosixPath(name)
            if pure.name not in wanted or len(pure.parts) != 1:
                continue
            if windows:
                if not member.is_dir():
                    files[pure.name] = archive.read(member)
            elif member.isfile():
                files[pure.name] = archive.extractfile(member).read()
        if set(files) != wanted:
            raise ValueError(f"{path.name} does not contain the Obscura executable and worker at archive root")
        return files


def deterministic_mcpb(output, manifest, files):
    with zipfile.ZipFile(output, "w") as archive:
        entries = {"manifest.json": manifest, **{f"bin/{name}": data for name, data in files.items()}}
        for name in sorted(entries):
            item = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            item.compress_type = zipfile.ZIP_DEFLATED
            item.external_attr = (0o100755 if name.startswith("bin/") else 0o100644) << 16
            archive.writestr(item, entries[name])


def manifest_for(windows, version):
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    cargo = (ROOT / "rgaa-rs/crates/rgaa-mcp/Cargo.toml").read_text(encoding="utf-8")
    release_version = re.search(r'^version = "([^"]+)"', cargo, re.MULTILINE).group(1)
    manifest["version"] = release_version if version == "latest" else version.removeprefix("v")
    manifest["server"]["entry_point"] = "bin/rgaa-mcp.exe" if windows else "bin/rgaa-mcp"
    return (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", default="latest", help="release tag, for example v0.1.0")
    parser.add_argument("--release-dir", type=Path, default=ROOT / "dist", help="directory containing release and Obscura archives")
    parser.add_argument("--output-dir", type=Path, default=ROOT / "dist/mcpb")
    parser.add_argument("--dry-run", action="store_true", help="list packages without reading binaries or creating files")
    args = parser.parse_args()

    for target, (extension, obscura_asset, windows) in TARGETS.items():
        filename = f"rgaa-rs-{args.version}-{target}.{extension}"
        output = args.output_dir / f"rgaa-mcp-{args.version}-{target}.mcpb"
        print(f"{target}: {filename} + {obscura_asset} -> {output}")
        if args.dry_run:
            continue
        release = args.release_dir / filename
        obscura = args.release_dir / obscura_asset
        release_checksum = args.release_dir / f"{filename}.sha256"
        if not release.is_file() or not release_checksum.is_file() or not obscura.is_file():
            raise SystemExit(f"missing release archive/checksum or Obscura archive in {args.release_dir} for {target}")
        expected_release = release_checksum.read_text(encoding="ascii").split()[0].lower()
        if digest(release) != expected_release:
            raise SystemExit(f"release archive SHA-256 mismatch for {filename}")
        if digest(obscura) != OBSCURA_SHA256[obscura_asset]:
            raise SystemExit(f"Obscura SHA-256 mismatch for {obscura_asset}")
        files = archive_members(release, windows)
        files.update(obscura_members(obscura, windows))
        args.output_dir.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(
            dir=args.output_dir, prefix=f".{output.name}.", suffix=".tmp", delete=False
        ) as temporary:
            temporary_path = Path(temporary.name)
        try:
            deterministic_mcpb(temporary_path, manifest_for(windows, args.version), files)
            temporary_path.replace(output)
        finally:
            temporary_path.unlink(missing_ok=True)
        print(f"packed {output}")


if __name__ == "__main__":
    main()
