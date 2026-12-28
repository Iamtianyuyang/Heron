<h1 align="center"><img src="assets/brand/icons/logo-128.png" alt="" width="44" align="absmiddle"> Heron</h1>

<p align="center"><strong>Trace an equation to the lines of code that implement it.</strong></p>

<p align="center">
  <a href="docs/media/heron-demo.mp4">Watch the 62-second demo</a> ·
  <a href="https://github.com/Iamtianyuyang/Heron/releases/tag/v0.0.65">Windows preview</a> ·
  <a href="docs/media/stable-softmax.zip?raw=true">Download the example</a>
</p>

[![Heron links the maximum shift in equation (2) to lines 12–17 of softmax.py. Open the full walkthrough.](docs/media/heron-preview.gif)](docs/media/heron-demo.mp4)

The paper calls it **m**. The Python implementation calls it **`offset`**. Draw a box around the equation, select the code, and connect them. The next time you open the project, you can follow the link in either direction.

Heron is a local desktop app for reading papers alongside source code and writing your own paper as you work. You can insert a mathematical note between paragraphs of a PDF or open a LaTeX manuscript, its compiled PDF, and the implementation side by side.

[Download the full video](docs/media/heron-demo.mp4?raw=true) · 2560 × 1440 · English captions · No audio

## Try it on Windows

1. Download the [v0.0.65 Windows x64 ZIP][windows] and extract it. This is an unsigned pre-release. Keep `heron-gpui.exe` and `heron-mcp.exe` together.
2. Extract the [stable softmax example](docs/media/stable-softmax.zip?raw=true). If you cloned this repository, use [`examples/stable-softmax`](examples/stable-softmax) directly.
3. Start `heron-gpui.exe`, choose **打开项目** (Open project), and select the **`stable-softmax` folder** containing `project.yaml`. The [paper](examples/stable-softmax/papers/softmax.pdf) and [Python implementation](examples/stable-softmax/code/softmax.py) open together.

The desktop controls are in Chinese. The walkthrough uses a 2560 × 1440 window with **设置 → 顶栏和侧栏字号 → 小** (Settings → Top bar and sidebar font size → Small).

[Release notes][release] · [SHA-256 checksum][checksum] · [All releases](https://github.com/Iamtianyuyang/Heron/releases)

## Follow the example

### Connect the paper to Python

In equation (1), evaluating `exp(1000)` directly would overflow. Equation (2) subtracts the largest score before exponentiation. Where does that happen in the code?

1. Drag a rectangle around **equation (2)**, including the definition of *m*.
2. Select [lines 12–17](examples/stable-softmax/code/softmax.py#L12-L17) from `offset = max(scores)` through the return statement. Choose **关联代码** (Link code) in the floating menu.
3. Follow the blue line between the two selections. Reopen the same folder and choose **关联** (Links) in the sidebar to revisit the pair.

The example starts without any links so you can make the first one yourself. For a larger project with existing links, open [FlashAttention](examples/flash-attention).

### Put the explanation next to the equation

Choose **剪开** (Cut) and click just below equation (2). The page opens a space for your note. Enter this LaTeX expression directly in the gap.

```latex
\max_i (x_i-m) = 0 \qquad e^{x_i-m} \leq 1
```

Choose **LaTeX**, **渲染** (Rendered), or **两者** (Both), then **保存** (Save). Use **原文** (Original) to compare the page with and without your insertion. The PDF file stays unchanged.

To check the result, run `python examples/stable-softmax/code/softmax.py` from the repository root with Python 3. The script checks that `[1000, 1001, 1002]` and `[-2, -1, 0]` give the same probabilities and prints `[0.09, 0.245, 0.665]`.

### Write the paper alongside the implementation

Open **LaTeX**, choose **三栏** (Three columns), then **编译** (Compile). The example includes the [source of the paper](examples/stable-softmax/theory/main.tex). Edit the manuscript on the left, check the typeset result in the middle, and keep the Python implementation on the right. You can also link a selection in the LaTeX source to code.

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
