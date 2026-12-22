from __future__ import annotations

import unittest

from phase3_lifecycle_metrics import parse_source_lifecycle_metrics


DISCOVERY_LOG = "\n".join(
    [
        "[INFO] [Discovery] Source freshness | Active: 28 | Stale-content probes: 6 | Stale cutoff: 7200 seconds",
        "[INFO] [Discovery] 410 Repositories searched | 115 New sources | 28 Active sources | 9 Proven core | 19 Exploratory | 4 Registry pruned",
        "[INFO] [Discovery] Source-pool decisions | Registry before: 10000 | Known refresh candidates: 45 | Registry after pruning: 10000 | Active selection: 28 of 500 cap",
        "[INFO] [Discovery] Source selection evidence | Scored: 12 | Unknown: 16 | Mean samples: 3.5 | Productive retained: 7 | Manual overrides: 1 | Families: sing-box:15,xray:13 | Quarantine reasons: low_quality:3,repeated_empty:2",
        "[INFO] [Discovery] Active-source diversity | Unique repositories: 24 | Families: sing-box:15,xray:13 | Registry age: under_7d:20,over_30d:8 | Transport evidence: acceptable:12,unmeasured:16",
    ]
)

COLLECTION_LOG = "\n".join(
    [
        "[INFO] [Discovery] Source lifecycle | Checked: 34 | Fingerprints initialized: 5 | Fingerprints changed: 7 | Reversible quarantine recovered: 2 | Retired sources reactivated: 1 | Permanently failed: 3 | Registry quarantined total: 9",
        "[INFO] [Discovery] Source health updated | Checked: 34 | Transient failures: 4 | Permanently failed this run: 3 | Registry quarantined total: 9",
        "[INFO] [Sources] Stale-content probe results | Checked: 6 | Still unchanged: 4 | Content changed, re-enabled for collection: 2",
        "[INFO] [Discovery] Permanently dead sources retired | Removed 3 | Active 28 | Stale probes 6",
    ]
)


class SourceLifecycleMetricTests(unittest.TestCase):
    def test_parses_discovery_registry_and_collection_lifecycle_counts(self):
        report = parse_source_lifecycle_metrics(DISCOVERY_LOG, COLLECTION_LOG)
        self.assertEqual(report["discovery"]["repositories_searched"], 410)
        self.assertEqual(report["discovery"]["registry_pruned"], 4)
        self.assertEqual(report["discovery"]["selection_evidence"]["quarantine_reasons"], {
            "low_quality": 3,
            "repeated_empty": 2,
        })
        self.assertEqual(report["discovery"]["active_diversity"]["transport_evidence"], {
            "acceptable": 12,
            "unmeasured": 16,
        })
        self.assertEqual(report["collection"]["fingerprints_initialized"], 5)
        self.assertEqual(report["collection"]["fingerprints_changed"], 7)
        self.assertEqual(report["collection"]["reversible_quarantine_recovered"], 2)
        self.assertEqual(report["collection"]["retired_sources_reactivated"], 1)
        self.assertEqual(report["collection"]["stale_probes_reactivated"], 2)
        self.assertEqual(report["collection"]["permanently_retired_removed"], 3)

    def test_optional_zero_probe_and_retirement_summaries_are_explicit(self):
        collection_log = "\n".join(
            [
                "[INFO] [Discovery] Source lifecycle | Checked: 1 | Fingerprints initialized: 1 | Fingerprints changed: 0 | Reversible quarantine recovered: 0 | Retired sources reactivated: 0 | Permanently failed: 0 | Registry quarantined total: 0",
                "[INFO] [Discovery] Source health updated | Checked: 1 | Transient failures: 0 | Permanently failed this run: 0 | Registry quarantined total: 0",
            ]
        )
        report = parse_source_lifecycle_metrics(DISCOVERY_LOG, collection_log)
        self.assertEqual(report["collection"]["stale_probes_checked"], 0)
        self.assertEqual(report["collection"]["permanently_retired_removed"], 0)

    def test_rejects_missing_core_lifecycle_diagnostics(self):
        with self.assertRaisesRegex(ValueError, "source_pool"):
            parse_source_lifecycle_metrics(
                DISCOVERY_LOG.replace(
                    "[INFO] [Discovery] Source-pool decisions | Registry before: 10000 | Known refresh candidates: 45 | Registry after pruning: 10000 | Active selection: 28 of 500 cap",
                    "",
                ),
                COLLECTION_LOG,
            )

    def test_rejects_malformed_count_summaries(self):
        malformed = DISCOVERY_LOG.replace("low_quality:3,repeated_empty:2", "low_quality:many")
        with self.assertRaisesRegex(ValueError, "invalid source lifecycle count summary"):
            parse_source_lifecycle_metrics(malformed, COLLECTION_LOG)


if __name__ == "__main__":
    unittest.main()
