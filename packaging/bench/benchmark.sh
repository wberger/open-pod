#!/bin/sh
# Runs every benchmark of open-pod into benchmark-results/ beside this file; result.txt there is
# the one to send. Needs the game's DATA folder beside this file, or: ./benchmark.sh /path/to/DATA
HERE=$(cd "$(dirname "$0")" && pwd)
exec "$HERE/open-pod" ${1:+--data "$1"} --bench-suite "$HERE/benchmark-results"
