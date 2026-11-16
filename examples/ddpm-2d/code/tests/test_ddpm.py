import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "code"))

from ddpm import cosine_schedule, eight_gaussians, sample_ddpm, train_ddpm

RUNNER = ROOT / "experiments" / "run_demo.py"


def fit(steps: int = 20, timesteps: int = 20):
    data = eight_gaussians(np.random.default_rng(7), 256)
    return train_ddpm(
        data,
        steps=steps,
        timesteps=timesteps,
        seed=3,
        batch_size=64,
        hidden=32,
    )


class DiffusionTest(unittest.TestCase):
    def test_cosine_schedule_is_monotonic(self):
        betas = cosine_schedule(50)
        abar = np.cumprod(1.0 - betas)
        self.assertEqual(betas.shape, (50,))
        self.assertTrue(np.all(betas > 0.0))
        self.assertTrue(np.all(betas < 1.0))
        self.assertTrue(np.all(np.diff(abar) < 0.0))
        self.assertLess(abar[-1], 0.01)

    def test_training_loss_is_finite(self):
        trained = fit(steps=40)
        self.assertEqual(trained.losses.shape, (40,))
        self.assertTrue(np.isfinite(trained.losses).all())
        for value in trained.params.values():
            self.assertTrue(np.isfinite(value).all())

    def test_sampler_shapes_and_finiteness(self):
        trained = fit(steps=20)
        first = sample_ddpm(trained, 32, seed=5)
        second = sample_ddpm(trained, 32, seed=5)
        other = sample_ddpm(trained, 32, seed=6)
        self.assertEqual(first.shape, (32, 2))
        self.assertTrue(np.isfinite(first).all())
        np.testing.assert_array_equal(first, second)
        self.assertFalse(np.array_equal(first, other))


class ExperimentTest(unittest.TestCase):
    def test_experiment_writes_artifacts(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "run"
            run = subprocess.run(
                [
                    sys.executable,
                    str(RUNNER),
                    "--samples",
                    "120",
                    "--steps",
                    "100",
                    "--timesteps",
                    "20",
                    "--seed",
                    "2",
                    "--output",
                    str(output),
                ],
                capture_output=True,
                text=True,
                timeout=120,
            )
            self.assertEqual(run.returncode, 0, run.stderr)
            metrics = json.loads((output / "metrics.json").read_text(encoding="utf-8"))
            self.assertTrue(metrics["all_finite"])
            self.assertGreater(metrics["initial_loss"], 0.0)
            self.assertEqual(
                set(metrics["artifacts"]),
                {"artifacts/samples.png", "artifacts/loss.png", "artifacts/samples.npz"},
            )
            for relative in metrics["artifacts"]:
                self.assertTrue((output / relative).is_file())
            with np.load(output / "artifacts" / "samples.npz") as arrays:
                self.assertEqual(arrays["samples"].shape, (120, 2))
                self.assertEqual(arrays["training"].shape, (4096, 2))

    def test_experiment_rejects_invalid_parameters(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "run"
            run = subprocess.run(
                [
                    sys.executable,
                    str(RUNNER),
                    "--samples",
                    "0",
                    "--output",
                    str(output),
                ],
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertNotEqual(run.returncode, 0)
            self.assertIn("samples", run.stderr)
            self.assertFalse((output / "metrics.json").exists())


if __name__ == "__main__":
    unittest.main()
