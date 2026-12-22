import argparse
import json
import re
import time
from pathlib import Path


MAX_REGISTRY_AGE_SECONDS = 7200


def validate_production_state(registry_path, commit_sha, now=None):
    if not re.fullmatch(r"[0-9a-f]{40}", commit_sha):
        raise ValueError("production source-state commit SHA must be a 40-character hexadecimal value")
    try:
        registry = json.loads(Path(registry_path).read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise ValueError(f"cannot read production source registry: {error}") from error
    if not isinstance(registry, dict) or registry.get("schema_version") != 1:
        raise ValueError("production source registry must use schema version 1")
    sources = registry.get("sources")
    if not isinstance(sources, dict) or not sources:
        raise ValueError("production source registry must contain a non-empty source object")
    updated_at = registry.get("updated_at")
    if isinstance(updated_at, bool) or not isinstance(updated_at, int) or updated_at <= 0:
        raise ValueError("production source registry updated_at must be a positive Unix timestamp")
    current_time = int(time.time()) if now is None else int(now)
    age_seconds = current_time - updated_at
    if age_seconds < 0:
        raise ValueError("production source registry timestamp is in the future")
    if age_seconds > MAX_REGISTRY_AGE_SECONDS:
        raise ValueError(
            f"production source registry is stale: {age_seconds}s old; "
            f"maximum allowed is {MAX_REGISTRY_AGE_SECONDS}s"
        )
    return {
        "commit_sha": commit_sha,
        "registry_updated_at": updated_at,
        "registry_age_seconds": age_seconds,
        "source_count": len(sources),
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--registry", required=True, type=Path)
    parser.add_argument("--commit-sha", required=True)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    state = validate_production_state(args.registry, args.commit_sha)
    with args.output.open("a", encoding="utf-8") as output:
        for key, value in state.items():
            output.write(f"{key}={value}\n")
    print(json.dumps(state, sort_keys=True))


if __name__ == "__main__":
    main()
