#!/usr/bin/env python3
"""Run commands side by side, a few at a time, and print each one's output whole, under its own heading, when it ends.

Each command is one argument, split as a shell would split it (no shell runs it). The exit code is 0 when every command
ended with 0; otherwise the failed ones are listed at the end and the exit code is 1.

usage: side_by_side.py [--jobs N] COMMAND...
"""
import concurrent.futures, shlex, subprocess, sys, threading, time


def main(argv):
    jobs = 4
    if argv[:1] == ["--jobs"]:
        jobs, argv = max(1, int(argv[1])), argv[2:]
    if not argv:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    lock = threading.Lock()

    def one(command):
        began = time.time()
        r = subprocess.run(shlex.split(command), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        with lock:
            print(f"---- {command} ({time.time() - began:.0f} s, exit code {r.returncode})\n{r.stdout}", end="", flush=True)
        return command, r.returncode

    with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
        ended = list(pool.map(one, argv))
    failed = [c for c, code in ended if code != 0]
    for c in failed:
        print(f"side_by_side: FAILED {c}", file=sys.stderr)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
