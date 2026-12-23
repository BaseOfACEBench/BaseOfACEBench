"""Allowlisting proxy in front of a Nix binary cache.

This is the agent VM's only network route. It serves packages from one pinned
nixpkgs release, plus the runtime dependencies those packages declare. It does
not serve sources, other releases, or any other URL.
"""

import argparse
import http.server
import json
import lzma
import os
import re
import socketserver
import threading
import time
import urllib.error
import urllib.request

NARINFO = re.compile(r"/([0-9a-z]{32})\.narinfo")
NAR = re.compile(r"/(nar/[0-9a-z]{52}\.nar(?:\.[a-z0-9]+)?)")
CACHE_INFO = b"StoreDir: /nix/store\nWantMassQuery: 1\nPriority: 40\n"


class Policy:
    """Which store hashes and archive files may be fetched."""

    def __init__(self, store_paths):
        self._hashes = {os.path.basename(p)[:32] for p in store_paths if p}
        self._nars = set()
        self._lock = threading.Lock()

    def allows_hash(self, digest):
        with self._lock:
            return digest in self._hashes

    def allows_nar(self, path):
        with self._lock:
            return path in self._nars

    def learn(self, narinfo):
        """An allowed package also allows its own archive and its dependencies."""
        fields = dict(l.split(": ", 1) for l in narinfo.splitlines() if ": " in l)
        with self._lock:
            self._nars.add(fields["URL"])
            self._hashes.update(r[:32] for r in fields.get("References", "").split())


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    timeout = 120

    def address_string(self):
        return "guest"

    def log_message(self, *args):
        pass

    def _finish(self, status, body=b"", content_type="text/plain"):
        # Logged first, so that no reply can go unrecorded.
        self._record(status, len(body))
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def _record(self, status, size):
        self.server.record({"time": time.time(), "method": self.command,
                            "path": self.path[:500], "status": status, "bytes": size})

    def do_GET(self):
        policy = self.server.policy
        if self.path == "/nix-cache-info":
            return self._finish(200, CACHE_INFO)
        if (m := NARINFO.fullmatch(self.path)) and policy.allows_hash(m[1]):
            return self._narinfo()
        if (m := NAR.fullmatch(self.path)) and policy.allows_nar(m[1]):
            return self._nar()
        # 404 rather than 403: Nix treats it as "not cached" and carries on.
        self._finish(404, b"not available\n")

    do_HEAD = do_GET

    def _open(self):
        # The path has already matched a strict pattern, and no guest headers are sent.
        return urllib.request.urlopen(self.server.upstream + self.path, timeout=60)

    def _narinfo(self):
        try:
            with self._open() as r:
                body = r.read(1 << 20)
        except urllib.error.HTTPError as e:
            return self._finish(404 if e.code in (403, 404) else 502)
        except OSError:
            return self._finish(502)
        self.server.policy.learn(body.decode())
        self._finish(200, body, "text/x-nix-narinfo")

    def _nar(self):
        try:
            upstream = self._open()
        except OSError:
            return self._finish(502)
        with upstream:
            self.send_response(200)
            self.send_header("Content-Type", "application/x-nix-nar")
            self.send_header("Content-Length", upstream.headers["Content-Length"])
            self.end_headers()
            sent = 0
            try:
                if self.command != "HEAD":
                    while chunk := upstream.read(1 << 16):
                        self.wfile.write(chunk)
                        sent += len(chunk)
            finally:  # Also when the guest hangs up halfway.
                self._record(200, sent)

    def _refuse(self):
        self.close_connection = True
        self._finish(405, b"not allowed\n")

    do_POST = do_PUT = do_DELETE = do_CONNECT = do_OPTIONS = do_PATCH = _refuse


class Server(socketserver.ThreadingMixIn, socketserver.UnixStreamServer):
    daemon_threads = True
    request_queue_size = 128

    def __init__(self, socket_path, policy, upstream, log_path):
        self.policy, self.upstream = policy, upstream.rstrip("/")
        self._log = open(log_path, "a", buffering=1)
        self._log_lock = threading.Lock()
        super().__init__(socket_path, Handler)

    def record(self, entry):
        with self._log_lock:
            self._log.write(json.dumps(entry) + "\n")

    def handle_error(self, request, client_address):
        pass  # Dropped connections are routine.


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--socket", required=True, help="Unix socket to listen on")
    p.add_argument("--store-paths", required=True, help="store-paths.xz of the pinned release")
    p.add_argument("--upstream", default="https://cache.nixos.org")
    p.add_argument("--log", required=True, help="request log (JSON lines)")
    args = p.parse_args()
    with lzma.open(args.store_paths, "rt") as f:
        policy = Policy(f.read().split("\n"))
    Server(args.socket, policy, args.upstream, args.log).serve_forever()


if __name__ == "__main__":
    main()
