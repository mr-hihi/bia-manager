#!/usr/bin/env bash
set -euo pipefail
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
cd "$(dirname "$0")/.."

TARGET=x86_64-pc-windows-gnullvm
EXE_NAME=bia-manager.exe
OUT_DIR=dist/windows
EXPECTED_FORMAT=coff-x86-64

if [ ! -f crates/web/dist/index.html ]; then
  echo "crates/web/dist/index.html is missing: run scripts/build-web.sh on macOS, then copy crates/web/dist here" >&2
  exit 1
fi

rustup target add "$TARGET"
cargo build --release -p bia-server --target "$TARGET"

mkdir -p "$OUT_DIR"
cp "${CARGO_TARGET_DIR:-target}/$TARGET/release/$EXE_NAME" "$OUT_DIR/$EXE_NAME"
cargo pkgid -p bia-server | sed 's/.*[#@]//' > "$OUT_DIR/version.txt"
ls -l "$OUT_DIR/$EXE_NAME"

llvm-objdump -f "$OUT_DIR/$EXE_NAME"
format=$(llvm-objdump -f "$OUT_DIR/$EXE_NAME" | awk '/file format/ { print $NF }')
if [ "$format" != "$EXPECTED_FORMAT" ]; then
  echo "Unexpected file format $format, expected $EXPECTED_FORMAT" >&2
  exit 1
fi

llvm-objdump -p "$OUT_DIR/$EXE_NAME" | awk '/DLL Name:/ { print "DLL Name: " $3 }'
runtime_dlls=$(llvm-objdump -p "$OUT_DIR/$EXE_NAME" | awk 'tolower($3) ~ /^(libunwind|libc\+\+|libwinpthread|libgcc)/ && /DLL Name:/ { print $3 }')
if [ -n "$runtime_dlls" ]; then
  echo "The exe needs runtime DLLs that Windows does not have:" >&2
  echo "$runtime_dlls" >&2
  exit 1
fi
