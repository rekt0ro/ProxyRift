from __future__ import annotations

import io
import json
import os
import re
import sys
import zipfile
from datetime import datetime, timezone
from pathlib import PurePosixPath
from urllib.error import HTTPError, URLError
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener, urlopen

API_ROOT = "https://api.github.com"
API_VERSION = "2022-11-28"
SOURCE_JOB_NAME = "Collect & Validate"
MAX_API_BYTES = 2 * 1024 * 1024
MAX_LOG_ARCHIVE_BYTES = 32 * 1024 * 1024
MAX_LOG_ENTRY_BYTES = 2 * 1024 * 1024
MAX_EXTRACTED_LOG_BYTES = 8 * 1024 * 1024
MAX_LOG_ENTRIES = 100
REPOSITORY_PATTERN = re.compile(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+")
LOG_TIMESTAMP_PATTERN = re.compile(r"^\ufeff?\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z\s*")
REGION_PATTERN = re.compile(r"[A-Za-z0-9][A-Za-z0-9-]{0,63}")
IMAGE_PATTERN = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}")
VERSION_PATTERN = re.compile(r"[A-Za-z0-9][A-Za-z0-9._+-]{0,63}")


class _NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, request, file_pointer, code, message, headers, new_url):
        return None


def _github_json(url: str, token: str) -> dict[str, object]:
    request = Request(
        url,
        headers={
            "Authorization": f"Bearer {token}",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": API_VERSION,
            "User-Agent": "ProxyRift-Runner-Placement",
        },
    )
    with urlopen(request, timeout=30) as response:
        payload = response.read(MAX_API_BYTES + 1)
    if len(payload) > MAX_API_BYTES:
        raise ValueError("GitHub API response exceeds the configured size limit")
    result = json.loads(payload)
    if not isinstance(result, dict):
        raise ValueError("GitHub API response is not a JSON object")
    return result


def _download_job_logs(url: str, token: str) -> bytes:
    request = Request(
        url,
        headers={
            "Authorization": f"Bearer {token}",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": API_VERSION,
            "User-Agent": "ProxyRift-Runner-Placement",
        },
    )
    opener = build_opener(_NoRedirect())
    try:
        response = opener.open(request, timeout=30)
    except HTTPError as error:
        if error.code not in {301, 302, 303, 307, 308}:
            raise
        location = error.headers.get("Location")
        if not location:
            raise ValueError("GitHub job-log redirect has no download URL") from error
        parsed = urlsplit(location)
        if parsed.scheme != "https" or not parsed.netloc:
            raise ValueError("GitHub job-log redirect is not an HTTPS URL") from error
        response = urlopen(
            Request(location, headers={"Accept": "application/zip"}),
            timeout=60,
        )
    with response:
        content_length = response.headers.get("Content-Length")
        if content_length and int(content_length) > MAX_LOG_ARCHIVE_BYTES:
            raise ValueError("GitHub job-log archive exceeds the configured size limit")
        payload = response.read(MAX_LOG_ARCHIVE_BYTES + 1)
    if len(payload) > MAX_LOG_ARCHIVE_BYTES:
        raise ValueError("GitHub job-log archive exceeds the configured size limit")
    return payload


def _log_texts(archive_bytes: bytes) -> list[str]:
    with zipfile.ZipFile(io.BytesIO(archive_bytes)) as archive:
        entries = [
            entry
            for entry in archive.infolist()
            if not entry.is_dir() and PurePosixPath(entry.filename).suffix.lower() == ".txt"
        ]
        if len(entries) > MAX_LOG_ENTRIES:
            raise ValueError("GitHub job-log archive contains too many entries")
        preferred = [
            entry
            for entry in entries
            if re.search(r"setup.?job|set.?up.?job", PurePosixPath(entry.filename).stem, re.IGNORECASE)
        ]
        remaining = [
            entry for entry in entries
            if entry not in preferred and 0 < entry.file_size <= MAX_LOG_ENTRY_BYTES
        ]
        candidates = preferred + remaining[:8]
        texts = []
        total_size = 0
        for entry in candidates:
            if entry.file_size <= 0 or entry.file_size > MAX_LOG_ENTRY_BYTES:
                continue
            total_size += entry.file_size
            if total_size > MAX_EXTRACTED_LOG_BYTES:
                raise ValueError("Extracted GitHub job logs exceed the configured size limit")
            texts.append(archive.read(entry).decode("utf-8", errors="replace"))
        return texts


def _group_fields(contents: str, group_name: str) -> dict[str, str]:
    active = False
    values: dict[str, str] = {}
    marker = re.compile(r"##\[group\]([^\r\n]+)")
    for line in contents.splitlines():
        line = LOG_TIMESTAMP_PATTERN.sub("", line, count=1)
        group_match = marker.search(line)
        if group_match:
            active = group_match.group(1).strip().casefold() == group_name.casefold()
            continue
        if "##[endgroup]" in line:
            active = False
            continue
        if not active or ":" not in line:
            continue
        key, value = line.split(":", 1)
        key = key.strip().casefold()
        value = value.strip()
        if value:
            values[key] = value
    return values


def parse_runner_metadata(log_texts: list[str]) -> dict[str, str] | None:
    provisioner: dict[str, str] = {}
    runner_image: dict[str, str] = {}
    for contents in log_texts:
        if not provisioner:
            provisioner = _group_fields(contents, "Runner Image Provisioner")
        if not runner_image:
            runner_image = _group_fields(contents, "Runner Image")
        if provisioner.get("region") and provisioner.get("cloud") and runner_image.get("image"):
            break
    region = provisioner.get("region", "")
    cloud = provisioner.get("cloud", "")
    image = runner_image.get("image", "")
    image_version = runner_image.get("version", "")
    if not REGION_PATTERN.fullmatch(region):
        return None
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9 ._-]{0,63}", cloud):
        return None
    if image and not IMAGE_PATTERN.fullmatch(image):
        image = ""
    if image_version and not VERSION_PATTERN.fullmatch(image_version):
        image_version = ""
    return {
        "cloud": " ".join(cloud.split()),
        "region": region.lower(),
        "image": image,
        "image_version": image_version,
    }


def _unavailable_document(
    environ: dict[str, str],
    reason: str,
    job_id: int | None = None,
) -> dict[str, object]:
    run_id = environ.get("GITHUB_RUN_ID", "")
    attempt = environ.get("GITHUB_RUN_ATTEMPT", "")
    return {
        "schema_version": 1,
        "status": "unavailable",
        "reason": reason,
        "provenance": "github_actions_runner_image_provisioner_log",
        "workflow_run_id": int(run_id) if run_id.isdigit() else None,
        "run_attempt": int(attempt) if attempt.isdigit() else None,
        "source_commit_sha": environ.get("GITHUB_SHA"),
        "source_job_id": job_id,
        "source_job_name": SOURCE_JOB_NAME,
        "cloud": None,
        "region": None,
        "runner_image": None,
        "runner_image_version": None,
        "collected_at_utc": datetime.now(timezone.utc).isoformat(),
    }


def collect_runner_metadata(environ: dict[str, str] | None = None) -> dict[str, object]:
    env = os.environ if environ is None else environ
    if env.get("RUNNER_ENVIRONMENT") != "github-hosted":
        return _unavailable_document(env, "collector_not_github_hosted")
    if env.get("GITHUB_REF_NAME") != "test":
        return _unavailable_document(env, "collector_not_test_branch")
    token = env.get("GH_TOKEN", "")
    repository = env.get("GITHUB_REPOSITORY", "")
    run_id = env.get("GITHUB_RUN_ID", "")
    attempt = env.get("GITHUB_RUN_ATTEMPT", "")
    commit_sha = env.get("GITHUB_SHA", "")
    if (
        not token
        or not REPOSITORY_PATTERN.fullmatch(repository)
        or not run_id.isdigit()
        or not attempt.isdigit()
        or not re.fullmatch(r"[0-9a-fA-F]{40}", commit_sha)
    ):
        return _unavailable_document(env, "missing_or_invalid_run_context")
    attempt_url = f"{API_ROOT}/repos/{repository}/actions/runs/{run_id}/attempts/{attempt}"
    try:
        attempt_payload = _github_json(attempt_url, token)
    except (HTTPError, URLError, TimeoutError, OSError, ValueError, RuntimeError):
        return _unavailable_document(env, "run_attempt_unavailable")
    if attempt_payload.get("head_branch") != "test":
        return _unavailable_document(env, "source_run_branch_mismatch")
    if str(attempt_payload.get("run_attempt", "")) != attempt:
        return _unavailable_document(env, "source_run_attempt_mismatch")
    if str(attempt_payload.get("head_sha", "")).lower() != commit_sha.lower():
        return _unavailable_document(env, "source_run_sha_mismatch")

    jobs_url = f"{API_ROOT}/repos/{repository}/actions/runs/{run_id}/attempts/{attempt}/jobs?per_page=100&page=1"
    try:
        jobs_payload = _github_json(jobs_url, token)
    except (HTTPError, URLError, TimeoutError, OSError, ValueError, RuntimeError):
        return _unavailable_document(env, "job_list_unavailable")
    jobs = jobs_payload.get("jobs")
    if not isinstance(jobs, list):
        return _unavailable_document(env, "job_list_unavailable")
    source_job = next(
        (
            job for job in jobs
            if isinstance(job, dict)
            and job.get("name") == SOURCE_JOB_NAME
            and (job.get("run_attempt") is None or str(job.get("run_attempt")) == attempt)
            and str(job.get("head_sha", "")).lower() == commit_sha.lower()
            and job.get("status") == "completed"
            and job.get("conclusion") == "success"
            and isinstance(job.get("id"), int)
        ),
        None,
    )
    if source_job is None:
        return _unavailable_document(env, "source_job_not_found")
    job_id = source_job["id"]
    logs_url = f"{API_ROOT}/repos/{repository}/actions/jobs/{job_id}/logs"
    try:
        archive = _download_job_logs(logs_url, token)
    except (HTTPError, URLError, TimeoutError, OSError, ValueError, RuntimeError):
        return _unavailable_document(env, "job_log_download_unavailable", job_id)
    try:
        metadata = parse_runner_metadata(_log_texts(archive))
    except (OSError, ValueError, zipfile.BadZipFile, RuntimeError):
        return _unavailable_document(env, "job_log_archive_invalid", job_id)
    if metadata is None:
        return _unavailable_document(env, "runner_metadata_not_found", job_id)
    return {
        "schema_version": 1,
        "status": "observed",
        "reason": None,
        "provenance": "github_actions_runner_image_provisioner_log",
        "workflow_run_id": int(run_id),
        "run_attempt": int(attempt),
        "source_commit_sha": commit_sha.lower(),
        "source_job_id": job_id,
        "source_job_name": SOURCE_JOB_NAME,
        "cloud": metadata["cloud"],
        "region": metadata["region"],
        "runner_image": metadata["image"] or None,
        "runner_image_version": metadata["image_version"] or None,
        "collected_at_utc": datetime.now(timezone.utc).isoformat(),
    }


def main() -> int:
    output_path = sys.argv[1] if len(sys.argv) > 1 else "/tmp/proxyrift/runner-vantage.json"
    document = collect_runner_metadata()
    destination = os.path.abspath(output_path)
    os.makedirs(os.path.dirname(destination), exist_ok=True)
    with open(destination, "w", encoding="utf-8") as output:
        json.dump(document, output, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        output.write("\n")
    print(f"Runner placement metadata status: {document['status']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
