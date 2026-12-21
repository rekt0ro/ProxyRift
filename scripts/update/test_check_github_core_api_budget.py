import os
import tempfile
from pathlib import Path
import unittest
from unittest import mock

import check_github_core_api_budget as budget


class CoreApiBudgetTests(unittest.TestCase):
    def test_parses_valid_core_resource(self):
        payload = {
            "resources": {
                "core": {
                    "remaining": 2345,
                    "limit": 5000,
                    "reset": 1797889821,
                }
            }
        }
        self.assertEqual(
            budget.parse_core_rate_limit(payload),
            (2345, 5000, 1797889821),
        )

    def test_rejects_missing_or_invalid_core_resource(self):
        self.assertIsNone(budget.parse_core_rate_limit({}))
        self.assertIsNone(budget.parse_core_rate_limit({"resources": {"core": {}}}))
        self.assertIsNone(
            budget.parse_core_rate_limit(
                {"resources": {"core": {"remaining": True, "limit": 5000, "reset": 1}}}
            )
        )

    def test_budget_requires_the_full_reserved_amount(self):
        self.assertTrue(budget.evaluate_core_budget((2000, 5000, 1), 2000))
        self.assertFalse(budget.evaluate_core_budget((1999, 5000, 1), 2000))
        self.assertFalse(budget.evaluate_core_budget(None, 1))

    def test_preflight_writes_outputs_without_exposing_credentials(self):
        with tempfile.TemporaryDirectory() as directory:
            output = os.path.join(directory, "output.txt")
            summary = os.path.join(directory, "summary.md")
            environment = {
                "PROXYRIFT_GITHUB_CORE_REQUIRED": "1400",
                "GITHUB_TOKEN": "secret-value",
                "GITHUB_OUTPUT": output,
                "GITHUB_STEP_SUMMARY": summary,
            }
            with mock.patch.dict(os.environ, environment, clear=True):
                with mock.patch.object(
                    budget,
                    "fetch_core_rate_limit",
                    return_value=(1500, 5000, 12345),
                ):
                    self.assertEqual(budget.main(), 0)
            output_text = Path(output).read_text(encoding="utf-8")
            summary_text = Path(summary).read_text(encoding="utf-8")
            self.assertIn("allowed=true", output_text)
            self.assertIn("remaining=1500", output_text)
            self.assertIn("Result: available", summary_text)
            self.assertNotIn("secret-value", output_text + summary_text)

    def test_preflight_fails_closed_when_budget_is_unavailable(self):
        with tempfile.TemporaryDirectory() as directory:
            output = os.path.join(directory, "output.txt")
            environment = {
                "PROXYRIFT_GITHUB_CORE_REQUIRED": "1400",
                "GITHUB_TOKEN": "secret-value",
                "GITHUB_OUTPUT": output,
            }
            with mock.patch.dict(os.environ, environment, clear=True):
                with mock.patch.object(budget, "fetch_core_rate_limit", return_value=None):
                    self.assertEqual(budget.main(), 0)
            output_text = Path(output).read_text(encoding="utf-8")
            self.assertIn("allowed=false", output_text)
            self.assertIn("remaining=None", output_text)


if __name__ == "__main__":
    unittest.main()
