"""Plan an optional preflight filter from the immediately preceding failed main CI run."""

import json
import os
import re
import urllib.request

ROOT = "https://api.github.com/repos/aiaimimi0920/Loom/actions"
LIMIT = 32 * 1024 * 1024
# Accept only canonical Nextest status/summary lines; reject arbitrary shell fragments.
FAILED = re.compile(
    r"^(?:\S+Z\s+)?(?:FAIL|TIMEOUT|LEAK-FAIL)\s+\[[^\]\r\n]+\]\s+"
    r"(?:\(\s*\d+/\d+\)\s+)?([A-Za-z0-9_:-]+)\s+([A-Za-z0-9_:]+)\s*$",
    re.M,
)


class SafeRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, url):
        if not url.startswith("https://"):
            raise ValueError("Unexpected non-HTTPS log redirect")
        redirected = super().redirect_request(req, fp, code, msg, headers, url)
        if redirected:
            redirected.remove_header("Authorization")
        return redirected


def fetch(path):
    request = urllib.request.Request(
        f"{ROOT}/{path}",
        headers={
            "User-Agent": "Loom-CI",
            "Authorization": "Bearer " + os.environ["GH_TOKEN"],
        },
    )
    with urllib.request.build_opener(SafeRedirect()).open(request, timeout=30) as response:
        raw = response.read(LIMIT + 1)
    if len(raw) > LIMIT:
        raise ValueError("Prior CI log exceeds bounded read limit")
    return raw


def filter_for(log):
    cleaned = re.sub(r"\x1b\[[0-9;]*m", "", log)
    names = sorted(set(FAILED.findall(cleaned)))
    expr = " | ".join(f"(binary_id(={binary}) & test(={name}))" for binary, name in names)
    return expr if len(expr) <= 12000 else ""


def previous(sha, read=fetch):
    if not re.fullmatch(r"[0-9a-f]{40}", sha) or sha == "0" * 40:
        return ""
    runs = json.loads(
        read(f"workflows/ci.yml/runs?branch=main&event=push&head_sha={sha}&per_page=1")
    )
    for run in runs.get("workflow_runs", [])[:1]:
        if (
            run.get("conclusion") != "failure"
            or run.get("head_sha") != sha
            or run.get("head_branch") != "main"
            or run.get("event") != "push"
            or type(run.get("id")) is not int
        ):
            continue
        jobs = json.loads(read(f"runs/{run['id']}/jobs?filter=latest"))
        collected = []
        for job in jobs.get("jobs", []):
            if (
                job.get("name") in {"Windows full validation", "Linux Rust validation"}
                and job.get("conclusion") == "failure"
                and type(job.get("id")) is int
            ):
                log_text = read(f"jobs/{job['id']}/logs").decode("utf-8-sig", errors="replace")
                part = filter_for(log_text)
                if part:
                    collected.append(part)
        combined = " | ".join(dict.fromkeys(collected))
        return combined if len(combined) <= 12000 else ""
    return ""


if __name__ == "__main__":
    try:
        expression = previous(os.environ.get("BEFORE_SHA", ""))
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"Previous test evidence unavailable ({type(error).__name__}); running normal gates.")
        expression = ""
    gh_output = os.environ.get("GITHUB_OUTPUT")
    if gh_output:
        with open(gh_output, "a", encoding="utf-8") as handle:
            handle.write(f"filter={expression}\n")
    else:
        print(expression)
