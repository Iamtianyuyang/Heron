"""Run the acoustic reference solver using the Heron runner protocol."""

import argparse
import json
from pathlib import Path
import sys
import time

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.animation import FuncAnimation, PillowWriter
import numpy as np

from numerics import Parameters, simulate


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--config", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    config = json.loads(args.config.read_text(encoding="utf-8"))
    if set(config) != {"schema_version", "parameters"} or config["schema_version"] != "0.1":
        raise ValueError("unsupported runner configuration")
    if not isinstance(config["parameters"], dict):
        raise ValueError("parameters must be an object")
    params = Parameters(**config["parameters"])
    params.validate()
    output = args.output.resolve()
    artifacts = output / "artifacts"
    artifacts.mkdir(parents=True, exist_ok=True)
    start = time.perf_counter()
    event_seq = 0
    with (output / "events.jsonl").open("w", encoding="utf-8") as events:
        def progress(step, total):
            nonlocal event_seq
            if step != 1 and step != total and step % max(1, total // 100):
                return
            event = {"seq": event_seq, "ts": time.time(), "type": "progress", "progress": step / total}
            events.write(json.dumps(event, allow_nan=False) + "\n")
            events.flush()
            event_seq += 1

        snapshots, times, final = simulate(params, progress)

    np.savez_compressed(
        artifacts / "snapshots.npz",
        x=np.arange(params.nx) * params.dx,
        z=np.arange(params.nz) * params.dz,
        snapshots=snapshots,
        snapshot_times=times,
        final=final,
    )
    amplitude = float(max(np.max(np.abs(snapshots)), np.max(np.abs(final))))
    color_limit = amplitude if amplitude > 0 else 1.0
    fig, ax = plt.subplots(figsize=(6, 5))
    image = ax.imshow(final, cmap="seismic", vmin=-color_limit, vmax=color_limit,
                      extent=(0, (params.nx - 1) * params.dx, (params.nz - 1) * params.dz, 0))
    ax.set(xlabel="x (m)", ylabel="z (m)")
    fig.colorbar(image, ax=ax, label="wavefield")
    fig.tight_layout()
    fig.savefig(artifacts / "preview.png", dpi=120)
    indices = np.unique(np.linspace(0, len(snapshots) - 1, min(len(snapshots), 60), dtype=int))
    def update(index):
        image.set_data(snapshots[index])
        ax.set_title(f"t = {times[index]:.4f} s")
        return (image,)
    animation = FuncAnimation(fig, update, frames=indices, blit=False)
    animation.save(artifacts / "preview.gif", writer=PillowWriter(fps=10))
    plt.close(fig)
    result = {
        "metrics": {
            "cfl_number": params.cfl,
            "max_abs_snapshot": float(np.max(np.abs(snapshots))),
            "max_abs_final": float(np.max(np.abs(final))),
            "all_finite": bool(np.isfinite(snapshots).all() and np.isfinite(final).all()),
            "wall_time_seconds": time.perf_counter() - start,
        },
        "artifacts": [
            {"name": "wavefield", "path": "artifacts/snapshots.npz"},
            {"name": "preview", "path": "artifacts/preview.png"},
            {"name": "animation", "path": "artifacts/preview.gif"},
        ],
    }
    (output / "result.json").write_text(json.dumps(result, indent=2, allow_nan=False), encoding="utf-8")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, TypeError) as error:
        print(f"error: {error}", file=sys.stderr)
        sys.exit(1)
