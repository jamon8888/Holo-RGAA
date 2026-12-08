#!/usr/bin/env python3
"""Reject common real API-key shapes in files tracked by Git."""

import os
import re
import subprocess
import sys
from pathlib import Path

# shortcut: blobs above 16 MiB fail closed; raise this only after adding chunked regex scanning.
MAX_BLOB_SIZE = 16 * 1024 * 1024


PATTERNS = (
    re.compile(rb"(?i)\bsk-" + rb"[A-Za-z0-9][A-Za-z0-9_-]{23,}"),
    re.compile(rb"(?i)\bgsk_" + rb"[A-Za-z0-9_-]{24,}"),
    re.compile(rb"(?i)\bxai-" + rb"[A-Za-z0-9_-]{24,}"),
    re.compile(rb"\bAIza" + rb"[A-Za-z0-9_-]{30,}"),
    re.compile(rb"(?i)\b(?:MYIA|MISTRAL)_API_KEY\s*[:=]\s*[\"']?([a-z0-9_-]{24,})\b"),
    re.compile(rb"(?i)\bRGAA_COMPTE_API_KEY\s*[:=]\s*[\"']?([a-z0-9_-]{24,})\b"),
)


def find_api_key(text: bytes) -> re.Match[bytes] | None:
    return next((match for pattern in PATTERNS if (match := pattern.search(text))), None)


def main() -> int:
    # Prove the contract detects a synthetic provider-shaped token, without
    # storing any real credential in the repository.
    synthetic = b"sk-" + b"A" * 40
    assert find_api_key(synthetic), "secret detector missed its synthetic self-check"
    assert find_api_key(b"sk-" + b"A" * 24), "secret detector missed its minimum length"
    assert find_api_key(b"MISTRAL_API_KEY=" + b"F" * 32), "Mistral key self-check failed"
    assert find_api_key(b"MISTRAL_API_KEY=" + b"AbCdEfGh" * 3), "Mistral key self-check missed uppercase"
    assert find_api_key(b"export MISTRAL_API_KEY='" + b"A" * 32 + b"'"), "secret detector missed a quoted key inside a longer line"
    assert find_api_key(b"prefix gsk_" + b"B" * 32 + b" suffix"), "secret detector missed a key surrounded by other text"
    assert find_api_key(b"sk-" + b"C" * 40 + b" trailing"), "secret detector missed a provider key in a longer line"

    index_entries = subprocess.run(
        ["git", "ls-files", "--stage", "-z"], check=True, capture_output=True
    ).stdout.split(b"\0")
    failures = []
    entries = []
    for entry in index_entries:
        if not entry:
            continue
        metadata, raw_path = entry.split(b"\t", 1)
        mode, oid, stage = metadata.split()
        if stage != b"0":
            continue
        entries.append((Path(os.fsdecode(raw_path)), oid.decode()))

    # Read the index blobs so staged content is checked and symlinks are not followed.
    with subprocess.Popen(
        ["git", "cat-file", "--batch"], stdin=subprocess.PIPE, stdout=subprocess.PIPE
    ) as process:
        assert process.stdin is not None and process.stdout is not None
        for path, oid in entries:
            process.stdin.write(f"{oid}\n".encode())
            process.stdin.flush()
            header = process.stdout.readline().split()
            if len(header) != 3:
                print("Could not read a tracked Git blob.", file=sys.stderr)
                return 1
            _, object_type, size = header
            try:
                length = int(size)
            except ValueError:
                print("Could not read a tracked Git blob size.", file=sys.stderr)
                return 1
            if length > MAX_BLOB_SIZE:
                print(f"Tracked blob is too large to scan safely: {path}", file=sys.stderr)
                return 1
            content = process.stdout.read(length)
            if len(content) != length or process.stdout.read(1) != b"\n":
                print(f"Could not read tracked Git blob: {path}", file=sys.stderr)
                return 1
            if object_type != b"blob":
                continue
            match = find_api_key(content)
            if match:
                line = content.count(b"\n", 0, match.start()) + 1
                failures.append(f"{path}:{line}: remove or rotate the API key")
        process.stdin.close()
        if process.wait() != 0:
            print("Could not scan tracked Git blobs.", file=sys.stderr)
            return 1

    if failures:
        print("Tracked API-key-shaped value(s) found:", file=sys.stderr)
        print("\n".join(failures), file=sys.stderr)
        return 1
    print("No API-key-shaped values in tracked files.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
