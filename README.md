<h1 align="center"><img src="assets/brand/icons/logo-128.png" alt="" width="44" align="absmiddle"> Heron</h1>

<p align="center"><strong>Trace an equation to the lines of code that implement it.</strong></p>

<p align="center">
  <a href="docs/media/heron-demo.mp4">Watch the FlashAttention and Codex demo (2:00)</a> ·
  <a href="https://github.com/Iamtianyuyang/Heron/releases/tag/v0.0.65">Windows preview</a> ·
  <a href="docs/media/flash-attention.zip?raw=true">Download the example</a>
</p>

[![Clicking numbers 1 to 4 on line 10 of FlashAttention Algorithm 1 selects the corresponding variables in the Triton kernel. Clicking 3 in the code returns to the paper.](docs/media/heron-preview.gif)](docs/media/heron-demo.mp4)

On page 5 of [FlashAttention](examples/flash-attention/papers/flash-attention.pdf), line 10 of Algorithm 1 packs three calculations into a single step. Which line computes the row sum? Click **4** in the paper and Heron selects **`l_ij`** on [line 217](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L217). Click the matching number in the code to go back.

Heron is a local desktop app for reading papers alongside source code. Connect a passage to an implementation, pair individual symbols with variables, and add your own LaTeX between paragraphs. When you write your own paper, keep the manuscript, compiled PDF, and code open together.

[Download the full video](docs/media/heron-demo.mp4?raw=true) · 2560 × 1440 · Chinese captions · No audio

## Try FlashAttention on Windows

1. Download the [v0.0.65 Windows x64 ZIP][windows] and extract it. This is an unsigned pre-release. Keep `heron-gpui.exe` and `heron-mcp.exe` together.
2. Extract the [FlashAttention example](docs/media/flash-attention.zip?raw=true), or use [`examples/flash-attention`](examples/flash-attention) from a checkout. It includes the paper by Dao et al., a snapshot of the [authors’ code](examples/flash-attention/code), and 23 links. You can follow the walkthrough without installing CUDA or running the kernels.
3. Start `heron-gpui.exe`, choose **打开项目** (Open project), and select the **`flash-attention` folder** containing `project.yaml`.

The desktop controls are in Chinese. In the video, the window is 2560 × 1440 with the divider about 45% of the way across. Drag the divider until the paper and code are comfortable to read together. **设置 → 顶栏和侧栏字号 → 小** reduces the size of the navigation text.

[Release notes][release] · [SHA-256 checksum][checksum] · [All releases](https://github.com/Iamtianyuyang/Heron/releases)

## Follow the walkthrough

### 00:03 · Compare the CUDA and Triton implementations

In **关联** (Links), select **Online softmax 增量更新** under page 5. The same passage leads to [`softmax.h`](examples/flash-attention/code/csrc/flash_attn/src/softmax.h#L136-L167) and two ranges of the Triton kernel. Choose [`flash_attn_triton.py`, lines 211–226](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L211-L226).

### 00:15 · Pair four symbols, then connect the whole line

The video adds these pairs to the supplied example. On line 10 of **Algorithm 1**, draw a small box around the first symbol below, choose **绑定参数** (Bind parameter), then click the matching variable in the code. Repeat in order to get the same numbers.

| Number | Symbol on line 10 | Triton variable | What to look for |
| --- | --- | --- | --- |
| 1 | $\tilde m_{ij}$ | [`m_ij` · 215](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L215) | Shift used before exponentiation |
| 2 | $S_{ij}$ | [`qk` · 215](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L215) | Scores before applying `softmax_scale` |
| 3 | $\tilde P_{ij}$ | [`p` · 216](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L216) | Exponential weights |
| 4 | $\tilde \ell_{ij}$ | [`l_ij` · 217](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L217) | Row sums of those weights |

Now box **all of line 10**, select [lines 215–217](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L215-L217), and choose **关联代码** (Link code). Heron aligns the blocks and groups the four numbers beside the equation.

### 00:38 · Jump between the paper and the kernel

Click **1**, **2**, **3**, and **4** beside the paper to follow each pair. Click **3** beside the code to find the corresponding weights in the paper. The video adds a spotlight and arrows to make the jumps easier to follow.

![FlashAttention page 5 in Heron, with the four numbered pairs and the connection to the forward kernel](docs/media/flash-attention.png)

The pairs help you compare the two formulations. For example, the paper takes a row maximum over the current block. The Triton code on line 215 also takes `lse_i` into account when choosing its shift.

### 00:55 · Add a note without changing the PDF

Choose **剪开** (Cut) and click just below Algorithm 1. To spell out the row sum for one row, enter this LaTeX in the gap.

```latex
\ell_{ij} = \sum_k e^{s_k - m_{ij}}
```

Choose **LaTeX**, **渲染** (Rendered), or **两者** (Both), then **保存** (Save). Use **原文** (Original) to compare the page with and without your insertion.

### 01:13 · Ask Codex to find the implementation over MCP

Line 9 of Algorithm 1 computes $S_{ij} = Q_i K_j^\top$. This segment starts with [Codex already paired with Heron](docs/mcp.md#connect-the-current-project). To try it yourself, box line 9, choose **问 AI → 找对应代码** (Ask AI → Find matching code), then send the copied question to the paired Codex chat. Ask for the shortest matching range in the Triton forward kernel.

Codex picked up the selection with `heron_take_task`, checked the source with `heron_find_code`, and returned a candidate with `heron_submit_result`. The video condenses the wait and shows the actual call sequence. On [line 183](examples/flash-attention/code/flash_attn/flash_attn_triton.py#L183), `qk += tl.dot(q, k, trans_b=True)` uses the transpose of the key block.

Select the candidate to preview the dashed line. **查看记录** (View log) shows which files Codex consulted. Choose **采纳并连线** (Accept and link) to save the connection as a solid line. A proposal stays temporary until you accept it.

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
