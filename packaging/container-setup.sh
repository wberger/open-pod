#!/usr/bin/env bash
# Run once in each image: ./container-setup.sh RUST_VERSION [apt packages...]
# The common tools, the given packages, Kitware's CMake (raylib wants 3.25; Ubuntu 22.04 has 3.22)
# and Rust in /opt.
set -euo pipefail

RUST_VERSION=$1
shift
CMAKE_VERSION=3.31.6

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends \
    build-essential pkg-config curl ca-certificates xz-utils file zip clang libclang-dev "$@"
rm -rf /var/lib/apt/lists/*

curl -fL "https://github.com/Kitware/CMake/releases/download/v$CMAKE_VERSION/cmake-$CMAKE_VERSION-linux-x86_64.tar.gz" \
    | tar -xz -C /opt
ln -s "/opt/cmake-$CMAKE_VERSION-linux-x86_64/bin/cmake" /usr/local/bin/cmake

curl -fsSL https://sh.rustup.rs | CARGO_HOME=/opt/cargo sh -s -- -y --no-modify-path \
    --profile minimal --default-toolchain "$RUST_VERSION"
