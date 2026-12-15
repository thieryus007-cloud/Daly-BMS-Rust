"""Essais réels du relais Claude sur le Pi5 (corps au format NeoMind 1.5.0).

Secrets lus dans l'environnement (RELAY_TOKEN, ANTHROPIC_KEY), jamais affichés.
"""
import json
import os
import time
import urllib.error
import urllib.request

RELAY = "http://127.0.0.1:8791/v1/messages"
API = "https://api.anthropic.com/v1/messages"
TOKEN = os.environ["RELAY_TOKEN"]
KEY = os.environ["ANTHROPIC_KEY"]

TOOL = {
    "name": "lire_soc_batterie",
    "description": "Renvoie l'état de charge (SOC, %) du parc de batteries.",
    "input_schema": {"type": "object", "properties": {"pack": {"type": "integer"}}, "required": []},
}
SYSTEM = "Tu es l'assistant de la plateforme NeoMind d'une maison autonome en énergie. Réponds en français, brièvement."


def call(url, key, body):
    data = json.dumps(body).encode()
    req = urllib.request.Request(url, data=data, method="POST", headers={
        "x-api-key": key, "anthropic-version": "2023-06-01", "content-type": "application/json"})
    t0 = time.monotonic()
    try:
        with urllib.request.urlopen(req, timeout=120) as resp:
            raw = resp.read()
            status = resp.status
            ctype = resp.headers.get("content-type", "")
    except urllib.error.HTTPError as err:
        raw, status, ctype = err.read(), err.code, err.headers.get("content-type", "")
    return status, ctype, raw, time.monotonic() - t0


def summarize(name, status, ctype, raw, dt):
    line = f"[{name}] HTTP {status} {dt:.1f}s"
    if ctype.startswith("text/event-stream"):
        text, kinds, stop, usage = "", [], None, {}
        for ln in raw.decode().splitlines():
            if not ln.startswith("data:"):
                continue
            ev = json.loads(ln[5:])
            if ev["type"] == "content_block_start":
                kinds.append(ev["content_block"]["type"])
            elif ev["type"] == "content_block_delta" and ev["delta"]["type"] == "text_delta":
                text += ev["delta"]["text"]
            elif ev["type"] == "message_start":
                usage.update(ev["message"].get("usage") or {})
            elif ev["type"] == "message_delta":
                stop = ev["delta"].get("stop_reason")
                usage.update(ev.get("usage") or {})
        line += f" SSE blocs={kinds} stop={stop} in={usage.get('input_tokens')} out={usage.get('output_tokens')} texte={text.strip()[:80]!r}"
    else:
        try:
            j = json.loads(raw)
        except ValueError:
            return print(line, raw[:200])
        if j.get("type") == "error":
            line += f" ERREUR {j['error']['type']}: {j['error']['message'][:160]}"
        else:
            kinds = [b["type"] for b in j.get("content", [])]
            text = " ".join(b.get("text", "") for b in j.get("content", []) if b["type"] == "text")
            tools = [f"{b['name']}({json.dumps(b['input'])})" for b in j.get("content", []) if b["type"] == "tool_use"]
            u = j.get("usage", {})
            line += f" modele={j.get('model')} blocs={kinds} stop={j.get('stop_reason')} in={u.get('input_tokens')} out={u.get('output_tokens')}"
            if tools:
                line += f" outils={tools}"
            if text:
                line += f" texte={text.strip()[:80]!r}"
    print(line, flush=True)


def body(model, **kw):
    b = {"model": model, "max_tokens": 256, "system": SYSTEM,
         "messages": [{"role": "user", "content": "Réponds seulement par le mot : OK"}], "stream": False}
    b.update(kw)
    return b


tests = [
    ("témoin direct Sonnet 5.5 temperature 0.6", API, KEY,
     body("claude-sonnet-5-5", temperature=0.6, top_p=0.85, thinking={"type": "disabled"})),
    ("témoin direct Haiku 5.5 budget_tokens", API, KEY,
     body("claude-haiku-5-5", max_tokens=16384, thinking={"type": "enabled", "budget_tokens": 10240})),
    ("relais Haiku 5.5 temp 0.1 + disabled", RELAY, TOKEN,
     body("claude-haiku-5-5", temperature=0.1, top_p=0.85, thinking={"type": "disabled"})),
    ("relais Haiku 5.5 budget 10240 stream", RELAY, TOKEN,
     body("claude-haiku-5-5", max_tokens=16384, stream=True, thinking={"type": "enabled", "budget_tokens": 10240},
          messages=[{"role": "user", "content": "En une phrase : pourquoi limiter la tension de charge d'une batterie LiFePO4 ?"}])),
    ("relais Haiku 5.5 outil forcé", RELAY, TOKEN,
     body("claude-haiku-5-5", temperature=0.2, thinking={"type": "disabled"}, tools=[TOOL],
          tool_choice={"type": "tool", "name": "lire_soc_batterie"},
          messages=[{"role": "user", "content": "Quel est le SOC du pack 1 ?"}])),
    ("relais Sonnet 5.5 temp 0.6 + disabled", RELAY, TOKEN,
     body("claude-sonnet-5-5", temperature=0.6, top_p=0.85, thinking={"type": "disabled"})),
    ("relais Sonnet 5.5 budget 10240 stream", RELAY, TOKEN,
     body("claude-sonnet-5-5", max_tokens=16384, stream=True, thinking={"type": "enabled", "budget_tokens": 10240},
          messages=[{"role": "user", "content": "En une phrase : pourquoi limiter la tension de charge d'une batterie LiFePO4 ?"}])),
    ("relais Sonnet 5.5 outil any + historique texte", RELAY, TOKEN,
     body("claude-sonnet-5-5", temperature=0.3, thinking={"type": "disabled"}, tools=[TOOL],
          tool_choice={"type": "any"},
          messages=[
              {"role": "user", "content": "Quel est le SOC du pack 2 ?"},
              {"role": "assistant", "content": "Je consulte l'outil lire_soc_batterie pour le pack 2."},
              {"role": "user", "content": "Résultat de l'outil lire_soc_batterie : {\"pack\": 2, \"soc\": 87}. Réponds maintenant à la question."},
          ])),
    ("relais mauvais jeton", RELAY, "mauvais-jeton", body("claude-haiku-5-5")),
]

for name, url, key, b in tests:
    summarize(name, *call(url, key, b))
