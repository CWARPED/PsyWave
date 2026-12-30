#!/usr/bin/env bash
# Construit la version navigateur dans web/dist. « ./construire.sh --servir » l'ouvre en local.
# Il faut : rustup target add wasm32-unknown-unknown, et wasm-bindgen-cli (même version que Cargo.lock).
set -euo pipefail
cd "$(dirname "$0")/.."
PORT=${PORT:-8790}
export RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$(realpath "$HOME")=/build --remap-path-prefix=$PWD=/psywave"
cargo build --locked --profile web -p psywave-web --target wasm32-unknown-unknown
rm -rf web/dist; mkdir -p web/dist
wasm-bindgen --target web --no-typescript --out-dir web/dist target/wasm32-unknown-unknown/web/psywave_web.wasm
cp web/page/* web/dist/
echo "web/dist : $(du -h web/dist/psywave_web_bg.wasm | cut -f1), $(gzip -9c web/dist/psywave_web_bg.wasm | wc -c | numfmt --to=iec) une fois compressé"
if [ "${1:-}" = "--servir" ]; then
  echo "PsyWave : http://localhost:$PORT   (Ctrl+C pour arrêter)"
  exec python3 -m http.server "$PORT" --bind 127.0.0.1 --directory web/dist
fi
