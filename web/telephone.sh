#!/usr/bin/env bash
# Ouvre web/dist aux appareils du même réseau (téléphone, tablette). Ctrl+C pour arrêter.
# En HTTPS, sinon le navigateur refuse le micro et l'analyse du son. Certificat maison :
# le téléphone affiche un avertissement la première fois.
set -euo pipefail
cd "$(dirname "$0")"
PORT=${PORT:-8791}
IP=${IP:-$(ip -4 -o addr show scope global | awk '$2 ~ /^(wl|en|eth)/ {sub("/.*", "", $4); print $4; exit}')}
[ -n "$IP" ] || { echo "Pas de réseau local trouvé." >&2; exit 1; }
D=${XDG_CACHE_HOME:-$HOME/.cache}/psywave-web
mkdir -p "$D"
if [ ! -s "$D/$IP.pem" ]; then
  (umask 077; openssl req -x509 -newkey rsa:2048 -nodes -days 365 -subj "/CN=PsyWave" \
    -addext "subjectAltName=IP:$IP" -keyout "$D/$IP.key" -out "$D/$IP.pem" 2>/dev/null)
fi
echo "PsyWave : https://$IP:$PORT"
exec python3 - "$IP" "$PORT" "$D/$IP" <<'PY'
import functools, http.server, ssl, sys
ip, port, cert = sys.argv[1:]
class Page(http.server.SimpleHTTPRequestHandler):
    timeout = 60
    def end_headers(self):
        self.send_header("Cache-Control", "no-cache")
        super().end_headers()
s = http.server.ThreadingHTTPServer((ip, int(port)), functools.partial(Page, directory="dist"))
c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
c.load_cert_chain(cert + ".pem", cert + ".key")
# Négociation dans le fil de chaque visiteur : un appareil lent ne bloque pas les autres.
s.socket = c.wrap_socket(s.socket, server_side=True, do_handshake_on_connect=False)
s.serve_forever()
PY
