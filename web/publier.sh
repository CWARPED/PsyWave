#!/usr/bin/env bash
# Construit la version navigateur et la met en ligne : https://cwarped.github.io/PsyWave/
# La branche gh-pages ne contient que la page construite, sans historique.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -z "$(git status --porcelain)" ] || { echo "Des changements ne sont pas enregistrés." >&2; exit 1; }
git fetch -q origin main
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || { echo "Poussez d'abord main : la page renvoie à ce code source." >&2; exit 1; }
web/construire.sh
V=$(git rev-parse --short HEAD) URL=$(git remote get-url origin)
D=$(mktemp -d); trap 'rm -rf "$D"' EXIT
cp -r web/dist/. "$D"; touch "$D/.nojekyll"
git -C "$D" init -q -b gh-pages
git -C "$D" config user.name "$(git config user.name)"
git -C "$D" config user.email "$(git config user.email)"
git -C "$D" add -A
git -C "$D" commit -qm "Page construite depuis $V"
git -C "$D" push -qf "$URL" gh-pages
echo "En ligne d'ici une minute ou deux : https://cwarped.github.io/PsyWave/"
