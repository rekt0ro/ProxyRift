#!/usr/bin/env python3
from __future__ import annotations

import hashlib
import hmac
import io
import tempfile
import unittest
import zipfile
from datetime import datetime, timezone
from pathlib import Path
from unittest.mock import patch
from urllib.error import URLError

import sync_observation_v2 as sync


class ObservationV2ArtifactSyncTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.secret = "observation-v2-test-secret-" * 2
        self.key_id = sync.observation_key_id(self.secret)
        self.now = datetime(2026, 12, 22, 20, 0, tzinfo=timezone.utc).timestamp()
        self.env = {
            "GH_TOKEN": "test-token",
            "GITHUB_REPOSITORY": "rekt0ro/ProxyRift",
            "GITHUB_RUN_ID": "500",
            "GITHUB_REF_NAME": "main",
            "PROXYRIFT_OBSERVATION_HMAC_KEY": self.secret,
            "PROXYRIFT_TMP_DIR": str(self.root / "tmp"),
        }

    def tearDown(self) -> None:
        self.temp.cleanup()

    def archive(self, filename: str, content: bytes) -> bytes:
        stream = io.BytesIO()
        with zipfile.ZipFile(stream, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            archive.writestr(filename, content)
        return stream.getvalue()

    def artifact(
        self,
        run_id: int,
        created_at: float,
        *,
        branch: str = "main",
        expired: bool = False,
        size: int = 128,
        name: str | None = None,
    ) -> dict[str, object]:
        timestamp = datetime.fromtimestamp(created_at, timezone.utc).isoformat().replace("+00:00", "Z")
        return {
            "id": run_id + 1000,
            "name": name or f"observation-v2-{run_id}-1",
            "size_in_bytes": size,
            "archive_download_url": f"https://api.github.com/repos/rekt0ro/ProxyRift/actions/artifacts/{run_id + 1000}/zip",
            "expired": expired,
            "created_at": timestamp,
            "workflow_run": {
                "id": run_id,
                "repository_id": 1386252617,
                "head_repository_id": 1386252617,
                "head_branch": branch,
            },
        }

    def report_artifact(
        self,
        run_id: int,
        created_at: float,
        *,
        branch: str = "main",
        expired: bool = False,
        size: int = 2600,
        name: str | None = None,
    ) -> dict[str, object]:
        timestamp = datetime.fromtimestamp(created_at, timezone.utc).isoformat().replace("+00:00", "Z")
        return {
            "id": run_id + 3000,
            "name": name or f"ml-intelligence-v2-{run_id}-1",
            "size_in_bytes": size,
            "expired": expired,
            "created_at": timestamp,
            "workflow_run": {
                "id": run_id,
                "repository_id": 1386252617,
                "head_repository_id": 1386252617,
                "head_branch": branch,
            },
        }

    def test_key_id_matches_the_rust_hmac_domain(self) -> None:
        expected = hmac.new(
            self.secret.encode("utf-8"),
            b"ProxyRift observation V2 key identifier",
            hashlib.sha256,
        ).digest()[:8].hex()
        self.assertEqual(sync.observation_key_id(self.secret), expected)

    def test_restore_prefers_newest_previous_main_artifact(self) -> None:
        artifacts = [
            self.artifact(501, self.now - 60),
            self.artifact(500, self.now - 120),
            self.artifact(499, self.now - 180, branch="test"),
            self.artifact(498, self.now - 240, expired=True),
            self.artifact(497, self.now - sync.RETENTION_SECONDS - 60),
            self.artifact(496, self.now - 3600, size=1024),
            self.artifact(495, self.now - 7200, size=2048),
            self.report_artifact(496, self.now - 3600),
            self.report_artifact(495, self.now - 7200),
        ]
        payload = self.archive(
            f"observations-v2.jsonl.{self.key_id}",
            b'{"schema_version":2,"record":"signed"}\n',
        )
        with patch.object(sync, "_github_json", return_value={"artifacts": artifacts}) as api:
            with patch.object(sync, "_download_artifact", return_value=payload) as download:
                self.assertEqual(sync.restore(self.env, self.now), 0)

        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertEqual(target.read_bytes(), b'{"schema_version":2,"record":"signed"}\n')
        self.assertEqual(
            download.call_args.args[0],
            next(
                artifact["archive_download_url"]
                for artifact in artifacts
                if artifact["name"] == "observation-v2-496-1"
            ),
        )
        self.assertEqual(api.call_count, 1)

    def test_restore_accepts_current_readable_artifact_names(self) -> None:
        run_id = 51786152657
        run_number = 2391
        attempt = 2
        env = dict(self.env, GITHUB_RUN_ID="51792656972")
        observation_name = (
            f"ProxyRift • Run #{run_number} • 03 Observation V2 history • Attempt {attempt}"
        )
        report_name = (
            f"ProxyRift • Run #{run_number} • 04 ML Intelligence V2 shadow • Attempt {attempt}"
        )
        observation = self.artifact(
            run_id,
            self.now - 60,
            name=observation_name,
        )
        report = self.report_artifact(
            run_id,
            self.now - 60,
            name=report_name,
        )
        artifacts = [observation, report]
        payload = self.archive(
            f"observations-v2.jsonl.{self.key_id}",
            b'{"schema_version":2,"record":"restored-modern-name"}\n',
        )
        with patch.object(sync, "_github_json", return_value={"artifacts": artifacts}):
            with patch.object(sync, "_download_artifact", return_value=payload) as download:
                self.assertEqual(sync.restore(env, self.now), 0)

        target = Path(env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertEqual(
            target.read_bytes(),
            b'{"schema_version":2,"record":"restored-modern-name"}\n',
        )
        self.assertEqual(download.call_args.args[0], observation["archive_download_url"])

    def test_restore_does_not_pair_modern_artifacts_from_different_attempts(self) -> None:
        run_id = 51786152657
        env = dict(self.env, GITHUB_RUN_ID="51792656972")
        observation = self.artifact(
            run_id,
            self.now - 60,
            name="ProxyRift • Run #2391 • 03 Observation V2 history • Attempt 2",
        )
        report = self.report_artifact(
            run_id,
            self.now - 60,
            name="ProxyRift • Run #2391 • 04 ML Intelligence V2 shadow • Attempt 1",
        )
        with patch.object(sync, "_github_json", return_value={"artifacts": [observation, report]}):
            with patch.object(sync, "_download_artifact") as download:
                self.assertEqual(sync.restore(env, self.now), 0)

        download.assert_not_called()
        target = Path(env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertFalse(target.exists())

    def test_restore_rejects_a_legacy_filename_with_a_mismatched_workflow_run_id(self) -> None:
        env = dict(self.env, GITHUB_RUN_ID="600")
        observation = self.artifact(599, self.now - 60, name="observation-v2-598-1")
        report = self.report_artifact(599, self.now - 60)
        with patch.object(sync, "_github_json", return_value={"artifacts": [observation, report]}):
            with patch.object(sync, "_download_artifact") as download:
                self.assertEqual(sync.restore(env, self.now), 0)

        download.assert_not_called()
        target = Path(env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertFalse(target.exists())

    def test_restore_prefers_newest_complete_artifact_even_when_smaller(self) -> None:
        env = dict(self.env, GITHUB_RUN_ID="51392613137")
        artifacts = [
            self.artifact(51318789012, self.now - 7200, size=8_189_894),
            self.artifact(51331089467, self.now - 3600, size=8_109_610),
            self.artifact(51337557489, self.now - 60, size=8_055_880),
            self.artifact(51340000000, self.now - 30, size=8_500_000),
            self.report_artifact(51318789012, self.now - 7200),
            self.report_artifact(51331089467, self.now - 3600),
            self.report_artifact(51337557489, self.now - 60),
        ]
        payload = self.archive(
            f"observations-v2.jsonl.{self.key_id}",
            b'{"schema_version":2,"record":"newest"}\\n',
        )
        with patch.object(sync, "_github_json", return_value={"artifacts": artifacts}):
            with patch.object(sync, "_download_artifact", return_value=payload) as download:
                self.assertEqual(sync.restore(env, self.now), 0)

        self.assertEqual(
            download.call_args.args[0],
            artifacts[2]["archive_download_url"],
        )

    def test_restore_ignores_larger_observation_artifact_without_ml_report(self) -> None:
        env = dict(self.env, GITHUB_RUN_ID="513100")
        artifacts = [
            self.artifact(513040, self.now - 60, size=4_898_232),
            self.artifact(512189, self.now - 7200, size=4_729_412),
            self.artifact(512926, self.now - 3600, size=4_725_588),
            self.report_artifact(512189, self.now - 7200),
            self.report_artifact(512926, self.now - 3600),
        ]
        payload = self.archive(
            f"observations-v2.jsonl.{self.key_id}",
            b'{"schema_version":2,"record":"complete"}\\n',
        )
        with patch.object(sync, "_github_json", return_value={"artifacts": artifacts}):
            with patch.object(sync, "_download_artifact", return_value=payload) as download:
                self.assertEqual(sync.restore(env, self.now), 0)

        self.assertEqual(
            download.call_args.args[0],
            artifacts[2]["archive_download_url"],
        )

    def test_restore_uses_only_the_current_test_branch_history(self) -> None:
        env = dict(self.env, GITHUB_REF_NAME="test", GITHUB_RUN_ID="600")
        artifacts = [
            self.artifact(599, self.now - 60, branch="main"),
            self.artifact(598, self.now - 120, branch="test"),
            self.artifact(597, self.now - 180, branch="main"),
            self.report_artifact(598, self.now - 120, branch="test"),
        ]
        payload = self.archive(
            f"observations-v2.jsonl.{self.key_id}",
            b'{"schema_version":2,"record":"test-branch"}\n',
        )
        with patch.object(sync, "_github_json", return_value={"artifacts": artifacts}):
            with patch.object(sync, "_download_artifact", return_value=payload) as download:
                self.assertEqual(sync.restore(env, self.now), 0)

        target = Path(env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertEqual(target.read_bytes(), b'{"schema_version":2,"record":"test-branch"}\n')
        self.assertEqual(download.call_args.args[0], artifacts[1]["archive_download_url"])

    def test_restore_rejects_an_artifact_from_another_hmac_key(self) -> None:
        artifacts = [
            self.artifact(499, self.now - 60),
            self.report_artifact(499, self.now - 60),
        ]
        payload = self.archive("observations-v2.jsonl.0000000000000000", b"unrelated\n")
        with patch.object(sync, "_github_json", return_value={"artifacts": artifacts}):
            with patch.object(sync, "_download_artifact", return_value=payload):
                self.assertEqual(sync.restore(self.env, self.now), 0)

        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertFalse(target.exists())

    def test_restore_rejects_zip_path_traversal(self) -> None:
        artifacts = [
            self.artifact(499, self.now - 60),
            self.report_artifact(499, self.now - 60),
        ]
        payload = self.archive(f"../observations-v2.jsonl.{self.key_id}", b"untrusted\n")
        with patch.object(sync, "_github_json", return_value={"artifacts": artifacts}):
            with patch.object(sync, "_download_artifact", return_value=payload):
                self.assertEqual(sync.restore(self.env, self.now), 0)

        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertFalse(target.exists())

    def test_restore_skips_when_a_local_store_already_exists(self) -> None:
        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        target.parent.mkdir(parents=True)
        target.write_bytes(b"already-restored\n")
        with patch.object(sync, "_github_json") as api:
            self.assertEqual(sync.restore(self.env, self.now), 0)
        api.assert_not_called()
        self.assertEqual(target.read_bytes(), b"already-restored\n")

    def test_restore_skips_without_an_available_previous_artifact(self) -> None:
        with patch.object(sync, "_github_json", return_value={"artifacts": []}):
            self.assertEqual(sync.restore(self.env, self.now), 0)
        self.assertFalse(Path(self.env["PROXYRIFT_TMP_DIR"]).exists())

    def test_api_errors_do_not_block_update_collection(self) -> None:
        with patch.object(sync, "_github_json", side_effect=URLError("temporary network failure")):
            self.assertEqual(sync.restore(self.env, self.now), 0)
        self.assertFalse(Path(self.env["PROXYRIFT_TMP_DIR"]).exists())

    def test_restore_skips_outside_allowlisted_branches(self) -> None:
        unsupported_branch = dict(self.env, GITHUB_REF_NAME="feature")
        with patch.object(sync, "_github_json") as api:
            self.assertEqual(sync.restore(unsupported_branch, self.now), 0)
        api.assert_not_called()
        self.assertFalse(Path(unsupported_branch["PROXYRIFT_TMP_DIR"]).exists())

    def test_restore_skips_when_the_hmac_key_is_invalid_or_missing(self) -> None:
        invalid = dict(self.env, PROXYRIFT_OBSERVATION_HMAC_KEY="short")
        with patch.object(sync, "_github_json") as api:
            self.assertEqual(sync.restore(invalid, self.now), 0)
            missing = dict(self.env)
            missing.pop("PROXYRIFT_OBSERVATION_HMAC_KEY")
            self.assertEqual(sync.restore(missing, self.now), 0)
        api.assert_not_called()


    def test_extract_store_accepts_a_store_above_the_previous_96_mib_limit(self) -> None:
        store = b"x" * (100 * 1024 * 1024)
        payload = self.archive(f"observations-v2.jsonl.{self.key_id}", store)
        self.assertEqual(sync._extract_store(payload, self.key_id), store)

    def test_extract_store_rejects_a_store_above_the_configured_limit(self) -> None:
        store = b"x" * 65
        payload = self.archive(f"observations-v2.jsonl.{self.key_id}", store)
        with patch.object(sync, "MAX_STORE_BYTES", 64):
            with self.assertRaisesRegex(ValueError, "invalid size"):
                sync._extract_store(payload, self.key_id)

    def test_observation_store_and_archive_limits_cover_live_history(self) -> None:
        self.assertEqual(sync.MAX_STORE_BYTES, 512 * 1024 * 1024)
        self.assertEqual(sync.MAX_ARCHIVE_BYTES, sync.MAX_STORE_BYTES + 1024 * 1024)

    def test_restore_falls_back_when_the_newest_artifact_is_invalid(self) -> None:
        artifacts = [
            self.artifact(499, self.now - 7200, size=2048),
            self.artifact(498, self.now - 3600, size=1024),
            self.report_artifact(499, self.now - 7200),
            self.report_artifact(498, self.now - 3600),
        ]
        payload = self.archive(
            f"observations-v2.jsonl.{self.key_id}",
            b'{"schema_version":2,"record":"fallback"}\\n',
        )
        with patch.object(sync, "_github_json", return_value={"artifacts": artifacts}):
            with patch.object(sync, "_download_artifact", side_effect=[b"invalid zip", payload]) as download:
                self.assertEqual(sync.restore(self.env, self.now), 0)

        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertEqual(target.read_bytes(), b'{"schema_version":2,"record":"fallback"}\\n')
        self.assertEqual(download.call_count, 2)

if __name__ == "__main__":
    unittest.main()
