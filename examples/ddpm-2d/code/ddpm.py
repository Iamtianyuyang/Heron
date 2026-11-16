"""Compact NumPy implementation of DDPM for a 2D toy distribution.

This is a small, self-contained reimplementation of Ho et al.,
"Denoising Diffusion Probabilistic Models" (2020), for local CPU demos.
It is not the official TensorFlow implementation.
"""

from dataclasses import dataclass
import math

import numpy as np

DATA_RADIUS = 3.5
DATA_STD = 0.28
TIME_DIM = 16
INPUT_DIM = 2 + TIME_DIM


@dataclass(frozen=True)
class Parameters:
    n_samples: int = 800
    train_steps: int = 5000
    timesteps: int = 100
    seed: int = 0

    def validate(self) -> None:
        for name, value, lower, upper in (
            ("n_samples", self.n_samples, 100, 5000),
            ("train_steps", self.train_steps, 100, 10000),
            ("timesteps", self.timesteps, 10, 1000),
            ("seed", self.seed, 0, 2**31 - 1),
        ):
            if isinstance(value, bool) or not isinstance(value, int) or not lower <= value <= upper:
                raise ValueError(f"{name} must be an integer between {lower} and {upper}")


@dataclass(frozen=True)
class TrainedModel:
    params: dict[str, np.ndarray]
    betas: np.ndarray
    losses: np.ndarray


def eight_gaussians(rng: np.random.Generator, n: int) -> np.ndarray:
    angles = np.arange(8, dtype=np.float64) * (np.pi / 4)
    centers = DATA_RADIUS * np.stack([np.cos(angles), np.sin(angles)], axis=1)
    labels = rng.integers(0, 8, size=n)
    noise = rng.normal(0.0, DATA_STD, size=(n, 2))
    return (centers[labels] + noise).astype(np.float32)


def cosine_schedule(timesteps: int) -> np.ndarray:
    steps = np.arange(timesteps + 1, dtype=np.float64)
    curve = np.cos(((steps / timesteps) + 0.008) / 1.008 * (np.pi / 2)) ** 2
    abar = curve / curve[0]
    betas = 1.0 - abar[1:] / abar[:-1]
    return np.clip(betas, 1e-4, 0.999).astype(np.float32)


def time_features(t: np.ndarray, timesteps: int) -> np.ndarray:
    frequencies = np.pi * (2.0 ** np.arange(TIME_DIM // 2, dtype=np.float32))
    phase = ((t.astype(np.float32) + 1.0) / timesteps)[:, None] * frequencies[None, :]
    return np.concatenate([np.sin(phase), np.cos(phase)], axis=1).astype(np.float32)


def _sigmoid(x: np.ndarray) -> np.ndarray:
    out = np.empty_like(x, dtype=np.float32)
    positive = x >= 0
    out[positive] = 1.0 / (1.0 + np.exp(-x[positive]))
    exp_x = np.exp(x[~positive])
    out[~positive] = exp_x / (1.0 + exp_x)
    return out


def _init_mlp(rng: np.random.Generator, hidden: int) -> dict[str, np.ndarray]:
    def layer(fan_in: int, fan_out: int) -> np.ndarray:
        scale = math.sqrt(2.0 / fan_in)
        return (rng.standard_normal((fan_in, fan_out), dtype=np.float32) * scale).astype(
            np.float32
        )

    return {
        "w1": layer(INPUT_DIM, hidden),
        "b1": np.zeros(hidden, dtype=np.float32),
        "w2": layer(hidden, hidden),
        "b2": np.zeros(hidden, dtype=np.float32),
        "w3": layer(hidden, 2),
        "b3": np.zeros(2, dtype=np.float32),
    }


def _forward(
    model: dict[str, np.ndarray], inputs: np.ndarray
) -> tuple[np.ndarray, tuple[np.ndarray, ...]]:
    h1 = inputs @ model["w1"] + model["b1"]
    s1 = _sigmoid(h1)
    a1 = h1 * s1
    h2 = a1 @ model["w2"] + model["b2"]
    s2 = _sigmoid(h2)
    a2 = h2 * s2
    out = a2 @ model["w3"] + model["b3"]
    return out, (inputs, h1, s1, a1, h2, s2, a2)


def _backward(
    model: dict[str, np.ndarray], cache: tuple[np.ndarray, ...], grad_out: np.ndarray
) -> dict[str, np.ndarray]:
    inputs, h1, s1, a1, h2, s2, a2 = cache
    grads = {
        "w3": a2.T @ grad_out,
        "b3": grad_out.sum(axis=0),
    }
    da2 = grad_out @ model["w3"].T
    dh2 = da2 * (s2 + h2 * s2 * (1.0 - s2))
    grads["w2"] = a1.T @ dh2
    grads["b2"] = dh2.sum(axis=0)
    da1 = dh2 @ model["w2"].T
    dh1 = da1 * (s1 + h1 * s1 * (1.0 - s1))
    grads["w1"] = inputs.T @ dh1
    grads["b1"] = dh1.sum(axis=0)
    return grads


def _adam_update(
    model: dict[str, np.ndarray],
    grads: dict[str, np.ndarray],
    first_moment: dict[str, np.ndarray],
    second_moment: dict[str, np.ndarray],
    step: int,
    learning_rate: float,
) -> None:
    beta1, beta2, eps = 0.9, 0.999, 1e-8
    for key in model:
        first_moment[key] = beta1 * first_moment[key] + (1.0 - beta1) * grads[key]
        second_moment[key] = beta2 * second_moment[key] + (1.0 - beta2) * grads[key] ** 2
        corrected_first = first_moment[key] / (1.0 - beta1**step)
        corrected_second = second_moment[key] / (1.0 - beta2**step)
        update = learning_rate * corrected_first / (np.sqrt(corrected_second) + eps)
        model[key] = (model[key] - update).astype(np.float32)


def train_ddpm(
    data: np.ndarray,
    *,
    steps: int,
    timesteps: int,
    seed: int,
    batch_size: int = 256,
    hidden: int = 128,
    learning_rate: float = 2e-3,
    progress=None,
) -> TrainedModel:
    """Train a noise-prediction network on the forward diffusion process.

    Theory: theory/ddpm.md#training-objective
    Validation: code/tests/test_ddpm.py::test_training_loss_is_finite
    """
    rng = np.random.default_rng(seed)
    betas = cosine_schedule(timesteps)
    alphas = 1.0 - betas
    abar = np.cumprod(alphas, dtype=np.float32)
    sqrt_abar = np.sqrt(abar)
    sqrt_one_minus = np.sqrt(1.0 - abar)
    model = _init_mlp(rng, hidden)
    first_moment = {key: np.zeros_like(value) for key, value in model.items()}
    second_moment = {key: np.zeros_like(value) for key, value in model.items()}
    losses = np.empty(steps, dtype=np.float32)

    for step in range(1, steps + 1):
        indices = rng.integers(0, len(data), size=batch_size)
        x0 = data[indices]
        t = rng.integers(0, timesteps, size=batch_size)
        noise = rng.standard_normal(x0.shape, dtype=np.float32)
        xt = sqrt_abar[t][:, None] * x0 + sqrt_one_minus[t][:, None] * noise
        inputs = np.concatenate([xt, time_features(t, timesteps)], axis=1)
        prediction, cache = _forward(model, inputs)
        difference = prediction - noise
        losses[step - 1] = np.mean(difference * difference, dtype=np.float64)
        grads = _backward(model, cache, (2.0 / difference.size) * difference)
        _adam_update(model, grads, first_moment, second_moment, step, learning_rate)
        if progress is not None:
            progress(step, steps)

    return TrainedModel(model, betas, losses)


def sample_ddpm(
    trained: TrainedModel, n: int, *, seed: int = 0, progress=None
) -> np.ndarray:
    """Draw samples with the reverse diffusion process.

    Theory: theory/ddpm.md#sampling
    Validation: code/tests/test_ddpm.py::test_sampler_shapes_and_finiteness
    """
    rng = np.random.default_rng(seed)
    betas = trained.betas
    alphas = 1.0 - betas
    abar = np.cumprod(alphas, dtype=np.float32)
    sqrt_abar = np.sqrt(abar)
    sqrt_one_minus = np.sqrt(1.0 - abar)
    steps = len(betas)
    x = rng.standard_normal((n, 2), dtype=np.float32)

    for index in range(steps - 1, -1, -1):
        t = np.full(n, index, dtype=np.int64)
        inputs = np.concatenate([x, time_features(t, steps)], axis=1)
        prediction, _ = _forward(trained.params, inputs)
        x0 = (x - sqrt_one_minus[index] * prediction) / sqrt_abar[index]
        x0 = np.clip(x0, -8.0, 8.0)
        abar_previous = float(abar[index - 1]) if index > 0 else 1.0
        one_minus_abar = 1.0 - float(abar[index])
        beta = float(betas[index])
        mean = (
            math.sqrt(abar_previous) * beta / one_minus_abar * x0
            + math.sqrt(float(alphas[index]))
            * (1.0 - abar_previous)
            / one_minus_abar
            * x
        )
        if index > 0:
            beta_tilde = beta * (1.0 - abar_previous) / one_minus_abar
            noise = rng.standard_normal(x.shape, dtype=np.float32)
            x = mean + math.sqrt(beta_tilde) * noise
        else:
            x = mean
        if progress is not None:
            progress(steps - index, steps)

    return x.astype(np.float32)
