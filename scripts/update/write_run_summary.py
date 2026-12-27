#!/usr/bin/env python3
from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from datetime import datetime
from pathlib import Path
from typing import Any

from speed_model_report import (
    format_count,
    format_decimal,
    format_mae_change,
    format_multiplier,
    format_score_coverage,
    nested_value,
)

UNKNOWN = "unknown"


def stage_status(outcome: str) -> str:
    return {
        "success": "Complete",
        "failure": "Failed",
        "cancelled": "Cancelled",
        "skipped": "Skipped",
    }.get(outcome, "Unknown")


def count_configs(path: Path) -> int:
    if not path.is_file():
        return 0
    with path.open("r", encoding="utf-8", errors="replace") as handle:
        return sum(1 for line in handle if line.strip() and not line.startswith("#"))


def read_json(path: Path) -> Any:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return {}


def value(data: Any, dotted_path: str, fallback: str = "n/a") -> str:
    return nested_value(data, dotted_path, fallback)


def format_ranking_strategy(strategy: str) -> str:
    return {
        "stream_speed_regression": "Speed model",
        "historical_stream_speed_prior_fallback": "Recent speed estimates",
    }.get(strategy, "Neutral ranking")


def format_percentage(value_text: str) -> str:
    if not re.fullmatch(r"-?[0-9]+(?:\.[0-9]+)?", value_text):
        return value_text
    return f"{float(value_text) * 100:.1f}%"


def format_model_decision(accepted: str, reason: str, minimum_lift: str) -> str:
    if accepted.lower() == "true":
        return "Active"
    messages = {
        "insufficient_speed_samples_or_temporal_coverage": "Not enabled — collecting more recent speed measurements",
        "insufficient_distinct_timestamps": "Not enabled — not enough separate test runs",
        "insufficient_unseen_candidate_holdout": "Not enabled — not enough unseen configs to validate",
        "model_did_not_beat_temporal_speed_baseline": "Not enabled — MAE did not improve on the temporal baseline by at least 1%",
        "top_20pct_speed_ranking_did_not_improve": "Not enabled — top-20% speed lift did not exceed the baseline",
        "final_model_fit_failed": "Not enabled — model training failed",
        "holdout_model_fit_failed": "Not enabled — model training failed",
    }
    if reason == "top_20pct_speed_lift_below_minimum":
        return f"Not enabled — top-20% holdout speed lift did not reach the required {format_multiplier(minimum_lift)} minimum"
    if reason in messages:
        return messages[reason]
    return f"Not evaluated — {reason.replace('_', ' ') or 'no evaluation report'}."


def format_model_evaluation(
    reason: str,
    model_mae: str,
    baseline_mae: str,
    improvement: str,
    speed_lift: str,
    speed_samples: str,
    unique_candidates: str,
    unique_timestamps: str,
    train_rows: str,
    holdout_rows: str,
    minimum_lift: str,
) -> str:
    number = re.compile(r"-?[0-9]+(?:\.[0-9]+)?")
    if all(number.fullmatch(item) for item in (model_mae, baseline_mae, improvement)):
        return (
            f"Evaluated — model MAE {format_decimal(model_mae)} vs baseline {format_decimal(baseline_mae)} "
            f"({format_mae_change(improvement)}); top-20% holdout speed lift {format_multiplier(speed_lift)} "
            f"(minimum {format_multiplier(minimum_lift)})."
        )
    if reason == "insufficient_speed_samples_or_temporal_coverage":
        return (
            "Not evaluated — insufficient speed samples or temporal coverage "
            f"(samples: {format_count(speed_samples)}; candidates: {format_count(unique_candidates)}; "
            f"timestamps: {format_count(unique_timestamps)})."
        )
    if reason == "insufficient_distinct_timestamps":
        return f"Not evaluated — fewer than two distinct measurement timestamps (found {format_count(unique_timestamps)})."
    if reason == "insufficient_unseen_candidate_holdout":
        return (
            "Not evaluated — insufficient unseen-candidate holdout "
            f"(train rows: {format_count(train_rows)}; holdout rows: {format_count(holdout_rows)})."
        )
    if reason == "model_did_not_beat_temporal_speed_baseline":
        return "Metrics unavailable, but the artifact reports that the model did not beat the temporal baseline."
    if reason == "top_20pct_speed_lift_below_minimum":
        return "Metrics unavailable, but the artifact reports that the top-20% holdout speed lift did not reach the required minimum."
    if reason == "top_20pct_speed_ranking_did_not_improve":
        return "Metrics unavailable, but the artifact reports that the top-20% speed ranking did not improve."
    if reason in ("final_model_fit_failed", "holdout_model_fit_failed"):
        return "Not evaluated — model fitting failed."
    return f"Not evaluated — {reason.replace('_', ' ') or 'no evaluation report'}."


def parse_timestamp(text: Any) -> int | None:
    if not isinstance(text, str) or not text:
        return None
    try:
        normalized = text[:-1] + "+00:00" if text.endswith("Z") else text
        return int(datetime.fromisoformat(normalized).timestamp())
    except (ValueError, OverflowError):
        return None


def gh_json(repository: str, *args: str) -> Any:
    try:
        result = subprocess.run(
            ["gh", "api", "--method", "GET", *args],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, check=False,
            env=os.environ.copy(),
        )
    except OSError:
        return None
    if result.returncode:
        return None
    try:
        return json.loads(result.stdout)
    except json.JSONDecodeError:
        return None


def step_elapsed(jobs: Any, step_name: str) -> str:
    if not isinstance(jobs, dict):
        return UNKNOWN
    job_rows = jobs.get("jobs")
    if not isinstance(job_rows, list):
        return UNKNOWN
    for job in job_rows:
        if not isinstance(job, dict):
            continue
        steps = job.get("steps")
        if not isinstance(steps, list):
            continue
        for step in steps:
            if not isinstance(step, dict) or step.get("name") != step_name:
                continue
            start = parse_timestamp(step.get("started_at"))
            end = parse_timestamp(step.get("completed_at"))
            if start is not None and end is not None:
                return str(end - start)
    return UNKNOWN


def job_started_and_publish_completed(jobs: Any) -> tuple[Any, Any]:
    if not isinstance(jobs, dict) or not isinstance(jobs.get("jobs"), list):
        return "", ""
    for job in jobs["jobs"]:
        if not isinstance(job, dict) or job.get("name") != "Collect & Validate":
            continue
        started = job.get("started_at") or ""
        completed = ""
        for step in job.get("steps", []):
            if isinstance(step, dict) and step.get("name") == "Publish generated changes":
                completed = step.get("completed_at") or ""
                break
        return started, completed
    return "", ""


def format_duration(seconds: int) -> str:
    minutes, remainder = divmod(abs(seconds), 60)
    if minutes:
        return f"{minutes}m {remainder:02d}s" if remainder else f"{minutes}m"
    return f"{remainder}s"


def format_minutes(seconds: str | int) -> str:
    text = str(seconds)
    if re.fullmatch(r"[0-9]+", text):
        return format_duration(int(text))
    return UNKNOWN


def format_delta(current: str | int, previous: str | int) -> str:
    current_text, previous_text = str(current), str(previous)
    if re.fullmatch(r"[0-9]+", current_text) and re.fullmatch(r"[0-9]+", previous_text):
        delta = int(current_text) - int(previous_text)
        pct = (delta / int(previous_text) * 100) if int(previous_text) > 0 else 0
        sign = "+" if delta > 0 else "-" if delta < 0 else ""
        return f"{sign}{format_duration(delta)} ({pct:+.1f}%)"
    return UNKNOWN


def make_summary(env: dict[str, str], workdir: Path) -> str:
    tmp_dir = Path(env.get("PROXYRIFT_TMP_DIR", "/tmp/proxyrift"))
    discovery = env.get("DISCOVERY_OUTCOME", "")
    collect = env.get("COLLECT_OUTCOME", "")
    light = env.get("LIGHT_OUTCOME", "")
    generation = env.get("GENERATION_OUTCOME", "")
    prepare = env.get("PREPARE_OUTCOME", "")
    publish = env.get("PUBLISH_OUTCOME", "")
    overall_status = stage_status(env.get("JOB_STATUS", ""))

    generation_status = stage_status(generation)
    if generation_status == "Complete" and prepare != "success":
        generation_status = stage_status(prepare)
    publish_status = stage_status(publish)

    tool_versions = (
        env.get("XRAY_VERSION", "unknown"),
        env.get("SINGBOX_VERSION", "unknown"),
        env.get("MIHOMO_VERSION", "unknown"),
    )
    subscriptions = workdir / "subscriptions"
    all_count = count_configs(subscriptions / "all.txt")
    light_count = count_configs(subscriptions / "light.txt")

    score_path = tmp_dir / "speed-ranking-scores.json"
    score_doc = read_json(score_path)
    training_stats = read_json(subscriptions / "light-training-stats.json")
    model_report = score_doc.get("model_report", {}) if isinstance(score_doc, dict) else {}
    if not isinstance(model_report, dict):
        model_report = {}
    trained = str(score_doc.get("trained", False)).lower() if isinstance(score_doc, dict) else "false"
    raw_strategy = str(model_report.get("ranking_strategy", "neutral_default"))
    ranking_strategy = "stream_speed_regression" if trained == "true" else raw_strategy

    ml_new_rows = value(training_stats, "dataset.new_speed_samples") if training_stats else "n/a"
    speed_samples = value(score_doc, "model_report.speed_samples", "n/a")
    unique_candidates = value(score_doc, "model_report.unique_candidates", "n/a")
    unique_timestamps = value(score_doc, "model_report.unique_timestamps", "n/a")
    train_rows = value(score_doc, "model_report.train_rows", "n/a")
    holdout_rows = value(score_doc, "model_report.holdout_rows", "n/a")
    candidate_count = value(score_doc, "model_report.candidate_count", "n/a")
    scored_candidate_count = value(score_doc, "model_report.scored_candidate_count", "n/a")
    model_mae = value(score_doc, "model_report.model_log_mae", "n/a")
    baseline_mae = value(score_doc, "model_report.baseline_log_mae", "n/a")
    improvement = value(score_doc, "model_report.relative_mae_improvement", "n/a")
    speed_lift = value(score_doc, "model_report.top_20pct_speed_lift", "n/a")
    accepted = value(score_doc, "model_report.accepted", "false")
    reason = value(score_doc, "model_report.reason", "not_evaluated")
    minimum_lift = value(score_doc, "model_report.minimum_top_20pct_speed_lift", "1.05")

    light_stats = read_json(tmp_dir / "light-stats.json")
    metric_names = (
        "input_candidates", "full_path_verified", "full_path_tested", "selection_target",
        "transfer_stability_tested", "transfer_stability_passed", "transfer_tested",
        "transfer_passed", "stream_continuity_tested", "stream_continuity_passed",
        "published", "fresh_family_target_percent", "published_new_candidates",
        "published_expired_candidates", "published_revalidated",
        "revalidated_candidate_max_percent", "published_from_fresh_families",
    )
    metrics = {key: value(light_stats, key, "unknown") for key in metric_names}
    fresh_actual = "n/a"
    if metrics["published_from_fresh_families"].isdigit() and metrics["published"].isdigit() and int(metrics["published"]) > 0:
        fresh_actual = f"{int(metrics['published_from_fresh_families']) / int(metrics['published']) * 100:.1f}%"

    light_report = read_json(tmp_dir / "light-validation-report.json")
    light_evidence_available = (
        isinstance(light_report, dict)
        and isinstance(light_report.get("configurations"), list)
    )
    light_configurations = light_report.get("configurations", []) if light_evidence_available else []
    required_download_bytes = light_report.get("required_download_bytes") if light_evidence_available else None
    validated_light_count = 0
    if isinstance(light_configurations, list):
        for config in light_configurations:
            if not isinstance(config, dict):
                continue
            one_mib = config.get("one_mib", {})
            nine_mib = config.get("nine_mib_sustained", {})
            if (
                config.get("validation_passed") is True
                and config.get("validated_core") == "sing-box"
                and config.get("total_download_bytes") == required_download_bytes
                and isinstance(one_mib, dict)
                and one_mib.get("bytes") == 1_048_576
                and one_mib.get("passed") is True
                and isinstance(nine_mib, dict)
                and nine_mib.get("bytes") == 9_437_184
                and nine_mib.get("passed") is True
            ):
                validated_light_count += 1

    try:
        stats_published_count = int(metrics["published"])
    except ValueError:
        stats_published_count = -1
    light_evidence_count = len(light_configurations) if light_evidence_available else -1
    light_evidence_consistent = (
        light_evidence_available
        and light_count == stats_published_count == light_evidence_count
        and validated_light_count == light_evidence_count
        and required_download_bytes == 10_485_760
    )

    shadow_report = read_json(tmp_dir / "ml-intelligence-v2-report.json")
    ml_v2_outcome = env.get("ML_INTELLIGENCE_V2_OUTCOME", "unknown")
    shadow_classifiers = shadow_report.get("classifiers", []) if isinstance(shadow_report, dict) else []
    shadow_regressors = shadow_report.get("regressors", []) if isinstance(shadow_report, dict) else []
    shadow_classifier_ready = sum(
        1 for item in shadow_classifiers
        if isinstance(item, dict) and item.get("status") == "shadow_ready"
    ) if isinstance(shadow_classifiers, list) else 0
    shadow_regressor_ready = sum(
        1 for item in shadow_regressors
        if isinstance(item, dict) and item.get("status") == "shadow_ready"
    ) if isinstance(shadow_regressors, list) else 0

    repository = env.get("GH_REPOSITORY", "")
    run_id = env.get("GITHUB_RUN_ID", "")
    run_number_text = env.get("GITHUB_RUN_NUMBER", "")
    try:
        run_number_index = int(run_number_text)
    except ValueError:
        run_number_index = 0
    current_jobs = gh_json(repository, f"/repos/{repository}/actions/runs/{run_id}/jobs?per_page=100") if repository and run_id else None
    collect_elapsed = step_elapsed(current_jobs, "Collect & transport-test configs")
    light_elapsed = step_elapsed(current_jobs, "Build Light subscription")
    current_job_started, current_publish_completed = job_started_and_publish_completed(current_jobs)
    pipeline_elapsed = UNKNOWN
    start_epoch = parse_timestamp(current_job_started)
    if start_epoch is not None:
        end_epoch = parse_timestamp(current_publish_completed)
        if end_epoch is None:
            end_epoch = int(datetime.now().timestamp())
        pipeline_elapsed = str(end_epoch - start_epoch)

    previous_run_id = ""
    previous_run_number = ""
    previous_total_elapsed = UNKNOWN
    previous_collect_elapsed = UNKNOWN
    previous_light_elapsed = UNKNOWN
    runs = gh_json(repository, f"/repos/{repository}/actions/workflows/update.yml/runs?per_page=30") if repository and run_number_index else None
    if isinstance(runs, dict) and isinstance(runs.get("workflow_runs"), list):
        previous = [
            item for item in runs["workflow_runs"]
            if isinstance(item, dict)
            and item.get("status") == "completed"
            and isinstance(item.get("run_number"), int)
            and item["run_number"] < run_number_index
        ]
        previous.sort(key=lambda item: item["run_number"])
        if previous:
            previous_run_id = str(previous[-1].get("id", ""))
            previous_run_number = str(previous[-1].get("run_number", ""))
    if previous_run_id:
        previous_jobs = gh_json(repository, f"/repos/{repository}/actions/runs/{previous_run_id}/jobs?per_page=100")
        previous_collect_elapsed = step_elapsed(previous_jobs, "Collect & transport-test configs")
        previous_light_elapsed = step_elapsed(previous_jobs, "Build Light subscription")
        previous_started, previous_published = job_started_and_publish_completed(previous_jobs)
        previous_start_epoch = parse_timestamp(previous_started)
        previous_end_epoch = parse_timestamp(previous_published)
        if previous_start_epoch is not None and previous_end_epoch is not None:
            previous_total_elapsed = str(previous_end_epoch - previous_start_epoch)

    current_total_display = format_minutes(pipeline_elapsed)
    current_collect_display = format_minutes(collect_elapsed)
    current_light_display = format_minutes(light_elapsed)
    previous_total_display = format_minutes(previous_total_elapsed)
    previous_collect_display = format_minutes(previous_collect_elapsed)
    previous_light_display = format_minutes(previous_light_elapsed)
    total_delta_display = format_delta(pipeline_elapsed, previous_total_elapsed)
    collect_delta_display = format_delta(collect_elapsed, previous_collect_elapsed)
    light_delta_display = format_delta(light_elapsed, previous_light_elapsed)

    if train_rows.isdigit() and holdout_rows.isdigit() and (int(train_rows) > 0 or int(holdout_rows) > 0):
        validation_split = f"{format_count(train_rows)} training rows / {format_count(holdout_rows)} holdout rows"
    else:
        validation_split = "Not available — validation data requirements were not met"

    run_number_label = run_number_text
    run_id = env.get("GITHUB_RUN_ID", "")
    server_url = env.get("GITHUB_SERVER_URL", "https://github.com").rstrip("/")
    run_url = f"{server_url}/{repository}/actions/runs/{run_id}" if repository and run_id else ""

    try:
        selection_cap = int(metrics["selection_target"])
    except ValueError:
        selection_cap = 0

    if selection_cap > 0:
        capacity_used = f"{light_count:,} / {selection_cap:,} max ({100 * light_count / selection_cap:.1f}% used)"
    else:
        capacity_used = f"{light_count:,} configs · cap unavailable"

    if light != "success":
        light_quality = f"Light validation {stage_status(light).lower()}; current output may be retained from the previous run"
    elif light_evidence_consistent:
        light_quality = (
            f"{format_count(validated_light_count)} validation records passed sing-box 10 MiB checks; "
            "record count matches published Light output"
        )
    elif light_evidence_available:
        light_quality = (
            "⚠ Validation evidence mismatch — "
            f"subscription: {format_count(light_count)}, stats: {format_count(stats_published_count)}, "
            f"report: {format_count(light_evidence_count)}, fully validated: {format_count(validated_light_count)}"
        )
    else:
        light_quality = "Validation evidence unavailable"

    try:
        mix_total = sum(
            int(metrics[key])
            for key in ("published_new_candidates", "published_expired_candidates", "published_revalidated")
        )
    except ValueError:
        mix_total = -1
    selection_mix_consistent = mix_total == light_count == stats_published_count

    if accepted.lower() == "true":
        ranking_headline = (
            f"Speed model active · {format_mae_change(improvement)} MAE · "
            f"top-20% holdout lift {format_multiplier(speed_lift)}"
        )
    else:
        ranking_headline = (
            f"{format_ranking_strategy(ranking_strategy)} · "
            f"{format_model_decision(accepted, reason, minimum_lift)}"
        )

    stage_items = [
        ("Sources", stage_status(discovery)),
        ("Collection", stage_status(collect)),
        ("Light", stage_status(light)),
        ("Exports", generation_status),
        ("Publishing", publish_status),
    ]
    stage_summary = " · ".join(f"{name}: {result.lower()}" for name, result in stage_items)
    status_label = {
        "Complete": "✓ Publication pipeline complete",
        "Failed": "✕ Publication pipeline failed",
        "Cancelled": "Ⅱ Publication pipeline cancelled",
    }.get(overall_status, "• Publication pipeline status unknown")
    run_heading = f"# ProxyRift · Update #{run_number_label}" if run_number_label else "# ProxyRift · Update"

    rows = [
        run_heading,
        "",
        f"**{status_label}**" + (f" · [Open workflow run]({run_url})" if run_url else ""),
        "",
        "| All subscription | Light subscription | Light capacity | Time to publish |",
        "|---:|---:|---:|---:|",
        f"| {format_count(all_count)} | {format_count(light_count)} | {capacity_used} | {current_total_display} |",
        "",
        f"**Light quality:** {light_quality}.",
        f"**Pipeline:** {stage_summary}.",
        f"**Production ranking:** {ranking_headline}.",
        "",
        "<details>",
        "<summary>Light validation · candidate funnel and selection</summary>",
        "",
        "The Light capacity is a maximum, not a required fill target. The published count is intentionally best-effort under the existing quality, freshness, endpoint, and family policies.",
        "",
        f"**Light validation evidence:** {light_quality}.",
        "",
        "| Candidate funnel | Passed / tested |",
        "|---|---:|",
        f"| Candidate pool | {format_count(metrics['input_candidates'])} |",
        f"| Full-path validation (10 MiB) | {format_count(metrics['full_path_verified'])} / {format_count(metrics['full_path_tested'])} |",
        f"| 1 MiB stability | {format_count(metrics['transfer_stability_passed'])} / {format_count(metrics['transfer_stability_tested'])} |",
        f"| 9 MiB sustained stream | {format_count(metrics['transfer_passed'])} / {format_count(metrics['transfer_tested'])} |",
        "",
        "The funnel figures above describe aggregate candidate testing. The per-config validation report is a separate evidence set whose record count is reconciled with the published Light output; funnel cohorts are not added together.",
        "",
        "| Selection mix | Configs |",
        "|---|---:|",
        f"| New candidates | {format_count(metrics['published_new_candidates'])} |",
        f"| Previously known; 24-hour revalidation expired | {format_count(metrics['published_expired_candidates'])} |",
        f"| Recently revalidated (maximum {metrics['revalidated_candidate_max_percent']}%) | {format_count(metrics['published_revalidated'])} ({format_percentage(str(int(metrics['published_revalidated']) / light_count) if metrics['published_revalidated'].isdigit() and light_count > 0 else 'n/a')}) |",
        f"| Fresh-family coverage | {format_count(metrics['published_from_fresh_families'])} / {format_count(light_count)} ({fresh_actual}; minimum {metrics['fresh_family_target_percent']}%) |",
        "",
        "_New means the candidate was absent from retained validation history and prior Light revisions. Expired candidates were previously known but had not passed full validation within 24 hours. Recently revalidated configs are reused only within the configured maximum share._",
        "",
        (
            f"Selection accounting reconciles: {format_count(mix_total)} configs."
            if selection_mix_consistent
            else f"⚠ Selection accounting mismatch: mix totals {format_count(mix_total)}; published output has {format_count(light_count)}."
        ),
        "",
        "</details>",
        "",
        "<details>",
        "<summary>Production speed model · evaluation details</summary>",
        "",
        "This is the production ranking model. Its activation is gated by chronological, unseen-candidate holdout validation.",
        "",
        "| Measure | Result |",
        "|---|---|",
        f"| Ranking mode | {format_ranking_strategy(ranking_strategy)} |",
        f"| Candidate score coverage | {format_score_coverage(scored_candidate_count, candidate_count)} |",
        f"| Recent speed data | {format_count(speed_samples)} speed measurements in the last 72 hours; {format_count(ml_new_rows)} new this run; {format_count(unique_candidates)} candidate identities across {format_count(unique_timestamps)} timestamps |",
        f"| Temporal validation split | {validation_split} |",
        f"| Evaluation | {format_model_evaluation(reason, model_mae, baseline_mae, improvement, speed_lift, speed_samples, unique_candidates, unique_timestamps, train_rows, holdout_rows, minimum_lift)} |",
        f"| Decision | {format_model_decision(accepted, reason, minimum_lift)} |",
        "",
        "</details>",
        "",
    ]

    if isinstance(shadow_report, dict) and shadow_report:
        shadow_mode = str(shadow_report.get("mode", "unknown")).replace("_", " ")
        shadow_status = str(shadow_report.get("phase4_acceptance_status", "unknown")).replace("_", " ")
        rows.extend([
            "<details>",
            "<summary>ML Intelligence V2 · experimental shadow report</summary>",
            "",
            f"- Mode: {shadow_mode}",
            f"- Observations loaded: {format_count(shadow_report.get('observation_records', 'n/a'))}",
            f"- Classifiers ready: {shadow_classifier_ready} / {len(shadow_classifiers) if isinstance(shadow_classifiers, list) else 0}",
            f"- Regressors ready: {shadow_regressor_ready} / {len(shadow_regressors) if isinstance(shadow_regressors, list) else 0}",
            f"- Acceptance: {shadow_status}",
            f"- Evaluator step: {ml_v2_outcome}",
            "- Shadow-only experiment; it does not affect production ranking or subscription publication.",
            "",
        ])
        blockers = shadow_report.get("phase4_acceptance_blockers", [])
        if isinstance(blockers, list) and blockers:
            rows.append("- Phase 4 blockers:")
            rows.extend(f"  - {str(blocker)}" for blocker in blockers[:10])
            if len(blockers) > 10:
                rows.append(f"  - {len(blockers) - 10} additional blockers omitted")
        rows.extend([
            "",
            "</details>",
            "",
        ])
    else:
        rows.extend([
            "<details>",
            "<summary>ML Intelligence V2 · experimental shadow report</summary>",
            "",
            f"- Evaluator step: {ml_v2_outcome}",
            "- No ML V2 report was generated for this run.",
            "",
            "</details>",
            "",
        ])

    rows.extend([
        "<details>",
        "<summary>Runtime comparison and core versions</summary>",
        "",
    ])
    if previous_run_number:
        rows.extend([
            f"Previous completed run: #{previous_run_number}.",
            "",
            "| Stage | This run | Previous | Change |",
            "|---|---:|---:|---:|",
            f"| Total time to publication | {current_total_display} | {previous_total_display} | {total_delta_display} |",
            f"| Collection and transport | {current_collect_display} | {previous_collect_display} | {collect_delta_display} |",
            f"| Light validation | {current_light_display} | {previous_light_display} | {light_delta_display} |",
        ])
    else:
        rows.extend([
            "| Stage | This run |",
            "|---|---:|",
            f"| Total time to publication | {current_total_display} |",
            f"| Collection and transport | {current_collect_display} |",
            f"| Light validation | {current_light_display} |",
            "",
            "No previous completed update run was available for comparison.",
        ])
    rows.extend([
        "",
        "| Xray | sing-box | Mihomo |",
        "|---|---|---|",
        f"| {tool_versions[0]} | {tool_versions[1]} | {tool_versions[2]} |",
        "",
        "</details>",
        "",
        "_This report covers discovery through publication; the run page shows the final workflow status after cleanup._",
        "",
        "_Generated by the ProxyRift Update Configs workflow._",
    ])
    return "\n".join(rows) + "\n"


def main() -> int:
    env = os.environ.copy()
    workdir = Path.cwd()
    tmp_dir = Path(env.get("PROXYRIFT_TMP_DIR", "/tmp/proxyrift"))
    output_path = tmp_dir / "run-summary.md"
    try:
        output_path.parent.mkdir(parents=True, exist_ok=True)
        summary = make_summary(env, workdir)
        output_path.write_text(summary, encoding="utf-8")
        step_summary = env.get("GITHUB_STEP_SUMMARY", "")
        if step_summary:
            with Path(step_summary).open("a", encoding="utf-8") as handle:
                handle.write(summary)
    except OSError as exc:
        print(f"[ERROR] {exc}", file=sys.stderr)
        return 1
    print(summary, end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
