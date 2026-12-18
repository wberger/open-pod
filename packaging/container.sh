#!/usr/bin/env bash
# Builds a package in its container: ./container.sh linux|windows
#   linux   → target/container/linux/open-pod-x86_64.AppImage, open-pod-linux-x86_64.tar.gz
#   windows → target/container/windows/open-pod-windows-x86_64.zip
# Needs podman or docker. The image is built once; the workspace is mounted, not copied.
set -euo pipefail

PLATFORM=${1:?usage: container.sh linux|windows}
case $PLATFORM in
    linux | windows) ;;
    *) echo "unknown platform: $PLATFORM" >&2; exit 2 ;;
esac

HERE=$(cd "$(dirname "$0")" && pwd)
WORKSPACE=$(cd "$HERE/.." && pwd)
IMAGE=open-pod-build-$PLATFORM
# The mounted workspace may lack its repository: a submodule's is its parent's.
COMMIT=$(git -C "$WORKSPACE" describe --always --dirty --exclude '*' 2>/dev/null || echo unknown)
CACHE=target/container

if command -v podman >/dev/null; then
    ENGINE=podman
    USER_ARGS=(--userns=keep-id)
else
    ENGINE=docker
    USER_ARGS=(--user "$(id -u):$(id -g)")
fi

"$ENGINE" build -t "$IMAGE" --target "$PLATFORM" -f "$HERE/Containerfile" "$HERE"

# Owned by the caller; the registry kept between runs, the output apart from the host's builds.
mkdir -p "$WORKSPACE/$CACHE/cargo-home" "$WORKSPACE/$CACHE/$PLATFORM"
"$ENGINE" run --rm "${USER_ARGS[@]}" \
    -v "$WORKSPACE:/work" \
    -e HOME=/tmp \
    -e OPEN_POD_COMMIT="$COMMIT" \
    -e CARGO_HOME=/work/$CACHE/cargo-home \
    -e OPEN_POD_PACKAGE_OUT=/work/$CACHE/$PLATFORM \
    -e GITHUB_REPOSITORY="${GITHUB_REPOSITORY:-}" \
    "$IMAGE"
