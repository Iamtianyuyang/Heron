# 模块协议

模块目录至少包含 `module.yaml`、理论文档与 Runner 入口。

```yaml
schema_version: "0.1"
id: acoustics.wave2d.fd2
name: 二维声波正演
version: "0.0.1"
science:
  theory: theory.md
  assumptions: [constant-density scalar wave equation]
runner:
  kind: python            # python | executable
  entry: src/runner.py
  timeout_seconds: 600
  dependencies: [numpy, matplotlib, PIL]
parameters:
  nx: { type: integer, default: 128, minimum: 16, maximum: 1024 }
  velocity: { type: number, default: 1500.0, exclusive_minimum: 0, unit: m/s }
outputs:
  - { name: wavefield, format: npz }
  - { name: preview, format: png }
validation:
  tests: [tests/test_numerics.py]
  checks:
    - { metric: cfl_number, op: lte, value: 1.0 }
```

## 参数类型

`integer`、`number`、`boolean`、`string`、`enum`、`file`。数值支持 `minimum/maximum` 或 `exclusive_minimum/exclusive_maximum`；`unit` 仅用于展示；`required` 缺省时由是否存在 `default` 推断。

`file` 参数声明 `format`（文件扩展名）。用户选择文件后，平台按 SHA-256 存入应用数据目录的 `inputs/<sha256>/<文件名>`，界面提交 `<sha256>/<文件名>`；运行开始前平台校验哈希并复制到运行目录，`run.json` 中该参数为相对运行目录的 `inputs/<参数名>-<文件名>`，同时把哈希写入 `provenance.json`。

## Runner 调用

```bash
python src/runner.py --config run.json --output <run_dir>
```

- `executable` 使用 `args` 占位符，仅允许 `{config}`、`{output}`、`{module_root}`；平台直接 spawn，不经 shell。
- `run.json`：`{ "schema_version": "0.1", "parameters": {...} }`，参数已由平台按清单校验并补默认值。
- `events.jsonl`：每行 `{seq, ts, type, progress?, message?}`，`type` 为 `progress|message|warning|error`，`seq` 从 0 连续递增。
- `result.json`：`{ "metrics": {...}, "artifacts": [{"name","path"}] }`；路径必须相对运行目录。
- 退出码 0 仅表示进程正常结束；平台校验 `result.json`、产物存在、格式与哈希，失败即判执行失败。
- 取消或中断保留日志与事件，但事件与产物均不登记为可用结果；验证状态为 `not_run`。

## 链接校验

核心函数 docstring 使用 `Theory: theory.md#anchor` 与 `Validation: tests/test_numerics.py::test_name`。锚点按 GitHub slug 规则匹配英文标题；测试函数必须存在，否则标记未关联而不生成解释。
