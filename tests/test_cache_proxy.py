import http.client
import http.server
import json
import os
import socket
import tempfile
import threading
import time

from cache_proxy import Policy, Server

A, B, SECRET = "a" * 32, "b" * 32, "c" * 32
NAR_A, NAR_SECRET = "nar/" + "1" * 52 + ".nar.zst", "nar/" + "2" * 52 + ".nar.zst"
FILES = {
    f"/{A}.narinfo": f"StorePath: /nix/store/{A}-a\nURL: {NAR_A}\nReferences: {B}-b\n",
    f"/{B}.narinfo": f"StorePath: /nix/store/{B}-b\nURL: nar/{'3' * 52}.nar.zst\nReferences: \n",
    f"/{SECRET}.narinfo": f"StorePath: /nix/store/{SECRET}-source\nURL: {NAR_SECRET}\n",
    f"/{NAR_A}": "archive a",
    f"/{NAR_SECRET}": "secret",
}
upstream_requests = []


class Upstream(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        upstream_requests.append(self.path)
        body = FILES.get(self.path)
        self.send_response(200 if body else 404)
        self.send_header("Content-Length", str(len(body or "")))
        self.end_headers()
        self.wfile.write((body or "").encode())

    def log_message(self, *args):
        pass


tmp = tempfile.mkdtemp()
sock, log = os.path.join(tmp, "s"), os.path.join(tmp, "log")
upstream = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Upstream)
proxy = Server(sock, Policy([f"/nix/store/{A}-a"]), f"http://127.0.0.1:{upstream.server_port}", log)
for server in (upstream, proxy):
    threading.Thread(target=server.serve_forever, daemon=True).start()


def request(path, method="GET"):
    conn = http.client.HTTPConnection("proxy", timeout=600)
    conn.sock = socket.socket(socket.AF_UNIX)
    conn.sock.connect(sock)
    conn.request(method, path)
    response = conn.getresponse()
    return response.status, response.read().decode()


def expect(status, path, method="GET"):
    got = request(path, method)
    assert got[0] == status, f"{method} {path}: expected {status}, got {got}"
    return got[1]


expect(200, "/nix-cache-info")
# Nothing is reachable until an allowed package leads to it.
expect(404, f"/{NAR_A}")
expect(404, f"/{B}.narinfo")
assert upstream_requests == []

expect(200, f"/{A}.narinfo")
assert expect(200, f"/{NAR_A}") == "archive a"
expect(200, f"/{B}.narinfo")

seen = len(upstream_requests)
for path in (f"/{SECRET}.narinfo", f"/{NAR_SECRET}", f"/{A}.narinfo?x=1", f"/x/../{A}.narinfo",
             f"/{A}.ls", "http://example.com/", "/"):
    expect(404, path)
for method in ("POST", "PUT", "DELETE", "CONNECT"):
    expect(405, f"/{A}.narinfo", method)
assert len(upstream_requests) == seen, "a refused request reached the upstream"

entries = [json.loads(line) for line in open(log)]
refused = [e for e in entries if e["status"] == 405]
assert [e["method"] for e in refused] == ["POST", "PUT", "DELETE", "CONNECT"]

# A download that the guest abandons must still be logged.
FILES[f"/{NAR_A}"] = "x" * (32 << 20)
conn = socket.socket(socket.AF_UNIX)
conn.connect(sock)
conn.sendall(f"GET /{NAR_A} HTTP/1.0\r\n\r\n".encode())
conn.recv(1)
conn.close()
deadline = time.monotonic() + 600
while not any(0 < e["bytes"] < 32 << 20 and NAR_A in e["path"] for e in map(json.loads, open(log))):
    assert time.monotonic() < deadline, "abandoned download was not logged"
    time.sleep(0.05)
print("proxy rules hold", flush=True)
os._exit(0)  # Server threads may still be busy with the abandoned download.
