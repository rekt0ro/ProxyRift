import json
import tempfile
import unittest
from pathlib import Path

from validate_phase3_production_state import (
    MAX_REGISTRY_AGE_SECONDS,
    validate_production_state,
)


class ProductionStateValidationTests(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.TemporaryDirectory()
        self.registry_path = Path(self.temp_dir.name) / "source-registry.json"
        self.now = 1_800_000_000
        self.commit_sha = "a" * 40

    def tearDown(self):
        self.temp_dir.cleanup()

    def write_registry(self, **overrides):
        registry = {
            "schema_version": 1,
            "updated_at": self.now - 120,
            "sources": {"source-a": {}, "source-b": {}},
        }
        registry.update(overrides)
        self.registry_path.write_text(json.dumps(registry), encoding="utf-8")

    def test_accepts_fresh_schema_v1_registry_and_reports_provenance(self):
        self.write_registry()
        state = validate_production_state(self.registry_path, self.commit_sha, now=self.now)
        self.assertEqual(state, {
            "commit_sha": self.commit_sha,
            "registry_updated_at": self.now - 120,
            "registry_age_seconds": 120,
            "source_count": 2,
        })

    def test_accepts_registry_at_age_limit(self):
        self.write_registry(updated_at=self.now - MAX_REGISTRY_AGE_SECONDS)
        state = validate_production_state(self.registry_path, self.commit_sha, now=self.now)
        self.assertEqual(state["registry_age_seconds"], MAX_REGISTRY_AGE_SECONDS)

    def test_rejects_stale_registry(self):
        self.write_registry(updated_at=self.now - MAX_REGISTRY_AGE_SECONDS - 1)
        with self.assertRaisesRegex(ValueError, "stale"):
            validate_production_state(self.registry_path, self.commit_sha, now=self.now)

    def test_rejects_future_timestamp(self):
        self.write_registry(updated_at=self.now + 1)
        with self.assertRaisesRegex(ValueError, "future"):
            validate_production_state(self.registry_path, self.commit_sha, now=self.now)

    def test_rejects_wrong_schema(self):
        self.write_registry(schema_version=2)
        with self.assertRaisesRegex(ValueError, "schema version 1"):
            validate_production_state(self.registry_path, self.commit_sha, now=self.now)

    def test_rejects_empty_or_invalid_sources(self):
        for sources in ({}, [], None):
            with self.subTest(sources=sources):
                self.write_registry(sources=sources)
                with self.assertRaisesRegex(ValueError, "non-empty source object"):
                    validate_production_state(self.registry_path, self.commit_sha, now=self.now)

    def test_rejects_invalid_timestamp_type(self):
        for updated_at in (True, "1800000000", 0, -1):
            with self.subTest(updated_at=updated_at):
                self.write_registry(updated_at=updated_at)
                with self.assertRaisesRegex(ValueError, "positive Unix timestamp"):
                    validate_production_state(self.registry_path, self.commit_sha, now=self.now)

    def test_rejects_invalid_commit_sha(self):
        self.write_registry()
        for commit_sha in ("", "abc", "g" * 40):
            with self.subTest(commit_sha=commit_sha):
                self.assertRaisesRegex(ValueError, "40-character hexadecimal") if False else None
                with self.assertRaisesRegex(ValueError, "40-character hexadecimal"):
                    validate_production_state(self.registry_path, commit_sha, now=self.now)


if __name__ == "__main__":
    unittest.main()
