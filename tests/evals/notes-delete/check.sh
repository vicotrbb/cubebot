set -euo pipefail
cd notes-api
python3 - <<'PY'
import json, socket, subprocess, time, urllib.error, urllib.request, os

with socket.socket() as probe:
    probe.bind(("127.0.0.1", 0))
    port = probe.getsockname()[1]
server = subprocess.Popen(["node", "server.mjs"], env=os.environ | {"PORT": str(port)})
try:
    for _ in range(100):
        try:
            socket.create_connection(("127.0.0.1", port), 0.2).close()
            break
        except OSError:
            time.sleep(0.1)

    def call(method, path, body=None):
        data = json.dumps(body).encode() if body is not None else None
        request = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data, method=method)
        try:
            with urllib.request.urlopen(request, timeout=5) as response:
                return response.status, response.read()
        except urllib.error.HTTPError as error:
            return error.code, error.read()

    assert call("POST", "/notes", {"text": "one"})[0] == 201
    assert call("POST", "/notes", {"text": "two"})[0] == 201
    assert call("DELETE", "/notes/1") == (204, b""), call("DELETE", "/notes/1")
    status, body = call("GET", "/notes")
    assert status == 200 and json.loads(body) == [{"id": 2, "text": "two"}], body
    assert call("DELETE", "/notes/1")[0] == 404
    assert call("DELETE", "/notes/abc")[0] == 404
    assert call("POST", "/notes", {"text": "three"}) [0] == 201
    assert call("GET", "/missing")[0] == 404
finally:
    server.terminate()
PY
