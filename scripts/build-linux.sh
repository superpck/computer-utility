#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != "Linux" ]]; then
    echo "This script must be run on Linux." >&2
    exit 1
fi

repo_root="$(cd -- "$(dirname -- "$0")/.." && pwd)"
cd "$repo_root"

cargo build --release
echo "Build complete: $repo_root/target/release/pk-computer-utility"
