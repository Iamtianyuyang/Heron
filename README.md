<h1 align="center"><img src="assets/brand/icons/logo-128.png" alt="" width="44" align="absmiddle"> Heron</h1>

<p align="center"><strong>See how a paper’s algorithm maps to a codebase.</strong></p>

<p align="center">
  <a href="docs/media/heron-demo.mp4">Watch Codex map FlashAttention to Triton (0:58)</a> ·
  <a href="https://github.com/Iamtianyuyang/Heron/releases/tag/v0.0.65">Windows preview</a> ·
  <a href="docs/media/flash-attention.zip?raw=true">Download the example</a>
</p>

[![From rowsum in FlashAttention to tl.sum(p, 1) on line 217. Codex proposes four links and Heron shows which variables implement the formula. A LaTeX note opens below the algorithm.](docs/media/heron-preview.gif)](docs/media/heron-demo.mp4)

Where does FlashAttention compute the row sum on page 5? Follow the line from `rowsum` in [Algorithm 1](examples/flash-attention/papers/flash-attention.pdf) to [`l_ij = tl.sum(p, 1)` in the Triton kernel](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L217).

Select the steps you want to understand and ask Codex where they appear in the [codebase](examples/flash-attention/code). In this example, **Codex quickly matched each step to a section of the Triton kernel** without a file name or line numbers. Review the suggested links in Heron and keep the ones you’ve checked.

Click a linked step to bring its code into view. In a separate query with the **current source build**, we asked Codex to match the symbols in step 10 to individual variables. Click **4** in the paper to find the row sum, then click the same number in the code to go back.

[Download the 58-second video](docs/media/heron-demo.mp4?raw=true) · 1920 × 1080 · Chinese captions · No audio

## Try FlashAttention on Windows

1. Download the [v0.0.65 Windows x64 ZIP][windows] and extract it. This is an unsigned pre-release. Keep `heron-gpui.exe` and `heron-mcp.exe` together.
2. Extract the [FlashAttention example](docs/media/flash-attention.zip?raw=true), or use [`examples/flash-attention`](examples/flash-attention) from a checkout. It includes the paper by Dao et al., a snapshot of the [authors’ code](examples/flash-attention/code), and 23 links. You can follow the walkthrough without installing CUDA or running the kernels.
3. Start `heron-gpui.exe`, choose **打开项目** (Open project), and select the **`flash-attention` folder** containing `project.yaml`.

The desktop controls are in Chinese. Drag the divider until the paper and code are comfortable to read together. **设置 → 顶栏和侧栏字号 → 小** reduces the size of the navigation text.

[Release notes][release] · [SHA-256 checksum][checksum] · [All releases](https://github.com/Iamtianyuyang/Heron/releases)

## From Algorithm 1 to the Triton kernel

On page 5, draw one box around **lines 9–12**. With [Codex paired through MCP](docs/mcp.md#connect-the-current-project), choose **问 AI → 按步骤细分** (Ask AI → Break into steps). Send the copied question to Codex and ask for the Triton forward pass, one source range per step, and an explanation of how the symbols on line 10 map to variables.

Codex located [`flash_attn_triton.py`](examples/flash-attention/code/flash_attn/flash_attn_triton.py). At **00:12**, the animation traces each proposed link from the algorithm to the kernel.

| Algorithm 1 | What to look for | Triton source |
| --- | --- | --- |
| 9 | Multiply the query block by the transposed key block | [182–183 · `qk`](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L182-L183) |
| 10 | Compute the weights and sum each row | [211–217 · `m_ij`, `p`, `l_ij`](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L211-L217) |
| 11 | Merge the current block with the running statistics | [250–252 · `m_i`, `l_i_new`, `lse_i`](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L250-L252) |
| 12 | Add the current block’s contribution to the output | [246–247 · `acc_o`](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L246-L247) |

Notice the last two steps appear in reverse order in the kernel. The code accumulates the output before updating the statistics and [normalizes it after the loop](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L254-L258).

Select a proposal to preview the dashed line. Choose **采纳并连线** (Accept and link) to save each match you’ve verified. The four accepted proposals bring the total to 27. At **00:18**, watch how selecting each step brings the corresponding lines into view.

### Follow a formula down to its variables

At **00:23**, the video switches to a separate query about step 10. The paper shifts the scores by the current block’s row maximum. The kernel also compares that value with the previous `lse_i`. If the previous value is larger, both the weights and the row sum shrink by the same factor.

**Automatic numbering in the current source build** requires matching builds of both `heron-gpui` and `heron-mcp`. Select line 10 and ask Codex to return four `bindings` in reading order for the Triton branch without bias. Check the symbol names and source locations in the reply, then choose **采纳并编号** (Accept and number). **仅连线** (Link only) keeps just the step. **补充编号** (Add numbers) adds pairs to an existing matching link. One undo reverses the group.

In the **v0.0.65 Windows preview**, pair symbols manually. Box a symbol, choose **绑定参数** (Bind parameter), then click its variable in the code.

| Number | Symbol on line 10 | Triton variable | What to look for |
| --- | --- | --- | --- |
| 1 | $\tilde m_{ij}$ | [`m_ij` · 215](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L215) | Shift used before exponentiation |
| 2 | $S_{ij}$ | [`qk` · 215](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L215) | Scores before applying `softmax_scale` |
| 3 | $\tilde P_{ij}$ | [`p` · 216](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L216) | Exponential weights |
| 4 | $\tilde \ell_{ij}$ | [`l_ij` · 217](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L217) | Row sums of those weights |

At **00:27**, follow **3** and **4** from the paper to the code. Click a number beside the code to return to the matching symbol. At **00:31**, watch the paper scroll. The link follows the formula while the code stays in place.

![FlashAttention page 5 in Heron, with the four numbered pairs and the connection to the forward kernel](docs/media/flash-attention.png)

At **00:36**, choose **批注** (Annotate) on the linked block. The note explains that [line 217](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L217) sums the weights in each row of the current block. Save the note and scroll the paper to see it move with the equation.

At **00:40**, choose **剪开** (Cut). Move the blue line just below Algorithm 1 and click to make room for a note. The video adds animated scissors to show where the page opens. Enter the LaTeX expression below, choose **渲染** (Rendered), then **保存** (Save). The note sits between the algorithm and the next paragraph. The original PDF stays intact.

```latex
\text{第 10 步：逐行求和}\quad \tilde{\ell}_{ij}[r] = \sum_k \tilde{P}_{ij}[r,k]
```

## Write your own paper

At **00:51**, the video shows Heron compiling [Stable Softmax](examples/stable-softmax) ([download ZIP](docs/media/stable-softmax.zip?raw=true)). This editable example includes a [one-page manuscript](examples/stable-softmax/theory/main.tex), the [PDF](examples/stable-softmax/papers/softmax.pdf), and a [runnable Python example](examples/stable-softmax/code/softmax.py).

Choose **LaTeX → 三栏** (Three columns), then **编译** (Compile). Edit the manuscript on the left, check the typeset result in the middle, and keep Python on the right. You can also link a selection in the LaTeX source to code.

![Heron showing theory/main.tex, its compiled one-page PDF, and softmax.py in three columns](docs/media/heron-latex.png)

Compiling this manuscript requires `pdflatex` on your PATH and the `geometry` and `xcolor` packages. Heron also supports XeLaTeX. The video shortens the wait for compilation. The supplied PDF is ready to read without a TeX installation.

## Where your work lives

| Location | Contents |
| --- | --- |
| Project folder | Papers, manuscripts, source code, and project files |
| Heron data directory | The SQLite workspace (`heron.db`), including links, annotations, and snapshot records, plus local settings |
| `theory/links.yaml` | Optional manual import and export, and first-open import for older projects |

Heron saves new links in SQLite. Reopening a registered project uses the saved workspace. You don't need to maintain a YAML file.

For a backup, close Heron and its MCP server, then copy **both the project and the Heron data directory**. On Windows the default is `%APPDATA%\dev.heron.desktop`. On Linux it is `$XDG_DATA_HOME/dev.heron.desktop` or `~/.local/share/dev.heron.desktop`. Set `HERON_DATA_DIR` before starting Heron to use a separate profile.

## Build from source

Heron uses Rust, GPUI, and SQLite. The repository [pins Rust 1.100.1](rust-toolchain.toml). From the repository root, build the desktop and the optional local MCP server together.

```sh
cargo build --release --locked -p heron-gpui -p heron-mcp
```

Run `target/release/heron-gpui` (`.exe` on Windows) and open an example folder. For a staged Windows build, the [PowerShell packaging script](scripts/package-windows.ps1) takes a new or empty destination. Linux [CI](docs/linux-ci.md) runs workspace checks. The v0.0.65 download is for Windows x64.

| For more detail | Start here |
| --- | --- |
| Connect a trusted external AI client to a selection | [Local MCP setup and pairing](docs/mcp.md) |
| Explore the desktop and storage layers | [Architecture](docs/architecture.md) |
| Change a feature and check it locally | [Feature guide](docs/feature-guide.md) · [Windows checklist](docs/windows-checklist.md) |

[windows]: https://github.com/Iamtianyuyang/Heron/releases/download/v0.0.65/Heron-v0.0.65-windows-x86_64.zip
[checksum]: https://github.com/Iamtianyuyang/Heron/releases/download/v0.0.65/Heron-v0.0.65-windows-x86_64.sha256
[release]: https://github.com/Iamtianyuyang/Heron/releases/tag/v0.0.65
