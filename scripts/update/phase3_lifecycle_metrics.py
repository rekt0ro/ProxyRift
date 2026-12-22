from __future__ import annotations

import re
from typing import Any


_PATTERNS = {
    "freshness": re.compile(
        r"Source freshness \| Active: (\d+) \| Stale-content probes: (\d+) \| Stale cutoff: (\d+) seconds"
    ),
    "repository_search": re.compile(
        r"(\d+) Repositories searched \| (\d+) New sources \| (\d+) Active sources \| (\d+) Proven core \| (\d+) Exploratory \| (\d+) Registry pruned"
    ),
    "source_pool": re.compile(
        r"Source-pool decisions \| Registry before: (\d+) \| Known refresh candidates: (\d+) \| Registry after pruning: (\d+) \| Active selection: (\d+) of (\d+) cap"
    ),
    "selection_evidence": re.compile(
        r"Source selection evidence \| Scored: (\d+) \| Unknown: (\d+) \| Mean samples: ([0-9.]+) \| Productive retained: (\d+) \| Manual overrides: (\d+) \| Families: ([^|]*) \| Quarantine reasons: (.*)"
    ),
    "active_diversity": re.compile(
        r"Active-source diversity \| Unique repositories: (\d+) \| Families: ([^|]*) \| Registry age: ([^|]*) \| Transport evidence: (.*)"
    ),
    "search_lens_diversity": re.compile(
        r"Search-lens diversity \| Active sources: (\d+) \| With evidence: (\d+) \| Without evidence: (\d+) \| Lenses: (.*)"
    ),
    "source_lifecycle": re.compile(
        r"Source lifecycle \| Checked: (\d+) \| Fingerprints initialized: (\d+) \| Fingerprints changed: (\d+) \| Reversible quarantine recovered: (\d+) \| Retired sources reactivated: (\d+) \| Permanently failed: (\d+) \| Registry quarantined total: (\d+)"
    ),
    "source_recovery_attempts": re.compile(
        r"Source recovery attempts \| Reversible quarantine checked: (\d+) \| Recovered: (\d+) \| Not recovered: (\d+) \| Retired sources checked: (\d+) \| Reactivated: (\d+) \| Not reactivated: (\d+)"
    ),
    "source_health": re.compile(
        r"Source health updated \| Checked: (\d+) \| Transient failures: (\d+) \| Permanently failed this run: (\d+) \| Registry quarantined total: (\d+)"
    ),
    "stale_probe_results": re.compile(
        r"Stale-content probe results \| Checked: (\d+) \| Still unchanged: (\d+) \| Content changed, re-enabled for collection: (\d+)"
    ),
    "retirement": re.compile(
        r"Permanently dead sources retired \| Removed (\d+) \| Active (\d+) \| Stale probes (\d+)"
    ),
    "transport_plan": re.compile(
        r"Transport\] Plan \| (\d+) Configs \| TCP (\d+) Configs → (\d+) unique \| Non-TCP (\d+)"
    ),
    "transport_complete": re.compile(
        r"Transport\] Complete \| (\d+) Configs \| (\d+) Reachable"
    ),
    "light_distribution": re.compile(
        r"\[INFO\] \[Light\] Distribution \| Protocols: (.*?) \| Backends: (.*)"
    ),
}


def _last_match(name: str, text: str, required: bool = True) -> re.Match[str] | None:
    matches = list(_PATTERNS[name].finditer(text))
    if not matches:
        if required:
            raise ValueError(f"missing required source lifecycle log record: {name}")
        return None
    return matches[-1]


def _count_map(value: str) -> dict[str, int]:
    result: dict[str, int] = {}
    for entry in value.split(","):
        entry = entry.strip()
        if not entry:
            continue
        key, separator, count = entry.rpartition(":")
        if not separator or not key.strip() or not count.strip().isdigit():
            raise ValueError(f"invalid source lifecycle count summary: {value!r}")
        result[key.strip()] = int(count.strip())
    return result


def _label_count_map(value: str) -> dict[str, int]:
    value = value.strip()
    if not value or value.lower() == "none":
        return {}
    result: dict[str, int] = {}
    for entry in value.split("|"):
        key, separator, count = entry.strip().rpartition(" ")
        if not separator or not key.strip() or not count.strip().isdigit():
            raise ValueError(f"invalid label/count summary: {value!r}")
        result[key.strip()] = int(count.strip())
    return result


def parse_source_lifecycle_metrics(
    discovery_log: str,
    collection_log: str,
    light_log: str,
) -> dict[str, Any]:
    freshness = _last_match("freshness", discovery_log)
    repository_search = _last_match("repository_search", discovery_log)
    source_pool = _last_match("source_pool", discovery_log)
    selection = _last_match("selection_evidence", discovery_log)
    diversity = _last_match("active_diversity", discovery_log)
    search_lenses = _last_match("search_lens_diversity", discovery_log)
    lifecycle = _last_match("source_lifecycle", collection_log)
    recovery_attempts = _last_match("source_recovery_attempts", collection_log)
    health = _last_match("source_health", collection_log)
    stale = _last_match("stale_probe_results", collection_log, required=False)
    retirement = _last_match("retirement", collection_log, required=False)
    transport_plan = _last_match("transport_plan", collection_log)
    transport_complete = _last_match("transport_complete", collection_log)
    light_distribution = _last_match("light_distribution", light_log)

    assert freshness is not None
    assert repository_search is not None
    assert source_pool is not None
    assert selection is not None
    assert diversity is not None
    assert search_lenses is not None
    assert lifecycle is not None
    assert recovery_attempts is not None
    assert health is not None
    assert transport_plan is not None
    assert transport_complete is not None
    assert light_distribution is not None

    reversible_checked = int(recovery_attempts.group(1))
    reversible_recovered = int(recovery_attempts.group(2))
    reversible_not_recovered = int(recovery_attempts.group(3))
    retired_checked = int(recovery_attempts.group(4))
    retired_reactivated = int(recovery_attempts.group(5))
    retired_not_reactivated = int(recovery_attempts.group(6))
    if reversible_checked != reversible_recovered + reversible_not_recovered:
        raise ValueError("reversible quarantine recovery counts do not match checked denominator")
    if retired_checked != retired_reactivated + retired_not_reactivated:
        raise ValueError("retired-source reactivation counts do not match checked denominator")

    return {
        "discovery": {
            "active_sources": int(freshness.group(1)),
            "stale_content_probes": int(freshness.group(2)),
            "stale_cutoff_seconds": int(freshness.group(3)),
            "repositories_searched": int(repository_search.group(1)),
            "new_sources": int(repository_search.group(2)),
            "selected_active_sources": int(repository_search.group(3)),
            "proven_core_sources": int(repository_search.group(4)),
            "exploratory_sources": int(repository_search.group(5)),
            "registry_pruned": int(repository_search.group(6)),
            "registry_before_pruning": int(source_pool.group(1)),
            "known_refresh_candidates": int(source_pool.group(2)),
            "registry_after_pruning": int(source_pool.group(3)),
            "active_selection_cap": int(source_pool.group(5)),
            "selection_evidence": {
                "scored_sources": int(selection.group(1)),
                "unknown_sources": int(selection.group(2)),
                "mean_evidence_samples": float(selection.group(3)),
                "productive_retained_sources": int(selection.group(4)),
                "manual_overrides": int(selection.group(5)),
                "families": _count_map(selection.group(6)),
                "quarantine_reasons": _count_map(selection.group(7)),
            },
            "active_diversity": {
                "unique_repositories": int(diversity.group(1)),
                "families": _count_map(diversity.group(2)),
                "registry_age": _count_map(diversity.group(3)),
                "transport_evidence": _count_map(diversity.group(4)),
                "search_lens_coverage": {
                    "active_sources": int(search_lenses.group(1)),
                    "sources_with_evidence": int(search_lenses.group(2)),
                    "sources_without_evidence": int(search_lenses.group(3)),
                    "lenses": _count_map(search_lenses.group(4)),
                },
            },
        },
        "transport": {
            "configs": int(transport_plan.group(1)),
            "tcp_configs": int(transport_plan.group(2)),
            "unique_tcp_endpoints": int(transport_plan.group(3)),
            "non_tcp_configs": int(transport_plan.group(4)),
            "probed_configs": int(transport_complete.group(1)),
            "reachable_configs": int(transport_complete.group(2)),
        },
        "light_distribution": {
            "protocols": _label_count_map(light_distribution.group(1)),
            "backends": _label_count_map(light_distribution.group(2)),
        },
        "collection": {
            "sources_checked": int(lifecycle.group(1)),
            "fingerprints_initialized": int(lifecycle.group(2)),
            "fingerprints_changed": int(lifecycle.group(3)),
            "reversible_quarantine_recovered": int(lifecycle.group(4)),
            "retired_sources_reactivated": int(lifecycle.group(5)),
            "permanently_failed": int(lifecycle.group(6)),
            "registry_quarantined_total": int(lifecycle.group(7)),
            "transient_failures": int(health.group(2)),
            "stale_probes_checked": int(stale.group(1)) if stale else 0,
            "stale_probes_unchanged": int(stale.group(2)) if stale else 0,
            "stale_probes_reactivated": int(stale.group(3)) if stale else 0,
            "permanently_retired_removed": int(retirement.group(1)) if retirement else 0,
            "recovery_attempts": {
                "reversible_quarantine": {
                    "checked": reversible_checked,
                    "recovered": reversible_recovered,
                    "not_recovered": reversible_not_recovered,
                },
                "retired_sources": {
                    "checked": retired_checked,
                    "reactivated": retired_reactivated,
                    "not_reactivated": retired_not_reactivated,
                },
            },
        },
    }
