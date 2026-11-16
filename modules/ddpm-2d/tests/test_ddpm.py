import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))

from ddpm import cosine_schedule, eight_gaussians, sample_ddpm, train_ddpm

RUNNER = ROOT / "src" / "runner.py"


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


class RunnerTest(unittest.TestCase):
    def test_runner_writes_protocol_outputs(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            config = root / "config.json"
            config.write_text(
                json.dumps(
                    {
                        "schema_version": "0.1",
                        "parameters": {
                            "n_samples": 120,
                            "train_steps": 100,
                            "timesteps": 20,
                            "seed": 2,
                        },
                    }
                ),
                encoding="utf-8",
            )
            output = root / "output"
            run = subprocess.run(
                [
                    sys.executable,
                    str(RUNNER),
                    "--config",
                    str(config),
                    "--output",
                    str(output),
                ],
                capture_output=True,
                text=True,
                timeout=120,
            )
            self.assertEqual(run.returncode, 0, run.stderr)
            result = json.loads((output / "result.json").read_text(encoding="utf-8"))
            self.assertTrue(result["metrics"]["all_finite"])
            self.assertGreater(result["metrics"]["initial_loss"], 0.0)
            self.assertEqual(
                {item["name"] for item in result["artifacts"]},
                {"samples", "loss", "points"},
            )
            for item in result["artifacts"]:
                self.assertTrue((output / item["path"]).is_file())
            with np.load(output / "artifacts" / "samples.npz") as arrays:
                self.assertEqual(arrays["samples"].shape, (120, 2))
                self.assertEqual(arrays["training"].shape, (4096, 2))
            events = [
                json.loads(line)
                for line in (output / "events.jsonl").read_text(encoding="utf-8").splitlines()
            ]
            self.assertEqual([event["seq"] for event in events], list(range(len(events))))
            self.assertEqual(events[-1]["progress"], 1.0)

    def test_runner_rejects_invalid_parameters(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            config = root / "config.json"
            config.write_text(
                json.dumps(
                    {
                        "schema_version": "0.1",
                        "parameters": {"n_samples": 3},
                    }
                ),
                encoding="utf-8",
            )
            output = root / "output"
            run = subprocess.run(
                [
                    sys.executable,
                    str(RUNNER),
                    "--config",
                    str(config),
                    "--output",
                    str(output),
                ],
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertNotEqual(run.returncode, 0)
            self.assertIn("n_samples", run.stderr)
            self.assertFalse((output / "result.json").exists())


if __name__ == "__main__":
    unittest.main()
