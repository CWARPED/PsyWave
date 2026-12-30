#!/usr/bin/env bash
# Essai sans déranger : écran virtuel + sortie audio virtuelle et muette.
# outils-essai.sh LARGEUR HAUTEUR SECONDES DOSSIER "morceau" [options PsyWave...]
set -u
cd "$(dirname "$0")"
W=$1 H=$2 S=$3 D=$4 A=$5; shift 5
mkdir -p "$D"
# Réglages à part : un essai ne touche jamais à ceux de l'utilisateur.
export PSYWAVE_REGLAGES=${PSYWAVE_REGLAGES:-$PWD/$D/reglages.txt}
SINK=psywave_essai_$$
MOD=$(pactl load-module module-null-sink sink_name=$SINK sink_properties=device.description=PsyWaveEssai)
if [ -n "$A" ]; then
  ffmpeg -v error -stream_loop -1 -i "$A" -t $((S + 20)) -f f32le -ac 2 -ar 48000 - |
    pw-cat -p --raw --format f32 --channels 2 --rate 48000 --latency 1024 --target $SINK - &
  PLAY=$!
fi
kwin_wayland --virtual --width "$W" --height "$H" --socket psywave-$$ --no-lockscreen --no-global-shortcuts \
  --exit-with-session "$PWD/target/release/psywave --sortie $SINK --duree $S --mesures $D/mesures.csv $*" >"$D/journal.txt" 2>&1
echo "fin : code $?"
[ -n "${PLAY:-}" ] && kill $PLAY 2>/dev/null
pactl unload-module "$MOD"
grep -vE '^(kwin|qt\.|QML|No backend)' "$D/journal.txt" | tail -15
