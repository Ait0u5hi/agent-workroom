#!/usr/bin/env python3
"""The whole flow, driven through the real `workroom start` and real bubblewrap sandboxes, with a stand-in agent
(fake_claude.py) in place of the `claude` program. No model, no network, no sign-in.

It walks what a person does, through the HTTP API: add a project, make a task, start the agent, answer a permission
request and a question, send a follow-up, read the diff, merge; two tasks at once;
stop; kill the program and start it again; resume. After each part it reads what is on disk (the project folder, the
worktrees, the processes, the record) and not only what the API says.

usage: flow.py WORKROOM [--keep] [--jobs N] [--only PART|walk]     exit 0 = every check held; the last line is the count
       --jobs N runs the later parts N - 1 at a time beside the first walk, each in a process and a Workroom of its own.
       `workroom-fence` must lie beside WORKROOM.
"""
import os, pathlib, shutil, signal, subprocess, sys, tempfile, time

# Each part is a file of its own beside this one (flow_PART.py, the first walk in flow_walk.py); what they share,
# the check count with it, is in flowlib.py. The folder of this file is where they are found, also under `python3 -P`.
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import flowlib
from flowlib import failed, new_repo, processes_of, report, Workroom, WORKROOM
from flow_walk import flow
from flow_adding import adding
from flow_harder import harder
from flow_renewal import renewal
from flow_account_limits import account_limits
from flow_account_fallback import account_fallback
from flow_quiet_turns import quiet_turns
from flow_accounts import accounts
from flow_orgs import orgs
from flow_workflows import workflows
from flow_workflow_actions import workflow_actions
from flow_restart_sweeps import restart_sweeps
from flow_intake import intake
from flow_step_options import step_options
from flow_review_example import review_example
from flow_local_models import local_models
from flow_budgets import budgets
from flow_mcp_tools import mcp_tools
from flow_api_keys import api_keys
from flow_acp_flow import acp_flow
from flow_hermes_flow import hermes_flow
from flow_messages import messages
from flow_prompt_files import prompt_files
from flow_workflow_edges import workflow_edges
from flow_org_edges import org_edges
from flow_workflow_examples import workflow_examples
from flow_team_chat import team_chat
from flow_agent_switch import agent_switch
from flow_notices import notices
from flow_news import news
from flow_tidy import tidy
from flow_health import health
from flow_backups import backups
from flow_live_stream import live_stream
from flow_base_remote import base_remote
from flow_past_task import past_task
from flow_attachments import attachments
from flow_after_finish import after_finish
from flow_git_view import git_view
from flow_goals import goals
from flow_warm_turns import warm_turns
from flow_links import links
from flow_https import https
from flow_requests import requests


def main():
    # Not under the checkout, where a unix socket's path can get too long, and not under /tmp, which the sandbox replaces.
    base = pathlib.Path(tempfile.mkdtemp(prefix="workroom-flow-", dir="/var/tmp")).resolve()
    home, repo = base / "h", new_repo(base / "repo")
    h = Workroom(home)
    others = []
    # `--only NAME` runs one part alone, for whoever is working on it: one of the later parts, or `walk`, the first
    # walk with the adding part that goes on from it.
    only = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
    try:
        if only and only != "walk":
            globals()[only](base, others)
            return report(base)
        jobs = int(sys.argv[sys.argv.index("--jobs") + 1]) if "--jobs" in sys.argv else 1
        parts = [] if only else LATER
        beside = in_parallel(parts, jobs - 1) if jobs > 1 else None
        h.start()
        flow(h, home, repo)
        adding(h, base, home, repo)
        if beside is not None:
            for part in beside:
                part.result()
        else:
            for part in parts:
                globals()[part](base, others)
    finally:
        for one in [h] + others:
            if one.proc and one.proc.poll() is None:
                one.kill(signal.SIGTERM)
        left = processes_of(base)
        for pid, _ in left:
            try: os.kill(pid, signal.SIGKILL)
            except OSError: pass
        if "--keep" in sys.argv:
            print(f"kept: {base}")
        else:
            shutil.rmtree(base, ignore_errors=True)
    return report(base)


# The parts after the first walk. Each starts a Workroom of its own, so each can also run alone (`--only NAME`).
LATER = ["harder", "renewal", "account_limits", "account_fallback", "quiet_turns", "accounts", "orgs", "workflows", "workflow_actions", "restart_sweeps", "intake", "step_options", "review_example",
         "local_models", "budgets", "mcp_tools", "api_keys", "acp_flow", "hermes_flow", "messages", "prompt_files",
         "workflow_edges", "org_edges", "workflow_examples", "team_chat", "agent_switch", "notices", "news", "tidy", "health", "backups", "live_stream", "base_remote", "past_task",
         "attachments", "after_finish", "git_view", "goals", "links", "https", "requests", "warm_turns"]
# The slowest parts, started first when they run side by side.
SLOWEST = ["harder", "step_options", "messages", "intake"]


def in_parallel(parts, jobs):
    """Run `parts`, `jobs` at a time, each as its own `flow.py WORKROOM --only PART` beside the first walk, which goes on
    in this process. Each part's lines are printed whole when it ends, and its checks are counted here. Returns one
    future for each part."""
    import concurrent.futures, threading
    lock = threading.Lock()
    order = [p for p in SLOWEST if p in parts] + [p for p in parts if p not in SLOWEST]
    extra = ["--keep"] if "--keep" in sys.argv else []

    def one(part):
        began = time.time()
        r = subprocess.run([sys.executable, __file__, WORKROOM, "--only", part, *extra], capture_output=True, text=True)
        lines = r.stdout.splitlines()
        with lock:
            print(f"---- {part} ({time.time() - began:.0f} s)\n" + r.stdout + r.stderr, end="", flush=True)
            flowlib.checks += sum(1 for line in lines if line.startswith(("ok     ", "FAILED ")))
            failed.extend(f"{part}: {line[7:]}" for line in lines if line.startswith("FAILED "))
            if r.returncode != 0 and not any(line.startswith("FAILED ") for line in lines):
                failed.append(f"{part}: ended with exit code {r.returncode} before any check failed")

    pool = concurrent.futures.ThreadPoolExecutor(jobs)
    futures = [pool.submit(one, p) for p in order]
    pool.shutdown(wait=False)
    return futures


if __name__ == "__main__":
    sys.exit(main())
