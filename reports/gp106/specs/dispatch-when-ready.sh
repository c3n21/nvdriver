#!/usr/bin/env bash
# Starts the queued GP106 workers when their provider limits reset, so the work continues without the
# orchestrator session. pi (ChatGPT Plus) resets ~03:32, antigravity ~03:53 (2026-12-06).
# usage: reports/gp106/specs/dispatch-when-ready.sh  (run in the background; logs to $LOG)
set -u
O=/home/zhifan/.config/orca/linux-orca-cli-shim/orca
RUN=run_a881bda784bc
REPO=id:17157c90-36a8-49c2-9adb-000ec5c3cb07
DIR=$(cd "$(dirname "$0")" && pwd)
LOG=${LOG:-$DIR/../../../.git/gp106-dispatch.log}
start() { # agent name spec
    echo "$(date '+%F %T') start $1 $2" >>"$LOG"
    "$O" orchestration worker-start --environment local --run "$RUN" --spec-file "$DIR/$3" --agent "$1" \
        --worktree new-top-level --repo "$REPO" --name "$2" --base-branch gp106/dev >>"$LOG" 2>&1
}
wait_until() { local t; t=$(date -d "today $1" +%s); local now; now=$(date +%s); [ "$t" -gt "$now" ] && sleep $((t - now)); }
wait_until 03:32
start pi gp106-m7b-builder-2 T-M7B.md
start pi gp106-m2g2-heap-split T-M2G2.md
wait_until 03:53
start antigravity gp106-m5b4-pmgr-parity T-M5B4.md
start antigravity gp106-m9e-display-trace T-M9E.md
start antigravity gp106-m9d-wiring-2 T-M9D.md
echo "$(date '+%F %T') done" >>"$LOG"
