import type {
  AgentResult,
  Bridge,
  ProjectFile,
  ProjectInfo,
  ProjectTree,
  Settings,
} from "../lib/types";

const project: ProjectInfo = {
  name: "DDPM 2D research example",
  description:
    "A compact NumPy reimplementation of denoising diffusion, trained and sampled locally on an eight-Gaussian distribution.",
  root: "浏览器预览 · examples/ddpm-2d",
  branch: null,
  revision: null,
  dirty: false,
  missingDirs: ["data"],
};

const tree: ProjectTree = {
  truncated: false,
  entries: [
    { path: "code", kind: "dir", size: null },
    { path: "code/ddpm.py", kind: "file", size: 18420 },
    { path: "code/tests", kind: "dir", size: null },
    { path: "code/tests/test_ddpm.py", kind: "file", size: 3820 },
    { path: "experiments", kind: "dir", size: null },
    { path: "experiments/README.md", kind: "file", size: 812 },
    { path: "experiments/run_demo.py", kind: "file", size: 3600 },
    { path: "papers", kind: "dir", size: null },
    { path: "papers/README.md", kind: "file", size: 402 },
    { path: "research", kind: "dir", size: null },
    { path: "research/README.md", kind: "file", size: 612 },
    { path: "theory", kind: "dir", size: null },
    { path: "theory/ddpm.md", kind: "file", size: 3900 },
    { path: "project.yaml", kind: "file", size: 212 },
  ],
};

const files: Record<string, string> = {
  "project.yaml": String.raw`schema_version: "0.1"
name: DDPM 2D research example
description: A compact NumPy reimplementation of denoising diffusion, trained and sampled locally on an eight-Gaussian distribution.
`,
  "code/ddpm.py": String.raw`"""Compact NumPy implementation of DDPM for a 2D toy distribution.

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
`,
  "theory/ddpm.md": String.raw`# Denoising Diffusion Probabilistic Models

DDPM learns to reverse a gradual noising process. The model is trained to predict the noise added at each step, then generates data by starting from Gaussian noise and applying the learned reverse transitions. This example follows Ho et al., [Denoising Diffusion Probabilistic Models](https://arxiv.org/abs/2006.11239) (2020), on a two-dimensional synthetic distribution.

The implementation here is a compact NumPy reimplementation written for this demo. It is not the [official TensorFlow code](https://github.com/hojonathanho/diffusion), and it does not reproduce image-generation results.

## Forward process

Given a data point $x_0$, the forward process produces

$$
q(x_t \mid x_0) = \mathcal{N}\left(\sqrt{\bar\alpha_t}\,x_0,\ (1-\bar\alpha_t)\,I\right),
$$

where $\alpha_t = 1-\beta_t$ and $\bar\alpha_t = \prod_{s=1}^{t}\alpha_s$. A single sample is obtained as

$$
x_t = \sqrt{\bar\alpha_t}\,x_0 + \sqrt{1-\bar\alpha_t}\,\epsilon,\qquad \epsilon\sim\mathcal{N}(0,I).
$$

At the end of the chain, $x_T$ is approximately Gaussian noise, so generation can start from a standard normal sample.

## Training objective

The network $\epsilon_\theta(x_t,t)$ predicts the noise that produced $x_t$. The simplified objective is

$$
L = \mathbb{E}_{t,x_0,\epsilon}\left[\left\|\epsilon-\epsilon_\theta\left(\sqrt{\bar\alpha_t}x_0+\sqrt{1-\bar\alpha_t}\epsilon,\ t\right)\right\|^2\right].
$$

This example trains the objective directly with a small multilayer perceptron, sinusoidal time features, and Adam. Gradients are derived and applied by hand in NumPy.

## Sampling

Generation starts with $x_T\sim\mathcal{N}(0,I)$ and applies

$$
x_{t-1} = \frac{\sqrt{\bar\alpha_{t-1}}\beta_t}{1-\bar\alpha_t}\hat x_0
+ \frac{\sqrt{\alpha_t}(1-\bar\alpha_{t-1})}{1-\bar\alpha_t}x_t
+ \sqrt{\tilde\beta_t}\,z,
$$

with $\hat x_0 = (x_t-\sqrt{1-\bar\alpha_t}\,\epsilon_\theta(x_t,t))/\sqrt{\bar\alpha_t}$ and $\tilde\beta_t = \beta_t(1-\bar\alpha_{t-1})/(1-\bar\alpha_t)$. The final step omits the noise term.

## Noise schedule

The demo uses the cosine schedule from Nichol and Dhariwal, [Improved Denoising Diffusion Probabilistic Models](https://arxiv.org/abs/2102.09672) (2021), so a short chain still ends close to Gaussian noise.

## This implementation

- Data: eight Gaussians on a circle of radius 3.5 with standard deviation 0.28, generated locally from a seed.
- Model: two hidden SiLU layers with 128 units and 16 sinusoidal time features.
- Training: 5000 Adam steps with batch size 256 and learning rate 0.002 by default.
- Outputs: a side-by-side sample plot, a training-loss plot, and the generated points as npz.

The demo is intentionally small. It shows that a diffusion model can be trained and evaluated locally, not that this network matches published sample quality.

## Validation

Tests check schedule monotonicity, finite training losses, sampler shape and determinism, and the experiment script. The experiment records losses and sample statistics for inspection. These checks verify numerical health, not scientific correctness of the method or its outputs.
`,
};

let settings: Settings = {
  python: null,
  agentProgram: null,
  agentArgs: [],
  dataDir: "浏览器预览",
  pluginsRoot: "浏览器预览",
  version: "0.0.1",
};

let opened = false;

export function createPreviewBridge(): Bridge {
  return {
    mode: "preview",
    canOpenExample: true,
    async openProject() {
      throw new Error(
        "浏览器预览无法打开本地文件夹。请打开 DDPM 2D 示例，或在 Heron 桌面应用中打开项目。",
      );
    },
    async openExampleProject(): Promise<ProjectInfo> {
      opened = true;
      return project;
    },
    async getOpenProject(): Promise<ProjectInfo | null> {
      return null;
    },
    async closeProject() {
      opened = false;
    },
    async getProjectTree(): Promise<ProjectTree> {
      if (!opened) {
        throw new Error("请先打开示例项目");
      }
      return tree;
    },
    async readProjectFile(path: string): Promise<ProjectFile> {
      const content = files[path];
      if (content === undefined) {
        throw new Error(
          "浏览器预览没有内置这个文件；打开真实项目后由 Heron 读取。",
        );
      }
      return { path, content };
    },
    async getSettings(): Promise<Settings> {
      return settings;
    },
    async updateSettings(input): Promise<Settings> {
      settings = {
        ...settings,
        python: input.python.trim() ? input.python.trim() : null,
        agentProgram: input.agentProgram.trim() ? input.agentProgram.trim() : null,
        agentArgs: input.agentArgs.map((arg) => arg.trim()).filter(Boolean),
      };
      return settings;
    },
    async runProjectAgent(): Promise<AgentResult> {
      throw new Error(
        "浏览器预览不连接本地 Agent。配置 ACP 适配器后，请使用 Heron 桌面应用。",
      );
    },
    async cancelAgent() {},
    async respondPermission() {},
  };
}
