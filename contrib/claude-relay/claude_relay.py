#!/usr/bin/env python3
"""Relais local entre NeoMind et l'API Anthropic (Claude Sonnet 5.5 et Haiku 5.5).

NeoMind 1.5.0 écrit ses requêtes au format des modèles Claude 4.5 : réflexion à
budget fixe (`thinking: {type: enabled, budget_tokens}`), réflexion désactivée
(`thinking: {type: disabled}`), `temperature` / `top_p` à des valeurs autres que
celles par défaut, outil forcé (`tool_choice` `any` ou `tool`). Claude Sonnet 5.5
et Claude Haiku 5.5 refusent ces réglages (erreur 400). Le relais les corrige
avant de transmettre la requête à l'API, sans toucher au reste :

- les deux modèles : `temperature`, `top_p`, `top_k` retirés ; réflexion à budget
  fixe remplacée par la réflexion adaptative, avec un niveau d'effort déduit du
  budget ; dernier message « assistant » (préremplissage) retiré ;
- Sonnet 5.5 : réflexion désactivée remplacée par `between_tools` (son réglage
  sans réflexion) ; outil forcé remplacé par `auto` ; repli côté serveur en cas
  de refus (`fallbacks: "default"`), sauf si RELAY_SONNET_FALLBACKS=0 ;
- Haiku 5.5 : réflexion désactivée et outil forcé acceptés tels quels.

Les autres modèles passent sans modification.

Sécurité : le relais n'écoute que sur la boucle locale. NeoMind s'y authentifie
avec un jeton local (en-tête `x-api-key`), que le relais remplace par la vraie clé
Anthropic : NeoMind ne détient jamais la clé. Les deux secrets sont lus dans le
dossier des identifiants systemd (`LoadCredential=`). Le journal ne contient ni
le contenu des requêtes ni les secrets : une ligne par appel (modèle, corrections,
statut, jetons, coût estimé).

Bibliothèque standard de Python uniquement (3.11 ou plus).
"""

from __future__ import annotations

import hmac
import http.client
import http.server
import json
import os
import socket
import ssl
import sys
import threading
import time
from datetime import datetime, timezone
from urllib.parse import urlsplit

DEFAULT_UPSTREAM = "https://api.anthropic.com"
DEFAULT_VERSION = "2023-06-01"
FALLBACK_BETA = "server-side-fallback-2026-07-01"
MAX_BODY = 32 * 1024 * 1024  # limite de taille d'une requête de l'API
UPSTREAM_TIMEOUT = 600  # secondes, par opération réseau (réflexion longue)

SAMPLING = ("temperature", "top_p", "top_k")

# Corrections par modèle. Un modèle absent passe sans modification.
#   disabled : que faire de `thinking: {type: disabled}` ("between_tools" ou "keep")
#   forced_tool_choice : le modèle accepte-t-il `tool_choice` `any` / `tool` ?
#   fallbacks : ajouter le repli côté serveur en cas de refus
MODEL_RULES = {
    "claude-sonnet-5-5": {"disabled": "between_tools", "forced_tool_choice": False, "fallbacks": True},
    "claude-haiku-5-5": {"disabled": "keep", "forced_tool_choice": True, "fallbacks": False},
}

# Prix en dollars par million de jetons (entrée, sortie), API Anthropic, 15/12/2026.
# Haiku 5.5 : tarif plus élevé quand l'invite dépasse 100 000 jetons.
PRICES = {
    "claude-sonnet-5-5": {"in": 2.00, "out": 10.00},
    "claude-haiku-5-5": {"in": 0.10, "out": 0.50, "long_in": 0.50, "long_out": 2.50, "long_from": 100_000},
}

PASS_RESPONSE_HEADERS_SKIP = {
    "connection", "keep-alive", "transfer-encoding", "content-length", "proxy-connection",
    "upgrade", "trailer", "te", "date", "server", "set-cookie",
}


def log(msg: str) -> None:
    print(msg, file=sys.stderr, flush=True)


def effort_for_budget(budget: int) -> str:
    """Niveau d'effort équivalent au budget de réflexion demandé par NeoMind."""
    if budget <= 4096:
        return "low"
    if budget <= 16384:
        return "medium"
    return "high"


def rewrite(body: dict, *, sonnet_fallbacks: bool = True, count_tokens: bool = False) -> tuple[dict, list[str], bool]:
    """Corrige une requête Messages pour le modèle visé.

    Renvoie (corps corrigé, liste des corrections, ajouter l'en-tête bêta du repli).
    """
    rules = MODEL_RULES.get(body.get("model"))
    if rules is None:
        return body, [], False
    notes: list[str] = []

    for key in SAMPLING:
        if key in body:
            del body[key]
            notes.append(f"-{key}")

    thinking_off = False
    thinking = body.get("thinking")
    if isinstance(thinking, dict):
        kind = thinking.get("type")
        if kind == "enabled":
            body["thinking"] = {"type": "adaptive"}
            config = body.get("output_config")
            if not isinstance(config, dict):
                config = {}
                body["output_config"] = config
            if "effort" in config:
                notes.append("thinking:enabled->adaptive")
            else:
                try:
                    budget = int(thinking.get("budget_tokens") or 0)
                except (TypeError, ValueError):
                    budget = 0
                config["effort"] = effort_for_budget(budget)
                notes.append(f"thinking:enabled->adaptive(effort={config['effort']})")
        elif kind == "disabled":
            thinking_off = True
            if rules["disabled"] == "between_tools":
                body["thinking"] = {"type": "between_tools"}
                notes.append("thinking:disabled->between_tools")

    if thinking_off:
        config = body.get("output_config")
        if isinstance(config, dict) and config.get("effort") in ("xhigh", "max"):
            config["effort"] = "high"
            notes.append("effort->high")

    choice = body.get("tool_choice")
    if not rules["forced_tool_choice"] and isinstance(choice, dict) and choice.get("type") in ("any", "tool"):
        new_choice = {"type": "auto"}
        if "disable_parallel_tool_use" in choice:
            new_choice["disable_parallel_tool_use"] = choice["disable_parallel_tool_use"]
        body["tool_choice"] = new_choice
        notes.append(f"tool_choice:{choice.get('type')}->auto")

    messages = body.get("messages")
    if isinstance(messages, list):
        dropped = 0
        while messages and isinstance(messages[-1], dict) and messages[-1].get("role") == "assistant":
            messages.pop()
            dropped += 1
        if dropped:
            notes.append(f"-prefill({dropped})")

    add_beta = False
    if rules["fallbacks"] and sonnet_fallbacks and not count_tokens and "fallbacks" not in body:
        body["fallbacks"] = "default"
        add_beta = True
        notes.append("fallbacks=default")

    return body, notes, add_beta


def estimate_cost(model: str | None, usage: dict) -> float | None:
    price = PRICES.get(model or "")
    if price is None or not usage:
        return None
    inp = int(usage.get("input_tokens") or 0)
    out = int(usage.get("output_tokens") or 0)
    cache_write = int(usage.get("cache_creation_input_tokens") or 0)
    cache_read = int(usage.get("cache_read_input_tokens") or 0)
    p_in, p_out = price["in"], price["out"]
    if "long_from" in price and inp + cache_write + cache_read > price["long_from"]:
        p_in, p_out = price["long_in"], price["long_out"]
    return (inp * p_in + cache_write * p_in * 1.25 + cache_read * p_in * 0.1 + out * p_out) / 1_000_000


class Ledger:
    """Cumul du coût estimé par jour (UTC), pour le journal."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._day = ""
        self._total = 0.0

    def add(self, cost: float | None) -> float:
        today = datetime.now(timezone.utc).strftime("%Y-%m-%d")
        with self._lock:
            if today != self._day:
                self._day, self._total = today, 0.0
            if cost:
                self._total += cost
            return self._total


class SseUsage:
    """Lit au passage les événements SSE pour noter l'usage et le motif d'arrêt."""

    def __init__(self) -> None:
        self._buf = b""
        self.usage: dict = {}
        self.stop_reason: str | None = None
        self.error: str | None = None

    def feed(self, chunk: bytes) -> None:
        self._buf += chunk
        while b"\n" in self._buf:
            line, self._buf = self._buf.split(b"\n", 1)
            line = line.strip()
            if not line.startswith(b"data:"):
                continue
            try:
                event = json.loads(line[5:].strip())
            except ValueError:
                continue
            kind = event.get("type")
            if kind == "message_start":
                self.usage.update((event.get("message") or {}).get("usage") or {})
            elif kind == "message_delta":
                self.usage.update(event.get("usage") or {})
                self.stop_reason = (event.get("delta") or {}).get("stop_reason") or self.stop_reason
            elif kind == "error":
                self.error = ((event.get("error") or {}).get("type")) or "error"


class Relay:
    def __init__(self, upstream: str, api_key: str, local_token: str, sonnet_fallbacks: bool) -> None:
        parts = urlsplit(upstream)
        if parts.scheme not in ("https", "http") or not parts.hostname:
            raise ValueError(f"RELAY_UPSTREAM invalide : {upstream!r}")
        self.scheme = parts.scheme
        self.host = parts.hostname
        self.port = parts.port or (443 if parts.scheme == "https" else 80)
        self.api_key = api_key
        self.local_token = local_token.encode()
        self.sonnet_fallbacks = sonnet_fallbacks
        self.ssl_context = ssl.create_default_context() if parts.scheme == "https" else None
        self.ledger = Ledger()

    def connection(self) -> http.client.HTTPConnection:
        if self.scheme == "https":
            return http.client.HTTPSConnection(self.host, self.port, timeout=UPSTREAM_TIMEOUT, context=self.ssl_context)
        return http.client.HTTPConnection(self.host, self.port, timeout=UPSTREAM_TIMEOUT)

    def authorized(self, presented: str | None) -> bool:
        if not presented:
            return False
        return hmac.compare_digest(presented.encode(), self.local_token)


class Handler(http.server.BaseHTTPRequestHandler):
    server_version = "claude-relay/1"
    sys_version = ""
    relay: Relay  # posé par make_server

    def log_message(self, format: str, *args) -> None:  # noqa: A002 - signature imposée
        pass  # une ligne par appel est écrite par _finish_log

    def _error(self, status: int, kind: str, message: str) -> None:
        payload = json.dumps({"type": "error", "error": {"type": kind, "message": f"relais : {message}"}}).encode()
        self.send_response(status)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def _route(self, method: str) -> str | None:
        path = self.path.split("?", 1)[0]
        if method == "POST" and path in ("/v1/messages", "/v1/messages/count_tokens"):
            return path
        if method == "GET" and (path == "/v1/models" or path.startswith("/v1/models/")):
            return self.path
        return None

    def do_GET(self) -> None:  # noqa: N802
        self._handle("GET")

    def do_POST(self) -> None:  # noqa: N802
        self._handle("POST")

    def _handle(self, method: str) -> None:
        started = time.monotonic()
        relay = self.relay
        path = self._route(method)
        if path is None:
            self._error(404, "not_found_error", f"chemin non relayé : {method} {self.path.split('?', 1)[0]}")
            return
        if not relay.authorized(self.headers.get("x-api-key")):
            self._error(401, "authentication_error", "jeton local absent ou invalide")
            log(f"{method} {path} refusé : jeton local invalide")
            return

        body_bytes = b""
        model = None
        notes: list[str] = []
        add_beta = False
        wants_stream = False
        if method == "POST":
            try:
                length = int(self.headers.get("content-length") or 0)
            except ValueError:
                length = -1
            if length < 0 or length > MAX_BODY:
                self._error(413, "request_too_large", "taille de requête invalide ou trop grande")
                return
            raw = self.rfile.read(length)
            try:
                body = json.loads(raw)
            except ValueError:
                self._error(400, "invalid_request_error", "corps JSON illisible")
                return
            if not isinstance(body, dict):
                self._error(400, "invalid_request_error", "le corps doit être un objet JSON")
                return
            model = body.get("model")
            body, notes, add_beta = rewrite(
                body, sonnet_fallbacks=relay.sonnet_fallbacks, count_tokens=path.endswith("count_tokens")
            )
            wants_stream = body.get("stream") is True
            body_bytes = json.dumps(body, ensure_ascii=False, separators=(",", ":")).encode()

        headers = {
            "x-api-key": relay.api_key,
            "anthropic-version": self.headers.get("anthropic-version") or DEFAULT_VERSION,
            "accept": self.headers.get("accept") or "application/json",
            "user-agent": "claude-relay/1",
        }
        betas = [b.strip() for b in (self.headers.get("anthropic-beta") or "").split(",") if b.strip()]
        if add_beta and FALLBACK_BETA not in betas:
            betas.append(FALLBACK_BETA)
        if betas:
            headers["anthropic-beta"] = ",".join(betas)
        if method == "POST":
            headers["content-type"] = "application/json"

        conn = relay.connection()
        status = 0
        usage: dict = {}
        stop_reason = None
        error_kind = None
        try:
            try:
                conn.request(method, path, body=body_bytes if method == "POST" else None, headers=headers)
                resp = conn.getresponse()
            except (OSError, http.client.HTTPException) as exc:
                self._error(502, "api_error", f"API Anthropic injoignable ({type(exc).__name__})")
                status = 502
                error_kind = type(exc).__name__
                return
            status = resp.status
            streaming = wants_stream and status == 200 and (resp.getheader("content-type") or "").startswith(
                "text/event-stream"
            )
            self.send_response(status)
            for name, value in resp.getheaders():
                if name.lower() not in PASS_RESPONSE_HEADERS_SKIP:
                    self.send_header(name, value)
            if streaming:
                self.send_header("cache-control", "no-cache")
                self.end_headers()
                sse = SseUsage()
                try:
                    while True:
                        chunk = resp.read1(65536)
                        if not chunk:
                            break
                        sse.feed(chunk)
                        self.wfile.write(chunk)
                        self.wfile.flush()
                except (BrokenPipeError, ConnectionResetError):
                    error_kind = "client_parti"
                usage, stop_reason = sse.usage, sse.stop_reason
                error_kind = error_kind or sse.error
            else:
                data = resp.read()
                self.send_header("content-length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)
                if method == "POST":
                    try:
                        parsed = json.loads(data)
                        usage = parsed.get("usage") or {}
                        stop_reason = parsed.get("stop_reason")
                        if parsed.get("type") == "error":
                            error_kind = (parsed.get("error") or {}).get("type")
                    except ValueError:
                        pass
        except (BrokenPipeError, ConnectionResetError):
            error_kind = error_kind or "client_parti"
        finally:
            conn.close()
            self._finish_log(method, path, model, wants_stream, notes, status, usage, stop_reason, error_kind, started)

    def _finish_log(self, method, path, model, stream, notes, status, usage, stop_reason, error_kind, started) -> None:
        cost = estimate_cost(model, usage) if status == 200 else None
        day_total = self.relay.ledger.add(cost)
        parts = [f"{method} {path.split('?', 1)[0]}", f"status={status}"]
        if model:
            parts.append(f"model={model}")
        if method == "POST":
            parts.append(f"stream={'1' if stream else '0'}")
        if notes:
            parts.append("corrections=" + ",".join(notes))
        if usage:
            parts.append(
                "jetons in={} out={} cache_w={} cache_r={}".format(
                    usage.get("input_tokens", 0),
                    usage.get("output_tokens", 0),
                    usage.get("cache_creation_input_tokens", 0) or 0,
                    usage.get("cache_read_input_tokens", 0) or 0,
                )
            )
        if stop_reason:
            parts.append(f"stop={stop_reason}")
        if error_kind:
            parts.append(f"erreur={error_kind}")
        if cost is not None:
            parts.append(f"cout=${cost:.5f} jour=${day_total:.4f}")
        parts.append(f"{time.monotonic() - started:.2f}s")
        log(" ".join(parts))


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 32


def read_secret(name: str) -> str:
    """Lit un secret dans le dossier des identifiants systemd, ou via RELAY_<NOM>_FILE (essais)."""
    env_file = os.environ.get(f"RELAY_{name.upper().replace('-', '_')}_FILE")
    if env_file:
        path = env_file
    else:
        cred_dir = os.environ.get("CREDENTIALS_DIRECTORY")
        if not cred_dir:
            raise SystemExit(f"secret {name!r} introuvable : ni CREDENTIALS_DIRECTORY ni RELAY_*_FILE")
        path = os.path.join(cred_dir, name)
    with open(path, encoding="utf-8") as fh:
        value = fh.read().strip()
    if not value:
        raise SystemExit(f"secret {name!r} vide")
    return value


def make_server(listen: str, port: int, relay: Relay) -> Server:
    handler = type("BoundHandler", (Handler,), {"relay": relay})
    family = socket.AF_INET6 if ":" in listen else socket.AF_INET
    Server.address_family = family
    return Server((listen, port), handler)


def main() -> None:
    listen = os.environ.get("RELAY_LISTEN", "127.0.0.1")
    port = int(os.environ.get("RELAY_PORT", "8791"))
    if listen not in ("127.0.0.1", "::1", "localhost") and os.environ.get("RELAY_ALLOW_NON_LOOPBACK") != "1":
        raise SystemExit(f"RELAY_LISTEN={listen!r} refusé : le relais n'écoute que sur la boucle locale")
    upstream = os.environ.get("RELAY_UPSTREAM", DEFAULT_UPSTREAM)
    sonnet_fallbacks = os.environ.get("RELAY_SONNET_FALLBACKS", "1") != "0"
    relay = Relay(upstream, read_secret("anthropic-key"), read_secret("local-token"), sonnet_fallbacks)
    server = make_server(listen, port, relay)
    log(
        f"relais prêt sur {listen}:{port} vers {upstream} ; modèles corrigés : {', '.join(MODEL_RULES)} ; "
        f"repli Sonnet : {'oui' if sonnet_fallbacks else 'non'}"
    )
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
