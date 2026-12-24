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
MIB = 1_048_576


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
        (self.subscriptions / "all.txt").write_text(
            "".join(f"vless://all-{index}@example.com:443\n" for index in range(2000)),
            encoding="utf-8",
        )
        (self.subscriptions / "light.txt").write_text(
            "".join(f"vless://light-{index}@example.net:443\n" for index in range(165)),
            encoding="utf-8",
        )
        light_stats = {
            "input_candidates": 6485,
            "full_path_verified": 202,
            "full_path_tested": 348,
            "selection_target": 200,
            "transfer_stability_tested": 448,
            "transfer_stability_passed": 383,
            "transfer_tested": 283,
            "transfer_passed": 202,
            "stream_continuity_tested": 283,
            "stream_continuity_passed": 202,
            "published": 165,
            "fresh_family_target_percent": 70,
            "published_from_fresh_families": 127,
            "published_new_candidates": 89,
            "published_expired_candidates": 51,
            "published_revalidated": 25,
            "revalidated_candidate_max_percent": 20,
        }
        (self.temp_data / "light-stats.json").write_text(
            json.dumps(light_stats), encoding="utf-8"
        )
        light_report = {
            "version": 3,
            "report_scope": "validation_only",
            "publication_decision": "not_evaluated",
            "validated_core": "sing-box",
            "required_download_bytes": 10 * MIB,
            "configurations": [
                {
                    "config_id": f"config-{index:03d}",
                    "validation_passed": True,
                    "validated_core": "sing-box",
                    "total_download_bytes": 10 * MIB,
                    "one_mib": {"bytes": MIB, "passed": True},
                    "nine_mib_sustained": {"bytes": 9 * MIB, "passed": True},
                }
                for index in range(165)
            ],
        }
        (self.temp_data / "light-validation-report.json").write_text(
            json.dumps(light_report), encoding="utf-8"
        )
        (self.temp_data / "speed-ranking-scores.json").write_text(
            json.dumps({
                "version": 6,
                "trained": True,
                "training_rows": 12249,
                "feature_count": 61,
                "scores": {"candidate-private-uri": 0.8},
                "model_report": {
                    "ranking_strategy": "stream_speed_regression",
                    "target": "log(stream_throughput_kbps)",
                    "accepted": True,
                    "reason": "promoted_after_temporal_speed_validation",
                    "speed_samples": 12249,
                    "unique_candidates": 4446,
                    "candidate_count": 6200,
                    "scored_candidate_count": 6200,
                    "unique_timestamps": 69,
                    "train_rows": 10197,
                    "holdout_rows": 679,
                    "model_log_mae": 0.5184226,
                    "baseline_log_mae": 0.5449873,
                    "relative_mae_improvement": 0.0487437,
                    "top_20pct_speed_lift": 1.519,
                    "minimum_top_20pct_speed_lift": 1.05,
                },
            }),
            encoding="utf-8",
        )
        (self.subscriptions / "light-training-stats.json").write_text(
            json.dumps({"dataset": {"speed_samples": 12249, "new_speed_samples": 202}}),
            encoding="utf-8",
        )
        (self.temp_data / "ml-intelligence-v2-report.json").write_text(
            json.dumps({
                "model_version": "ml-intelligence-v2.5.0",
                "mode": "shadow_only",
                "input_status": "verified_observation_records_loaded",
                "phase4_acceptance_status": "not_accepted_requires_representative_live_evidence",
                "observation_records": 2144,
                "direct_probe_records": 1610,
                "classifiers": [
                    {"task": "connectivity_probability", "status": "not_ready"},
                    {"task": "strict_usability_probability", "status": "not_ready"},
                    {"task": "sustained_transfer_probability", "status": "not_ready"},
                ],
                "regressors": [
                    {"task": "throughput_kbps", "status": "not_ready"},
                    {"task": "median_latency_ms", "status": "not_ready"},
                    {"task": "jitter_ms", "status": "not_ready"},
                ],
            }),
            encoding="utf-8",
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
            "GITHUB_SERVER_URL": "https://github.com",
            "GITHUB_RUN_ID": "51653249317",
            "GITHUB_RUN_NUMBER": "2376",
            "JOB_STATUS": "success",
            "DISCOVERY_OUTCOME": "success",
            "COLLECT_OUTCOME": "success",
            "LIGHT_OUTCOME": "success",
            "GENERATION_OUTCOME": "success",
            "PREPARE_OUTCOME": "success",
            "PUBLISH_OUTCOME": "success",
            "XRAY_VERSION": "26.12.22",
            "SINGBOX_VERSION": "1.14.11",
            "MIHOMO_VERSION": "1.19.36",
            "GITHUB_STEP_SUMMARY": str(self.summary_file),
        })

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def generate(self) -> str:
        result = subprocess.run(
            [sys.executable, str(SCRIPT)],
            cwd=self.work,
            env=self.env,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        report_path = self.temp_data / "run-summary.md"
        self.assertTrue(report_path.is_file())
        self.assertEqual(
            self.summary_file.read_text(encoding="utf-8"),
            report_path.read_text(encoding="utf-8"),
        )
        return report_path.read_text(encoding="utf-8")

    def test_summary_is_compact_and_light_capacity_is_not_a_quota(self) -> None:
        summary = self.generate()
        for expected in (
            "# ProxyRift · Update #2376",
            "[Open workflow run](https://github.com/test/repo/actions/runs/51653249317)",
            "| 2,000 | 165 | 165 / 200 max (82.5% used) |",
            "165 validation records passed sing-box 10 MiB checks; record count matches published Light output",
            "The Light capacity is a maximum, not a required fill target.",
            "| Candidate pool | 6,485 |",
            "| Full-path validation (10 MiB) | 202 / 348 |",
            "| 1 MiB stability | 383 / 448 |",
            "| 9 MiB sustained stream | 202 / 283 |",
            "| New candidates | 89 |",
            "| Previously known; 24-hour revalidation expired | 51 |",
            "| Recently revalidated (maximum 20%) | 25 (15.2%) |",
            "| Fresh-family coverage | 127 / 165 (77.0%; minimum 70%) |",
            "Selection accounting reconciles: 165 configs.",
            "| Candidate score coverage | 6,200 / 6,200 candidates scored (100.0%; complete) |",
            "| Recent speed data | 12,249 speed measurements in the last 72 hours; 202 new this run; 4,446 candidate identities across 69 timestamps |",
            "| Temporal validation split | 10,197 training rows / 679 holdout rows |",
            "| Decision | Active |",
            "<summary>ML Intelligence V2 · experimental shadow report</summary>",
            "Classifiers ready: 0 / 3",
            "Regressors ready: 0 / 3",
            "Shadow-only experiment; it does not affect production ranking or subscription publication.",
            "| 26.12.22 | 1.14.11 | 1.19.36 |",
        ):
            with self.subTest(expected=expected):
                self.assertIn(expected, summary)
        self.assertNotIn("165 of 200 target", summary)
        self.assertNotIn("shortfall", summary.lower())
        self.assertNotIn("candidate-private-uri", summary)
        self.assertNotIn("example.invalid", summary)

    def test_fallback_model_is_not_described_as_active_or_evaluated(self) -> None:
        path = self.temp_data / "speed-ranking-scores.json"
        score = json.loads(path.read_text(encoding="utf-8"))
        report = score["model_report"]
        score["trained"] = False
        report.update({
            "ranking_strategy": "historical_stream_speed_prior_fallback",
            "accepted": False,
            "reason": "insufficient_speed_samples_or_temporal_coverage",
            "speed_samples": 20,
            "unique_candidates": 12,
            "unique_timestamps": 1,
            "baseline_log_mae": None,
            "model_log_mae": None,
            "relative_mae_improvement": None,
            "top_20pct_speed_lift": None,
            "train_rows": 0,
            "holdout_rows": 0,
        })
        path.write_text(json.dumps(score), encoding="utf-8")
        stats = self.subscriptions / "light-training-stats.json"
        stats.write_text(
            json.dumps({"dataset": {"speed_samples": 20, "new_speed_samples": 8}}),
            encoding="utf-8",
        )
        summary = self.generate()
        self.assertIn("**Production ranking:** Recent speed estimates", summary)
        self.assertIn("| Ranking mode | Recent speed estimates |", summary)
        self.assertIn(
            "| Temporal validation split | Not available — validation data requirements were not met |",
            summary,
        )
        self.assertIn(
            "| Evaluation | Not evaluated — insufficient speed samples or temporal coverage",
            summary,
        )
        self.assertIn(
            "| Decision | Not enabled — collecting more recent speed measurements |",
            summary,
        )

    def test_validation_evidence_mismatch_is_visible(self) -> None:
        path = self.temp_data / "light-validation-report.json"
        report = json.loads(path.read_text(encoding="utf-8"))
        report["configurations"][0]["nine_mib_sustained"]["passed"] = False
        path.write_text(json.dumps(report), encoding="utf-8")
        summary = self.generate()
        self.assertIn("⚠ Validation evidence mismatch", summary)
        self.assertIn("fully validated: 164", summary)

    def test_selection_mix_mismatch_is_visible(self) -> None:
        path = self.temp_data / "light-stats.json"
        stats = json.loads(path.read_text(encoding="utf-8"))
        stats["published_new_candidates"] = 90
        path.write_text(json.dumps(stats), encoding="utf-8")
        summary = self.generate()
        self.assertIn("⚠ Selection accounting mismatch", summary)

    def test_missing_validation_report_is_not_misreported_as_a_mismatch(self) -> None:
        (self.temp_data / "light-validation-report.json").unlink()
        summary = self.generate()
        self.assertIn("Validation evidence unavailable", summary)
        self.assertNotIn("Validation evidence mismatch", summary)

    def test_light_failure_reports_retained_output_without_claiming_revalidation(self) -> None:
        self.env["LIGHT_OUTCOME"] = "failure"
        summary = self.generate()
        self.assertIn("Light validation failed; current output may be retained from the previous run", summary)
        self.assertNotIn("validation records passed sing-box 10 MiB checks", summary)

    def test_missing_previous_run_is_reported_without_noise(self) -> None:
        summary = self.generate()
        self.assertIn("No previous completed update run was available for comparison.", summary)
        self.assertNotIn("| Previous (#", summary)


if __name__ == "__main__":
    unittest.main()
