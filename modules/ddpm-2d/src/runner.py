"""Run the DDPM 2D demo using the Heron runner protocol."""

import argparse
import json
from pathlib import Path
import sys
import time

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np

from ddpm import Parameters, eight_gaussians, sample_ddpm, train_ddpm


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
    last_reported = -1.0
    with (output / "events.jsonl").open("w", encoding="utf-8") as events:
        def report(fraction: float) -> None:
            nonlocal event_seq, last_reported
            fraction = min(1.0, max(0.0, fraction))
            if fraction < 1.0 and fraction - last_reported < 0.01:
                return
            if fraction == 1.0 and last_reported == 1.0:
                return
            event = {
                "seq": event_seq,
                "ts": time.time(),
                "type": "progress",
                "progress": fraction,
            }
            events.write(json.dumps(event, allow_nan=False) + "\n")
            events.flush()
            event_seq += 1
            last_reported = fraction

        data_rng = np.random.default_rng(params.seed + 11)
        training_data = eight_gaussians(data_rng, 4096)
        trained = train_ddpm(
            training_data,
            steps=params.train_steps,
            timesteps=params.timesteps,
            seed=params.seed + 1,
            progress=lambda step, total: report(0.85 * step / total),
        )
        samples = sample_ddpm(
            trained,
            params.n_samples,
            seed=params.seed + 2,
            progress=lambda step, total: report(0.85 + 0.15 * step / total),
        )
        report(1.0)

    np.savez_compressed(
        artifacts / "samples.npz",
        samples=samples,
        training=training_data,
    )

    figure, axes = plt.subplots(1, 2, figsize=(8.8, 4.2), sharex=True, sharey=True)
    panels = (
        (axes[0], training_data[:2000], "Training data (8 Gaussians)", "#395C8C"),
        (axes[1], samples, "DDPM samples", "#B8342A"),
    )
    for axis, points, title, color in panels:
        axis.scatter(points[:, 0], points[:, 1], s=5, alpha=0.5, linewidths=0, color=color)
        axis.set_aspect("equal")
        axis.set_title(title, fontsize=11, loc="left")
        for side in ("top", "right"):
            axis.spines[side].set_visible(False)
    figure.tight_layout()
    figure.savefig(artifacts / "samples.png", dpi=150)
    plt.close(figure)

    figure, axis = plt.subplots(figsize=(5.6, 3.2))
    axis.plot(np.arange(1, len(trained.losses) + 1), trained.losses, color="#171A1C", linewidth=1)
    axis.set_yscale("log")
    axis.set_xlabel("Training step")
    axis.set_ylabel("Noise-prediction MSE")
    for side in ("top", "right"):
        axis.spines[side].set_visible(False)
    figure.tight_layout()
    figure.savefig(artifacts / "loss.png", dpi=150)
    plt.close(figure)

    window = max(10, params.train_steps // 10)
    initial_loss = float(np.mean(trained.losses[:window]))
    final_loss = float(np.mean(trained.losses[-window:]))
    result = {
        "metrics": {
            "initial_loss": initial_loss,
            "final_loss": final_loss,
            "loss_ratio": final_loss / initial_loss,
            "sample_rms": float(np.sqrt(np.mean(samples**2))),
            "all_finite": bool(
                np.isfinite(samples).all() and np.isfinite(trained.losses).all()
            ),
            "wall_time_seconds": time.perf_counter() - start,
        },
        "artifacts": [
            {"name": "samples", "path": "artifacts/samples.png"},
            {"name": "loss", "path": "artifacts/loss.png"},
            {"name": "points", "path": "artifacts/samples.npz"},
        ],
    }
    (output / "result.json").write_text(
        json.dumps(result, indent=2, allow_nan=False), encoding="utf-8"
    )


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, TypeError) as error:
        print(f"error: {error}", file=sys.stderr)
        sys.exit(1)
