#!/usr/bin/env bash
# Build a portable Linux x86-64 archive after compiling the release binary.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"
source scripts/dev-env.sh
cargo build --locked --release -p bm-desktop --bin briskmic
version="0.1.0"
stage="$root/dist/briskmic-$version-linux-x86_64"
rm -rf "$stage"
PREFIX="$stage" BRISKMIC_BINARY="$root/target/release/briskmic" bash packaging/linux/install.sh
install -Dm644 docs/USER-GUIDE.md "$stage/share/doc/briskmic/USER-GUIDE.md"
install -Dm644 LICENSE "$stage/share/doc/briskmic/LICENSE"
tar -C "$root/dist" -czf "$root/dist/briskmic-$version-linux-x86_64.tar.gz" "briskmic-$version-linux-x86_64"
sha256sum "$root/dist/briskmic-$version-linux-x86_64.tar.gz" > "$root/dist/briskmic-$version-linux-x86_64.tar.gz.sha256"
echo "Артефакт: $root/dist/briskmic-$version-linux-x86_64.tar.gz"
