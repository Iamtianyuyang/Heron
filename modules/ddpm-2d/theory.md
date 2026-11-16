# Denoising Diffusion Probabilistic Models

DDPM learns to reverse a gradual noising process. The model is trained to predict the noise added at each step, then generates data by starting from Gaussian noise and applying the learned reverse transitions. This module follows Ho et al., [Denoising Diffusion Probabilistic Models](https://arxiv.org/abs/2006.11239) (2020), on a two-dimensional synthetic distribution.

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

This module trains the objective directly with a small multilayer perceptron, sinusoidal time features, and Adam. Gradients are derived and applied by hand in NumPy.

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
- Outputs: a side-by-side sample plot, a training-loss plot, and the generated points as `npz`.

The demo is intentionally small. It shows that a diffusion model can be trained and evaluated locally, not that this network matches published sample quality.

## Validation

Tests check schedule monotonicity, finite training losses, sampler shape and determinism, and the Runner protocol. Run-level checks require finite metrics and a final-to-initial loss ratio of at most 0.9. These checks verify numerical health, not scientific correctness of the method or its outputs.
