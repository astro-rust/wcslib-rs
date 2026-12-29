#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 2 ]]; then
    printf 'Usage: %s WCSLIB_8_10_ARCHIVE_OR_GIT_CHECKOUT OUTPUT_DIR\n' "$0" >&2
    exit 2
fi

for tool in cargo emcc emar emranlib git make node pkg-config rustc rustup; do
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

input="$1"
if [[ -d "$input" ]]; then
    input="$(cd -- "$input" && pwd -P)"
elif [[ -f "$input" ]]; then
    input="$(cd -- "$(dirname -- "$input")" && pwd -P)/$(basename -- "$input")"
else
    printf 'WCSLIB source is missing: %s\n' "$input" >&2
    exit 1
fi

mkdir -p "$2"
output="$(cd -- "$2" && pwd -P)"
cargo_target="${CARGO_TARGET_DIR:-"$output/cargo-emscripten"}"
mkdir -p "$cargo_target"
CARGO_TARGET_DIR="$(cd -- "$cargo_target" && pwd -P)"
export CARGO_TARGET_DIR
for directory in "$output" "$CARGO_TARGET_DIR"; do
    case "$directory/" in
        "$repo/"*|"$input/"*)
            printf 'Choose an output directory outside the source trees: %s\n' "$directory" >&2
            exit 1 ;;
    esac
done

work="$(mktemp -d "$output/wcs-browser.XXXXXX")"
source="$work/source"
prefix="$work/prefix"
browser="$work/browser"
mkdir -p "$source" "$browser"
printf 'Build files and logs: %s\n' "$work"
emcc --version
rustc --version
node --version

if [[ -d "$input" ]]; then
    git -C "$input" archive v8.10 | tar -xf - -C "$source"
else
    tar -xf "$input" -C "$source"
fi
shopt -s nullglob
if [[ ! -f "$source/configure" ]]; then
    configure=("$source"/*/configure)
    if (( ${#configure[@]} != 1 )); then
        printf 'Expected one WCSLIB source tree in %s\n' "$input" >&2
        exit 1
    fi
    source="$(dirname -- "${configure[0]}")"
fi

# The parsers and the final link must agree on setjmp/longjmp.
export EMCC_CFLAGS="${EMCC_CFLAGS:+$EMCC_CFLAGS }-sSUPPORT_LONGJMP=wasm"
(
    cd -- "$source"
    # WCSLIB 8.10's config.sub accepts this host name. emcc selects the ABI.
    CC=emcc LD=emcc AR=emar RANLIB=emranlib CFLAGS=-O2 \
        ./configure --host=wasm32-unknown-none --prefix="$prefix" \
        --disable-shared --disable-fortran --disable-flex \
        --without-cfitsio --without-pgplot
    make -C C -j"${WCS_WASM_JOBS:-2}" install AR=emar ARFLAGS= RANLIB=emranlib
    mkdir -p "$prefix/lib/pkgconfig"
    install -m 644 wcslib.pc "$prefix/lib/pkgconfig/wcslib.pc"
    install -m 644 wcsconfig.h "$prefix/include/wcslib/wcsconfig.h"
) 2>&1 | tee "$work/wcslib.log"

export PKG_CONFIG_ALLOW_CROSS_wasm32_unknown_emscripten=1
export PKG_CONFIG_PATH_wasm32_unknown_emscripten=
export PKG_CONFIG_LIBDIR_wasm32_unknown_emscripten="$prefix/lib/pkgconfig"
export PKG_CONFIG_SYSROOT_DIR_wasm32_unknown_emscripten=/
export CC_wasm32_unknown_emscripten=emcc
export AR_wasm32_unknown_emscripten=emar
export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_LINKER=emcc
PKG_CONFIG_PATH= PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig" PKG_CONFIG_SYSROOT_DIR=/ \
    pkg-config --exact-version=8.10 wcslib
test -s "$prefix/lib/libwcs.a"

(
    cd -- "$repo"
    cargo rustc --locked --release --jobs "${WCS_WASM_JOBS:-2}" --target "$target" \
        --example browser_smoke -- -C link-arg=-sSTACK_SIZE=1048576 \
        -C link-arg=-sENVIRONMENT=web,node
) 2>&1 | tee "$work/rust.log"

artifacts="$CARGO_TARGET_DIR/$target/release/examples"
# The launcher may refer to a Wasm filename with Cargo's build hash.
wasm=("$artifacts"/browser_smoke*.wasm)
if (( ${#wasm[@]} == 0 )); then
    printf 'Missing Wasm output under %s\n' "$artifacts" >&2
    exit 1
fi
cp "$artifacts/browser_smoke.js" "${wasm[@]}" "$browser/"
cp "$repo/examples/browser_smoke.html" "$browser/index.html"
node "$browser/browser_smoke.js" | tee "$work/node.log"
grep -Fqx 'PASS: WCSLIB TAN round trip (1025 coordinates) and SIN row status' "$work/node.log"
printf 'Static WCSLIB prefix: %s\n' "$prefix"
printf 'Serve over loopback: python3 -m http.server 8765 --bind 127.0.0.1 --directory %q\n' "$browser"
