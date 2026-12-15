#!/usr/bin/env bash
# Bangun UI Next.js sebagai export statis dan pasang ke shell Tauri v2.
# Route API dipindahkan sementara (export statis tidak mendukung route dinamis;
# di v2 API dilayani engine Rust) lalu dikembalikan — kegagalan apa pun
# mengembalikan kondisi asli lewat trap.
#
# Pakai:  bash tools/build_tauri_ui.sh
set -euo pipefail
cd "$(dirname "$0")/.."

UI_DIR="kilatdm-rs/src-tauri/ui"
OUT="out"
HELD=".api-held-static-build"

if [ -d "$HELD" ]; then
  echo "Error: $HELD tersisa dari build sebelumnya; kembalikan manual dulu." >&2
  exit 1
fi
if [ -d "$OUT" ]; then rm -rf "$OUT"; fi

mv app/api "$HELD"
restore() {
  if [ -d "$HELD" ]; then
    rm -rf app/api
    mv "$HELD" app/api
    echo "(app/api dikembalikan)"
  fi
}
trap restore EXIT

KILATDM_STATIC=1 npx next build

trap - EXIT
restore

rm -rf "$UI_DIR"
mkdir -p "$UI_DIR"
cp -R "$OUT"/* "$UI_DIR"/
rm -rf "$OUT"
echo "UI statis terpasang di $UI_DIR ($(find "$UI_DIR" -type f | wc -l) berkas)"
touch kilatdm-rs/src-tauri/build.rs  # paksa rebuild crate Tauri agar UI baru ikut disematkan
