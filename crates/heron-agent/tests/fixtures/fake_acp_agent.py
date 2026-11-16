import json
import sys


def read_message():
    line = sys.stdin.readline()
    if not line:
        return None
    return json.loads(line)


def send(payload):
    sys.stdout.write(json.dumps(payload) + "\n")
    sys.stdout.flush()


def main():
    session_id = "session-1"
    pending_id = None
    permission_id = None
    prompt = ""
    while True:
        message = read_message()
        if message is None:
            return
        method = message.get("method")
        request_id = message.get("id")
        if method is None and request_id == permission_id:
            outcome = message.get("result", {}).get("outcome", {})
            option = outcome.get("optionId", "cancelled")
            send({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": session_id,
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": f"permission: {option}"},
                    },
                },
            })
            send({"jsonrpc": "2.0", "id": pending_id, "result": {"stopReason": "end_turn"}})
            permission_id = None
            pending_id = None
            continue
        if method == "initialize":
            send({
                "jsonrpc": "2.0",
                "id": request_id,
                "result": {"protocolVersion": 1, "agentCapabilities": {}},
            })
        elif method == "session/new":
            send({
                "jsonrpc": "2.0",
                "id": request_id,
                "result": {"sessionId": session_id},
            })
        elif method == "session/prompt":
            prompt = "".join(
                block.get("text", "")
                for block in message.get("params", {}).get("prompt", [])
                if block.get("type") == "text"
            )
            if prompt == "ask permission":
                pending_id = request_id
                permission_id = 100
                send({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": session_id,
                        "update": {
                            "sessionUpdate": "tool_call",
                            "toolCallId": "tool-1",
                            "title": "Edit numerics.py",
                            "kind": "edit",
                            "status": "in_progress",
                            "content": [{
                                "type": "diff",
                                "path": "src/numerics.py",
                                "oldText": "a = 1\n",
                                "newText": "a = 2\n",
                            }],
                        },
                    },
                })
                send({
                    "jsonrpc": "2.0",
                    "id": permission_id,
                    "method": "session/request_permission",
                    "params": {
                        "sessionId": session_id,
                        "toolCall": {
                            "toolCallId": "tool-1",
                            "title": "Edit numerics.py",
                            "kind": "edit",
                            "status": "pending",
                        },
                        "options": [
                            {"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"},
                            {"optionId": "reject_once", "name": "Reject", "kind": "reject_once"},
                        ],
                    },
                })
                continue
            for chunk in ("stub reply: ", prompt):
                send({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": session_id,
                        "update": {
                            "sessionUpdate": "agent_message_chunk",
                            "content": {"type": "text", "text": chunk},
                        },
                    },
                })
            if prompt in ("wait for cancel", "ignore cancel"):
                pending_id = request_id
            else:
                send({
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "result": {"stopReason": "end_turn"},
                })
        elif method == "session/cancel" and pending_id is not None:
            if prompt != "ignore cancel":
                send({"jsonrpc": "2.0", "id": pending_id, "result": {"stopReason": "cancelled"}})
                pending_id = None
        elif method == "$/cancel_request":
            continue
        else:
            send({
                "jsonrpc": "2.0",
                "id": request_id,
                "error": {"code": -32601, "message": f"unsupported method {method}"},
            })


if __name__ == "__main__":
    main()
