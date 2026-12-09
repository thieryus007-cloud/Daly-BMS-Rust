#!/usr/bin/env python3
"""Serveur HTTP OTA des climatiseurs Toshiba (Shorai-3x) — Pi5, port 8099.

Sert les fichiers de /srv/ota/toshiba en GET, avec deux réglages que
`python3 -m http.server` n'a pas :

* MSS TCP bridé (`--mss`, 128 o par défaut) : avec le firmware d'origine
  (économie d'énergie WiFi par défaut), l'ESP32 perdait la plupart des
  trames de plus de ~500 o ; l'OTA tombait à ~300 o/s puis échouait
  (délai de lecture HTTP). Avec un MSS de 128 o, 1,18 Mo passent en
  ~2 min 15 s (mesuré le 09/12/2026).
* tampon d'envoi réduit : la progression journalisée correspond à ce que
  l'ESP32 a réellement reçu, pas au remplissage du tampon du Pi5.

Journal : une ligne par requête, puis tous les 128 Kio, puis fin/erreur.
"""
import argparse
import http.server
import os
import socket
import time

p = argparse.ArgumentParser()
p.add_argument("--port", type=int, default=8099)
p.add_argument("--dir", default="/srv/ota/toshiba")
p.add_argument("--mss", type=int, default=128)
args = p.parse_args()


def log(msg):
    print(time.strftime("%H:%M:%S"), msg, flush=True)


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def server_bind(self):
        self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        if args.mss > 0:
            self.socket.setsockopt(socket.IPPROTO_TCP, socket.TCP_MAXSEG, args.mss)
        self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_SNDBUF, 8192)
        super().server_bind()


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        name = os.path.basename(self.path.split("?")[0])
        path = os.path.join(args.dir, name)
        peer = self.client_address[0]
        if not name or not os.path.isfile(path):
            log(f"{peer} GET {self.path} -> 404")
            self.send_error(404)
            return
        size = os.path.getsize(path)
        log(f"{peer} GET {name} ({size} o, MSS {args.mss})")
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", str(size))
        self.send_header("Connection", "close")
        self.end_headers()
        sent, t0, nxt = 0, time.time(), 131072
        try:
            with open(path, "rb") as f:
                while True:
                    chunk = f.read(4096)
                    if not chunk:
                        break
                    self.wfile.write(chunk)
                    sent += len(chunk)
                    if sent >= nxt:
                        log(f"{peer} {name} : {sent}/{size} o ({time.time() - t0:.0f} s)")
                        nxt += 131072
            log(f"{peer} {name} : FIN {sent} o en {time.time() - t0:.1f} s")
        except (BrokenPipeError, ConnectionResetError, TimeoutError) as e:
            log(f"{peer} {name} : interrompu à {sent}/{size} o ({type(e).__name__})")

    def log_message(self, *a):
        pass


log(f"serveur OTA prêt : port {args.port}, dossier {args.dir}, MSS {args.mss}")
Server(("0.0.0.0", args.port), Handler).serve_forever()
