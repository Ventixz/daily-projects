"""Runs the tests on all processor cores. The slow file is split up, one process per test."""

import os
import subprocess
import sys
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
ENV = {**os.environ, "OPENBLAS_NUM_THREADS": "1", "OMP_NUM_THREADS": "1"}     # one thread per process is enough


def names(suite):
    for item in suite:
        yield from names(item) if isinstance(item, unittest.TestSuite) else [item.id()]


def run(job):
    done = subprocess.run([sys.executable, "-m", "unittest", *job], cwd=HERE, env=ENV, text=True, capture_output=True)
    return job, done.returncode, done.stderr


def main():
    found = list(names(unittest.defaultTestLoader.discover(HERE)))
    slow = [[n] for n in found if n.startswith("test_stitch.")]
    files = dict.fromkeys(n.split(".")[0] for n in found)
    quick = [[n for n in found if n.startswith(f + ".")] for f in files if f != "test_stitch"]
    failed = False
    with ThreadPoolExecutor(os.cpu_count()) as pool:
        for job, code, output in pool.map(run, slow + quick):
            if code:
                failed = True
                print(output)
    print(f"{len(found)} tests,", "FAILED" if failed else "all passed")
    return failed


if __name__ == "__main__":
    sys.exit(main())
