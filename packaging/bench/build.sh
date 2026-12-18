#!/usr/bin/env bash
# Builds the benchmark packages in the containers: the game with a starter for `--bench-suite`.
#   target/bench/open-pod-bench-linux-x86_64.tar.gz     open-pod-bench/benchmark.sh
#   target/bench/open-pod-bench-windows-x86_64.zip      open-pod-bench/benchmark.bat
# Not a release: for measuring other machines.
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
WORKSPACE=$(cd "$HERE/../.." && pwd)
BUILT=$WORKSPACE/target/container
OUT=$WORKSPACE/target/bench
NAME=open-pod-bench

"$HERE/../container.sh" linux
"$HERE/../container.sh" windows

rm -rf "$OUT"
mkdir -p "$OUT/linux" "$OUT/windows"

cp -r "$BUILT/linux/open-pod" "$OUT/linux/$NAME"
install -m 755 "$HERE/benchmark.sh" "$OUT/linux/$NAME/"
tar -czf "$OUT/$NAME-linux-x86_64.tar.gz" --owner=0 --group=0 -C "$OUT/linux" "$NAME"

cp -r "$BUILT/windows/open-pod" "$OUT/windows/$NAME"
# cmd.exe wants CRLF.
sed 's/$/\r/' "$HERE/benchmark.bat" > "$OUT/windows/$NAME/benchmark.bat"
(cd "$OUT/windows" && python3 -m zipfile -c "$OUT/$NAME-windows-x86_64.zip" "$NAME")

echo "built $OUT/$NAME-linux-x86_64.tar.gz, $OUT/$NAME-windows-x86_64.zip"
