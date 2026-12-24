from __future__ import annotations

import io
import json
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

import collect_runner_vantage as collector


class RunnerPlacementCollectorTests(unittest.TestCase):
    def setUp(self) -> None:
        self.environment = {
            "GH_TOKEN": "test-token",
            "GITHUB_REPOSITORY": "rekt0ro/ProxyRift",
            "GITHUB_RUN_ID": "51584507978",
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_SHA": "a" * 40,
            "GITHUB_REF_NAME": "test",
            "RUNNER_ENVIRONMENT": "github-hosted",
        }
        self.provisioner_log = "\n".join(
            [
                "2026-12-24T12:25:16.3199474Z Region: fake-outside-group",
                "2026-12-24T12:25:16.3227460Z ##[group]Runner Image Provisioner",
                "2026-12-24T12:25:16.3229058Z Hosted Compute Agent",
                "2026-12-24T12:25:16.3230093Z Version: 20261207.648",
                "2026-12-24T12:25:16.3235804Z Region: southcentralus",
                "2026-12-24T12:25:16.3236947Z Cloud: Azure",
                "2026-12-24T12:25:16.3237988Z ##[endgroup]",
                "2026-12-24T12:25:16.3240469Z ##[group]Operating System",
                "2026-12-24T12:25:16.3244629Z ##[endgroup]",
                "2026-12-24T12:25:16.3245909Z ##[group]Runner Image",
                "2026-12-24T12:25:16.3246969Z Image: ubuntu-26.04",
                "2026-12-24T12:25:16.3248193Z Version: 20261214.36.1",
                "2026-12-24T12:25:16.3253489Z Image Release: https://github.com/actions/runner-images/releases/tag/ubuntu26%2F20261214.36",
                "2026-12-24T12:25:16.3255261Z ##[endgroup]",
            ]
        )

    def archive(self, files: dict[str, str]) -> bytes:
        stream = io.BytesIO()
        with zipfile.ZipFile(stream, "w", compression=zipfile.ZIP_DEFLATED) as output:
            for name, contents in files.items():
                output.writestr(name, contents)
        return stream.getvalue()

    def test_parser_reads_only_runner_provisioner_and_image_groups(self) -> None:
        parsed = collector.parse_runner_metadata([self.provisioner_log])
        self.assertEqual(
            parsed,
            {
                "cloud": "Azure",
                "region": "southcentralus",
                "image": "ubuntu-26.04",
                "image_version": "20261214.36.1",
            },
        )

    def test_archive_prefers_setup_job_log(self) -> None:
        archive = self.archive(
            {
                "1_Set up job.txt": self.provisioner_log,
                "2_Checkout.txt": "Region: unrelated\n",
            }
        )
        texts = collector._log_texts(archive)
        self.assertEqual(len(texts), 2)
        self.assertEqual(collector.parse_runner_metadata(texts)["region"], "southcentralus")

    def test_archive_rejects_too_many_entries(self) -> None:
        archive = self.archive({f"{index}.txt": "log" for index in range(collector.MAX_LOG_ENTRIES + 1)})
        with self.assertRaisesRegex(ValueError, "too many entries"):
            collector._log_texts(archive)

    def test_collector_binds_exact_run_attempt_job_and_sha(self) -> None:
        run_attempt = {
            "head_branch": "test",
            "head_sha": "a" * 40,
            "run_attempt": 1,
        }
        jobs = {
            "jobs": [
                {
                    "id": 100,
                    "name": collector.SOURCE_JOB_NAME,
                    "head_sha": "a" * 40,
                    "run_attempt": 1,
                    "status": "completed",
                    "conclusion": "success",
                }
            ]
        }
        archive = self.archive({"1_Set up job.txt": self.provisioner_log})
        with patch.object(collector, "_github_json", side_effect=[run_attempt, jobs]) as api:
            with patch.object(collector, "_download_job_logs", return_value=archive) as download:
                result = collector.collect_runner_metadata(self.environment)
        self.assertEqual(result["status"], "observed")
        self.assertEqual(result["workflow_run_id"], 51584507978)
        self.assertEqual(result["run_attempt"], 1)
        self.assertEqual(result["source_job_id"], 100)
        self.assertEqual(result["source_commit_sha"], "a" * 40)
        self.assertEqual(result["source_job_name"], "Collect & Validate")
        self.assertEqual(result["cloud"], "Azure")
        self.assertEqual(result["region"], "southcentralus")
        self.assertEqual(result["runner_image"], "ubuntu-26.04")
        self.assertEqual(api.call_count, 2)
        self.assertTrue(api.call_args_list[0].args[0].endswith("/actions/runs/51584507978/attempts/1"))
        self.assertTrue(
            api.call_args_list[1].args[0].endswith(
                "/actions/runs/51584507978/attempts/1/jobs?per_page=100&page=1"
            )
        )
        self.assertTrue(download.call_args.args[0].endswith("/actions/jobs/100/logs"))

    def test_collector_rejects_non_test_branch(self) -> None:
        environment = dict(self.environment, GITHUB_REF_NAME="main")
        with patch.object(collector, "_github_json") as api:
            result = collector.collect_runner_metadata(environment)
        self.assertEqual(result["status"], "unavailable")
        self.assertEqual(result["reason"], "collector_not_test_branch")
        api.assert_not_called()

    def test_collector_rejects_run_sha_mismatch(self) -> None:
        run_attempt = {"head_branch": "test", "head_sha": "b" * 40, "run_attempt": 1}
        with patch.object(collector, "_github_json", return_value=run_attempt) as api:
            result = collector.collect_runner_metadata(self.environment)
        self.assertEqual(result["status"], "unavailable")
        self.assertEqual(result["reason"], "source_run_sha_mismatch")
        self.assertEqual(api.call_count, 1)

    def test_collector_rejects_source_job_sha_mismatch(self) -> None:
        run_attempt = {"head_branch": "test", "head_sha": "a" * 40, "run_attempt": 1}
        jobs = {
            "jobs": [
                {
                    "id": 100,
                    "name": collector.SOURCE_JOB_NAME,
                    "head_sha": "b" * 40,
                    "run_attempt": 1,
                    "status": "completed",
                    "conclusion": "success",
                }
            ]
        }
        with patch.object(collector, "_github_json", side_effect=[run_attempt, jobs]):
            with patch.object(collector, "_download_job_logs") as download:
                result = collector.collect_runner_metadata(self.environment)
        self.assertEqual(result["status"], "unavailable")
        self.assertEqual(result["reason"], "source_job_not_found")
        download.assert_not_called()

    def test_missing_metadata_is_unavailable_without_guessing(self) -> None:
        archive = self.archive({"1_Set up job.txt": "runner setup log without placement"})
        run_attempt = {"head_branch": "test", "head_sha": "a" * 40, "run_attempt": 1}
        jobs = {
            "jobs": [
                {
                    "id": 100,
                    "name": collector.SOURCE_JOB_NAME,
                    "head_sha": "a" * 40,
                    "run_attempt": 1,
                    "status": "completed",
                    "conclusion": "success",
                }
            ]
        }
        with patch.object(collector, "_github_json", side_effect=[run_attempt, jobs]):
            with patch.object(collector, "_download_job_logs", return_value=archive):
                result = collector.collect_runner_metadata(self.environment)
        self.assertEqual(result["status"], "unavailable")
        self.assertEqual(result["reason"], "runner_metadata_not_found")
        self.assertIsNone(result["region"])
        self.assertIsNone(result["cloud"])

    def test_non_github_hosted_collector_is_rejected(self) -> None:
        environment = dict(self.environment, RUNNER_ENVIRONMENT="self-hosted")
        result = collector.collect_runner_metadata(environment)
        self.assertEqual(result["status"], "unavailable")
        self.assertEqual(result["reason"], "collector_not_github_hosted")

    def test_archive_download_errors_produce_unavailable_metadata(self) -> None:
        run_attempt = {"head_branch": "test", "head_sha": "a" * 40, "run_attempt": 1}
        jobs = {
            "jobs": [
                {
                    "id": 100,
                    "name": collector.SOURCE_JOB_NAME,
                    "head_sha": "a" * 40,
                    "run_attempt": 1,
                    "status": "completed",
                    "conclusion": "success",
                }
            ]
        }
        with patch.object(collector, "_github_json", side_effect=[run_attempt, jobs]):
            with patch.object(collector, "_download_job_logs", side_effect=OSError("private diagnostic detail")):
                result = collector.collect_runner_metadata(self.environment)
        self.assertEqual(result["status"], "unavailable")
        self.assertEqual(result["reason"], "job_log_download_unavailable")
        self.assertNotIn("private diagnostic detail", json.dumps(result))

    def test_output_is_small_json_and_created_without_local_state(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "nested" / "runner-vantage.json"
            with patch.object(collector, "collect_runner_metadata", return_value={"schema_version": 1, "status": "unavailable"}):
                with patch("sys.argv", ["collect_runner_vantage.py", str(output)]):
                    self.assertEqual(collector.main(), 0)
            self.assertEqual(json.loads(output.read_text(encoding="utf-8")), {"schema_version": 1, "status": "unavailable"})


if __name__ == "__main__":
    unittest.main()
