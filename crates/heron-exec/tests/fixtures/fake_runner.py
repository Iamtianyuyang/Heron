import json
import sys
import time
from pathlib import Path

arguments = sys.argv[1:]
options = dict(zip(arguments[0::2], arguments[1::2]))
config = json.loads(Path(options["--config"]).read_text(encoding="utf-8"))
output = Path(options["--output"])
mode = config.get("parameters", {}).get("mode", "ok")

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

(output / "artifacts").mkdir(exist_ok=True)
if mode != "missing":
    (output / "artifacts" / "data.json").write_text("{}", encoding="utf-8")

(output / "result.json").write_text(json.dumps({
    "metrics": {"ok": 1},
    "artifacts": [{"name": "preview", "path": "artifacts/data.json"}],
}), encoding="utf-8")
