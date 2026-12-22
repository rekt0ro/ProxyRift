from __future__ import annotations

import re
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SOURCE_ROOT = ROOT / "src"
LIGHT_GBM_SOURCE = SOURCE_ROOT / "light_gbm.rs"
FORBIDDEN = {
    "LightGBM model-file or model-string deserialization": (
        re.compile(r"\bBooster\s*::\s*(?:from_file|from_string|load_model)\b"),
        re.compile(r"\.\s*(?:load_model|load_model_from_string)\s*\("),
        re.compile(r"\bLGBM_Booster(?:LoadModelFrom(?:File|String|Modelfile)|CreateFrom(?:Modelfile|ModelStr))\b"),
    ),
    "SHAP or feature-contribution prediction": (
        re.compile(r"\bPredictType\s*::\s*Contrib\b"),
        re.compile(r"\bpred_contrib\b"),
        re.compile(r"\bpredict_contrib\b"),
    ),
}


def main() -> int:
    rust_files = sorted(SOURCE_ROOT.rglob("*.rs"))
    if not rust_files:
        raise SystemExit("No Rust source files found for the LightGBM model-ingestion boundary check.")

    violations: list[str] = []
    for path in rust_files:
        source = path.read_text(encoding="utf-8")
        for category, patterns in FORBIDDEN.items():
            for pattern in patterns:
                for match in pattern.finditer(source):
                    line = source.count("\n", 0, match.start()) + 1
                    violations.append(f"{path.relative_to(ROOT)}:{line}: {category}")

    light_gbm_source = LIGHT_GBM_SOURCE.read_text(encoding="utf-8")
    required_in_memory_path = (
        "Dataset::from_mat",
        "Booster::new",
        "PredictType::Normal",
    )
    for required in required_in_memory_path:
        if required not in light_gbm_source:
            violations.append(f"src/light_gbm.rs: required in-memory path is missing: {required}")

    if violations:
        print("LightGBM model-ingestion boundary violation:", file=sys.stderr)
        for violation in violations:
            print(f"- {violation}", file=sys.stderr)
        return 1

    print(
        "LightGBM model-ingestion boundary passed: source code uses in-memory training "
        "and normal prediction only; model deserialization and SHAP contributions are absent."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
