"""Tests du relais (bibliothèque standard) : python3 -I -m unittest -v test_claude_relay

Aucun appel à l'API réelle : l'essai de bout en bout passe par une fausse API locale.
"""

import http.client
import http.server
import json
import os
import sys
import tempfile
import threading
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import claude_relay as cr  # noqa: E402


def neomind_body(model, **extra):
    body = {
        "model": model,
        "max_tokens": 8192,
        "system": "Tu es l'assistant de NeoMind.",
        "messages": [{"role": "user", "content": "Bonjour"}],
        "stream": False,
    }
    body.update(extra)
    return body


class RewriteTests(unittest.TestCase):
    def test_other_models_untouched(self):
        body = neomind_body("claude-haiku-4-5", temperature=0.1, thinking={"type": "disabled"})
        out, notes, beta = cr.rewrite(json.loads(json.dumps(body)))
        self.assertEqual(out, body)
        self.assertEqual(notes, [])
        self.assertFalse(beta)

    def test_sampling_removed_both_models(self):
        for model in ("claude-sonnet-5-5", "claude-haiku-5-5"):
            out, notes, _ = cr.rewrite(neomind_body(model, temperature=0.6, top_p=0.85, top_k=40))
            for key in ("temperature", "top_p", "top_k"):
                self.assertNotIn(key, out)
                self.assertIn(f"-{key}", notes)

    def test_budget_thinking_to_adaptive_with_effort(self):
        cases = {1024: "low", 4096: "low", 10240: "medium", 16384: "medium", 30000: "high"}
        for budget, effort in cases.items():
            for model in ("claude-sonnet-5-5", "claude-haiku-5-5"):
                out, _, _ = cr.rewrite(
                    neomind_body(model, max_tokens=32768, thinking={"type": "enabled", "budget_tokens": budget})
                )
                self.assertEqual(out["thinking"], {"type": "adaptive"})
                self.assertEqual(out["output_config"], {"effort": effort})

    def test_explicit_effort_kept(self):
        out, notes, _ = cr.rewrite(
            neomind_body(
                "claude-haiku-5-5",
                thinking={"type": "enabled", "budget_tokens": 2000},
                output_config={"effort": "high"},
            )
        )
        self.assertEqual(out["output_config"], {"effort": "high"})
        self.assertIn("thinking:enabled->adaptive", notes)

    def test_disabled_thinking(self):
        sonnet, notes, _ = cr.rewrite(neomind_body("claude-sonnet-5-5", thinking={"type": "disabled"}))
        self.assertEqual(sonnet["thinking"], {"type": "between_tools"})
        self.assertIn("thinking:disabled->between_tools", notes)
        haiku, notes, _ = cr.rewrite(neomind_body("claude-haiku-5-5", thinking={"type": "disabled"}))
        self.assertEqual(haiku["thinking"], {"type": "disabled"})
        self.assertFalse([n for n in notes if n.startswith("thinking")])

    def test_effort_capped_when_thinking_off(self):
        out, notes, _ = cr.rewrite(
            neomind_body("claude-sonnet-5-5", thinking={"type": "disabled"}, output_config={"effort": "max"})
        )
        self.assertEqual(out["output_config"]["effort"], "high")
        self.assertIn("effort->high", notes)

    def test_forced_tool_choice(self):
        tool = {"name": "lire", "description": "x", "input_schema": {"type": "object", "properties": {}}}
        for kind in ({"type": "any"}, {"type": "tool", "name": "lire", "disable_parallel_tool_use": True}):
            out, notes, _ = cr.rewrite(neomind_body("claude-sonnet-5-5", tools=[tool], tool_choice=dict(kind)))
            expected = {"type": "auto"}
            if "disable_parallel_tool_use" in kind:
                expected["disable_parallel_tool_use"] = True
            self.assertEqual(out["tool_choice"], expected)
            haiku, _, _ = cr.rewrite(neomind_body("claude-haiku-5-5", tools=[tool], tool_choice=dict(kind)))
            self.assertEqual(haiku["tool_choice"], kind)

    def test_prefill_removed(self):
        messages = [
            {"role": "user", "content": "Donne du JSON"},
            {"role": "assistant", "content": "{"},
        ]
        out, notes, _ = cr.rewrite(neomind_body("claude-haiku-5-5", messages=messages))
        self.assertEqual(out["messages"], [{"role": "user", "content": "Donne du JSON"}])
        self.assertIn("-prefill(1)", notes)

    def test_fallbacks_only_sonnet(self):
        out, notes, beta = cr.rewrite(neomind_body("claude-sonnet-5-5"))
        self.assertEqual(out["fallbacks"], "default")
        self.assertTrue(beta)
        out, _, beta = cr.rewrite(neomind_body("claude-sonnet-5-5"), sonnet_fallbacks=False)
        self.assertNotIn("fallbacks", out)
        self.assertFalse(beta)
        out, _, beta = cr.rewrite(neomind_body("claude-sonnet-5-5"), count_tokens=True)
        self.assertNotIn("fallbacks", out)
        out, _, beta = cr.rewrite(neomind_body("claude-haiku-5-5"))
        self.assertNotIn("fallbacks", out)
        self.assertFalse(beta)

    def test_cost(self):
        self.assertAlmostEqual(
            cr.estimate_cost("claude-haiku-5-5", {"input_tokens": 1_000_000, "output_tokens": 1_000_000}), 3.0
        )
        self.assertAlmostEqual(
            cr.estimate_cost("claude-haiku-5-5", {"input_tokens": 10_000, "output_tokens": 0}), 0.001
        )
        self.assertAlmostEqual(
            cr.estimate_cost("claude-sonnet-5-5", {"input_tokens": 1000, "output_tokens": 1000}), 0.012
        )
        self.assertIsNone(cr.estimate_cost("claude-haiku-4-5", {"input_tokens": 1}))


class FakeApi(http.server.BaseHTTPRequestHandler):
    received = []

    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        FakeApi.received.append({"path": self.path, "headers": dict(self.headers), "body": body})
        if body.get("stream"):
            self.send_response(200)
            self.send_header("content-type", "text/event-stream")
            self.end_headers()
            events = [
                {"type": "message_start", "message": {"usage": {"input_tokens": 12, "output_tokens": 1}}},
                {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "OK"}},
                {"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 3}},
                {"type": "message_stop"},
            ]
            for event in events:
                self.wfile.write(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n".encode())
                self.wfile.flush()
            return
        payload = json.dumps(
            {"type": "message", "content": [{"type": "text", "text": "OK"}], "stop_reason": "end_turn",
             "usage": {"input_tokens": 10, "output_tokens": 2}}
        ).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("request-id", "req_test")
        self.send_header("content-length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def do_GET(self):
        FakeApi.received.append({"path": self.path, "headers": dict(self.headers), "body": None})
        payload = b'{"data":[]}'
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


class EndToEndTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.api = http.server.ThreadingHTTPServer(("127.0.0.1", 0), FakeApi)
        threading.Thread(target=cls.api.serve_forever, daemon=True).start()
        relay = cr.Relay(f"http://127.0.0.1:{cls.api.server_address[1]}", "vraie-cle", "jeton-local", True)
        cls.relay = cr.make_server("127.0.0.1", 0, relay)
        threading.Thread(target=cls.relay.serve_forever, daemon=True).start()
        cls.port = cls.relay.server_address[1]

    @classmethod
    def tearDownClass(cls):
        cls.relay.shutdown()
        cls.api.shutdown()

    def setUp(self):
        FakeApi.received.clear()

    def post(self, body, token="jeton-local", path="/v1/messages", headers=None):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
        hdrs = {"content-type": "application/json", "anthropic-version": "2023-06-01"}
        if token is not None:
            hdrs["x-api-key"] = token
        hdrs.update(headers or {})
        conn.request("POST", path, body=json.dumps(body), headers=hdrs)
        resp = conn.getresponse()
        data = resp.read()
        conn.close()
        return resp, data

    def test_rejects_bad_token(self):
        for token in (None, "", "mauvais"):
            resp, data = self.post(neomind_body("claude-haiku-5-5"), token=token)
            self.assertEqual(resp.status, 401)
            self.assertEqual(json.loads(data)["error"]["type"], "authentication_error")
        self.assertEqual(FakeApi.received, [])

    def test_unknown_path(self):
        resp, _ = self.post({}, path="/v1/complete")
        self.assertEqual(resp.status, 404)
        self.assertEqual(FakeApi.received, [])

    def test_forwards_rewritten_with_real_key(self):
        resp, data = self.post(
            neomind_body("claude-sonnet-5-5", temperature=0.1, thinking={"type": "disabled"}),
            headers={"anthropic-beta": "autre-beta"},
        )
        self.assertEqual(resp.status, 200)
        self.assertEqual(json.loads(data)["content"][0]["text"], "OK")
        self.assertEqual(resp.getheader("request-id"), "req_test")
        sent = FakeApi.received[0]
        self.assertEqual(sent["path"], "/v1/messages")
        self.assertEqual(sent["headers"]["x-api-key"], "vraie-cle")
        self.assertEqual(sent["headers"]["anthropic-version"], "2023-06-01")
        self.assertEqual(sent["headers"]["anthropic-beta"], "autre-beta," + cr.FALLBACK_BETA)
        self.assertNotIn("temperature", sent["body"])
        self.assertEqual(sent["body"]["thinking"], {"type": "between_tools"})
        self.assertEqual(sent["body"]["fallbacks"], "default")

    def test_streaming_passthrough(self):
        resp, data = self.post(neomind_body("claude-haiku-5-5", stream=True, top_p=0.85))
        self.assertEqual(resp.status, 200)
        self.assertTrue(resp.getheader("content-type").startswith("text/event-stream"))
        text = data.decode()
        self.assertIn('"text": "OK"', text)
        self.assertIn("message_stop", text)
        self.assertNotIn("top_p", FakeApi.received[0]["body"])
        self.assertNotIn("anthropic-beta", FakeApi.received[0]["headers"])

    def test_models_listing(self):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
        conn.request("GET", "/v1/models?limit=5", headers={"x-api-key": "jeton-local"})
        resp = conn.getresponse()
        self.assertEqual(resp.status, 200)
        resp.read()
        conn.close()
        self.assertEqual(FakeApi.received[0]["path"], "/v1/models?limit=5")
        self.assertEqual(FakeApi.received[0]["headers"]["x-api-key"], "vraie-cle")


class SecretTests(unittest.TestCase):
    def test_read_secret_from_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "k")
            with open(path, "w", encoding="utf-8") as fh:
                fh.write("  abc\n")
            os.environ["RELAY_ANTHROPIC_KEY_FILE"] = path
            try:
                self.assertEqual(cr.read_secret("anthropic-key"), "abc")
            finally:
                del os.environ["RELAY_ANTHROPIC_KEY_FILE"]


if __name__ == "__main__":
    unittest.main()
