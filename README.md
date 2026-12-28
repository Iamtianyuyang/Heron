<h1 align="center"><img src="assets/brand/icons/logo-128.png" alt="" width="44" align="absmiddle"> Heron</h1>

<p align="center"><strong>Trace an equation to the lines of code that implement it.</strong></p>

<p align="center">
  <a href="docs/media/heron-demo.mp4">Watch Heron trace FlashAttention from paper to code (0:40)</a> ·
  <a href="https://github.com/Iamtianyuyang/Heron/releases/tag/v0.0.65">Windows preview</a> ·
  <a href="docs/media/flash-attention.zip?raw=true">Download the example</a>
</p>

[![Clicking numbers 1 to 4 on line 10 of FlashAttention Algorithm 1 selects the corresponding variables in the Triton kernel. Clicking 3 in the code returns to the paper.](docs/media/heron-preview.gif)](docs/media/heron-demo.mp4)

[FlashAttention](examples/flash-attention/papers/flash-attention.pdf) spans 34 pages. The accompanying [code tree](examples/flash-attention/code) contains 938 files. Where does the matrix multiplication on page 5 happen?

In Heron, ask Codex to find the implementation and review the proposed link. Or connect the paper and code yourself, down to individual variables. Click **4** in Algorithm 1 to jump to `l_ij` on [line 217](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L217). Write a formula between paragraphs or attach a note to the link without editing the PDF.

[Download the 40-second video](docs/media/heron-demo.mp4?raw=true) · 2560 × 1440 · Chinese captions · No audio

## Try FlashAttention on Windows

1. Download the [v0.0.65 Windows x64 ZIP][windows] and extract it. This is an unsigned pre-release. Keep `heron-gpui.exe` and `heron-mcp.exe` together.
2. Extract the [FlashAttention example](docs/media/flash-attention.zip?raw=true), or use [`examples/flash-attention`](examples/flash-attention) from a checkout. It includes the paper by Dao et al., a snapshot of the [authors’ code](examples/flash-attention/code), and 23 links. You can follow the walkthrough without installing CUDA or running the kernels.
3. Start `heron-gpui.exe`, choose **打开项目** (Open project), and select the **`flash-attention` folder** containing `project.yaml`.

The desktop controls are in Chinese. In the video, the window is 2560 × 1440 with the divider about 45% of the way across. Drag the divider until the paper and code are comfortable to read together. **设置 → 顶栏和侧栏字号 → 小** reduces the size of the navigation text.

[Release notes][release] · [SHA-256 checksum][checksum] · [All releases](https://github.com/Iamtianyuyang/Heron/releases)

## Try the two workflows in the video

### 00:02 · Ask Codex to find the code

On page 5, line 9 of Algorithm 1 computes $S_{ij} = Q_i K_j^\top$. With [Codex paired through MCP](docs/mcp.md#connect-the-current-project), box the equation, choose **问 AI → 找对应代码** (Ask AI → Find matching code), then send the copied question to Codex. For this example, ask it to check the forward kernel in `flash_attn_triton.py`.

Codex read the selected passage, checked the source, and proposed [line 183](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L183). In `qk += tl.dot(q, k, trans_b=True)`, the kernel transposes the key block. Select the proposal to preview the dashed line. Choose **采纳并连线** (Accept and link) to save it as a solid line. The video cuts out the wait for Codex.

### 00:13 · Make your own links and annotations

In **关联** (Links), select **Online softmax 增量更新** under page 5. Open [lines 211–226 of the Triton kernel](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L211-L226). To recreate the four numbered pairs shown in the clip, first box each symbol on line 10, choose **绑定参数** (Bind parameter), then click its variable in the code.

| Number | Symbol on line 10 | Triton variable | What to look for |
| --- | --- | --- | --- |
| 1 | $\tilde m_{ij}$ | [`m_ij` · 215](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L215) | Shift used before exponentiation |
| 2 | $S_{ij}$ | [`qk` · 215](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L215) | Scores before applying `softmax_scale` |
| 3 | $\tilde P_{ij}$ | [`p` · 216](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L216) | Exponential weights |
| 4 | $\tilde \ell_{ij}$ | [`l_ij` · 217](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L217) | Row sums of those weights |

Now box **all of line 10**, select [lines 215–217](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L215-L217), and choose **关联代码** (Link code). Heron aligns the blocks and groups the four numbers beside the equation.

At **00:19**, click **1** through **4** in the paper to follow each pair. Click **3** beside the code to return to the matching symbol. The spotlight and arrows highlight the jumps in the video.

![FlashAttention page 5 in Heron, with the four numbered pairs and the connection to the forward kernel](docs/media/flash-attention.png)

At **00:26**, choose **剪开** (Cut) and click just below Algorithm 1. Enter the row sum in LaTeX, select **渲染** (Rendered), then **保存** (Save).

```latex
\ell_{ij} = \sum_k e^{s_k - m_{ij}}
```

At **00:33**, select the linked block on line 10 and choose **批注** (Annotate). The note in the video records that [line 217](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L217) sums each row of the current block. Save it to keep that observation beside the equation.

## Write your own paper

For a separate, editable example, open [Stable Softmax](examples/stable-softmax) ([download ZIP](docs/media/stable-softmax.zip?raw=true)). It includes a [one-page manuscript](examples/stable-softmax/theory/main.tex), the [PDF](examples/stable-softmax/papers/softmax.pdf), and a [runnable Python example](examples/stable-softmax/code/softmax.py).

Choose **LaTeX → 三栏** (Three columns), then **编译** (Compile). Edit the manuscript on the left, check the typeset result in the middle, and keep Python on the right. You can also link a selection in the LaTeX source to code.

![Heron showing theory/main.tex, its compiled one-page PDF, and softmax.py in three columns](docs/media/heron-latex.png)

Compiling this manuscript requires `pdflatex` on your PATH and the `geometry` and `xcolor` packages. Heron also supports XeLaTeX. The supplied PDF is ready to read without a TeX installation.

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
