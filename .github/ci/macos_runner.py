#!/usr/bin/env python3
"""Tell a macOS job that found no machine from one that failed.

GitHub gives a hosted job up when no runner takes it within fifteen minutes.
The job is then reported as cancelled and the run as failed, although nothing
in the job ran. The jobs API shows the difference: such a job has no steps.

Usage:
  macos_runner.py result       fail unless every job named in NEEDS passed, or
                               only a Mac was missing in the run GITHUB_RUN_ID
  macos_runner.py retry        start the macOS job of the run RUN_ID again, up
                               to three times, while no runner takes it
  macos_runner.py --self-test  check the decisions on known answers

NEEDS is the `needs` context as JSON. The first two call `gh` with GH_TOKEN on
the repository GITHUB_REPOSITORY, and `retry` needs `actions: write`.

Needs Python 3.8 or later and nothing else.
"""

import json
import os
import subprocess
import sys
import time

MACOS_JOB = "macos"
MACOS_NAME = "macOS "
RETRIES = 3
POLL_SECONDS = 60


def never_started(job):
    """Whether a job was given up before any machine ran it.

    A job that a machine took has steps, also when it was cancelled later.
    """
    return job["conclusion"] == "cancelled" and not job["steps"]


def macos_of(jobs):
    return [job for job in jobs if job["name"].startswith(MACOS_NAME)]


def missing_mac(jobs):
    """The macOS jobs that never started, or none if another job is not fine."""
    others = [job for job in jobs if job not in macos_of(jobs)]
    if any(job["conclusion"] not in ("success", "skipped") for job in others):
        return []
    return [job for job in macos_of(jobs) if never_started(job)]


def judge(needs, jobs):
    """What is wrong with a run, and whether only a Mac was missing in it."""
    wrong = []
    no_mac = False
    for name, need in needs.items():
        outcome = need["result"]
        if outcome == "success":
            continue
        if name == MACOS_JOB:
            if outcome == "skipped":
                continue
            # The jobs decide, not the outcome: `needs` says "abandoned" for a
            # job that the jobs API calls "cancelled".
            macos = macos_of(jobs)
            if macos and all(map(never_started, macos)):
                no_mac = True
                continue
        wrong.append(f"{name}: {outcome}")
    return wrong, no_mac


def gh(path, *arguments):
    """Call the repository's REST API and return what it answers."""
    command = ["gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/{path}"]
    done = subprocess.run(command + list(arguments), stdout=subprocess.PIPE, check=True)
    return json.loads(done.stdout) if done.stdout.strip() else None


def read(path):
    """Read from the API, and try again when it does not answer."""
    for delay in (10, 30):
        try:
            return gh(path)
        except subprocess.CalledProcessError:
            time.sleep(delay)
    return gh(path)


def jobs_of(run_id):
    """The jobs of a run, each as its latest attempt left it."""
    return read(f"actions/runs/{run_id}/jobs?per_page=100")["jobs"]


def result():
    wrong, no_mac = judge(
        json.loads(os.environ["NEEDS"]), jobs_of(os.environ["GITHUB_RUN_ID"])
    )
    if no_mac:
        print("::warning::No macOS runner was free, so this run did not test macOS.")
    for line in wrong:
        print(f"::error::{line}")
    return 1 if wrong else 0


def is_latest(run):
    """Whether no newer run exists for the same branch.

    Both would be in one concurrency group, and starting the old one again
    would cancel the new one.
    """
    workflow, event = run["workflow_id"], run["event"]
    runs = read(f"actions/workflows/{workflow}/runs?event={event}&per_page=100")
    same = [r["id"] for r in runs["workflow_runs"] if r["head_branch"] == run["head_branch"]]
    return bool(same) and max(same) == run["id"]


def retry():
    run_id = os.environ["RUN_ID"]
    for attempt in range(1, RETRIES + 1):
        missing = missing_mac(jobs_of(run_id))
        if not missing:
            print("No macOS job is waiting for a machine.")
            return
        if not is_latest(read(f"actions/runs/{run_id}")):
            print("A newer run replaced this one.")
            return
        for job in missing:
            print(f"{job['name']}: starting again, {attempt} of {RETRIES}.", flush=True)
            gh(f"actions/jobs/{job['id']}/rerun", "--method", "POST")
        # The run still reads as completed for a moment after the request.
        time.sleep(POLL_SECONDS)
        while read(f"actions/runs/{run_id}")["status"] != "completed":
            time.sleep(POLL_SECONDS)
    if missing_mac(jobs_of(run_id)):
        print("::warning::No macOS runner was free. Start the job again by hand.")


def self_test():
    def job(name, conclusion, steps=1):
        return {"name": name, "conclusion": conclusion, "steps": [{}] * steps}

    linux = job("Linux x86_64 / OIIO 3.2.1", "success")
    broken = job("Linux x86_64 / OIIO 3.2.1", "failure")
    passed = job("macOS arm64 / OIIO 3.2.1", "success")
    skipped = job("macOS arm64 / OIIO 3.2.1", "skipped", 0)
    failed = job("macOS arm64 / OIIO 3.2.1", "failure")
    timed_out = job("macOS arm64 / OIIO 3.2.1", "cancelled")
    absent = job("macOS arm64 / OIIO 3.2.1", "cancelled", 0)

    for jobs, expected in [
        ([linux, passed], []),
        ([linux, skipped], []),
        ([linux, failed], []),
        ([linux, timed_out], []),
        ([linux, absent], [absent]),
        ([broken, absent], []),
    ]:
        assert missing_mac(jobs) == expected, jobs

    def needs(**results):
        return {name: {"result": value} for name, value in results.items()}

    for given, jobs, expected in [
        (needs(linux="success", macos="success"), [linux, passed], ([], False)),
        (needs(linux="success", macos="skipped"), [linux, skipped], ([], False)),
        (needs(linux="success", macos="abandoned"), [linux, absent], ([], True)),
        (needs(linux="success", macos="cancelled"), [linux, absent], ([], True)),
        (
            needs(linux="success", macos="cancelled"),
            [linux, timed_out],
            (["macos: cancelled"], False),
        ),
        (
            needs(linux="success", macos="failure"),
            [linux, failed],
            (["macos: failure"], False),
        ),
        (
            needs(linux="failure", macos="abandoned"),
            [broken, absent],
            (["linux: failure"], True),
        ),
        (needs(linux="skipped"), [], (["linux: skipped"], False)),
        (needs(linux="cancelled"), [], (["linux: cancelled"], False)),
    ]:
        assert judge(given, jobs) == expected, given
    print("self-test passed")


if __name__ == "__main__":
    command = sys.argv[1] if len(sys.argv) == 2 else ""
    if command == "result":
        sys.exit(result())
    elif command == "retry":
        try:
            retry()
        except subprocess.CalledProcessError as error:
            # The run shows on its own that macOS is missing. An error here
            # would mark the default branch instead, where this runs.
            print(f"::warning::Could not start the macOS job again: {error}")
    elif command == "--self-test":
        self_test()
    else:
        sys.exit(__doc__)
