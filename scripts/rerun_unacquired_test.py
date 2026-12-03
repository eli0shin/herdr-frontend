#!/usr/bin/env python3
"""Tests for scripts/rerun-unacquired, in place of trying its workflow, which can't run on a PR:
what it decides for each fixture in scripts/fixtures/rerun-unacquired (the jobs API's and the
annotations API's JSON, real runs' or built from them, each saying which), and how it re-runs,
waits and stops.
`just test` runs it."""

import copy
import importlib.machinery
import importlib.util
import json
import subprocess
import sys
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
FIXTURES = SCRIPTS / "fixtures" / "rerun-unacquired"

# Loading the script would leave a __pycache__ in scripts/.
sys.dont_write_bytecode = True
_loader = importlib.machinery.SourceFileLoader(
    "rerun_unacquired", str(SCRIPTS / "rerun-unacquired")
)
_spec = importlib.util.spec_from_loader("rerun_unacquired", _loader)
rerun = importlib.util.module_from_spec(_spec)
_loader.exec_module(rerun)


def fixture(name):
    return json.loads((FIXTURES / f"{name}.json").read_text())


class Fixtures(unittest.TestCase):
    def test_each_fixture(self):
        names = sorted(FIXTURES.glob("*.json"))
        self.assertGreater(len(names), 0)
        for path in names:
            with self.subTest(path.stem):
                f = json.loads(path.read_text())
                p = rerun.plan(f["run"], f["jobs"]["jobs"], f["annotations"], f["newest_run_id"])
                self.assertEqual(p.action, f["expect"]["action"], p.reason)
                self.assertEqual([job["name"] for job in p.jobs], f["expect"]["jobs"])
                self.assertIn(f["expect"]["reason"], p.reason)


class FakeGitHub:
    """A run whose attempts are fixtures: a re-run starts the next, done on the second look."""

    def __init__(self, attempts, newest_run_id=None, refuse_after=None):
        # attempts: one fixture per attempt, the first being the event's.
        self.attempts = attempts
        self.attempt = 1
        self.running = False
        self.newest = newest_run_id
        self.refuse_after = refuse_after
        self.calls = []

    def _fixture(self):
        return self.attempts[min(self.attempt, len(self.attempts)) - 1]

    def run(self, run_id):
        if self.running:
            # The first look after a re-run sees it running; the next sees it done.
            self.running = False
            return {**self._fixture()["run"], "run_attempt": self.attempt, "status": "in_progress"}
        return {**self._fixture()["run"], "run_attempt": self.attempt, "status": "completed"}

    def jobs(self, run_id, attempt):
        assert attempt == self.attempt
        return self._fixture()["jobs"]["jobs"]

    def annotations(self, job_id):
        self.calls.append(("annotations", job_id))
        return self._fixture()["annotations"].get(str(job_id), [])

    def newest_run_id(self, run):
        return self.newest or run["id"]

    def _rerun(self):
        self.attempt += 1
        self.running = True

    def rerun_failed(self, run_id):
        self.calls.append(("rerun_failed", run_id))
        self._rerun()

    def rerun_job(self, job_id):
        if (
            self.refuse_after is not None
            and len([c for c in self.calls if c[0] == "rerun_job"]) >= self.refuse_after
        ):
            raise subprocess.CalledProcessError(1, "gh", stderr="This workflow is already running")
        self.calls.append(("rerun_job", job_id))
        if not self.running:
            self._rerun()


def succeeded(f):
    """The fixture's run with every job passed, as a re-run that got its runner."""
    f = copy.deepcopy(f)
    for job in f["jobs"]["jobs"]:
        if job["conclusion"] != "skipped":
            job.update(
                conclusion="success",
                runner_id=1,
                runner_name="GitHub Actions 1",
                steps=[{"name": "x"}],
            )
    f["annotations"] = {}
    return f


class Handle(unittest.TestCase):
    def go(self, gh, attempt=1, ticks=None):
        out, sleeps = [], []
        clock = iter(ticks) if ticks else None
        status = rerun.handle(
            gh,
            gh.attempts[0]["run"]["id"],
            attempt,
            sleep=sleeps.append,
            clock=(lambda: next(clock)) if clock else (lambda: 0),
            out=out.append,
        )
        return status, "\n".join(out), sleeps

    def reruns(self, gh):
        return [c for c in gh.calls if c[0] != "annotations"]

    def test_reruns_twice_then_leaves_it(self):
        f = fixture("main-ci-macos-unacquired")
        gh = FakeGitHub([f, f, f])
        status, out, sleeps = self.go(gh)
        self.assertEqual(status, 0)
        self.assertEqual(self.reruns(gh), [("rerun_failed", f["run"]["id"])] * 2)
        self.assertEqual(gh.attempt, 3)
        self.assertIn("Started attempt 2", out)
        self.assertIn("Started attempt 3", out)
        # It waited for attempt 2, and not for attempt 3, which nothing re-runs.
        self.assertEqual(len(sleeps), 2)

    def test_stops_once_a_rerun_gets_its_runner(self):
        f = fixture("release-ios-unacquired")
        gh = FakeGitHub([f, succeeded(f)])
        status, out, _ = self.go(gh)
        self.assertEqual(status, 0)
        self.assertEqual(self.reruns(gh), [("rerun_failed", f["run"]["id"])])
        self.assertIn("Nothing re-run: no job was cancelled for never getting a runner", out)

    def test_third_attempt_is_left(self):
        f = fixture("release-ios-unacquired-second-time")
        gh = FakeGitHub([f, f, f])
        gh.attempt = 3
        status, out, _ = self.go(gh, attempt=3)
        self.assertEqual((status, self.reruns(gh)), (0, []))
        self.assertIn("re-run 2 times already", out)

    def test_a_newer_attempt_is_left_to_its_own_event(self):
        f = fixture("main-ci-macos-unacquired")
        gh = FakeGitHub([f, f])
        gh.attempt = 2
        status, out, _ = self.go(gh, attempt=1)
        self.assertEqual((status, gh.calls), (0, []))
        self.assertIn("isn't its latest", out)

    def test_nothing_to_do_reads_no_annotations_of_jobs_that_ran(self):
        f = fixture("main-ci-macos-failed")
        gh = FakeGitHub([f])
        status, out, _ = self.go(gh)
        self.assertEqual((status, gh.calls), (0, []))
        self.assertIn("Nothing re-run", out)

    def test_only_the_unacquired_job_beside_a_failure(self):
        f = fixture("ci-unacquired-and-a-real-failure")
        gh = FakeGitHub([f, f, f])
        macos = next(j["id"] for j in f["jobs"]["jobs"] if j["name"] == "macos")
        status, out, _ = self.go(gh)
        self.assertEqual(status, 0)
        self.assertEqual(self.reruns(gh), [("rerun_job", macos)] * 2)
        self.assertIn("`check` (failure) stays as it was", out)

    def test_a_refused_second_job_fails_after_the_summary(self):
        f = fixture("ci-unacquired-and-a-real-failure")
        f = copy.deepcopy(f)
        e2e = next(j for j in f["jobs"]["jobs"] if j["name"] == "e2e (linux)")
        macos = next(j for j in f["jobs"]["jobs"] if j["name"] == "macos")
        e2e.update({k: macos[k] for k in ("conclusion", "runner_id", "runner_name", "steps")})
        f["annotations"][str(e2e["id"])] = f["annotations"][str(macos["id"])]
        gh = FakeGitHub([f], refuse_after=1)
        status, out, _ = self.go(gh)
        self.assertEqual(status, 1)
        self.assertEqual(self.reruns(gh), [("rerun_job", macos["id"])])
        self.assertIn("`e2e (linux)` wasn't re-run: This workflow is already running", out)

    def test_a_newer_run_is_left_alone(self):
        f = fixture("main-ci-macos-unacquired")
        gh = FakeGitHub([f], newest_run_id=f["run"]["id"] + 1)
        status, out, _ = self.go(gh)
        self.assertEqual((status, self.reruns(gh)), (0, []))
        self.assertIn("a newer ci run on main started since", out)

    def test_gives_up_waiting(self):
        f = fixture("main-ci-macos-unacquired")
        gh = FakeGitHub([f, f])
        gh.run = lambda run_id: {
            **f["run"],
            "run_attempt": gh.attempt,
            "status": "in_progress" if gh.attempt == 2 else "completed",
        }
        status, out, sleeps = self.go(gh, ticks=[0, rerun.WAIT_SECONDS + 1])
        self.assertEqual(status, 0)
        self.assertEqual(len(sleeps), 1)
        self.assertIn("Stopped waiting for attempt 2", out)


if __name__ == "__main__":
    unittest.main()
