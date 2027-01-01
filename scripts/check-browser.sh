#!/usr/bin/env bash
# Build a browser page and run its example and the Rust tests in Node.
# Usage: bash scripts/check-browser.sh EXTERNAL_OUTPUT_DIR
# Needs Emscripten, Node and the Rust target wasm32-unknown-emscripten.
# Only the optional command to serve the page uses uv.
set -euo pipefail

if [[ $# != 1 ]]; then
    printf 'Usage: %s EXTERNAL_OUTPUT_DIR\n' "$0" >&2
    exit 2
fi

for tool in cargo emcc emar node rustc rustup; do
    if ! command -v "$tool" >/dev/null; then
        printf 'Required tool is missing: %s\n' "$tool" >&2
        exit 1
    fi
done

repo="$(cd -- "$(dirname -- "$0")/.." && pwd -P)"
target=wasm32-unknown-emscripten
if ! rustup target list --installed | grep -Fx "$target" >/dev/null; then
    printf 'Install the Rust target: rustup target add %s\n' "$target" >&2
    exit 1
fi

mkdir -p "$1"
output="$(cd -- "$1" && pwd -P)"
cargo_target="${CARGO_TARGET_DIR:-"$output/cargo-emscripten"}"
mkdir -p "$cargo_target"
CARGO_TARGET_DIR="$(cd -- "$cargo_target" && pwd -P)"
export CARGO_TARGET_DIR
for directory in "$output" "$CARGO_TARGET_DIR"; do
    case "$directory/" in
        "$repo/"*)
            printf 'Choose an output directory outside the source tree: %s\n' "$directory" >&2
            exit 1 ;;
    esac
done

work="$(mktemp -d "$output/wcs-browser.XXXXXX")"
browser="$work/browser"
mkdir "$browser"
printf 'Build files and logs: %s\n' "$work"
emcc --version
rustc --version
node --version

# The bundled Flex scanners and the final link must agree on setjmp/longjmp.
export EMCC_CFLAGS="${EMCC_CFLAGS:+$EMCC_CFLAGS }-sSUPPORT_LONGJMP=wasm"
export CC_wasm32_unknown_emscripten=emcc
export AR_wasm32_unknown_emscripten=emar
export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_LINKER=emcc
(
    cd -- "$repo"
    cargo rustc --locked --release --jobs "${WCS_WASM_JOBS:-2}" --target "$target" \
        --example browser_smoke -- -C link-arg=-sSTACK_SIZE=1048576 \
        -C link-arg=-sENVIRONMENT=web,node
) 2>&1 | tee "$work/rust.log"

artifacts="$CARGO_TARGET_DIR/$target/release/examples"
# The launcher may refer to a Wasm filename with Cargo's build hash.
shopt -s nullglob
wasm=("$artifacts"/browser_smoke*.wasm)
if (( ${#wasm[@]} == 0 )); then
    printf 'Missing Wasm output under %s\n' "$artifacts" >&2
    exit 1
fi
cp "$artifacts/browser_smoke.js" "${wasm[@]}" "$browser/"
cp "$repo/examples/browser_smoke.html" "$browser/index.html"
node "$browser/browser_smoke.js" | tee "$work/node.log"
grep -Fqx 'PASS: WCSLIB TAN round trip (1025 coordinates), SIN row status and alternate A' "$work/node.log"

# The tests read WCSLIB's test files, and the target has no threads.
(
    cd -- "$repo"
    export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_RUNNER=node
    export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_RUSTFLAGS="-C link-arg=-sSTACK_SIZE=1048576 -C link-arg=-sNODERAWFS=1"
    cargo test --locked --release --jobs "${WCS_WASM_JOBS:-2}" --target "$target" \
        --lib --tests -- --test-threads=1 \
        --skip five_axes_match_the_matrix_and_close \
        --skip separate_handles_can_be_constructed_and_used_on_separate_threads
) 2>&1 | tee "$work/tests.log"
printf 'To view the example, run this command and open http://127.0.0.1:8765/\n'
printf 'uv run python -m http.server 8765 --bind 127.0.0.1 --directory %q\n' "$browser"
