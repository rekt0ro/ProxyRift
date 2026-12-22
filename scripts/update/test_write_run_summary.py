#!/usr/bin/env python3
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/update/write_run_summary.py"


class RunSummaryTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.work = self.root / "work"
        self.subscriptions = self.work / "subscriptions"
        self.temp_data = self.work / "proxyrift"
        self.bin = self.root / "bin"
        self.subscriptions.mkdir(parents=True)
        self.temp_data.mkdir()
        self.bin.mkdir()
        (self.subscriptions / "all.txt").write_text("vless://all@example.com:443\n", encoding="utf-8")
        (self.subscriptions / "light.txt").write_text("vless://light@example.net:443\n", encoding="utf-8")
        (self.temp_data / "light-stats.json").write_text(json.dumps({
            "input_candidates": 20000, "full_path_verified": 200, "full_path_tested": 317,
            "selection_target": 200, "transfer_stability_tested": 232, "transfer_stability_passed": 220,
            "transfer_tested": 232, "transfer_passed": 211, "stream_continuity_tested": 232,
            "stream_continuity_passed": 211, "published": 200, "fresh_family_target_percent": 70,
            "published_from_fresh_families": 140, "published_new_candidates": 100,
            "published_expired_candidates": 60, "published_revalidated": 40,
            "revalidated_candidate_max_percent": 20,
        }), encoding="utf-8")
        (self.temp_data / "speed-ranking-scores.json").write_text(json.dumps({
            "version": 1, "training_rows": 1200, "feature_count": 53,
            "scores": {"candidate-private-uri": 0.8},
            "model_report": {
                "ranking_strategy": "historical_speed_prior", "target": "log(stream_throughput_kbps)",
                "speed_samples": 1200, "unique_candidates": 1100, "candidate_count": 200,
                "scored_candidate_count": 200, "unique_timestamps": 15,
            },
        }), encoding="utf-8")
        (self.subscriptions / "light-training-stats.json").write_text(
            json.dumps({"dataset": {"speed_samples": 1200, "new_speed_samples": 120}}), encoding="utf-8"
        )
        gh_stub = self.bin / "gh"
        gh_stub.write_text(
            "#!/usr/bin/env python3\nimport sys\n"
            "print('{\"jobs\": []}' if 'jobs' in sys.argv[-1] else '{\"workflow_runs\": []}')\n",
            encoding="utf-8",
        )
        gh_stub.chmod(0o755)
        self.summary_file = self.root / "step-summary.md"
        self.env = os.environ.copy()
        self.env.update({
            "PATH": f"{self.bin}:{self.env.get('PATH', '')}",
            "PROXYRIFT_TMP_DIR": str(self.temp_data),
            "GH_REPOSITORY": "test/repo",
            "GITHUB_RUN_ID": "1", "GITHUB_RUN_NUMBER": "1",
            "JOB_STATUS": "success", "DISCOVERY_OUTCOME": "success", "COLLECT_OUTCOME": "success",
            "LIGHT_OUTCOME": "success", "GENERATION_OUTCOME": "success", "PREPARE_OUTCOME": "success",
            "PUBLISH_OUTCOME": "success", "XRAY_VERSION": "test", "SINGBOX_VERSION": "test",
            "MIHOMO_VERSION": "test", "GITHUB_STEP_SUMMARY": str(self.summary_file),
        })

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def generate(self) -> str:
        result = subprocess.run(
            [sys.executable, str(SCRIPT)], cwd=self.work, env=self.env,
            text=True, capture_output=True, check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        report_path = self.temp_data / "run-summary.md"
        self.assertTrue(report_path.is_file())
        self.assertEqual(self.summary_file.read_text(encoding="utf-8"), report_path.read_text(encoding="utf-8"))
        return report_path.read_text(encoding="utf-8")

    def test_summary_includes_validation_selection_and_model_details(self) -> None:
        summary = self.generate()
        for expected in (
            "| Candidates received | 20,000 |",
            "| Full-path validation (10 MiB) | 200 / 317 |",
            "| 1 MiB stability | 220 / 232 |",
            "| 9 MiB sustained stream | 211 / 232 |",
            "| Candidate score coverage | 200 / 200 candidates scored (100.0%; complete) |",
            "| New candidates (not in retained history) | 100 |",
            "| Previously known; 24-hour revalidation expired | 60 |",
            "| Recently reused (validated within 24 hours) | 40 of 200 (maximum 20%) |",
            "| Configs from unseen families | 140 of 200 (70.0%; target 70%) |",
            "| Light published | 200 of 200 target |",
            "| Ranking method | Historical speed prior |",
            "| Candidate score coverage | 200 / 200 |",
            "| Recent speed history | 1,200 validated measurements in the last 72 hours; 120 new this run; 1,100 candidate identities across 15 timestamps |",
            "| Scoring rule | Exact-candidate history blended with family history; otherwise the recent median is used. |",
            "| Trained ML model | Not used; scoring is deterministic and implemented in Rust. |",
            "| test | test | test |",
        ):
            with self.subTest(expected=expected):
                self.assertIn(expected, summary)
        self.assertNotIn("| Sustained stream |", summary)
        self.assertNotIn("candidate-private-uri", summary)

    def test_neutral_fallback_is_reported_without_claiming_a_trained_model(self) -> None:
        path = self.temp_data / "speed-ranking-scores.json"
        score = json.loads(path.read_text(encoding="utf-8"))
        report = score["model_report"]
        score["trained"] = False
        report.update({
            "ranking_strategy": "neutral_default",
            "reason": "no_recent_speed_history",
            "speed_samples": 0, "unique_candidates": 0, "unique_timestamps": 0,
        })
        path.write_text(json.dumps(score), encoding="utf-8")
        stats = self.subscriptions / "light-training-stats.json"
        stats.write_text(json.dumps({"dataset": {"speed_samples": 0, "new_speed_samples": 0}}), encoding="utf-8")
        summary = self.generate()
        self.assertIn("| Ranking method | Neutral ranking |", summary)
        self.assertIn("| Trained ML model | Not used; scoring is deterministic and implemented in Rust. |", summary)
        self.assertNotIn("LightGBM", summary)
        self.assertNotIn("| Evaluation |", summary)


if __name__ == "__main__":
    unittest.main()
