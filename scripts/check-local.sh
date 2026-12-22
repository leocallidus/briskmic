#!/usr/bin/env bash
# No-device checks. Logs contain no serial numbers, addresses, codes or keys.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
source scripts/dev-env.sh
logs="$root/.tools/logs"
mkdir -p "$logs"
run() {
    local name="$1"
    shift
    echo "== $name =="
    "$@" 2>&1 | tee "$logs/local-$name.log"
}
runfmt() { cargo fmt --all -- --check; }

runfmt
run clippy-host cargo clippy --locked --workspace --exclude bm-android --all-targets -- -D warnings
run clippy-jni cargo clippy --locked -p bm-android --target aarch64-linux-android -- -D warnings
run tests cargo test --locked --workspace --exclude bm-android
run desktop-debug cargo build --locked -p bm-desktop
run desktop-release cargo build --locked --release -p bm-desktop
(
    cd apps/android || exit 1
    ./gradlew --no-daemon :app:testDebugUnitTest :app:lintDebug :app:assembleDebug :app:assembleRelease 2>&1 \
        | tee "$logs/local-gradle.log"
)
runfmt
echo "PASS · no-device checks"
