#!/usr/bin/env bash
# Construit la version navigateur dans web/dist. « ./construire.sh --servir » l'ouvre en local.
# Il faut : rustup target add wasm32-unknown-unknown, wasm-bindgen-cli (même version que Cargo.lock) et cargo-about.
set -euo pipefail
cd "$(dirname "$0")/.."
PORT=${PORT:-8790}
export RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$(realpath "$HOME")=/build --remap-path-prefix=$PWD=/psywave"
cargo build --locked --profile web -p psywave-web --target wasm32-unknown-unknown
rm -rf web/dist; mkdir -p web/dist
wasm-bindgen --target web --no-typescript --out-dir web/dist target/wasm32-unknown-unknown/web/psywave_web.wasm
cp web/page/* web/dist/
cp packaging/linux/psywave-256.png web/dist/icone.png
cargo about generate --manifest-path web/Cargo.toml --target wasm32-unknown-unknown -c packaging/about.toml packaging/licences.hbs -o web/dist/licences.txt
if grep -aqF -e "$HOME/" -e "$(realpath "$HOME")/" -r web/dist; then
  echo "Chemins personnels dans web/dist : refusé." >&2
  exit 1
fi
echo "web/dist : $(du -h web/dist/psywave_web_bg.wasm | cut -f1), $(gzip -9c web/dist/psywave_web_bg.wasm | wc -c | numfmt --to=iec) une fois compressé"
if [ "${1:-}" = "--servir" ]; then
  echo "PsyWave : http://localhost:$PORT   (Ctrl+C pour arrêter)"
  exec python3 -m http.server "$PORT" --bind 127.0.0.1 --directory web/dist
fi
