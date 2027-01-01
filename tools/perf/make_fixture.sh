#!/usr/bin/env bash
# 生成可重复的性能测试项目：同样的参数两次生成，文件内容与数量完全一致。
#
# 用法（Git Bash）：
#     bash tools/perf/make_fixture.sh [输出目录] [可选的 PDF 路径]
# 产物目录结构（Heron 项目根应有的样子）：
#     project.yaml
#     theory/     240 篇 .md，每篇 80 行
#     research/    60 篇 .md，每篇 60 行
#     experiments/ 40 篇 .md，每篇 40 行
#     code/       160 个 .rs，每个 120 行
#     papers/     有 PDF 参数时放一份 paper.pdf，否则留空目录
set -euo pipefail

OUT="${1:-/tmp/heron-perf-fixture}"
PDF="${2:-}"

rm -rf "$OUT"
mkdir -p "$OUT/theory" "$OUT/research" "$OUT/experiments" "$OUT/code" "$OUT/papers"

cat > "$OUT/project.yaml" <<'YAML'
schema_version: "0.1"
name: Heron perf fixture
description: 性能基线用的可重复项目，由 tools/perf/make_fixture.sh 生成。
YAML

# 生成一段固定正文：中文段落 + 若干代码/公式样式的行，便于全文搜索命中。
body() {
  local index="$1"
  local lines="$2"
  local i
  for ((i = 1; i <= lines; i++)); do
    case $((i % 5)) in
      0) printf '第 %d 段第 %d 行：论文在这里讨论边界条件与收敛速度，用作搜索命中样本。\n' "$index" "$i" ;;
      1) printf 'the quick brown fox jumps over the lazy dog %d-%d\n' "$index" "$i" ;;
      2) printf 'fn sample_%d_%d(value: u64) -> u64 { value.saturating_mul(3) }\n' "$index" "$i" ;;
      3) printf 'zeta function residue at s = 1 tends to a pole, see lemma %d.%d\n' "$index" "$i" ;;
      4) printf '参考章节 %d，公式引用第 %d 条，图表编号 F%d\n' "$index" "$i" "$i" ;;
    esac
  done
}

for index in $(seq 1 240); do
  { printf '# 章节 %d\n\n' "$index"; body "$index" 80; } > "$OUT/theory/chapter-$(printf '%03d' "$index").md"
done

for index in $(seq 1 60); do
  { printf '# 研究笔记 %d\n\n' "$index"; body "$((index + 1000))" 60; } > "$OUT/research/note-$(printf '%03d' "$index").md"
done

for index in $(seq 1 40); do
  { printf '# 实验记录 %d\n\n' "$index"; body "$((index + 2000))" 40; } > "$OUT/experiments/run-$(printf '%03d' "$index").md"
done

for index in $(seq 1 160); do
  {
    printf '// 模块 %d\n\n' "$index"
    local_i=1
    for ((local_i = 1; local_i <= 120; local_i++)); do
      case $((local_i % 4)) in
        0) printf 'pub fn unit_%d_%d(input: &str) -> usize { input.chars().count() }\n' "$index" "$local_i" ;;
        1) printf '/// 文档注释 %d-%d：统计字符数并返回结果。\n' "$index" "$local_i" ;;
        2) printf 'const LIMIT_%d_%d: usize = %d;\n' "$index" "$local_i" "$local_i" ;;
        3) printf '\n' ;;
      esac
    done
  } > "$OUT/code/mod-$(printf '%03d' "$index").rs"
done

if [ -n "$PDF" ]; then
  if [ ! -f "$PDF" ]; then
    echo "错误：找不到 PDF：$PDF" >&2
    exit 1
  fi
  cp -f "$PDF" "$OUT/papers/paper.pdf"
fi

echo "fixture: $OUT"
echo "  theory      $(find "$OUT/theory" -name '*.md' | wc -l) 个文件"
echo "  research    $(find "$OUT/research" -name '*.md' | wc -l) 个文件"
echo "  experiments $(find "$OUT/experiments" -name '*.md' | wc -l) 个文件"
echo "  code        $(find "$OUT/code" -name '*.rs' | wc -l) 个文件"
echo "  papers      $(find "$OUT/papers" -name '*.pdf' | wc -l) 个文件"
