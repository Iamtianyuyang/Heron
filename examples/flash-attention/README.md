# FlashAttention 论文与官方实现示例

这是一个用于演示「论文—原理—官方代码」逐段对照的复杂示例工程。

- 论文：[`papers/flash-attention.pdf`](papers/flash-attention.pdf)，*FlashAttention: Fast and Memory-Efficient Exact Attention with IO-Awareness*（Tri Dao、Daniel Y. Fu、Stefano Ermon、Atri Rudra、Christopher Ré，arXiv:2205.14135v2）。
- 代码：[`code/`](code/)，官方 FlashAttention 仓库快照，包含 `flash_attn` Python/Triton 接口、`csrc` CUDA/C++ 内核、`hopper` SM90 TMA/GMMA 实现、`tests`、`benchmarks` 与构建脚本，共约 940 个文件。原有 BSD 3-Clause 许可与 `LICENSE`、`AUTHORS` 保留在 `code/` 中。
- 标注：[`theory/links.yaml`](theory/links.yaml)，schema 4，共 **10 个论文区域（其中一个嵌套子区域）与 23 条代码关联**。所有论文区域的页面坐标、引文锚点与摘要哈希都由 Heron 的 PDF 文本层实际计算；代码关联的片段、起止行与哈希均与 `code/` 中的文件逐一核对。

## 标注地图

| 论文区域（页码） | 标注内容 | 关联的实现 |
| --- | --- | --- |
| 第 1 页 · IO-aware 分块注意力 | 用 tiling 把 Q/K/V 分块搬入 SRAM，避免将 N×N 注意力矩阵物化到 HBM | `flash_attn/flash_attn_triton.py` 的 `_fwd_kernel` 常驻 Q / 分块循环与 `_flash_attn_forward` 资源分配；`flash_attn_interface.py` 的单内核前向分发 |
| 第 4 页 · 标准注意力的 HBM 瓶颈 | 标准注意力为 S、P 付出 O(N²) 显存与访存；FlashAttention 反向只保存 O(N) 状态 | Triton `FlashAttnQKVPackedFunc` 只缓存 QKV/O/LSE；接口 `FlashAttnFunc` 的 `save_for_backward` |
| 第 4 页 · Tiling：分块与合并 | 按 B_r、B_c 切分 Q/K/V，逐块计算再合并 | Hopper 主循环的 `TileShape_MNK` / `kBlockM` / `kBlockN` 配置；Triton 的 `BLOCK_N` 循环 |
| 第 5 页 · Online softmax | 增量维护 m 与 ℓ，按 `\tilde{P}_{ij} = \exp(S_{ij} - m_{ij})` 计算未归一化概率并重缩放累计输出 | Triton `_fwd_kernel` 的 `m_ij/l_ij/acc_o_scale` 与 LSE 更新；CUDA `softmax.h` 的 `softmax_rescale_o` |
| 第 5 页 · 反向重计算 | 不缓存 S/P，用保存的 O、LSE、QKV 在 SRAM 中重算梯度 | Triton `_bwd_preprocess_do_o_dot`；`FlashAttnFunc` 的 CUDA 反向调度 |
| 第 5 页 · 选择性重计算（子区域） | 只保留 (m, ℓ) 与 O，反向按列块由 LSE 恢复 P | Triton `_bwd_kernel_one_col_block` 用 LSE 重算 P；CUDA `normalize_softmax_lse` 写出 LSE |
| 第 5 页 · Kernel fusion | QKᵀ、softmax、mask/dropout 与 PV 融合在单个 CUDA 内核 | `csrc/flash_attn/src/flash_fwd_kernel.h` 的 `n_block` 主循环：softmax → rP → dropout → GEMM 累加 `acc_o` |
| 第 5 页 · 定理 1：精确结果与 O(N) 额外显存 | 精确 softmax(QKᵀ)V，FLOPs 为 O(N²d)，额外显存 O(N) | `flash_attn_func` 返回 `out` 与 `softmax_lse` 的形状约定；`Flash_fwd_params` 的 LSE 指针与缩放参数 |
| 第 6 页 · 定理 2：HBM 访问复杂度 | 标准注意力 Θ(Nd+N²) vs FlashAttention Θ(N²d²/M) 次 HBM 访问 | `_get_block_size_n` 按架构/head_dim/dropout/causal 选择块大小；Triton `BLOCK_M/BLOCK_N` 启发式与 autotune 配置 |
| 第 7 页 · Block-sparse 扩展 | 给定 0/1 块掩码，只计算非零块、跳过零块 | `convert_blockmask` 压缩列索引；`fwd_block` 块稀疏内核；`FlashBlocksparseAttention` 缓冲区；`FlashBlocksparseAttnFun` 反向 |

## 在 Heron 中查看

1. 打开项目后，左侧「对照目录」会列出 `flash-attention.pdf` 与 10 张中文原理卡片。
2. 点击任意卡片或点击论文上的高亮区域，会同时定位论文页码/原文与右侧对应源码行；右侧显示函数名和精确行段。
3. 工具栏可切换「阅读 / 框选 / 连线」，查看论文块与代码块之间的连线；「全部文件」可浏览约 940 个真实仓库文件。
4. 子区域「选择性重计算：只留 (m, ℓ) 与 O」嵌套在「反向重计算：不存 N×N 中间矩阵」之下，可在大区间内看到更细的推理。

## 来源与许可

- 论文：Tri Dao, Daniel Y. Fu, Stefano Ermon, Atri Rudra, Christopher Ré, *FlashAttention: Fast and Memory-Efficient Exact Attention with IO-Awareness*, arXiv:2205.14135v2（2022）。PDF 为论文公开版本，版权归原作者所有。
- 代码：官方 FlashAttention 仓库快照，BSD 3-Clause License，见 `code/LICENSE` 与 `code/AUTHORS`。示例未修改源码语义，仅将其作为研究与演示材料。
