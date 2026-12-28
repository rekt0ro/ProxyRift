#!/usr/bin/env python3
from __future__ import annotations

import hashlib
import hmac
import io
import json
import os
import re
import sys
import tempfile
import time
import unicodedata
import zipfile
from datetime import datetime, timezone
from pathlib import Path, PurePosixPath
from urllib.error import HTTPError
from urllib.request import HTTPRedirectHandler, Request, build_opener, urlopen

API_ROOT = "https://api.github.com"
API_VERSION = "2022-11-28"
KEY_ID_MESSAGE = b"ProxyRift observation V2 key identifier"
UPDATE_WORKFLOW_PATH = ".github/workflows/update.yml"
RECORD_RUN_ATTEMPT = re.compile(r"(?P<run_id>[1-9]\d*)_(?P<attempt>[1-9]\d*)(?:_[A-Za-z0-9_-]+)?\Z")
OBSERVATION_ID = re.compile(r"[0-9a-f]{64}\Z")
ARTIFACT_NAME = re.compile(
    r"(?:observation-v2-(?:(?P<controlled_prefix>controlled-))?(?P<legacy_run_id>\d+)-(?P<legacy_attempt>\d+)|"
    r"ProxyRift • Run #(?P<run_number>[1-9]\d*) • 03 Observation V2 history • Attempt "
    r"(?P<display_attempt>[1-9]\d*))\Z"
)
RETENTION_SECONDS = 7 * 24 * 60 * 60
MAX_RECORDS = 1_536_000
MAX_STORE_BYTES = 2 * 1024 * 1024 * 1024
MAX_ARCHIVE_BYTES = MAX_STORE_BYTES + 1024 * 1024
ARTIFACT_PAGES = 10
RESTORE_STATUS_FILE = "observations-v2-restore-status.json"


def _artifact_run_attempt(
    match: re.Match[str],
    workflow_run_id: int,
) -> tuple[int, int] | None:
    if workflow_run_id <= 0:
        return None
    groups = match.groupdict()
    legacy_run_id = groups.get("legacy_run_id")
    if legacy_run_id is not None and int(legacy_run_id) != workflow_run_id:
        return None
    attempt_text = groups.get("legacy_attempt") or groups.get("display_attempt")
    if attempt_text is None:
        return None
    attempt = int(attempt_text)
    if attempt <= 0:
        return None
    return workflow_run_id, attempt


def observation_key_id(secret: str) -> str:
    secret_bytes = secret.encode("utf-8")
    if len(secret_bytes) < 32 or any(
        character.isspace() or unicodedata.category(character) == "Cc"
        for character in secret
    ):
        raise ValueError("Observation HMAC key is invalid")
    return hmac.new(secret_bytes, KEY_ID_MESSAGE, hashlib.sha256).digest()[:8].hex()



def inventory_checkpoint_signature(
    secret: str,
    key_id: str,
    pruned_at: int,
    run_id: str,
) -> str:
    payload = bytearray()
    for component in (
        key_id.encode("utf-8"),
        pruned_at.to_bytes(8, "big"),
        run_id.encode("utf-8"),
    ):
        payload.extend(len(component).to_bytes(8, "big"))
        payload.extend(component)
    domain = b"inventory-checkpoint"
    message = bytearray(b"ProxyRift Observation V2\0")
    message.extend(len(domain).to_bytes(8, "big"))
    message.extend(domain)
    message.extend(len(payload).to_bytes(8, "big"))
    message.extend(payload)
    return hmac.new(secret.encode("utf-8"), message, hashlib.sha256).hexdigest()


def _write_restore_status(temp_root: Path, complete: bool) -> None:
    temp_root.mkdir(parents=True, exist_ok=True)
    target = temp_root / RESTORE_STATUS_FILE
    descriptor, temporary_name = tempfile.mkstemp(
        prefix=f".{target.name}.",
        dir=temp_root,
    )
    temporary = Path(temporary_name)
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8") as stream:
            json.dump({"complete": complete}, stream, separators=(",", ":"))
            stream.write("\n")
        os.replace(temporary, target)
    finally:
        temporary.unlink(missing_ok=True)


def _checkpoint_path(temp_root: Path, key_id: str) -> Path:
    return temp_root / f"observations-v2.inventory.{key_id}.json"


def _write_checkpoint(temp_root: Path, checkpoint: dict[str, object], key_id: str) -> None:
    target = _checkpoint_path(temp_root, key_id)
    descriptor, temporary_name = tempfile.mkstemp(
        prefix=f".{target.name}.",
        dir=temp_root,
    )
    temporary = Path(temporary_name)
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8") as stream:
            json.dump(checkpoint, stream, sort_keys=True, separators=(",", ":"))
            stream.write("\n")
        os.replace(temporary, target)
    finally:
        temporary.unlink(missing_ok=True)


def _utc_timestamp(value: str) -> float:
    return datetime.fromisoformat(value.replace("Z", "+00:00")).astimezone(timezone.utc).timestamp()


def _github_json(url: str, token: str) -> dict[str, object]:
    request = Request(
        url,
        headers={
            "Authorization": f"Bearer {token}",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": API_VERSION,
            "User-Agent": "ProxyRift-Observation-V2",
        },
    )
    with urlopen(request, timeout=30) as response:
        payload = json.loads(response.read())
    if not isinstance(payload, dict):
        raise ValueError("GitHub API response was not a JSON object")
    return payload


class _NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, request, file_pointer, code, message, headers, new_url):
        return None


def _download_artifact(url: str, token: str) -> bytes:
    request = Request(
        url,
        headers={
            "Authorization": f"Bearer {token}",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": API_VERSION,
            "User-Agent": "ProxyRift-Observation-V2",
        },
    )
    opener = build_opener(_NoRedirect())
    try:
        response = opener.open(request, timeout=60)
    except HTTPError as error:
        if error.code not in {301, 302, 303, 307, 308}:
            raise
        location = error.headers.get("Location")
        if not location:
            raise ValueError("GitHub artifact redirect did not include a download URL") from error
        response = urlopen(
            Request(location, headers={"Accept": "application/octet-stream"}),
            timeout=60,
        )
    with response:
        content_length = response.headers.get("Content-Length")
        if content_length and int(content_length) > MAX_ARCHIVE_BYTES:
            raise ValueError("Observation V2 artifact archive exceeds the size limit")
        payload = response.read(MAX_ARCHIVE_BYTES + 1)
    if len(payload) > MAX_ARCHIVE_BYTES:
        raise ValueError("Observation V2 artifact archive exceeds the size limit")
    return payload


def _workflow_attempt_matches(
    payload: dict[str, object],
    workflow_run_id: int,
    attempt: int,
    repository_id: int,
    head_repository_id: int,
    branch: str,
) -> bool:
    try:
        run_repository = payload.get("repository")
        head_repository = payload.get("head_repository")
        return (
            int(payload.get("id", -1)) == workflow_run_id
            and int(payload.get("run_attempt", -1)) == attempt
            and payload.get("name") == "Update Configs"
            and payload.get("path") == UPDATE_WORKFLOW_PATH
            and payload.get("head_branch") == branch
            and isinstance(run_repository, dict)
            and int(run_repository.get("id", -1)) == repository_id
            and isinstance(head_repository, dict)
            and int(head_repository.get("id", -1)) == head_repository_id
        )
    except (TypeError, ValueError):
        return False


def _previous_artifacts_latest_first(
    repository: str,
    token: str,
    current_run_id: int,
    branch: str,
    now: float,
) -> tuple[list[dict[str, object]], set[tuple[int, int]], set[tuple[int, int]], bool]:
    cutoff = now - RETENTION_SECONDS
    candidates_by_attempt: dict[tuple[int, int], dict[str, object]] = {}
    excluded_attempts: set[tuple[int, int]] = set()
    unverified_attempts: set[tuple[int, int]] = set()
    history_truncated = False
    for page in range(1, ARTIFACT_PAGES + 1):
        url = f"{API_ROOT}/repos/{repository}/actions/artifacts?per_page=100&page={page}"
        payload = _github_json(url, token)
        artifacts = payload.get("artifacts")
        if not isinstance(artifacts, list):
            raise ValueError("GitHub artifact response does not contain a valid artifact list")
        if not artifacts:
            break
        for artifact in artifacts:
            if not isinstance(artifact, dict):
                raise ValueError("GitHub artifact list contains an invalid entry")
            name = artifact.get("name")
            if not isinstance(name, str):
                raise ValueError("GitHub artifact entry has no valid name")
            match = ARTIFACT_NAME.fullmatch(name)
            if match is None:
                if name.startswith("observation-v2-") or (
                    name.startswith("ProxyRift • Run #")
                    and "03 Observation V2 history" in name
                ):
                    raise ValueError("Observation V2 artifact name is malformed")
                continue
            if match.group("controlled_prefix") is not None:
                continue
            workflow_run = artifact.get("workflow_run")
            if not isinstance(workflow_run, dict):
                raise ValueError("Observation V2 artifact has no workflow-run metadata")
            try:
                workflow_run_id = int(workflow_run.get("id", -1))
                run_attempt = _artifact_run_attempt(match, workflow_run_id)
                if run_attempt is None:
                    raise ValueError("Observation V2 artifact has an invalid run attempt")
                artifact_run_id, artifact_attempt = run_attempt
                repository_id = int(workflow_run.get("repository_id", -1))
                head_repository_id = int(workflow_run.get("head_repository_id", -2))
                created_at = _utc_timestamp(str(artifact["created_at"]))
                size = int(artifact.get("size_in_bytes", 0))
            except (KeyError, TypeError, ValueError) as error:
                raise ValueError("Observation V2 artifact metadata is malformed") from error
            if artifact_run_id != workflow_run_id:
                raise ValueError("Observation V2 artifact run ID does not match its filename")
            if (
                artifact_run_id >= current_run_id
                or workflow_run.get("head_branch") != branch
                or repository_id != head_repository_id
                or created_at < cutoff
            ):
                continue
            if artifact.get("expired") is not False:
                raise ValueError("Observation V2 artifact expired before its retention window")
            if size <= 0 or size > MAX_ARCHIVE_BYTES or not isinstance(artifact.get("archive_download_url"), str):
                raise ValueError("Observation V2 artifact has invalid size or download metadata")
            pair = (artifact_run_id, artifact_attempt)
            previous = candidates_by_attempt.get(pair)
            if previous is None or created_at > float(previous["_created_at"]):
                candidates_by_attempt[pair] = {
                    **artifact,
                    "_created_at": created_at,
                    "_run_attempt": pair,
                    "_repository_id": repository_id,
                    "_head_repository_id": head_repository_id,
                }
        if len(artifacts) < 100:
            break
        if page == ARTIFACT_PAGES:
            history_truncated = True

    candidates: list[dict[str, object]] = []
    for pair, artifact in sorted(
        candidates_by_attempt.items(),
        key=lambda item: float(item[1]["_created_at"]),
        reverse=True,
    ):
        run_id, attempt = pair
        run_url = (
            f"{API_ROOT}/repos/{repository}/actions/runs/{run_id}/attempts/{attempt}"
        )
        try:
            run = _github_json(run_url, token)
        except Exception as error:
            excluded_attempts.add(pair)
            unverified_attempts.add(pair)
            print(
                "[WARN] [Observation V2] Could not verify Update Configs run "
                f"{run_id} attempt {attempt}; its records will be excluded: {error}",
                file=sys.stderr,
            )
            continue
        if not _workflow_attempt_matches(
            run,
            run_id,
            attempt,
            int(artifact["_repository_id"]),
            int(artifact["_head_repository_id"]),
            branch,
        ):
            excluded_attempts.add(pair)
            unverified_attempts.add(pair)
            continue
        if run.get("status") != "completed" or run.get("conclusion") != "success":
            excluded_attempts.add(pair)
            continue
        candidates.append(artifact)

    return candidates, excluded_attempts, unverified_attempts, history_truncated


def _extract_store(
    payload: bytes,
    key_id: str,
    secret: str,
    now: float,
) -> tuple[bytes, dict[str, object] | None]:
    expected_store = f"observations-v2.jsonl.{key_id}"
    expected_checkpoint = f"observations-v2.inventory.{key_id}.json"
    with zipfile.ZipFile(io.BytesIO(payload)) as archive:
        files = [entry for entry in archive.infolist() if not entry.is_dir()]
        if not 1 <= len(files) <= 2:
            raise ValueError("Observation V2 artifact must contain its store and optional checkpoint")
        entries: dict[str, zipfile.ZipInfo] = {}
        for entry in files:
            archive_path = PurePosixPath(entry.filename)
            if str(archive_path) != archive_path.name:
                raise ValueError("Observation V2 artifact contains an unsupported archive path")
            if archive_path.name not in {expected_store, expected_checkpoint}:
                raise ValueError("Observation V2 artifact contains an unexpected file")
            if archive_path.name in entries:
                raise ValueError("Observation V2 artifact contains duplicate files")
            entries[archive_path.name] = entry

        store_entry = entries.get(expected_store)
        if store_entry is None:
            raise ValueError("Observation V2 artifact does not contain its key-matched store")
        if store_entry.file_size <= 0 or store_entry.file_size > MAX_STORE_BYTES:
            raise ValueError("Observation V2 store has an invalid size")
        store = archive.read(store_entry)

        checkpoint_entry = entries.get(expected_checkpoint)
        if checkpoint_entry is None:
            return store, None
        if checkpoint_entry.file_size <= 0 or checkpoint_entry.file_size > 4096:
            raise ValueError("Observation V2 inventory checkpoint has an invalid size")
        try:
            checkpoint = json.loads(archive.read(checkpoint_entry))
        except (UnicodeDecodeError, json.JSONDecodeError) as error:
            raise ValueError("Observation V2 inventory checkpoint is not valid JSON") from error
        if (
            not isinstance(checkpoint, dict)
            or type(checkpoint.get("schema_version")) is not int
            or checkpoint.get("schema_version") != 1
            or checkpoint.get("key_id") != key_id
            or type(checkpoint.get("pruned_at")) is not int
            or checkpoint["pruned_at"] < 0
            or checkpoint["pruned_at"] > now
            or not isinstance(checkpoint.get("run_id"), str)
            or re.fullmatch(
                r"(?:[1-9]\d*_[1-9]\d*|local_[1-9]\d*_[1-9]\d*)",
                checkpoint["run_id"],
            ) is None
            or not isinstance(checkpoint.get("signature"), str)
            or re.fullmatch(r"[0-9a-f]{64}", checkpoint["signature"]) is None
        ):
            raise ValueError("Observation V2 inventory checkpoint has invalid fields")
        expected_signature = inventory_checkpoint_signature(
            secret,
            key_id,
            checkpoint["pruned_at"],
            checkpoint["run_id"],
        )
        if not hmac.compare_digest(checkpoint["signature"], expected_signature):
            raise ValueError("Observation V2 inventory checkpoint signature is invalid")
        return store, checkpoint


def _record_run_attempt(record: dict[str, object]) -> tuple[int, int] | None:
    value = record.get("run_id")
    if not isinstance(value, str):
        return None
    match = RECORD_RUN_ATTEMPT.fullmatch(value)
    if match is None:
        return None
    return int(match.group("run_id")), int(match.group("attempt"))


def _snapshot_records(
    contents: bytes,
    key_id: str,
    now: float,
) -> dict[str, tuple[dict[str, object], bytes]]:
    records: dict[str, tuple[dict[str, object], bytes]] = {}
    for index, line in enumerate(contents.splitlines(), 1):
        if not line.strip():
            continue
        try:
            record = json.loads(line)
        except (UnicodeDecodeError, json.JSONDecodeError) as error:
            raise ValueError(
                f"Observation V2 store contains invalid JSON on line {index}"
            ) from error
        if (
            not isinstance(record, dict)
            or record.get("schema_version") != 2
            or record.get("key_id") != key_id
            or not isinstance(record.get("observation_id"), str)
            or OBSERVATION_ID.fullmatch(record["observation_id"]) is None
            or not isinstance(record.get("observed_at"), int)
            or isinstance(record.get("observed_at"), bool)
        ):
            raise ValueError(
                f"Observation V2 store contains an invalid record on line {index}"
            )
        observed_at = record["observed_at"]
        if observed_at > now:
            raise ValueError(
                f"Observation V2 record on line {index} has a future timestamp"
            )
        if now - observed_at > RETENTION_SECONDS:
            continue
        previous = records.get(record["observation_id"])
        if previous is not None and previous[0] != record:
            raise ValueError(
                "Observation ID collision within a signed snapshot"
            )
        records.setdefault(record["observation_id"], (record, line))
    if not records:
        raise ValueError("Observation V2 store contains no retained records")
    return records


def _merge_snapshot_artifacts(
    artifacts: list[dict[str, object]],
    excluded_attempts: set[tuple[int, int]],
    key_id: str,
    secret: str,
    token: str,
    now: float,
) -> tuple[bytes, int, int, dict[str, object] | None, bool]:
    merged: dict[str, tuple[dict[str, object], bytes]] = {}
    represented_attempts: set[tuple[int, int]] = set()
    downloaded_attempts: set[tuple[int, int]] = set()
    snapshot_count = 0
    last_error: Exception | None = None
    checkpoint: dict[str, object] | None = None
    all_snapshots_loaded = True

    for artifact in artifacts:
        pair = artifact["_run_attempt"]
        if pair in represented_attempts or pair in downloaded_attempts:
            continue
        downloaded_attempts.add(pair)
        try:
            archive = _download_artifact(str(artifact["archive_download_url"]), token)
            contents, snapshot_checkpoint = _extract_store(archive, key_id, secret, now)
            if snapshot_checkpoint is not None:
                checkpoint_attempt = _record_run_attempt({"run_id": snapshot_checkpoint["run_id"]})
                if checkpoint_attempt != pair:
                    raise ValueError("Observation V2 inventory checkpoint does not match its artifact run attempt")
            snapshot = _snapshot_records(contents, key_id, now)
        except Exception as error:
            all_snapshots_loaded = False
            last_error = error
            print(
                "[WARN] [Observation V2] Previous signed snapshot skipped: "
                f"{error}",
                file=sys.stderr,
            )
            continue

        snapshot_count += 1
        for observation_id, entry in snapshot.items():
            record = entry[0]
            record_attempt = _record_run_attempt(record)
            if record_attempt in excluded_attempts:
                continue
            previous = merged.get(observation_id)
            if previous is not None and previous[0] != record:
                raise ValueError(
                    "Observation ID collision across signed snapshots"
                )
            merged.setdefault(observation_id, entry)
            if record_attempt is not None:
                represented_attempts.add(record_attempt)

        if snapshot_checkpoint is not None:
            checkpoint = snapshot_checkpoint
            break

    if not merged:
        raise ValueError("No valid previous Observation V2 records could be restored") from last_error

    ordered = sorted(
        merged.items(),
        key=lambda item: (int(item[1][0]["observed_at"]), item[0]),
    )
    if len(ordered) > MAX_RECORDS:
        ordered = ordered[-MAX_RECORDS:]
    contents = b"".join(line + b"\n" for _, (_, line) in ordered)
    if len(contents) > MAX_STORE_BYTES:
        raise ValueError(
            "Merged Observation V2 store exceeds the configured size limit"
        )
    return contents, snapshot_count, len(ordered), checkpoint, all_snapshots_loaded


def restore(environ: dict[str, str] | None = None, now: float | None = None) -> int:
    env = os.environ if environ is None else environ
    branch = env.get("GITHUB_REF_NAME", "")
    temp_root = Path(env.get("PROXYRIFT_TMP_DIR", "/tmp/proxyrift"))
    try:
        _write_restore_status(temp_root, False)
    except OSError as error:
        print(
            f"[WARN] [Observation V2] Restore status could not be written: {error}",
            file=sys.stderr,
        )
        return 0

    if branch not in {"main", "test"}:
        print("[INFO] [Observation V2] Restore skipped outside the allowlisted main/test branches.")
        return 0
    token = env.get("GH_TOKEN", "")
    repository = env.get("GITHUB_REPOSITORY", "")
    secret = env.get("PROXYRIFT_OBSERVATION_HMAC_KEY", "")
    run_id_text = env.get("GITHUB_RUN_ID", "")
    if not token or not repository or not secret or not run_id_text:
        print("[INFO] [Observation V2] Restore skipped because repository, token, run ID, or HMAC key is unavailable.")
        return 0
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository):
        print("[WARN] [Observation V2] Restore skipped because the repository identifier is invalid.", file=sys.stderr)
        return 0
    try:
        current_run_id = int(run_id_text)
        key_id = observation_key_id(secret)
    except (TypeError, ValueError):
        print("[WARN] [Observation V2] Restore skipped because the run ID or HMAC key is invalid.", file=sys.stderr)
        return 0

    checkpoint_path = _checkpoint_path(temp_root, key_id)
    checkpoint_path.unlink(missing_ok=True)
    observed_at = time.time() if now is None else now
    target = temp_root / f"observations-v2.jsonl.{key_id}"
    if target.exists():
        print("[INFO] [Observation V2] A local store already exists; no artifact restore is needed.")
        return 0

    try:
        artifacts, excluded_attempts, unverified_attempts, history_truncated = (
            _previous_artifacts_latest_first(
                repository,
                token,
                current_run_id,
                branch,
                observed_at,
            )
        )
        if not artifacts:
            restore_complete = not unverified_attempts and not history_truncated
            _write_restore_status(temp_root, restore_complete)
            print(
                "[INFO] [Observation V2] No previous successful seven-day Update Configs artifact is available."
            )
            return 0

        store, snapshot_count, record_count, checkpoint, all_snapshots_loaded = (
            _merge_snapshot_artifacts(
                artifacts,
                excluded_attempts,
                key_id,
                secret,
                token,
                observed_at,
            )
        )
        restore_complete = (
            all_snapshots_loaded
            and not unverified_attempts
            and (not history_truncated or checkpoint is not None)
        )
        temp_root.mkdir(parents=True, exist_ok=True)
        descriptor, temporary_name = tempfile.mkstemp(
            prefix=f".{target.name}.restore.",
            dir=temp_root,
        )
        temporary = Path(temporary_name)
        try:
            with os.fdopen(descriptor, "wb") as stream:
                stream.write(store)
            os.replace(temporary, target)
        finally:
            temporary.unlink(missing_ok=True)

        if restore_complete and checkpoint is not None:
            _write_checkpoint(temp_root, checkpoint, key_id)
        else:
            checkpoint_path.unlink(missing_ok=True)
        _write_restore_status(temp_root, restore_complete)
        print(
            "[INFO] [Observation V2] Restored signed observation history | "
            f"snapshots: {snapshot_count} | records: {record_count} | "
            f"excluded unsuccessful attempts: {len(excluded_attempts)} | "
            f"inventory checkpoint: {'yes' if checkpoint is not None and restore_complete else 'no'} | "
            f"complete: {str(restore_complete).lower()}"
        )
        return 0
    except Exception as error:
        checkpoint_path.unlink(missing_ok=True)
        _write_restore_status(temp_root, False)
        print(
            "[WARN] [Observation V2] Previous signed history could not be restored; "
            f"this run will continue with fresh observations: {error}",
            file=sys.stderr,
        )
        return 0


def main() -> int:
    if sys.argv[1:] != ["restore"]:
        print("Usage: sync_observation_v2.py restore", file=sys.stderr)
        return 2
    return restore()


if __name__ == "__main__":
    raise SystemExit(main())
