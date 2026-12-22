#!/usr/bin/env python3
import os
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

command = ["MCPJUNGLE", *sys.argv[1:]]
if not os.path.exists("stranger"):
    os.execv(command[0], command)
os.remove("stranger")


class InitializedGateway(BaseHTTPRequestHandler):
    def answer(self):
        self.send_response({"/health": 200, "/init": 400}.get(self.path, 401))
        self.end_headers()
        self.wfile.write(b"{}")

    def log_message(self, *_):
        pass

    do_GET = do_POST = answer


port = int(command[command.index("--port") + 1])
server = ThreadingHTTPServer(("127.0.0.1", port), InitializedGateway)
threading.Thread(target=server.serve_forever, daemon=True).start()
sys.exit(subprocess.run(command).returncode)
