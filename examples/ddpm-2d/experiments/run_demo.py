"""Run the DDPM 2D example experiment and write its artifacts."""

import argparse
import json
from pathlib import Path
import sys
import time

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "code"))

from ddpm import eight_gaussians, sample_ddpm, train_ddpm


def run_experiment(output: Path, samples: int, steps: int, timesteps: int, seed: int) -> dict:
    if samples < 1 or steps < 1 or timesteps < 1 or seed < 0:
        raise ValueError("samples, steps, and timesteps must be positive; seed must be non-negative")

    output = output.resolve()
    artifacts = output / "artifacts"
    artifacts.mkdir(parents=True, exist_ok=True)
    start = time.perf_counter()

    data_rng = np.random.default_rng(seed + 11)
    training_data = eight_gaussians(data_rng, 4096)
    trained = train_ddpm(
        training_data,
        steps=steps,
        timesteps=timesteps,
        seed=seed + 1,
        progress=lambda step, total: print(f"train {step}/{total}", end="\r"),
    )
    samples_data = sample_ddpm(
        trained,
        samples,
        seed=seed + 2,
        progress=lambda step, total: print(f"sample {step}/{total}", end="\r"),
    )
    print()

    np.savez_compressed(
        artifacts / "samples.npz",
        samples=samples_data,
        training=training_data,
    )

    figure, axes = plt.subplots(1, 2, figsize=(8.8, 4.2), sharex=True, sharey=True)
    panels = (
        (axes[0], training_data[:2000], "Training data (8 Gaussians)", "#395C8C"),
        (axes[1], samples_data, "DDPM samples", "#B8342A"),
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

    window = max(1, min(steps, max(10, steps // 10)))
    initial_loss = float(np.mean(trained.losses[:window]))
    final_loss = float(np.mean(trained.losses[-window:]))
    metrics = {
        "parameters": {
            "samples": samples,
            "steps": steps,
            "timesteps": timesteps,
            "seed": seed,
        },
        "initial_loss": initial_loss,
        "final_loss": final_loss,
        "loss_ratio": final_loss / initial_loss,
        "sample_rms": float(np.sqrt(np.mean(samples_data**2))),
        "all_finite": bool(np.isfinite(samples_data).all() and np.isfinite(trained.losses).all()),
        "wall_time_seconds": time.perf_counter() - start,
        "artifacts": [
            "artifacts/samples.png",
            "artifacts/loss.png",
            "artifacts/samples.npz",
        ],
    }
    (output / "metrics.json").write_text(
        json.dumps(metrics, indent=2, allow_nan=False), encoding="utf-8"
    )
    return metrics


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "experiments" / "runs" / "demo")
    parser.add_argument("--samples", type=int, default=800)
    parser.add_argument("--steps", type=int, default=5000)
    parser.add_argument("--timesteps", type=int, default=100)
    parser.add_argument("--seed", type=int, default=0)
    args = parser.parse_args()
    run_experiment(args.output, args.samples, args.steps, args.timesteps, args.seed)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, TypeError) as error:
        print(f"error: {error}", file=sys.stderr)
        sys.exit(1)
