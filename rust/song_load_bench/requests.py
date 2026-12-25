#!/usr/bin/env python3
"""Counts the file requests of one refresh in each scenario, with strace, as a table."""

import re
import subprocess
import sys
import tempfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor

LEVELS = 100
VERSIONS = ["original", "raine", "async"]
SCENARIOS = ["first_start", "later_start", "nothing_new", "one_new", "one_changed", "one_folder"]
KINDS = {
    "statx": "stat", "newfstatat": "stat", "fstat": "stat", "openat": "open",
    "getdents64": "list", "read": "read", "pread64": "read",
}


def count(program, version, scenario):
    with tempfile.NamedTemporaryFile("r") as log:
        command = ["strace", "-f", "-y", "-e", "trace=" + ",".join(KINDS), "-o", log.name]
        ran = subprocess.run([*command, program, version, scenario, str(LEVELS)],
                             check=True, capture_output=True, text=True)
        if "unsupported" in ran.stdout:
            return None
        counts, is_inside = Counter(), False
        for line in log:
            if "/bench-begin" in line:
                is_inside = True
            elif "/bench-end" in line:
                break
            elif is_inside and "/songs" in line and "resumed>" not in line:
                if call := re.match(r"\d+ +(\w+)\(", line):
                    counts[KINDS[call[1]]] += 1
        return counts


def main():
    program = sys.argv[1]
    jobs = [(scenario, version) for scenario in SCENARIOS for version in VERSIONS]
    with ThreadPoolExecutor(4) as pool:
        results = pool.map(lambda job: count(program, job[1], job[0]), jobs)
    print(f"{LEVELS} levels\n\n| Scenario | Version | stat | open | list | read | total |")
    print("| --- | --- | --- | --- | --- | --- | --- |")
    for (scenario, version), counts in zip(jobs, results):
        cells = ["-"] * 5
        if counts is not None:
            cells = [counts[kind] for kind in ("stat", "open", "list", "read")]
            cells.append(sum(cells))
        print(f"| {scenario} | {version} |", " | ".join(map(str, cells)), "|")


main()
