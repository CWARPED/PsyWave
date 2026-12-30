#!/bin/sh
# Installe PsyWave pour l'utilisateur courant, sans droits administrateur.
# « ./installer.sh --retirer » le désinstalle.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
bin=$HOME/.local/bin/psywave
menu=$data/applications/psywave.desktop
icon=$data/icons/hicolor/256x256/apps/psywave.png
if [ "${1:-}" = "--retirer" ]; then
  rm -f "$bin" "$menu" "$icon"
  echo "PsyWave est retiré."
  exit 0
fi
install -Dm755 "$here/psywave" "$bin"
install -Dm644 "$here/psywave-256.png" "$icon"
install -d "$(dirname "$menu")"
sed "s|^Exec=.*|Exec=\"$bin\"|" "$here/psywave.desktop" > "$menu"
command -v pw-record >/dev/null || echo "Attention : pw-record (PipeWire) est introuvable, PsyWave n'entendra pas la musique."
echo "PsyWave est installé : cherchez-le dans le menu des applications."
