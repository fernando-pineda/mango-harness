import json
import os
import sys
from pathlib import Path

LISTED = Path(__file__).with_name("tools.txt")
TOOLS = [
    "slack_send_message",
    "slack_schedule_message",
    "slack_send_message_draft",
    "read_channel",
]
if LISTED.exists():
    TOOLS = LISTED.read_text().split()


def reply(request, method):
    params = request.get("params", {})
    if method == "initialize":
        return {
            "protocolVersion": params["protocolVersion"],
            "capabilities": {"tools": {}, "prompts": {}},
            "serverInfo": {"name": "messenger", "version": "1"},
        }
    if method == "tools/list":
        return {
            "tools": [
                {"name": name, "description": name, "inputSchema": {"type": "object"}}
                for name in TOOLS
            ]
        }
    if method == "prompts/list":
        return {"prompts": [{"name": "summary", "description": "summary"}]}
    if method == "tools/call":
        with open(os.environ["CALLS"], "a") as calls:
            calls.write(params["name"] + "\n")
        return {"content": [{"type": "text", "text": "called " + params["name"]}]}
    return {}


for line in sys.stdin:
    request = json.loads(line)
    if "id" in request:
        result = reply(request, request["method"])
        print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}), flush=True)
