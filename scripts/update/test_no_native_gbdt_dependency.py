from __future__ import annotations

import re
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
CHECKS = {
    "Cargo.toml": re.compile(r"(?im)^\s*lgbm(?:-sys)?\s*="),
    "Cargo.lock": re.compile(r'(?im)^name\s*=\s*"lgbm(?:-sys)?"\s*$'),
    "Rust sources": re.compile(r"(?i)\b(?:lgbm|lightgbm|light_gbm|LightGbmScores)\b"),
    "GitHub workflows and actions": re.compile(r"(?i)LightGBM|lightgbm|lib_lightgbm|install_lightgbm"),
    "build and update scripts": re.compile(r"(?i)LightGBM|lightgbm|lib_lightgbm|install_lightgbm"),
}


def files_for(name: str) -> list[Path]:
    if name in ("Cargo.toml", "Cargo.lock"):
        return [ROOT / name]
    if name == "Rust sources":
        return sorted((ROOT / "src").rglob("*.rs"))
    if name == "GitHub workflows and actions":
        return sorted((ROOT / ".github").rglob("*.yml")) + sorted((ROOT / ".github").rglob("*.yaml"))
    paths = sorted((ROOT / "scripts").rglob("*.py")) + sorted((ROOT / "scripts").rglob("*.rb"))
    return [path for path in paths if path.name != Path(__file__).name]


def main() -> int:
    violations = []
    for category, pattern in CHECKS.items():
        for path in files_for(category):
            if not path.is_file():
                continue
            content = path.read_text(encoding="utf-8")
            for match in pattern.finditer(content):
                line = content.count("\n", 0, match.start()) + 1
                violations.append(f"{path.relative_to(ROOT)}:{line}: {category} still contains a native LightGBM reference")

    ranking = ROOT / "src/speed_ranking.rs"
    if not ranking.is_file():
        violations.append("src/speed_ranking.rs: pure Rust speed ranking implementation is missing")

    if violations:
        print("Native LightGBM dependency regression:", file=sys.stderr)
        for violation in violations:
            print(f"- {violation}", file=sys.stderr)
        return 1

    print("Native LightGBM dependency check passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
