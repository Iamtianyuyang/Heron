"""Prepare a fresh, local DDPM sample for the paper/source pairing tests.

Usage: python scripts/e2e/ddpm-focus.py path/to/ddpm.pdf path/to/diffusion new/dir
The PDF is arXiv:2006.11239v2. The code is hojonathanho/diffusion at
1e0dceb3b3495bbe19116a5e1b3596cd0706c543. No downloads, user state or writes
to the originals. Supply the repository directory containing diffusion_tf.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
from pathlib import Path

PAPER = "papers/ddpm.pdf"
SOURCE = "code/diffusion_tf/diffusion_utils.py"
DIGEST = "aee5e07a802e8dfd2a386374c94fd61d1d056cb7e1e0fec4f28e8120ff5d8505"
CODE_DIGEST = "cd3b4c790d0803c2ae2bd6722e12500bd82e6cf699e5af2dd5d6fc7f5bc6ecee"
META = dict(source="user", review="confirmed", muted=False, created_at="", updated_at="")


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def box(page, origin, rect):
    # Page 2 measured at 432 dpi, pages 3 and 4 at 288 dpi. Store millionths.
    width, height = (3672, 4752) if page == 2 else (2448, 3168)
    x, y, w, h = rect
    x, y = x + origin[0], y + origin[1]
    return (round(x * 1e6 / width), round(y * 1e6 / height),
            round((x + w) * 1e6 / width), round((y + h) * 1e6 / height))


def make_links(lines, outer_only=False):
    regions, links = [], []

    def add(page, rect, title, note, first, last, color, parent=None, token=None):
        index = len(regions) + 1
        region_id = f"reg_gpui_{index:016x}"
        left, top, right, bottom = rect
        area = dict(page=page, left=left, top=top, right=right, bottom=bottom, digest=DIGEST)
        if parent:
            outer = next(r["theory"]["area"] for r in regions if r["id"] == parent)
            if not (page == outer["page"] and outer["left"] < left < right < outer["right"]
                    and outer["top"] < top < bottom < outer["bottom"]):
                raise ValueError(f"Out-of-bounds marker: {title}")
        raw = json.dumps(area, separators=(",", ":")).encode()
        quote = dict(text="", prefix="", suffix="", ordinal=1, hash="sha256:" + digest(raw))
        theory = dict(path=PAPER, heading=[], start=quote, end=quote, area=area)
        regions.append(dict(id=region_id, parent_id=parent, theory=theory, kind="other",
                            label=title, summary="", color=color, **META))
        if token:
            match = re.search(r"\b" + re.escape(token) + r"\b", lines[first - 1])
            if not match or first != last:
                raise ValueError(f"Expected {token} on line {first}")
            start, end = match.span()
        else:
            row = lines[first - 1]
            start, end = len(row) - len(row.lstrip()), len(lines[last - 1])
        snippet = "\n".join(lines[first - 1:last])[start:]
        if first == last:
            snippet = lines[first - 1][start:end]
        if token and snippet != token:
            raise ValueError(f"Unmatched token: {token}")
        code = dict(path=SOURCE, language=None, symbol=token, start=first, end=last,
                    start_column=start + 1, end_column=end + 1, snippet=snippet,
                    hash="sha256:" + digest(snippet.strip().encode()))
        links.append(dict(id=f"lnk_gpui_{index:016x}", region_id=region_id, role="implements",
                          theory=dict(path=PAPER, heading=[], quote=quote), code=code,
                          note=note, **META))
        return region_id

    formula = add(2, (170552, 859716, 830675, 914692), "前向扩散 · 公式（4）",
                  "q_sample 在第 114–115 行按累计系数加权原图和高斯噪声，得到第 t 步的样本。",
                  106, 116, 0)
    training = add(4, (170552, 101422, 493252, 222749), "Algorithm 1 Training",
                   "p_losses 先给图像加噪，再预测噪声。第 158 行计算预测值与真实噪声的均方误差。",
                   140, 163, 4)
    sampling = add(4, (500614, 101422, 829448, 221801), "Algorithm 2 Sampling",
                   "p_sample_loop 从高斯噪声开始，在第 201 行调用 p_sample 逐步还原样本。",
                   190, 208, 2)
    result = dict(schema=4, regions=regions, code_blocks=[], links=links, evidence=[])
    if outer_only:
        # Start the MCP review with existing parents and no saved children.
        return result
    # Every mark is tied to an exact, hash-checked occurrence, including
    # the zero-based loop index, and not just a similarly named variable.
    for parent, page, origin, pairs in [
        (formula, 2, (1350, 4230), [
            ((151, 34, 68, 51), "原始样本 x₀", 106, "x_start", "x₀ 是传入 q_sample 的原始样本。"),
            ((486, 17, 110, 69), "信号系数", 114, "sqrt_alphas_cumprod", "第 t 步的信号系数乘在原图上。"),
            ((683, 20, 209, 69), "噪声方差", 115, "sqrt_one_minus_alphas_cumprod",
             "论文给出方差，代码取平方根后乘以标准高斯噪声。"),
        ]),
        (training, 4, (400, 310), [
            ((106, 134, 46, 35), "训练样本 x₀", 140, "x_start", "训练的输入样本来自数据集。"),
            ((106, 174, 21, 31), "训练时间步 t", 150, "t", "调用 q_sample 时传入的时间步。"),
            ((106, 214, 28, 32), "训练噪声 ε", 148, "noise", "没有提供噪声时，从标准高斯分布采样。"),
        ]),
        (sampling, 4, (1220, 327), [
            ((68, 94, 50, 34), "初始噪声 x_T", 196, "img_0", "采样从最初的高斯噪声开始。"),
            ((121, 132, 23, 34), "逆向时间步 t", 198, "i_", "代码从 T−1 递减到 0，对应论文的 T 到 1。"),
            ((304, 227, 47, 43), "当前样本 xₜ", 201, "img_", "当前样本作为 x 传给单步采样函数。"),
            ((177, 319, 44, 37), "生成样本 x₀", 208, "img_final", "返回最后一次采样得到的结果。"),
        ]),
    ]:
        for color, (rect, name, line, token, note) in enumerate(pairs):
            add(page, box(page, origin, rect), name, note, line, line, color, parent, token)
    add(4, box(4, (400, 310), (219, 287, 516, 58)), "去噪损失",
        "训练噪声和模型预测值的平方差在第 158 行求平均。", 155, 158, 3, training)
    posterior = add(3, box(3, (390, 555), (200, 127, 1440, 68)), "条件后验 · 公式（6）",
                    "q_posterior 接收原始样本、带噪样本和时间步。它返回后验分布的均值、方差和截断的对数方差。",
                    125, 129, 0)
    moments = add(3, box(3, (390, 555), (143, 201, 1497, 107)), "均值与方差 · 公式（7）",
                  "函数按时间步查出预先计算的两个系数，加权求出均值，再取出后验方差。",
                  130, 134, 2)
    add(3, box(3, (390, 555), (351, 151, 38, 38)), "带噪样本 xₜ", "后验分布的第一个条件。", 125, 125, 0, posterior, "x_t")
    add(3, box(3, (390, 555), (406, 151, 45, 38)), "已知样本 x₀", "作为已知条件传入的原始样本。", 125, 125, 1, posterior, "x_start")
    for rect, title, line, token in [
        ((528, 204, 158, 96), "原图的系数", 131, "posterior_mean_coef1"),
        ((778, 204, 258, 96), "带噪样本的系数", 132, "posterior_mean_coef2"),
        ((1212, 223, 42, 57), "后验方差", 134, "posterior_variance"),
    ]:
        add(3, box(3, (390, 555), rect), title, f"对应第 {line} 行的 {token}。", line, line, 0, moments, token)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--outer-only", action="store_true",
                        help="Only equation (4), training and sampling for the five-step MCP test")
    parser.add_argument("pdf", type=Path)
    parser.add_argument("repo", type=Path)
    parser.add_argument("target", type=Path)
    args = parser.parse_args()
    source = args.repo / "diffusion_tf/diffusion_utils.py"
    data = source.read_bytes().replace(b"\r\n", b"\n")
    if digest(args.pdf.read_bytes()) != DIGEST or digest(data) != CODE_DIGEST:
        raise ValueError("This fixture requires the exact paper and source revisions.")
    links = make_links(data.decode().splitlines(), args.outer_only)
    root = args.target
    root.mkdir(parents=True, exist_ok=False)
    for directory in ("papers", "code/diffusion_tf", "theory"):
        (root / directory).mkdir(parents=True)
    shutil.copyfile(args.pdf, root / PAPER)
    shutil.copyfile(source, root / SOURCE)
    sibling = source.with_name("diffusion_utils_2.py")
    if not args.outer_only and sibling.is_file():
        shutil.copyfile(sibling, (root / SOURCE).with_name(sibling.name))
    # Match the original pinned fixture byte-for-byte for mcp-selection.ps1.
    (root / "project.yaml").write_bytes(b'schema_version: "0.1"\nname: DDPM\r\n')
    # JSON flow mappings are a subset of YAML. Keep this test dependency-free.
    (root / "theory/links.yaml").write_text(
        json.dumps(links, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"{len(links['regions'])} paper regions, {len(links['links'])} verified mappings")


if __name__ == "__main__":
    main()
