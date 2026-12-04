#!/usr/bin/env python3
"""Reject common real API-key shapes in files tracked by Git."""

import re
import subprocess
import sys
from pathlib import Path


PATTERNS = (
    re.compile(rb"(?i)\bsk-" + rb"[A-Za-z0-9][A-Za-z0-9_-]{23,}"),
    re.compile(rb"(?i)\bgsk_" + rb"[A-Za-z0-9_-]{24,}"),
    re.compile(rb"(?i)\bxai-" + rb"[A-Za-z0-9_-]{24,}"),
    re.compile(rb"\bAIza" + rb"[A-Za-z0-9_-]{30,}"),
    re.compile(rb"(?i)\b(?:MYIA|MISTRAL)_API_KEY\s*[:=]\s*[\"']?([a-z0-9_-]{24,})\b"),
)


def find_api_key(text: bytes) -> re.Match[bytes] | None:
    return next((match for pattern in PATTERNS if (match := pattern.search(text))), None)


def main() -> int:
    # Prove the contract detects a synthetic provider-shaped token, without
    # storing any real credential in the repository.
    synthetic = b"sk-" + b"A" * 40
    assert find_api_key(synthetic), "secret detector missed its synthetic self-check"
    assert find_api_key(b"MISTRAL_API_KEY=" + b"F" * 32), "Mistral key self-check failed"

    tracked = subprocess.run(
        ["git", "ls-files", "-z"], check=True, capture_output=True
    ).stdout.split(b"\0")
    failures = []
    for raw_path in tracked:
        if not raw_path:
            continue
        path = Path(raw_path.decode())
        try:
            content = path.read_bytes()
        except OSError:
            continue
        match = find_api_key(content)
        if match:
            line = content.count(b"\n", 0, match.start()) + 1
            failures.append(f"{path}:{line}: remove or rotate the API key")

    if failures:
        print("Tracked API-key-shaped value(s) found:", file=sys.stderr)
        print("\n".join(failures), file=sys.stderr)
        return 1
    print("No API-key-shaped values in tracked files.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
