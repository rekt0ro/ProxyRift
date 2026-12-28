#!/usr/bin/env python3
from __future__ import annotations

import hashlib
import hmac
import io
import json
import re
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
        attempt: int = 1,
        branch: str = "main",
        expired: bool = False,
        size: int = 128,
        name: str | None = None,
    ) -> dict[str, object]:
        timestamp = datetime.fromtimestamp(created_at, timezone.utc).isoformat().replace("+00:00", "Z")
        return {
            "id": run_id + attempt * 1000,
            "name": name or f"observation-v2-{run_id}-{attempt}",
            "size_in_bytes": size,
            "archive_download_url": f"https://api.github.com/repos/rekt0ro/ProxyRift/actions/artifacts/{run_id + attempt * 1000}/zip",
            "expired": expired,
            "created_at": timestamp,
            "workflow_run": {
                "id": run_id,
                "repository_id": 1386252617,
                "head_repository_id": 1386252617,
                "head_branch": branch,
            },
        }

    def workflow_run(
        self,
        run_id: int,
        *,
        attempt: int = 1,
        branch: str = "main",
        status: str = "completed",
        conclusion: str | None = "success",
        path: str = ".github/workflows/update.yml",
        name: str = "Update Configs",
    ) -> dict[str, object]:
        return {
            "id": run_id,
            "name": name,
            "path": path,
            "run_attempt": attempt,
            "status": status,
            "conclusion": conclusion,
            "head_branch": branch,
            "repository": {"id": 1386252617},
            "head_repository": {"id": 1386252617},
        }

    def api(self, artifacts: list[dict[str, object]], runs: dict[tuple[int, int], dict[str, object]] | None = None):
        run_data = {} if runs is None else runs

        def response(url: str, token: str) -> dict[str, object]:
            if "/actions/artifacts?" in url:
                return {"artifacts": artifacts}
            match = re.search(r"/actions/runs/(\d+)/attempts/(\d+)\Z", url)
            if match is None:
                raise AssertionError(f"Unexpected GitHub API request: {url}")
            pair = (int(match.group(1)), int(match.group(2)))
            return run_data.get(pair, self.workflow_run(pair[0], attempt=pair[1]))

        return patch.object(sync, "_github_json", side_effect=response)

    def observation_record(
        self,
        run_id: int,
        marker: str,
        *,
        attempt: int = 1,
        observed_at: int | None = None,
    ) -> bytes:
        record = {
            "schema_version": 2,
            "key_id": self.key_id,
            "observation_id": hashlib.sha256(marker.encode("utf-8")).hexdigest(),
            "run_id": f"{run_id}_{attempt}",
            "observed_at": int(self.now - 60 if observed_at is None else observed_at),
            "marker": marker,
        }
        return json.dumps(record, separators=(",", ":"), sort_keys=True).encode("utf-8") + b"\n"

    def snapshot(
        self,
        *records: bytes,
        checkpoint: dict[str, object] | None = None,
    ) -> bytes:
        stream = io.BytesIO()
        with zipfile.ZipFile(stream, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            archive.writestr(
                f"observations-v2.jsonl.{self.key_id}",
                b"".join(records),
            )
            if checkpoint is not None:
                archive.writestr(
                    f"observations-v2.inventory.{self.key_id}.json",
                    json.dumps(checkpoint, separators=(",", ":"), sort_keys=True),
                )
        return stream.getvalue()

    def checkpoint(
        self,
        run_id: str = "104_1",
        pruned_at: int | None = None,
    ) -> dict[str, object]:
        timestamp = int(self.now - 30 if pruned_at is None else pruned_at)
        return {
            "schema_version": 1,
            "key_id": self.key_id,
            "pruned_at": timestamp,
            "run_id": run_id,
            "signature": sync.inventory_checkpoint_signature(
                self.secret,
                self.key_id,
                timestamp,
                run_id,
            ),
        }

    def restore_status(self) -> dict[str, object]:
        path = Path(self.env["PROXYRIFT_TMP_DIR"]) / sync.RESTORE_STATUS_FILE
        return json.loads(path.read_text(encoding="utf-8"))

    def restored_records(self) -> list[dict[str, object]]:
        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        return [json.loads(line) for line in target.read_text(encoding="utf-8").splitlines()]

    def test_key_id_matches_the_rust_hmac_domain(self) -> None:
        expected = hmac.new(
            self.secret.encode("utf-8"),
            b"ProxyRift observation V2 key identifier",
            hashlib.sha256,
        ).digest()[:8].hex()
        self.assertEqual(sync.observation_key_id(self.secret), expected)

    def test_restore_merges_successful_snapshots_and_excludes_cancelled_run_data(self) -> None:
        env = dict(self.env, GITHUB_RUN_ID="200")
        latest = self.artifact(104, self.now - 60)
        cancelled = self.artifact(103, self.now - 90)
        previous = self.artifact(102, self.now - 120)
        oldest = self.artifact(101, self.now - 180)
        artifacts = [latest, cancelled, previous, oldest]
        runs = {
            (103, 1): self.workflow_run(103, status="completed", conclusion="cancelled")
        }
        payloads = {
            latest["archive_download_url"]: self.snapshot(
                self.observation_record(104, "latest", observed_at=int(self.now - 10)),
                self.observation_record(103, "cancelled-partial", observed_at=int(self.now - 20)),
                self.observation_record(900, "shared-legacy", observed_at=int(self.now - 300)),
            ),
            previous["archive_download_url"]: self.snapshot(
                self.observation_record(102, "previous", observed_at=int(self.now - 40)),
                self.observation_record(900, "shared-legacy", observed_at=int(self.now - 300)),
            ),
            oldest["archive_download_url"]: self.snapshot(
                self.observation_record(101, "oldest", observed_at=int(self.now - 50)),
            ),
        }
        with self.api(artifacts, runs):
            with patch.object(
                sync,
                "_download_artifact",
                side_effect=lambda url, token: payloads[url],
            ) as download:
                self.assertEqual(sync.restore(env, self.now), 0)

        records = self.restored_records()
        markers = {record["marker"] for record in records}
        self.assertEqual(markers, {"latest", "previous", "oldest", "shared-legacy"})
        self.assertEqual(len(records), 4)
        self.assertEqual(download.call_count, 3)
        self.assertEqual(self.restore_status(), {"complete": True})
        self.assertEqual(
            [record["marker"] for record in records],
            ["shared-legacy", "oldest", "previous", "latest"],
        )


    def test_restore_excludes_records_when_workflow_attempt_status_cannot_be_verified(self) -> None:
        latest = self.artifact(104, self.now - 60)
        unknown = self.artifact(103, self.now - 90)
        payload = self.snapshot(
            self.observation_record(104, "latest"),
            self.observation_record(103, "unverified-partial"),
        )

        def api_response(url: str, token: str) -> dict[str, object]:
            if "/actions/artifacts?" in url:
                return {"artifacts": [latest, unknown]}
            if url.endswith("/actions/runs/104/attempts/1"):
                return self.workflow_run(104)
            raise URLError("workflow attempt metadata unavailable")

        with patch.object(sync, "_github_json", side_effect=api_response):
            with patch.object(sync, "_download_artifact", return_value=payload):
                self.assertEqual(self.restore_with_run_id("200"), 0)

        self.assertEqual(
            [record["marker"] for record in self.restored_records()],
            ["latest"],
        )
        self.assertEqual(self.restore_status(), {"complete": False})
        self.assertFalse(sync._checkpoint_path(Path(self.env["PROXYRIFT_TMP_DIR"]), self.key_id).exists())


    def test_restore_rejects_observation_id_collisions_across_snapshots(self) -> None:
        latest = self.artifact(104, self.now - 60)
        previous = self.artifact(103, self.now - 90)
        first = json.loads(self.observation_record(104, "first"))
        second = dict(first, run_id="103_1", marker="different-content")
        payloads = {
            latest["archive_download_url"]: self.snapshot(
                json.dumps(first, separators=(",", ":"), sort_keys=True).encode("utf-8")
            ),
            previous["archive_download_url"]: self.snapshot(
                json.dumps(second, separators=(",", ":"), sort_keys=True).encode("utf-8")
            ),
        }
        with self.api([latest, previous]):
            with patch.object(
                sync,
                "_download_artifact",
                side_effect=lambda url, token: payloads[url],
            ):
                self.assertEqual(self.restore_with_run_id("200"), 0)

        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertFalse(target.exists())

    def test_restore_ignores_controlled_ci_artifacts_without_marking_history_incomplete(self) -> None:
        env = dict(self.env, GITHUB_REF_NAME="test", GITHUB_RUN_ID="200")
        controlled = self.artifact(
            105,
            self.now - 30,
            branch="test",
            name="observation-v2-controlled-105-1",
        )
        previous = self.artifact(104, self.now - 60, branch="test")
        runs = {
            (105, 1): self.workflow_run(
                105,
                branch="test",
                name="CI",
                path=".github/workflows/validate.yml",
            ),
            (104, 1): self.workflow_run(104, branch="test"),
        }
        payload = self.snapshot(self.observation_record(104, "valid-test-history"))
        with self.api([controlled, previous], runs) as api:
            with patch.object(sync, "_download_artifact", return_value=payload) as download:
                self.assertEqual(sync.restore(env, self.now), 0)

        self.assertEqual(
            [record["marker"] for record in self.restored_records()],
            ["valid-test-history"],
        )
        self.assertEqual(download.call_count, 1)
        self.assertEqual(download.call_args.args[0], previous["archive_download_url"])
        self.assertEqual(
            [
                call.args[0]
                for call in api.call_args_list
                if "/actions/runs/" in call.args[0]
            ],
            [f"{sync.API_ROOT}/repos/rekt0ro/ProxyRift/actions/runs/104/attempts/1"],
        )
        self.assertEqual(self.restore_status(), {"complete": True})

    def test_restore_rejects_unrecognized_observation_artifact_names(self) -> None:
        malformed = self.artifact(
            105,
            self.now - 30,
            name="observation-v2-unexpected-105-1",
        )
        with self.api([malformed]):
            self.assertEqual(self.restore_with_run_id("200"), 0)

        self.assertEqual(self.restore_status(), {"complete": False})
        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertFalse(target.exists())

    def test_restore_accepts_current_readable_artifact_names_and_actual_workflow_run_id(self) -> None:
        run_id = 51786152657
        artifact = self.artifact(
            run_id,
            self.now - 60,
            attempt=2,
            name="ProxyRift • Run #2391 • 03 Observation V2 history • Attempt 2",
        )
        env = dict(self.env, GITHUB_RUN_ID="51792656972")
        payload = self.snapshot(
            self.observation_record(run_id, "restored-modern-name", attempt=2)
        )
        with self.api([artifact]):
            with patch.object(sync, "_download_artifact", return_value=payload) as download:
                self.assertEqual(sync.restore(env, self.now), 0)

        self.assertEqual(
            [record["marker"] for record in self.restored_records()],
            ["restored-modern-name"],
        )
        self.assertEqual(download.call_args.args[0], artifact["archive_download_url"])

    def test_restore_rejects_artifact_when_workflow_attempt_metadata_differs(self) -> None:
        run_id = 51786152657
        artifact = self.artifact(
            run_id,
            self.now - 60,
            attempt=2,
            name="ProxyRift • Run #2391 • 03 Observation V2 history • Attempt 2",
        )
        runs = {(run_id, 2): self.workflow_run(run_id, attempt=1)}
        env = dict(self.env, GITHUB_RUN_ID="51792656972")
        with self.api([artifact], runs):
            with patch.object(sync, "_download_artifact") as download:
                self.assertEqual(sync.restore(env, self.now), 0)

        download.assert_not_called()
        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertFalse(target.exists())

    def test_restore_excludes_cancelled_attempt_without_dropping_successful_prior_attempt(self) -> None:
        run_id = 499
        successful = self.artifact(run_id, self.now - 120, attempt=1)
        cancelled = self.artifact(run_id, self.now - 60, attempt=2)
        runs = {
            (run_id, 1): self.workflow_run(run_id, attempt=1),
            (run_id, 2): self.workflow_run(
                run_id,
                attempt=2,
                status="completed",
                conclusion="cancelled",
            ),
        }
        payload = self.snapshot(
            self.observation_record(run_id, "successful-attempt", attempt=1),
            self.observation_record(run_id, "cancelled-attempt", attempt=2),
        )
        with self.api([cancelled, successful], runs):
            with patch.object(sync, "_download_artifact", return_value=payload) as download:
                self.assertEqual(sync.restore(dict(self.env, GITHUB_RUN_ID="600"), self.now), 0)

        self.assertEqual(
            [record["marker"] for record in self.restored_records()],
            ["successful-attempt"],
        )
        self.assertEqual(download.call_count, 1)
        self.assertEqual(download.call_args.args[0], successful["archive_download_url"])

    def test_restore_rejects_a_legacy_filename_with_a_mismatched_workflow_run_id(self) -> None:
        artifact = self.artifact(599, self.now - 60, name="observation-v2-598-1")
        with self.api([artifact]):
            with patch.object(sync, "_download_artifact") as download:
                self.assertEqual(sync.restore(dict(self.env, GITHUB_RUN_ID="600"), self.now), 0)

        download.assert_not_called()
        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertFalse(target.exists())
        self.assertEqual(self.restore_status(), {"complete": False})

    def test_restore_uses_only_the_current_test_branch_history(self) -> None:
        env = dict(self.env, GITHUB_REF_NAME="test", GITHUB_RUN_ID="600")
        main_artifact = self.artifact(599, self.now - 60, branch="main")
        test_artifact = self.artifact(598, self.now - 120, branch="test")
        other_artifact = self.artifact(597, self.now - 180, branch="main")
        runs = {(598, 1): self.workflow_run(598, branch="test")}
        payload = self.snapshot(self.observation_record(598, "test-branch"))
        with self.api([main_artifact, test_artifact, other_artifact], runs):
            with patch.object(sync, "_download_artifact", return_value=payload) as download:
                self.assertEqual(sync.restore(env, self.now), 0)

        self.assertEqual(
            [record["marker"] for record in self.restored_records()],
            ["test-branch"],
        )
        self.assertEqual(
            download.call_args.args[0],
            test_artifact["archive_download_url"],
        )

    def test_restore_rejects_an_artifact_from_another_hmac_key(self) -> None:
        artifact = self.artifact(499, self.now - 60)
        payload = self.archive("observations-v2.jsonl.0000000000000000", b"unrelated\n")
        with self.api([artifact]):
            with patch.object(sync, "_download_artifact", return_value=payload):
                self.assertEqual(self.restore_with_run_id("600"), 0)

        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertFalse(target.exists())

    def test_restore_rejects_zip_path_traversal(self) -> None:
        artifact = self.artifact(499, self.now - 60)
        payload = self.archive(f"../observations-v2.jsonl.{self.key_id}", b"untrusted\n")
        with self.api([artifact]):
            with patch.object(sync, "_download_artifact", return_value=payload):
                self.assertEqual(self.restore_with_run_id("600"), 0)

        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertFalse(target.exists())

    def restore_with_run_id(self, run_id: str) -> int:
        return sync.restore(dict(self.env, GITHUB_RUN_ID=run_id), self.now)

    def test_restore_skips_when_a_local_store_already_exists(self) -> None:
        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        target.parent.mkdir(parents=True)
        target.write_bytes(b"already-restored\n")
        with patch.object(sync, "_github_json") as api:
            self.assertEqual(sync.restore(self.env, self.now), 0)
        api.assert_not_called()
        self.assertEqual(target.read_bytes(), b"already-restored\n")

    def test_restore_skips_without_an_available_previous_artifact(self) -> None:
        with self.api([]):
            self.assertEqual(sync.restore(self.env, self.now), 0)
        self.assertEqual(self.restore_status(), {"complete": True})
        self.assertFalse((Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}").exists())

    def test_api_errors_do_not_block_update_collection(self) -> None:
        with patch.object(sync, "_github_json", side_effect=URLError("temporary network failure")):
            self.assertEqual(sync.restore(self.env, self.now), 0)
        self.assertEqual(self.restore_status(), {"complete": False})

    def test_restore_skips_outside_allowlisted_branches(self) -> None:
        unsupported_branch = dict(self.env, GITHUB_REF_NAME="feature")
        with patch.object(sync, "_github_json") as api:
            self.assertEqual(sync.restore(unsupported_branch, self.now), 0)
        api.assert_not_called()
        status_path = Path(unsupported_branch["PROXYRIFT_TMP_DIR"]) / sync.RESTORE_STATUS_FILE
        self.assertEqual(json.loads(status_path.read_text(encoding="utf-8")), {"complete": False})

    def test_restore_skips_when_the_hmac_key_is_invalid_or_missing(self) -> None:
        invalid = dict(self.env, PROXYRIFT_OBSERVATION_HMAC_KEY="short")
        with patch.object(sync, "_github_json") as api:
            self.assertEqual(sync.restore(invalid, self.now), 0)
            missing = dict(self.env)
            missing.pop("PROXYRIFT_OBSERVATION_HMAC_KEY")
            self.assertEqual(sync.restore(missing, self.now), 0)
        api.assert_not_called()
        self.assertEqual(self.restore_status(), {"complete": False})

    def test_extract_store_accepts_a_store_above_the_previous_96_mib_limit(self) -> None:
        store = b"x" * (100 * 1024 * 1024)
        payload = self.archive(f"observations-v2.jsonl.{self.key_id}", store)
        restored, checkpoint = sync._extract_store(payload, self.key_id, self.secret, self.now)
        self.assertEqual(restored, store)
        self.assertIsNone(checkpoint)

    def test_extract_store_rejects_a_store_above_the_configured_limit(self) -> None:
        payload = self.archive(
            f"observations-v2.jsonl.{self.key_id}",
            b"x" * 65,
        )
        with patch.object(sync, "MAX_STORE_BYTES", 64):
            with self.assertRaisesRegex(ValueError, "invalid size"):
                sync._extract_store(payload, self.key_id, self.secret, self.now)



    def test_restore_does_not_mark_inventory_complete_when_artifact_metadata_is_malformed(self) -> None:
        malformed = self.artifact(104, self.now - 60)
        malformed.pop("workflow_run")
        with self.api([malformed]):
            self.assertEqual(self.restore_with_run_id("200"), 0)

        self.assertEqual(self.restore_status(), {"complete": False})
        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertFalse(target.exists())

    def test_restore_does_not_mark_inventory_complete_when_an_observation_artifact_expired_early(self) -> None:
        expired = self.artifact(104, self.now - 60, expired=True)
        with self.api([expired]):
            self.assertEqual(self.restore_with_run_id("200"), 0)

        self.assertEqual(self.restore_status(), {"complete": False})
        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertFalse(target.exists())

    def test_inventory_checkpoint_signature_is_verified_and_supersedes_older_snapshots(self) -> None:
        latest = self.artifact(105, self.now - 30)
        checkpoint_artifact = self.artifact(104, self.now - 60)
        oldest = self.artifact(103, self.now - 90)
        checkpoint = self.checkpoint(run_id="104_1")
        payloads = {
            latest["archive_download_url"]: self.snapshot(
                self.observation_record(105, "after-checkpoint")
            ),
            checkpoint_artifact["archive_download_url"]: self.snapshot(
                self.observation_record(104, "checkpoint"),
                checkpoint=checkpoint,
            ),
            oldest["archive_download_url"]: self.snapshot(
                self.observation_record(103, "before-checkpoint")
            ),
        }
        with self.api([latest, checkpoint_artifact, oldest]):
            with patch.object(
                sync,
                "_download_artifact",
                side_effect=lambda url, token: payloads[url],
            ) as download:
                self.assertEqual(self.restore_with_run_id("200"), 0)

        self.assertEqual(
            {record["marker"] for record in self.restored_records()},
            {"after-checkpoint", "checkpoint"},
        )
        self.assertEqual(download.call_count, 2)
        self.assertEqual(self.restore_status(), {"complete": True})
        restored_checkpoint = sync._checkpoint_path(
            Path(self.env["PROXYRIFT_TMP_DIR"]),
            self.key_id,
        )
        self.assertEqual(
            json.loads(restored_checkpoint.read_text(encoding="utf-8")),
            checkpoint,
        )

    def test_failed_newer_snapshot_prevents_checkpoint_propagation_and_cleanup(self) -> None:
        latest = self.artifact(105, self.now - 30)
        checkpoint_artifact = self.artifact(104, self.now - 60)
        checkpoint = self.checkpoint(run_id="104_1")
        payloads = {
            latest["archive_download_url"]: b"invalid zip",
            checkpoint_artifact["archive_download_url"]: self.snapshot(
                self.observation_record(104, "checkpoint"),
                checkpoint=checkpoint,
            ),
        }
        with self.api([latest, checkpoint_artifact]):
            with patch.object(
                sync,
                "_download_artifact",
                side_effect=lambda url, token: payloads[url],
            ):
                self.assertEqual(self.restore_with_run_id("200"), 0)

        self.assertEqual(
            [record["marker"] for record in self.restored_records()],
            ["checkpoint"],
        )
        self.assertEqual(self.restore_status(), {"complete": False})
        self.assertFalse(
            sync._checkpoint_path(Path(self.env["PROXYRIFT_TMP_DIR"]), self.key_id).exists()
        )


    def test_inventory_checkpoint_must_match_the_artifact_run_attempt(self) -> None:
        checkpoint = self.checkpoint(run_id="103_1")
        payload = self.snapshot(
            self.observation_record(104, "checkpoint"),
            checkpoint=checkpoint,
        )
        artifact = self.artifact(104, self.now - 60)
        with self.api([artifact]):
            with patch.object(sync, "_download_artifact", return_value=payload):
                self.assertEqual(self.restore_with_run_id("200"), 0)

        self.assertEqual(self.restore_status(), {"complete": False})
        target = Path(self.env["PROXYRIFT_TMP_DIR"]) / f"observations-v2.jsonl.{self.key_id}"
        self.assertFalse(target.exists())

    def test_inventory_checkpoint_rejects_an_invalid_signature(self) -> None:
        checkpoint = self.checkpoint()
        checkpoint["signature"] = "0" * 64
        payload = self.snapshot(
            self.observation_record(104, "checkpoint"),
            checkpoint=checkpoint,
        )
        with self.assertRaisesRegex(ValueError, "signature is invalid"):
            sync._extract_store(payload, self.key_id, self.secret, self.now)

    def test_observation_store_and_archive_limits_cover_live_history(self) -> None:
        self.assertEqual(sync.MAX_RECORDS, 1_536_000)
        self.assertEqual(sync.MAX_STORE_BYTES, 2 * 1024 * 1024 * 1024)
        self.assertEqual(sync.MAX_ARCHIVE_BYTES, sync.MAX_STORE_BYTES + 1024 * 1024)

    def test_restore_falls_back_when_the_newest_artifact_is_invalid(self) -> None:
        newest = self.artifact(498, self.now - 60, size=1024)
        older = self.artifact(499, self.now - 7200, size=2048)
        invalid_url = newest["archive_download_url"]
        payloads = {
            invalid_url: b"invalid zip",
            older["archive_download_url"]: self.snapshot(
                self.observation_record(499, "fallback")
            ),
        }
        with self.api([newest, older]):
            with patch.object(
                sync,
                "_download_artifact",
                side_effect=lambda url, token: payloads[url],
            ) as download:
                self.assertEqual(self.restore_with_run_id("600"), 0)

        self.assertEqual(
            [record["marker"] for record in self.restored_records()],
            ["fallback"],
        )
        self.assertEqual(download.call_count, 2)
        self.assertEqual(self.restore_status(), {"complete": False})


if __name__ == "__main__":
    unittest.main()
