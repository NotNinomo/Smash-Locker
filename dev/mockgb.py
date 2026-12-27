"""A stand-in for GameBanana on this machine: python mockgb.py <port> <folder of archives>. The first download of each
file is cut off half way, to see it picked up again."""
import hashlib, json, os, re, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
port, folder = int(sys.argv[1]), sys.argv[2]
names = {100: ["taken.zip"], 101: ["Beach Pack.zip", "inside.zip"], 102: ["cut.zip"], 103: ["inside.zip"]}
site = f"http://127.0.0.1:{port}"; cut = set()
def files(i):
    out = []
    for k, n in enumerate(names.get(i, [])):
        d = open(os.path.join(folder, n), "rb").read()
        out.append({"_idRow": i * 10 + k, "_sFile": n, "_nFilesize": len(d), "_tsDateAdded": 1700000000 + k, "_sDescription": f"file {k}", "_sDownloadUrl": f"{site}/dl/{i * 10 + k}",
                    "_sMd5Checksum": hashlib.md5(d).hexdigest(), "_sAvResult": "clean", "_sAnalysisResult": "ok"})
    return out
class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def js(self, v, code=200):
        d = json.dumps(v).encode(); self.send_response(code); self.send_header("Content-Type", "application/json"); self.send_header("Content-Length", str(len(d))); self.end_headers(); self.wfile.write(d)
    def do_GET(self):
        if m := re.match(r"/apiv11/Mod/(\d+)/ProfilePage", self.path):
            i = int(m[1])
            if i not in names: return self.js({"_sErrorCode": "RECORD_NOT_FOUND", "_sErrorMessage": "gone"}, 404)
            return self.js({"_idRow": i, "_sName": f"Mock mod {i}", "_sProfileUrl": f"{site}/mods/{i}", "_aSubmitter": {"_sName": "Someone"}, "_aCategory": {"_sName": "Luigi"}, "_sText": "<p>hi</p>", "_aFiles": files(i)})
        if self.path.startswith("/apiv11/Mod/Multi"):
            ids = [int(x) for x in re.search(r"_csvRowIds=([\d,]+)", self.path)[1].split(",")]
            for i in ids:
                if i not in names: return self.js({"_sErrorCode": "X", "_sErrorMessage": f"Record Mod.{i} doesn't exist"})
            return self.js([{"_idRow": i, "_sName": "x", "_aFiles": files(i)} for i in ids])
        if m := re.match(r"/dl/(\d+)", self.path):
            n = int(m[1]); d = open(os.path.join(folder, names[n // 10][n % 10]), "rb").read(); at = 0
            if r := self.headers.get("Range"): at = int(re.search(r"(\d+)-", r)[1]); print("resumed", n, "at", at, flush=True)
            self.send_response(206 if at else 200); self.send_header("Content-Length", str(len(d) - at)); self.end_headers()
            body = d[at:]
            if n not in cut: cut.add(n); body = body[: len(body) // 2]
            self.wfile.write(body); return
        self.js({"_sErrorCode": "X", "_sErrorMessage": "?"}, 404)
ThreadingHTTPServer(("127.0.0.1", port), H).serve_forever()
