#!/usr/bin/env python3
"""Read the deliberately small, literal KEY=VALUE instance env-file format."""

import hashlib
import json
import re
import sys
from pathlib import Path
from urllib.parse import quote


def read_env(path: str) -> dict[str, str]:
    values: dict[str, str] = {}
    for number, line in enumerate(Path(path).read_text().splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        key, separator, value = line.partition("=")
        if not separator or not re.fullmatch(r"[A-Z][A-Z0-9_]*", key):
            raise ValueError(f"invalid environment assignment on line {number}")
        if key in values:
            raise ValueError(f"duplicate environment key {key}")
        if value.startswith("'") and value.endswith("'") and len(value) >= 2:
            value = value[1:-1]
        elif value.startswith('"') and value.endswith('"') and len(value) >= 2:
            try:
                value = json.loads(value)
            except json.JSONDecodeError as error:
                raise ValueError(f"invalid JSON value on line {number}: {error.msg} at column {error.colno}") from error
        elif "#" in value:
            value = value.split(" #", 1)[0].rstrip()
        values[key] = value
    return values


def main() -> int:
    if len(sys.argv) != 3:
        raise ValueError("usage: instance-agence-config.py {url|hash|validate|user|database} ENV_FILE")
    action, path = sys.argv[1:3]
    env = read_env(path)
    database_fields = ("POSTGRES_USER", "POSTGRES_PASSWORD", "POSTGRES_DB")
    required = database_fields + ("POSTGRES_IMAGE", "API_IMAGE", "API_PORT")
    if action in ("url", "validate"):
        keys = required if action == "validate" else database_fields
        missing = [key for key in keys if not env.get(key)]
        if missing:
            raise ValueError("missing or empty required variables: " + ", ".join(missing))
    if action == "validate":
        for key in ("POSTGRES_IMAGE", "API_IMAGE"):
            if not re.search(r"@sha256:[0-9a-f]{64}$", env[key]):
                raise ValueError(f"{key} must be pinned with @sha256:<64 lowercase hex digits>")
        if not env["API_PORT"].isdigit() or not 1 <= int(env["API_PORT"]) <= 65535:
            raise ValueError("API_PORT must be an integer from 1 to 65535")
    if action == "url":
        user, password, database = (quote(env[key], safe="") for key in database_fields)
        print(f"postgres://{user}:{password}@postgres:5432/{database}")
    elif action == "hash":
        if not env.get("POSTGRES_PASSWORD"):
            raise ValueError("POSTGRES_PASSWORD is required")
        print(hashlib.sha256(env["POSTGRES_PASSWORD"].encode()).hexdigest())
    elif action == "user":
        print(env["POSTGRES_USER"])
    elif action == "database":
        print(env["POSTGRES_DB"])
    elif action == "validate":
        return 0
    else:
        raise ValueError("unknown action")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, json.JSONDecodeError) as error:
        print(error, file=sys.stderr)
        raise SystemExit(2)
