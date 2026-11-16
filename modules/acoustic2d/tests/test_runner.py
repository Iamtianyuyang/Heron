import json
from pathlib import Path
import subprocess
import sys

import numpy as np

RUNNER = Path(__file__).resolve().parents[1] / "src" / "runner.py"


def test_runner_writes_protocol_outputs(tmp_path):
    config = tmp_path / "config.json"
    config.write_text(json.dumps({"schema_version": "0.1", "parameters": {
        "nx": 16, "nz": 16, "nt": 3, "source_x": 70, "source_z": 70, "snapshot_every": 1,
    }}), encoding="utf-8")
    output = tmp_path / "output"
    run = subprocess.run([sys.executable, str(RUNNER), "--config", str(config), "--output", str(output)], capture_output=True, text=True, timeout=60)
    assert run.returncode == 0, run.stderr
    result = json.loads((output / "result.json").read_text(encoding="utf-8"))
    assert result["metrics"]["all_finite"] is True
    assert result["metrics"]["cfl_number"] <= 1
    assert {item["name"] for item in result["artifacts"]} == {"wavefield", "preview", "animation"}
    for item in result["artifacts"]:
        assert (output / item["path"]).is_file()
    with np.load(output / "artifacts" / "snapshots.npz") as arrays:
        assert arrays["snapshots"].shape == (3, 16, 16)
        assert arrays["final"].shape == (16, 16)
    events = [json.loads(line) for line in (output / "events.jsonl").read_text().splitlines()]
    assert [event["seq"] for event in events] == list(range(len(events)))
    assert events[-1]["progress"] == 1


def test_runner_rejects_unstable_parameters_before_output(tmp_path):
    config = tmp_path / "config.json"
    config.write_text(json.dumps({"schema_version": "0.1", "parameters": {
        "nx": 16, "nz": 16, "source_x": 70, "source_z": 70, "dt": 1,
    }}), encoding="utf-8")
    output = tmp_path / "output"
    run = subprocess.run([sys.executable, str(RUNNER), "--config", str(config), "--output", str(output)], capture_output=True, text=True, timeout=30)
    assert run.returncode != 0
    assert "CFL" in run.stderr
    assert not (output / "result.json").exists()
