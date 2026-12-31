#!/usr/bin/env bash
# Construit les paquets Linux et Windows dans dist/, sans rien installer sur le système.
# Il faut : podman, cargo-xwin, cargo-about, zip, lld-link + llvm-rc et minisign (brew install llvm lld minisign).
# La clé qui signe les mises à jour reste sur ce PC, hors du dépôt et jamais sur GitHub. Perdue,
# les versions installées ne pourraient plus se mettre à jour seules : en garder une copie.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PATH:/home/linuxbrew/.linuxbrew/bin"
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
CARGO=${CARGO_HOME:-$HOME/.cargo} RUSTUP=${RUSTUP_HOME:-$HOME/.rustup}
CLE=${PSYWAVE_CLE:-$HOME/.config/psywave-signature/psywave.key}
[ -r "$CLE" ] || { echo "Clé de signature absente : $CLE" >&2; exit 1; }
OUT=$PWD/dist TMP=$PWD/target/paquets
rm -rf "$OUT" "$TMP"; mkdir -p "$OUT" "$TMP"
# Chemins personnels retirés des binaires.
# Ces programmes-là savent se mettre à jour (voir src/update.rs).
export PSYWAVE_PAQUET=1
REMAP="--remap-path-prefix=$HOME=/build --remap-path-prefix=$(realpath "$HOME")=/build --remap-path-prefix=$PWD=/psywave"

cargo about generate -c packaging/about.toml packaging/licences.hbs -o "$TMP/LICENCES-TIERCES.txt"

# Linux : compilé sur Ubuntu 22.04, pour marcher aussi sur des distributions plus anciennes.
podman build -q -t psywave-build - <<'E'
FROM docker.io/library/ubuntu:22.04
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev ca-certificates
E
podman run --rm --security-opt label=disable -v "$PWD:$PWD" -v "$CARGO:$CARGO" -v "$RUSTUP:$RUSTUP:ro" -w "$PWD" \
  -e CARGO_HOME="$CARGO" -e RUSTUP_HOME="$RUSTUP" -e CARGO_TARGET_DIR="$PWD/target/ubuntu" -e RUSTFLAGS="$REMAP" -e PSYWAVE_PAQUET=1 \
  psywave-build "$CARGO/bin/cargo" build --locked --profile dist --bin psywave
BIN=target/ubuntu/dist/psywave

propre() {
  if grep -aqF -e "$HOME/" -e "$(realpath "$HOME")/" "$1"; then
    echo "Chemins personnels dans $1 : paquet refusé." >&2
    exit 1
  fi
}
propre "$BIN"

D=$TMP/PsyWave-$V-linux-x86_64; mkdir -p "$D"
cp "$BIN" packaging/linux/{psywave.desktop,psywave-256.png,installer.sh} packaging/LISEZMOI.txt LICENSE "$TMP/LICENCES-TIERCES.txt" "$D"
tar -C "$TMP" --owner=0 --group=0 -czf "$OUT/PsyWave-$V-linux-x86_64.tar.gz" "$(basename "$D")"

A=$TMP/AppDir; mkdir -p "$A/usr/bin" "$A/usr/share/doc/psywave"
cp "$BIN" "$A/usr/bin/"; cp packaging/linux/psywave.desktop "$A/"
cp packaging/linux/psywave-256.png "$A/psywave.png"; ln -s psywave.png "$A/.DirIcon"; ln -s usr/bin/psywave "$A/AppRun"
cp LICENSE "$TMP/LICENCES-TIERCES.txt" "$A/usr/share/doc/psywave/"
TOOL=target/appimagetool
[ -x $TOOL ] || { curl -fsSL -o $TOOL https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage; chmod +x $TOOL; }
ARCH=x86_64 $TOOL --appimage-extract-and-run --no-appstream "$A" "$OUT/PsyWave-$V-x86_64.AppImage"

# Windows : bibliothèques de base intégrées à l'exe, rien à installer.
# CL : options ajoutées au compilateur C (clang-cl), pour y retirer aussi les chemins.
export CL="/clang:-ffile-prefix-map=$HOME=/build /clang:-ffile-prefix-map=$(realpath "$HOME")=/build"
RUSTFLAGS="-C target-feature=+crt-static -A linker-messages $REMAP" cargo xwin build --locked --profile dist --bin psywave --target x86_64-pc-windows-msvc
propre target/x86_64-pc-windows-msvc/dist/psywave.exe
W=$TMP/PsyWave-$V-windows-x64; mkdir -p "$W"
cp target/x86_64-pc-windows-msvc/dist/psywave.exe "$W/PsyWave.exe"
crlf() { sed 's/\r$//; s/$/\r/' "$1" > "$W/$2"; }
crlf packaging/LISEZMOI.txt LISEZMOI.txt; crlf LICENSE LICENSE.txt; crlf "$TMP/LICENCES-TIERCES.txt" LICENCES-TIERCES.txt
(cd "$TMP" && zip -qr "$OUT/PsyWave-$V-windows-x64.zip" "$(basename "$W")")
(cd "$OUT" && sha256sum PsyWave-* > SHA256SUMS.txt)
minisign -S -s "$CLE" -m "$OUT/SHA256SUMS.txt" -t "PsyWave $V"
# La clé publique embarquée dans l'appli doit accepter cette signature.
minisign -V -q -p packaging/psywave.pub -m "$OUT/SHA256SUMS.txt" || { echo "Signature refusée par packaging/psywave.pub." >&2; exit 1; }
ls -la "$OUT"
