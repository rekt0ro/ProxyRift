import json
import os
import urllib.error
import urllib.request


def parse_core_rate_limit(payload):
    if not isinstance(payload, dict):
        return None
    resources = payload.get("resources")
    if not isinstance(resources, dict):
        return None
    core = resources.get("core")
    if not isinstance(core, dict):
        return None
    remaining = core.get("remaining")
    limit = core.get("limit")
    reset = core.get("reset")
    if any(isinstance(value, bool) or not isinstance(value, int) for value in (remaining, limit, reset)):
        return None
    if remaining < 0 or limit <= 0 or reset < 0:
        return None
    return remaining, limit, reset


def fetch_core_rate_limit(token):
    request = urllib.request.Request(
        "https://api.github.com/rate_limit",
        headers={
            "Accept": "application/vnd.github+json",
            "Authorization": f"Bearer {token}",
            "User-Agent": "ProxyRift-core-api-budget",
            "X-GitHub-Api-Version": "2022-11-28",
        },
    )
    with urllib.request.urlopen(request, timeout=15) as response:
        payload = json.loads(response.read())
    return parse_core_rate_limit(payload)


def evaluate_core_budget(budget, required):
    return budget is not None and budget[0] >= required


def write_outputs(allowed, remaining, limit, reset, required):
    output_path = os.environ.get("GITHUB_OUTPUT")
    if output_path:
        with open(output_path, "a", encoding="utf-8") as output:
            output.write(f"allowed={'true' if allowed else 'false'}\n")
            output.write(f"remaining={remaining}\n")
            output.write(f"limit={limit}\n")
            output.write(f"reset={reset}\n")
            output.write(f"required={required}\n")

    summary_path = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary_path:
        state = "available" if allowed else "not available"
        with open(summary_path, "a", encoding="utf-8") as summary:
            summary.write("## GitHub Core API budget preflight\n\n")
            summary.write(f"- Result: {state}\n")
            summary.write(f"- Remaining: {remaining if remaining is not None else 'unknown'}")
            summary.write(f" / {limit if limit is not None else 'unknown'}\n")
            summary.write(f"- Required: {required}\n")
            summary.write(f"- Reset epoch: {reset if reset is not None else 'unknown'}\n")


def main():
    required_text = os.environ.get("PROXYRIFT_GITHUB_CORE_REQUIRED", "")
    try:
        required = int(required_text)
    except ValueError:
        required = -1
    if required < 0:
        raise SystemExit("PROXYRIFT_GITHUB_CORE_REQUIRED must be a non-negative integer")

    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    budget = None
    if token:
        try:
            budget = fetch_core_rate_limit(token)
        except (OSError, ValueError, urllib.error.URLError, json.JSONDecodeError):
            budget = None

    allowed = evaluate_core_budget(budget, required)
    remaining, limit, reset = budget if budget is not None else (None, None, None)
    write_outputs(allowed, remaining, limit, reset, required)

    if allowed:
        print(f"GitHub Core API budget preflight passed: {remaining}/{limit}, required {required}.")
    else:
        print(
            "::notice::Phase 3 benchmark skipped because GitHub Core API budget "
            f"is unavailable or below the required {required} requests."
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
