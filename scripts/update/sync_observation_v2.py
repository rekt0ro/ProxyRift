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
ARTIFACT_NAME = re.compile(
    r"(?:observation-v2-(?P<legacy_run_id>\d+)-(?P<legacy_attempt>\d+)|"
    r"ProxyRift • Run #(?P<run_number>[1-9]\d*) • 03 Observation V2 history • Attempt "
    r"(?P<display_attempt>[1-9]\d*))\Z"
)
REPORT_ARTIFACT_NAME = re.compile(
    r"(?:ml-intelligence-v2-(?P<legacy_run_id>\d+)-(?P<legacy_attempt>\d+)|"
    r"ProxyRift • Run #(?P<run_number>[1-9]\d*) • 04 ML Intelligence V2 shadow • Attempt "
    r"(?P<display_attempt>[1-9]\d*))\Z"
)
RETENTION_SECONDS = 7 * 24 * 60 * 60
MAX_STORE_BYTES = 512 * 1024 * 1024
MAX_ARCHIVE_BYTES = MAX_STORE_BYTES + 1024 * 1024
ARTIFACT_PAGES = 10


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


def _previous_artifacts_latest_first(
    repository: str,
    token: str,
    current_run_id: int,
    branch: str,
    now: float,
) -> list[dict[str, object]]:
    cutoff = now - RETENTION_SECONDS
    candidates: list[dict[str, object]] = []
    completed_runs: set[tuple[int, int]] = set()
    for page in range(1, ARTIFACT_PAGES + 1):
        url = f"{API_ROOT}/repos/{repository}/actions/artifacts?per_page=100&page={page}"
        payload = _github_json(url, token)
        artifacts = payload.get("artifacts")
        if not isinstance(artifacts, list) or not artifacts:
            break
        for artifact in artifacts:
            if not isinstance(artifact, dict) or artifact.get("expired") is not False:
                continue
            name = artifact.get("name")
            match = ARTIFACT_NAME.fullmatch(name) if isinstance(name, str) else None
            report_match = REPORT_ARTIFACT_NAME.fullmatch(name) if isinstance(name, str) else None
            workflow_run = artifact.get("workflow_run")
            if (not match and not report_match) or not isinstance(workflow_run, dict):
                continue
            try:
                artifact_match = match or report_match
                workflow_run_id = int(workflow_run.get("id", -1))
                run_attempt = _artifact_run_attempt(artifact_match, workflow_run_id)
                if run_attempt is None:
                    continue
                artifact_run_id, artifact_attempt = run_attempt
                repository_id = int(workflow_run.get("repository_id", -1))
                head_repository_id = int(workflow_run.get("head_repository_id", -2))
                created_at = _utc_timestamp(str(artifact["created_at"]))
                size = int(artifact.get("size_in_bytes", 0))
            except (KeyError, TypeError, ValueError):
                continue
            if (
                artifact_run_id != workflow_run_id
                or artifact_run_id >= current_run_id
                or workflow_run.get("head_branch") != branch
                or repository_id != head_repository_id
                or created_at < cutoff
                or size <= 0
                or size > MAX_ARCHIVE_BYTES
            ):
                continue
            if report_match:
                completed_runs.add((artifact_run_id, artifact_attempt))
                continue
            if not isinstance(artifact.get("archive_download_url"), str):
                continue
            candidates.append(
                {
                    **artifact,
                    "_created_at": created_at,
                    "_run_attempt": (artifact_run_id, artifact_attempt),
                }
            )
        if len(artifacts) < 100:
            break
    candidates = [
        artifact
        for artifact in candidates
        if artifact["_run_attempt"] in completed_runs
    ]
    if not candidates:
        return []
    candidates.sort(
        key=lambda artifact: float(artifact["_created_at"]),
        reverse=True,
    )
    return candidates


def _extract_store(payload: bytes, key_id: str) -> bytes:
    expected_name = f"observations-v2.jsonl.{key_id}"
    with zipfile.ZipFile(io.BytesIO(payload)) as archive:
        files = [entry for entry in archive.infolist() if not entry.is_dir()]
        if len(files) != 1:
            raise ValueError("Observation V2 artifact must contain exactly one file")
        entry = files[0]
        archive_path = PurePosixPath(entry.filename)
        if archive_path.name != expected_name or str(archive_path) != expected_name:
            raise ValueError("Observation V2 artifact key ID does not match the current HMAC key")
        if entry.file_size <= 0 or entry.file_size > MAX_STORE_BYTES:
            raise ValueError("Observation V2 store has an invalid size")
        return archive.read(entry)


def restore(environ: dict[str, str] | None = None, now: float | None = None) -> int:
    env = os.environ if environ is None else environ
    branch = env.get("GITHUB_REF_NAME", "")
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
    temp_root = Path(env.get("PROXYRIFT_TMP_DIR", "/tmp/proxyrift"))
    target = temp_root / f"observations-v2.jsonl.{key_id}"
    if target.exists():
        print("[INFO] [Observation V2] A local store already exists; no artifact restore is needed.")
        return 0
    try:
        artifacts = _previous_artifacts_latest_first(
            repository,
            token,
            current_run_id,
            branch,
            time.time() if now is None else now,
        )
        if not artifacts:
            print("[INFO] [Observation V2] No previous seven-day Update Configs artifact is available.")
            return 0
        artifact = None
        store = None
        last_error = None
        for candidate in artifacts:
            try:
                archive = _download_artifact(str(candidate["archive_download_url"]), token)
                store = _extract_store(archive, key_id)
                artifact = candidate
                break
            except Exception as error:
                last_error = error
        if artifact is None or store is None:
            raise ValueError("No valid previous Observation V2 artifact could be restored") from last_error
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
        workflow_run = artifact["workflow_run"]
        print(
            "[INFO] [Observation V2] Restored the latest key-matched signed corpus "
            f"from Update Configs run {workflow_run['id']}."
        )
        return 0
    except Exception as error:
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
