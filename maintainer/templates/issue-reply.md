# Issue reply: not now

Use when an issue is real but not worth implementing now, or does not fit the
current milestone. Always explain the reason and what would change it. Never
close silently.

```text
感谢你的建议。我们认真看过了，这个方向目前不在 Heron 的近期路线图内，原因是：

- <原因：范围过大 / 与本地优先和证据可追溯的产品原则不符 / 需要先完成 X / 维护成本过高>
- <如果适用：当前更优先的是 Y，因为它直接打通「原理 → 代码 → 实验 → 证据」的闭环>

如果后续条件变化（例如 <条件>），我们会重新评估。也欢迎补充 <具体信息>，帮助我们把问题定义清楚。
```

For a bug that cannot be reproduced:

```text
感谢反馈。我们按你给的步骤在 <commit/版本> 上尝试复现，但没有得到同样的结果。能否补充：

- 操作系统与 Heron 版本（设置里可以看到）
- 项目类型与相关文件（不要上传隐私数据）
- 完整报错或一段可复现的最小项目

有了这些信息我们才能确认是产品问题还是环境差异。
```
