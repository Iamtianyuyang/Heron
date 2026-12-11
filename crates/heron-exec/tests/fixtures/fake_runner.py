import json
import os
import subprocess
import sys
import time
from pathlib import Path

arguments = sys.argv[1:]
options = dict(zip(arguments[0::2], arguments[1::2]))
config = json.loads(Path(options["--config"]).read_text(encoding="utf-8"))
output = Path(options["--output"])
mode = config.get("parameters", {}).get("mode", "ok")

if mode.startswith("tree-"):
    child_code = '''
import os, sys, time
from pathlib import Path
out = Path(sys.argv[1])
(out / "descendant-pid").write_text(str(os.getpid()))
(out / "descendant-ready").write_text("ready")
deadline = time.monotonic() + 30
while time.monotonic() < deadline:
    (out / "descendant-heartbeat").write_text(str(time.time()))
    if (out / "release-descendant").exists():
        (out / "descendant-wrote").write_text("alive")
        break
    time.sleep(0.02)
'''
    (output / "runner-pid").write_text(str(os.getpid()))
    subprocess.Popen(
        [sys.executable, "-c", child_code, str(output)],
        start_new_session=mode == "tree-escape",
    )
    deadline = time.monotonic() + 10
    while not (output / "descendant-ready").exists():
        if time.monotonic() > deadline:
            raise RuntimeError("descendant did not start")
        time.sleep(0.02)
    if mode not in ("tree-exit", "tree-escape"):
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            (output / "runner-heartbeat").write_text(str(time.time()))
            time.sleep(0.1)

with (output / "events.jsonl").open("w", encoding="utf-8") as events:
    for index in range(3):
        events.write(json.dumps({
            "seq": index,
            "ts": time.time(),
            "type": "progress",
            "progress": index / 2,
        }) + "\n")
        events.flush()

if mode == "fail":
    sys.exit(2)
if mode == "sleep":
    time.sleep(10)
if mode == "oversized-result":
    (output / "result.json").write_text(
        '{"metrics":{"pad":"' + "x" * (1024 * 1024) + '"}}',
        encoding="utf-8",
    )
    sys.exit(0)

(output / "artifacts").mkdir(exist_ok=True)
if mode != "missing":
    (output / "artifacts" / "data.json").write_text("{}", encoding="utf-8")

(output / "result.json").write_text(json.dumps({
    "metrics": {"ok": 1},
    "artifacts": [{"name": "preview", "path": "artifacts/data.json"}],
}), encoding="utf-8")
