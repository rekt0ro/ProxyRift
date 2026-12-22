from __future__ import annotations

import re
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
CHECKS = {
    "Cargo.toml": re.compile(r"(?im)^\s*(?:lgbm|lightgbm)(?:-sys)?\s*="),
    "Cargo.lock": re.compile(r'(?im)^name\s*=\s*"(?:lgbm|lightgbm)(?:-sys)?"\s*$'),
    "Rust sources": re.compile(
        r"(?im)^\s*(?:use\s+(?:lgbm|lightgbm)(?:::|\s|;)|extern\s+crate\s+(?:lgbm|lightgbm)\b)"
        r"|\b(?:lgbm|lightgbm)::|LightGbmScores|pub\s+mod\s+light_gbm"
        r"|#\s*\[\s*link\s*\(\s*name\s*=\s*['\"](?:lgbm|lightgbm)['\"]"
    ),
    "GitHub workflows and actions": re.compile(
        r"(?i)install_lightgbm|lib_lightgbm|lgbm-sys|LIGHTGBM_LIB_DIR"
    ),
    "build and update scripts": re.compile(
        r"(?i)install_lightgbm|lib_lightgbm|lgbm-sys|LIGHTGBM_LIB_DIR"
    ),
}


def files_for(name: str) -> list[Path]:
    if name in ("Cargo.toml", "Cargo.lock"):
        return [ROOT / name]
    if name == "Rust sources":
        return sorted((ROOT / "src").rglob("*.rs"))
    if name == "GitHub workflows and actions":
        return sorted((ROOT / ".github").rglob("*.yml")) + sorted((ROOT / ".github").rglob("*.yaml"))
    paths = (
        sorted((ROOT / "scripts").rglob("*.py"))
        + sorted((ROOT / "scripts").rglob("*.rb"))
        + sorted((ROOT / "scripts").rglob("*.sh"))
    )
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
                violations.append(
                    f"{path.relative_to(ROOT)}:{line}: {category} still contains a native LightGBM reference"
                )

    obsolete_paths = (
        ROOT / "src/light_gbm.rs",
        ROOT / "scripts/install_lightgbm.py",
        ROOT / "scripts/test_install_lightgbm.py",
    )
    for path in obsolete_paths:
        if path.exists():
            violations.append(f"{path.relative_to(ROOT)}: obsolete native LightGBM file must remain removed")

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
