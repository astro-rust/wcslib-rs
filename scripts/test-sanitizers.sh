#!/usr/bin/env bash
# Run the tests with the C code under AddressSanitizer and UndefinedBehaviorSanitizer.
# Usage: bash scripts/test-sanitizers.sh [arguments of cargo test]
# Needs Clang on Linux or macOS. Leaks are found on Linux only.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

host="$(rustc -vV | sed -n 's/^host: //p')"
sanitizers=-fsanitize=address,undefined,float-cast-overflow
leaks=1
if [[ "$(uname)" == Darwin ]]; then
    leaks=0
fi

# Clang adds the sanitizer runtime only together with the default libraries.
link="-C linker=clang -C default-linker-libraries=yes -C link-arg=$sanitizers"
export CC=clang
export CFLAGS="$sanitizers -fno-sanitize-recover=all -fno-omit-frame-pointer -ftrivial-auto-var-init=pattern -g -O1"
export RUSTFLAGS="$link" RUSTDOCFLAGS="$link"
export ASAN_OPTIONS="detect_leaks=$leaks:detect_stack_use_after_return=1"
export UBSAN_OPTIONS="halt_on_error=1:print_stacktrace=1"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}/sanitizers"

# With a target, the flags do not apply to the build scripts.
cargo test --locked --workspace --target "$host" "$@"
