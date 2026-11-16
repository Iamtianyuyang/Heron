# Diffusion Theory Notes

This document is a long-form fixture for the Heron theory reader. It mixes running
prose with inline formulas, display formulas, code blocks, tables, lists, quotes,
cross-document links, and explicit links into the project's `code/` directory.
The reader must stay comfortable at a wide desktop width and remain readable when
the theory panel is narrowed by the source split.

The notes describe a compact denoising diffusion model. They are intentionally
verbose so that typography, line length, heading hierarchy, and scroll restoration
can be inspected with realistic content instead of a short placeholder. Nothing in
this fixture is a published result; it exists to exercise the interface.

## Forward process

Given a data point $x_0$, the forward process produces

$$
q(x_t \mid x_0) = \mathcal{N}\left(\sqrt{\bar\alpha_t}\,x_0,\ (1-\bar\alpha_t)\,I\right),
$$

where $\alpha_t = 1-\beta_t$ and $\bar\alpha_t = \prod_{s=1}^{t}\alpha_s$. A single
sample is obtained as

$$
x_t = \sqrt{\bar\alpha_t}\,x_0 + \sqrt{1-\bar\alpha_t}\,\epsilon,\qquad \epsilon\sim\mathcal{N}(0,I).
$$

At the end of the chain, $x_T$ is approximately Gaussian noise, so generation can
start from a standard normal sample. The forward sampler is implemented in
[`forward_sample`](../code/demo.py#L6-L7).

### Noise schedule

The fixture uses a cosine schedule so that a short chain still ends close to
Gaussian noise. The schedule is a plain list of positive values; the reader only
needs to show the formula and the list without clipping either one.

## Training objective

The network $\epsilon_\theta(x_t,t)$ predicts the noise that produced $x_t$. The
simplified objective is

$$
L = \mathbb{E}_{t,x_0,\epsilon}\left[\left\|\epsilon-\epsilon_\theta\left(\sqrt{\bar\alpha_t}x_0+\sqrt{1-\bar\alpha_t}\epsilon,\ t\right)\right\|^2\right].
$$

The fixture implementation is in
[`training_objective`](../code/demo.py#L10-L12). This is an explicit link from the
document to a file and a line range; the reader may show it as an association, but
it must not infer any other mapping from the prose.

The same objective is repeated in the [Chinese notes](zh.md#训练目标) so that
cross-document links and non-Latin anchors can be checked.

## Sampling

Generation starts with $x_T\sim\mathcal{N}(0,I)$ and applies

$$
x_{t-1} = \frac{\sqrt{\bar\alpha_{t-1}}\beta_t}{1-\bar\alpha_t}\hat x_0
+ \frac{\sqrt{\alpha_t}(1-\bar\alpha_{t-1})}{1-\bar\alpha_t}x_t
+ \sqrt{\tilde\beta_t}\,z,
$$

with $\hat x_0 = (x_t-\sqrt{1-\bar\alpha_t}\,\epsilon_\theta(x_t,t))/\sqrt{\bar\alpha_t}$
and $\tilde\beta_t = \beta_t(1-\bar\alpha_{t-1})/(1-\bar\alpha_t)$. The final step
omits the noise term. A narrow panel may scroll this formula horizontally; it must
not crop the right-hand side.

## Implementation notes

The fixture follows these rules:

1. Read the schedule before sampling.
2. Keep the training objective separate from the sampler.
3. Record the loss so that a run can be inspected later.
4. Do not claim that a passing loss proves scientific correctness.

> The notes describe the intended method. They are not a validation report and do
> not prove that the code matches the equations.

A small parameter table:

| Symbol | Meaning | Typical value |
| --- | --- | --- |
| $T$ | diffusion steps | 1000 |
| $\beta_1$ | first noise level | 0.0001 |
| $\beta_T$ | last noise level | 0.02 |
| $d$ | hidden width | 128 |

A configuration block:

```yaml
steps: 5000
batch_size: 256
learning_rate: 0.002
hidden: 128
```

## References

- Ho, Jain, and Abbeel, [Denoising Diffusion Probabilistic Models](https://arxiv.org/abs/2006.11239), 2020.
- Nichol and Dhariwal, [Improved Denoising Diffusion Probabilistic Models](https://arxiv.org/abs/2102.09672), 2021.
- An [anchor link back to the forward process](#forward-process).
- A [missing document](missing.md#absent-section) that must be reported as missing.
- A [missing code target](../code/absent.py#L4-L6) that must not become an association.
