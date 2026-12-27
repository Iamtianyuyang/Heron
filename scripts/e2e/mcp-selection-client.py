"""Offline E2E client for mcp-selection.ps1. Sends a fixed review example, never a model turn."""
from __future__ import annotations

import asyncio
import json
import os
from pathlib import Path
import queue
import sqlite3
import subprocess
import sys
import threading
import time

RUN, SERVER = map(Path, sys.argv[1:3])
CODEX = Path(sys.argv[3]) if len(sys.argv) > 3 else None
PROFILE = RUN / "profile"
PROJECT = RUN / "DDPM"
SOURCE = "code/diffusion_tf/diffusion_utils.py"
ARGS = ["--project", str(PROJECT), "--data-dir", str(PROFILE)]
TOOLS = {"heron_current_selection", "heron_current_selection_result", "heron_pair_desktop",
         "heron_find_code", "heron_take_task", "heron_submit_result", "heron_context"}


def desktop(action: str, **params) -> None:
    """No clipboard, files or logging for the ephemeral pairing receipt."""
    print(json.dumps(dict(action=action, **params)), flush=True)
    if sys.stdin.readline().strip() != "ok":
        raise RuntimeError("Desktop driver stopped at " + action)


def check_database(count: int) -> tuple | None:
    deadline = time.monotonic() + 8
    while True:
        with sqlite3.connect((PROFILE / "heron.db").as_uri() + "?mode=ro", uri=True) as db:
            totals = db.execute(
                "select registry_revision, (select count(*) from workspace_regions),"
                " (select count(*) from workspace_links) from workspace_projects"
            ).fetchone()
            row = db.execute(
                "select r.id,r.area_page,r.summary,l.code_path,l.code_start,l.code_end,"
                "l.code_snippet,r.parent_id,r.area_left,r.area_right,r.area_top,r.area_bottom"
                " from workspace_links l join workspace_regions r on r.id=l.region_id"
            ).fetchone()
        db.close()
        if totals[1:] == (count, count):
            assert bool(row) == bool(count)
            return row
        if time.monotonic() >= deadline:
            raise AssertionError(f"Expected {count} boxes/links, saw {totals}")
        time.sleep(0.12)


def test_env() -> dict[str, str]:
    base = RUN / "client"
    env = {k: v for k, v in os.environ.items() if k.upper() in
           {"PATH", "COMSPEC", "SYSTEMROOT", "PATHEXT", "SYSTEMDRIVE", "WINDIR",
            "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE"}}
    for key, name in (("CODEX_HOME", "codex"), ("USERPROFILE", "user"), ("HOME", "user"),
                      ("APPDATA", "user/AppData/Roaming"), ("LOCALAPPDATA", "user/AppData/Local"),
                      ("TEMP", "temp"), ("TMP", "temp")):
        (base / name).mkdir(exist_ok=True, parents=True)
        env[key] = str(base / name)
    # The local desktop and the server must share one private temporary directory.
    env["TEMP"] = env["TMP"] = str(RUN / "temp")
    return env


async def exercise(call, client: str, tools) -> None:
    assert TOOLS <= set(tools)
    assert (await call("project"))["linkCount"] == 0
    check_database(0)
    receipt = await call("pair_desktop")
    desktop("pair", receipt=json.dumps(receipt, separators=(",", ":")))
    if CODEX:
        pending = await call("current_selection", intent="split", note="按步骤细分，找对应实现")
        request_id = pending["requestId"]
        assert pending["status"] == "pending"
        assert "error" in await call("take_task")
        desktop("approve")
        ticket = await call("current_selection_result", requestId=request_id)
        assert ticket["status"] == "shared" and ticket["selection"]["theoryRanges"]
        replay = await call("current_selection_result", requestId=request_id)
        assert replay.get("status") == "consumed" or "error" in replay
    else:
        desktop("dispatch")

    task = await call("take_task")
    if "error" in task:
        raise AssertionError(f"Task pickup failed - {task['error']}")
    selection = task["selection"]
    ranges = selection["theoryRanges"]
    assert task["intent"] == "split" and len(ranges) == 1
    assert not selection["links"] and not selection["codeRanges"]
    assert ranges[0]["origin"] == "unsaved_draft" and ranges[0]["path"] == "papers/ddpm.pdf"
    assert ranges[0]["area"]["page"] == 4
    lines = task["paperLines"]
    assert len(lines) == 7 and lines[0] == "Algorithm 2 Sampling"
    assert "else z = 0" in lines[3] and "Training" not in ranges[0]["quote"]["text"]
    task_id = task["id"]
    assert "error" in await call("find_code", taskId=task_id, file="../outside.py", start=1)
    hits = await call("find_code", taskId=task_id, query="def p_sample_loop")
    assert any(h["file"] == SOURCE and h["matchLine"] == 190 for h in hits["hits"])
    source = (await call("find_code", taskId=task_id, file=SOURCE, start=184, end=187))["hits"][0]
    assert "nonzero_mask" in source["text"] and "tf.equal(t, 0)" in source["text"]
    assert source["revision"] == "cd3b4c790d0803c2"
    # Deterministic client-side proposal grounded in the excerpt above.
    # Neither mode runs a model or claims to assess generative quality.
    answer = {
        "answer": "最后一步的噪声由掩码控制。",
        "parts": [{
            "title": "最后一步不再加噪", "detail": "索引为零时 nonzero_mask 将噪声项置零。",
            "firstLine": 4, "lastLine": 4,
            "source": {k: source[k] for k in ("file", "start", "end", "revision")},
        }, {
            "title": "返回最终样本", "detail": "返回去噪后的样本。",
            "firstLine": 7, "lastLine": 7,
        }],
    }
    result = await call("submit_result", taskId=task_id, result=answer)
    assert result["status"] == "queued-for-review"
    assert "error" in await call("find_code", taskId=task_id, file=SOURCE, start=1)
    check_database(0)
    desktop("preview")
    check_database(0)
    desktop("accept")
    saved = check_database(1)
    assert saved[1] == 4 and task_id in saved[2]
    assert saved[3:7] == (SOURCE, 184, 187, source["text"])
    assert saved[7] is None
    outer = ranges[0]["area"]
    assert outer["left"] <= saved[8] < saved[9] <= outer["right"]
    assert outer["top"] <= saved[10] < saved[11] <= outer["bottom"]
    context = await call("context", regionId=saved[0])
    assert context["paperExcerpt"]["text"] == lines[3]
    assert context["paperExcerpt"]["status"] == "exact"
    desktop("finish")
    check_database(1)
    desktop("undo")
    check_database(0)
    desktop("redo")
    assert check_database(1) == saved
    desktop("restart")
    assert check_database(1) == saved
    report = dict(client=client, modelTurn=False, tools=len(tools), paperPage=4, paperLines=len(lines),
                  source=SOURCE, sourceLines=[184, 187], sourceRevision=source["revision"],
                  before=[0, 0], preview=[0, 0], accepted=[1, 1], undo=[0, 0], redo=[1, 1],
                  reopened=[1, 1], paperExcerpt="exact", outsideProject="denied", afterReturn="denied")
    (RUN / "result.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")


async def sdk() -> None:
    import importlib.metadata
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client
    params = StdioServerParameters(command=str(SERVER), args=ARGS, env=test_env())
    async with stdio_client(params) as (r, w), ClientSession(r, w) as session:
        hello = await session.initialize()
        names = [t.name for t in (await session.list_tools()).tools]

        async def call(name, **args):
            res = await session.call_tool("heron_" + name, args)
            if res.isError:
                return {"error": res.content[0].text}
            return json.loads(res.content[0].text)

        version = importlib.metadata.version("mcp")
        await exercise(call, f"Python MCP SDK {version}, protocol {hello.protocolVersion}", names)


async def codex() -> None:
    """Use the actual optional Codex CLI and its MCP client, in a clean, ephemeral thread."""
    env = test_env()
    work = RUN / "client" / "workspace"
    work.mkdir()
    config = f"[mcp_servers.heron]\ncommand = {json.dumps(str(SERVER), ensure_ascii=False)}\n"
    config += f"args = {json.dumps(ARGS, ensure_ascii=False)}\n"
    (Path(env["CODEX_HOME"]) / "config.toml").write_text(config, encoding="utf-8")
    proc = subprocess.Popen([str(CODEX), "app-server"], cwd=work, env=env, stdin=subprocess.PIPE,
                            stdout=subprocess.PIPE, stderr=(work / "app-server.log").open("wb"),
                            creationflags=subprocess.CREATE_NO_WINDOW)
    messages = queue.Queue()
    seq = 0

    def reader():
        for line in proc.stdout:
            messages.put(json.loads(line))
        messages.put(None)

    def send(payload):
        proc.stdin.write(json.dumps(payload).encode() + b"\n")
        proc.stdin.flush()

    def rpc(method, **params):
        nonlocal seq
        seq += 1
        send(dict(id=seq, method=method, params=params))
        while True:
            msg = messages.get(timeout=30)
            if msg is None:
                raise RuntimeError("Codex app-server exited")
            if "method" in msg and "id" in msg:
                send(dict(id=msg["id"], error=dict(code=-32601, message="No interactive requests")))
            elif msg.get("id") == seq:
                if "error" in msg:
                    raise RuntimeError(f"{method} failed: {msg['error']['message']}")
                return msg["result"]

    threading.Thread(target=reader, daemon=True).start()
    try:
        info = rpc("initialize", clientInfo=dict(name="heronAcceptance", version="1.0.0"),
                   capabilities=dict(experimentalApi=True))
        send(dict(method="initialized"))
        thread = rpc("thread/start", ephemeral=True, cwd=str(work), approvalPolicy="never",
                     sandbox="read-only")["thread"]["id"]
        servers = rpc("mcpServerStatus/list", threadId=thread, serverName="heron", detail="full")
        names = next(s["tools"] for s in servers["data"] if s["name"] == "heron")

        async def call(name, **args):
            res = rpc("mcpServer/tool/call", server="heron", threadId=thread,
                      tool="heron_" + name, arguments=args)
            if res.get("isError"):
                return {"error": res["content"][0]["text"]}
            return res.get("structuredContent") or json.loads(res["content"][0]["text"])

        await exercise(call, info["userAgent"].split(" ")[0], names)
    finally:
        proc.stdin.close()
        proc.wait(timeout=15)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    asyncio.run(codex() if CODEX else sdk())
