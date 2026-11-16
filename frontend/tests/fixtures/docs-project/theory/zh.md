# 扩散模型理论笔记

这份中文文档用于检查理论阅读器在中文字体、长段落、行内公式和块公式下的排版。
正文应当保持舒适的行高与阅读宽度，标题层级清楚，代码块和列表不挤压正文。

## 前向过程

给定数据点 $x_0$，前向过程产生

$$
q(x_t \mid x_0) = \mathcal{N}\left(\sqrt{\bar\alpha_t}\,x_0,\ (1-\bar\alpha_t)\,I\right),
$$

其中 $\alpha_t = 1-\beta_t$，$\bar\alpha_t = \prod_{s=1}^{t}\alpha_s$。单步采样为

$$
x_t = \sqrt{\bar\alpha_t}\,x_0 + \sqrt{1-\bar\alpha_t}\,\epsilon,\qquad \epsilon\sim\mathcal{N}(0,I).
$$

前向采样器的实现位于 [`forward_sample`](../code/demo.py#L6-L7)。这是一条显式
文件链接，阅读器可以据此显示“关联代码”，但不能从正文推断其他映射。

## 训练目标

网络 $\epsilon_\theta(x_t,t)$ 预测产生 $x_t$ 的噪声。简化后的目标为

$$
L = \mathbb{E}_{t,x_0,\epsilon}\left[\left\|\epsilon-\epsilon_\theta\left(\sqrt{\bar\alpha_t}x_0+\sqrt{1-\bar\alpha_t}\epsilon,\ t\right)\right\|^2\right].
$$

训练目标的实现位于 [`training_objective`](../code/demo.py#L10-L12)。英文笔记中的
对应章节是 [Training objective](long-form.md#training-objective)。

### 实现约束

- 先读取噪声调度，再开始采样。
- 训练目标与采样器保持独立。
- 记录损失，便于后续检查。
- 损失有限并不证明方法在科学上正确。

## 采样

生成从 $x_T\sim\mathcal{N}(0,I)$ 开始，并应用

$$
x_{t-1} = \frac{\sqrt{\bar\alpha_{t-1}}\beta_t}{1-\bar\alpha_t}\hat x_0
+ \frac{\sqrt{\alpha_t}(1-\bar\alpha_{t-1})}{1-\bar\alpha_t}x_t
+ \sqrt{\tilde\beta_t}\,z.
$$

最后一步省略噪声项。窄面板下公式可以横向滚动，但不能被裁切。

## 参数

| 符号 | 含义 | 典型值 |
| --- | --- | --- |
| $T$ | 扩散步数 | 1000 |
| $\beta_1$ | 初始噪声水平 | 0.0001 |
| $\beta_T$ | 最终噪声水平 | 0.02 |

## 参考

- Ho、Jain 与 Abbeel，[Denoising Diffusion Probabilistic Models](https://arxiv.org/abs/2006.11239)，2020。
- 返回[前向过程](#前向过程)。
