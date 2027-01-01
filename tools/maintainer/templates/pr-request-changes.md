# PR review: request changes

Use when the change may be acceptable but the exact head SHA has not passed the
gate, the diff has problems, or the evidence is missing. Reference exact files
and lines. Do not merge with a promise to fix later.

```text
感谢提交。我们对这个 PR 做了逐行审查，并在本地对 head <SHA> 跑了维护者验证门（结果：<通过/失败/未运行>）。目前还需要修改：

1. <文件:行> — <问题与为什么重要>
2. <文件:行> — <问题>
3. <缺失的测试/真实窗口验证/文档>

请推送修改后重新触发验证；任何新提交都会移除 `verified` 标签，需要重新验证。具体验证项见 `tools/maintainer/PLAYBOOK.md`。
```

For a change that is out of scope but salvageable:

```text
这个 PR 混入了与标题无关的改动（<文件列表>）。请把它拆成聚焦的 PR；当前这个 PR 我们无法在保证可回滚和可验证的前提下合并。
```
