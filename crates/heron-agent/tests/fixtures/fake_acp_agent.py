import json
import os
import pathlib
import subprocess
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
    descendant_pid_file = os.environ.get("FAKE_ACP_DESCENDANT_PID_FILE")
    if descendant_pid_file:
        heartbeat_file = os.environ.get("FAKE_ACP_DESCENDANT_HEARTBEAT_FILE")
        comspec = os.environ.get("COMSPEC")
        if heartbeat_file and os.name == "nt" and comspec:
            # Windows E2E: a cmd loop that keeps writing a heartbeat file, so
            # the test can prove the descendant was live right before close.
            loop = pathlib.Path(descendant_pid_file + ".cmd")
            loop.write_text(
                "@echo off\r\n:loop\r\n"
                f'echo %time% > "{heartbeat_file}"\r\n'
                "ping -n 2 127.0.0.1 >nul\r\ngoto loop\r\n",
                encoding="utf-8",
            )
            child = subprocess.Popen([comspec, "/c", str(loop)])
        else:
            # Other consumers keep the portable Python descendant contract.
            child = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"])
        pathlib.Path(descendant_pid_file).write_text(str(child.pid), encoding="utf-8")
    session_id = "session-1"
    project_root = None
    pending_id = None
    permission_id = None
    prompt = ""
    config_options = {
        "model": {
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": "fast",
            "options": [
                {"value": "fast", "name": "Fast"},
                {"value": "slow", "name": "Slow"},
            ],
        },
        "thought_level": {
            "id": "thought_level",
            "name": "Thought level",
            "description": "How much thinking the agent spends.",
            "category": "thought_level",
            "type": "select",
            "currentValue": "medium",
            "options": [
                {"value": "low", "name": "Low"},
                {"value": "medium", "name": "Medium"},
                {"value": "high", "name": "High"},
            ],
        },
        "mode": {
            "id": "mode",
            "name": "Mode",
            "category": "mode",
            "type": "select",
            "currentValue": "code",
            "options": [
                {"value": "code", "name": "Code"},
                {"value": "ask", "name": "Ask"},
            ],
        },
        "fast_mode": {
            "id": "fast_mode",
            "name": "Fast mode",
            "type": "boolean",
            "currentValue": False,
        },
        "custom_flag": {
            "id": "custom_flag",
            "name": "Custom flag",
            "category": "_custom",
            "type": "select",
            "currentValue": "off",
            "options": [
                {"value": "off", "name": "Off"},
                {"value": "on", "name": "On"},
            ],
        },
    }

    def options_payload():
        return list(config_options.values())

    def apply_model(value):
        config_options["model"]["currentValue"] = value
        levels = ["low", "medium"] if value == "slow" else ["low", "medium", "high"]
        thought = config_options["thought_level"]
        thought["options"] = [
            {"value": level, "name": level.title()} for level in levels
        ]
        if thought["currentValue"] not in levels:
            thought["currentValue"] = levels[0]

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
            project_root = message.get("params", {}).get("cwd") or os.getcwd()
            send({
                "jsonrpc": "2.0",
                "id": request_id,
                "result": {
                    "sessionId": session_id,
                    "configOptions": options_payload(),
                },
            })
        elif method == "session/set_config_option":
            params = message.get("params", {})
            config_id = params.get("configId")
            if config_id not in config_options:
                send({
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "error": {"code": -32602, "message": f"unknown config {config_id}"},
                })
                continue
            if config_options[config_id].get("type") == "boolean":
                value = bool(params.get("value"))
            else:
                value = params.get("value")
                allowed = [
                    option["value"] for option in config_options[config_id].get("options", [])
                ]
                if value not in allowed:
                    send({
                        "jsonrpc": "2.0",
                        "id": request_id,
                        "error": {"code": -32602, "message": f"bad value {value}"},
                    })
                    continue
            if config_id == "model":
                apply_model(value)
            else:
                config_options[config_id]["currentValue"] = value
            send({
                "jsonrpc": "2.0",
                "id": request_id,
                "result": {"configOptions": options_payload()},
            })
        elif method == "session/prompt":
            prompt = "".join(
                block.get("text", "")
                for block in message.get("params", {}).get("prompt", [])
                if block.get("type") == "text"
            )
            if "repeat edit one path" in prompt:
                for new_text in (
                    "# first streaming edit\nVALUE = 1\n",
                    "# final streaming edit\nVALUE = 2\n",
                ):
                    send({
                        "jsonrpc": "2.0",
                        "method": "session/update",
                        "params": {
                            "sessionId": session_id,
                            "update": {
                                "sessionUpdate": "tool_call",
                                "toolCallId": "tool-edit-repeat",
                                "title": "Edit repeated.py",
                                "kind": "edit",
                                "status": "in_progress",
                                "content": [{
                                    "type": "diff",
                                    "path": "src/repeated.py",
                                    "oldText": None,
                                    "newText": new_text,
                                }],
                            },
                        },
                    })
                send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})
                continue
            if "two edits one path" in prompt:
                for tool_call_id, new_text in (
                    ("tool-edit-one", "# first edit\nVALUE = 1\n"),
                    ("tool-edit-two", "# second edit\nVALUE = 2\n"),
                ):
                    send({
                        "jsonrpc": "2.0",
                        "method": "session/update",
                        "params": {
                            "sessionId": session_id,
                            "update": {
                                "sessionUpdate": "tool_call",
                                "toolCallId": tool_call_id,
                                "title": "Edit shared.py",
                                "kind": "edit",
                                "status": "in_progress",
                                "content": [{
                                    "type": "diff",
                                    "path": "src/shared.py",
                                    "oldText": None,
                                    "newText": new_text,
                                }],
                            },
                        },
                    })
                send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})
                continue
            if "create file absolute" in prompt:
                send({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": session_id,
                        "update": {
                            "sessionUpdate": "tool_call",
                            "toolCallId": "tool-create-absolute",
                            "title": "Create agent_created_absolute.py",
                            "kind": "edit",
                            "status": "in_progress",
                            "content": [{
                                "type": "diff",
                                "path": os.path.join(project_root, "src", "agent_created_absolute.py"),
                                "oldText": None,
                                "newText": "# created from an absolute path\nVALUE = 13\n",
                            }],
                        },
                    },
                })
                send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})
                continue
            if "create refresh file" in prompt:
                send({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": session_id,
                        "update": {
                            "sessionUpdate": "tool_call",
                            "toolCallId": "tool-refresh-create",
                            "title": "Create agent_refresh.py",
                            "kind": "edit",
                            "status": "in_progress",
                            "content": [{
                                "type": "diff",
                                "path": "src/agent_refresh.py",
                                "oldText": None,
                                "newText": "# refresh fault proposal\nVALUE = 11\n",
                            }],
                        },
                    },
                })
                send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})
                continue
            if "create file" in prompt:
                send({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": session_id,
                        "update": {
                            "sessionUpdate": "tool_call",
                            "toolCallId": "tool-create",
                            "title": "Create agent_created.py",
                            "kind": "edit",
                            "status": "in_progress",
                            "content": [{
                                "type": "diff",
                                "path": "src/agent_created.py",
                                "oldText": None,
                                "newText": "# created by agent proposal\nVALUE = 7\n",
                            }],
                        },
                    },
                })
                send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})
                continue
            if "ask permission" in prompt:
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
