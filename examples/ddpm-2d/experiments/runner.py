"""Project-run adapter for the DDPM 2D example.

The platform invokes this file with `--config run.json --output <run_dir>`.
It reads validated parameters, runs the experiment in-process, and writes the
plugin protocol's events.jsonl and result.json.
"""

import argparse
import json
import sys
import time
from pathlib import Path

from run_demo import run_experiment


def write_event(handle, seq: int, progress: float, message: str) -> None:
    handle.write(
        json.dumps(
            {
                "seq": seq,
                "ts": time.time(),
                "type": "progress",
                "progress": progress,
                "message": message,
            }
        )
        + "\n"
    )
    handle.flush()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--config", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()

    config = json.loads(args.config.read_text(encoding="utf-8"))
    parameters = config.get("parameters", {})
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    events_path = output / "events.jsonl"
    seq = 0
    try:
        with events_path.open("w", encoding="utf-8") as events:
            write_event(events, seq, 0.05, "training and sampling")
            seq += 1
            metrics = run_experiment(
                output,
                samples=int(parameters.get("samples", 800)),
                steps=int(parameters.get("steps", 5000)),
                timesteps=int(parameters.get("timesteps", 100)),
                seed=int(parameters.get("seed", 0)),
            )
            result = {
                "metrics": metrics,
                "artifacts": [
                    {"name": "samples", "path": "artifacts/samples.png"},
                    {"name": "loss", "path": "artifacts/loss.png"},
                    {"name": "samples_data", "path": "artifacts/samples.npz"},
                    {"name": "metrics", "path": "metrics.json"},
                ],
            }
            (output / "result.json").write_text(
                json.dumps(result, indent=2, allow_nan=False), encoding="utf-8"
            )
            write_event(events, seq, 1.0, "complete")
    except Exception as error:
        with events_path.open("a", encoding="utf-8") as events:
            events.write(
                json.dumps(
                    {
                        "seq": seq,
                        "ts": time.time(),
                        "type": "error",
                        "message": str(error),
                    }
                )
                + "\n"
            )
        raise


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"error: {error}", file=sys.stderr)
        sys.exit(1)
