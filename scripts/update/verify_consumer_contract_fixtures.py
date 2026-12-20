#!/usr/bin/env python3
from __future__ import annotations

import difflib
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
FIXTURES = Path(__file__).resolve().parent / "fixtures" / "consumer-contract"
SOURCES = FIXTURES / "sources"
EXPECTED = FIXTURES / "expected"
OUTPUTS = (
    "all.txt",
    "light.txt",
    "all-base64.txt",
    "light-base64.txt",
    "all-clash.yaml",
    "light-clash.yaml",
    "all-singbox.json",
    "light-singbox.json",
)


def fail(message: str) -> int:
    print(f"[ERROR] {message}", file=sys.stderr)
    return 1


def main() -> int:
    encoder = ROOT / "target" / "release" / "encode_subscriptions"
    if not encoder.is_file() or not os.access(encoder, os.X_OK):
        return fail(f"Subscription encoder is missing or not executable: {encoder}")

    for source_name in ("all.txt", "light.txt"):
        source = SOURCES / source_name
        if not source.is_file() or source.stat().st_size == 0:
            return fail(f"Missing synthetic consumer-contract source fixture: {source}")
        for line in source.read_text(encoding="utf-8").splitlines():
            if not line.strip() or line.lstrip().startswith("#"):
                continue
            if ".invalid" not in line or "@" in line.split("://", 1)[-1].split("#", 1)[0]:
                return fail(f"Fixture must use a reserved .invalid hostname and contain no credentials: {source}")

    with tempfile.TemporaryDirectory(prefix="proxyrift-consumer-contract-") as directory:
        work = Path(directory)
        subscriptions = work / "subscriptions"
        subscriptions.mkdir()
        shutil.copyfile(SOURCES / "all.txt", subscriptions / "all.txt")
        shutil.copyfile(SOURCES / "light.txt", subscriptions / "light.txt")

        result = subprocess.run(
            [str(encoder)],
            cwd=work,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode:
            return fail(f"Subscription encoder failed ({result.returncode}):\n{result.stdout}")

        for name in OUTPUTS:
            expected_path = EXPECTED / name
            actual_path = subscriptions / name
            if not expected_path.is_file() or not actual_path.is_file():
                return fail(f"Missing generated or golden output for {name}")
            expected = expected_path.read_bytes()
            actual = actual_path.read_bytes()
            if actual != expected:
                expected_text = expected.decode("utf-8", errors="replace").splitlines(keepends=True)
                actual_text = actual.decode("utf-8", errors="replace").splitlines(keepends=True)
                diff = "".join(difflib.unified_diff(
                    expected_text,
                    actual_text,
                    fromfile=f"golden/{name}",
                    tofile=f"generated/{name}",
                ))
                return fail(f"Consumer-contract fixture mismatch for {name}:\n{diff}")

    print(f"[OK] All {len(OUTPUTS)} synthetic consumer-contract golden outputs match the encoder.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
