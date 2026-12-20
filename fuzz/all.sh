#!/bin/sh
# Runs every fuzz target for some seconds, 600 if not given, and fails if one
# of them found something. What it found lies in fuzz/artifacts.
#
#   cargo build && python3 -I fuzz/begin.py && sh fuzz/all.sh 60
cd "$(dirname "$0")/.." || exit 1
seconds=${1:-600}
failed=0
for file in fuzz/fuzz_targets/*.rs; do
    target=$(basename "$file" .rs)
    echo "== $target"
    cargo +"${NIGHTLY:-nightly}" fuzz run "$target" -- \
        "-max_total_time=$seconds" -max_len=65536 -timeout=25 \
        -rss_limit_mb=3000 -verbosity=0 || failed=1
done
exit "$failed"
