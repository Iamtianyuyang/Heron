#!/usr/bin/env bash
# Heron 的唯一检查契约。任何 CI（Jenkins / Actions / 本地 hook）都只当它的薄壳：
#   scripts/ci.sh            # 全量：fmt -> clippy -> test -> workspace
#   scripts/ci.sh --fast     # 快速：跳过 test（改完文件秒查）
#   scripts/ci.sh fmt clippy # 只跑指定阶段
# 退出码：0 全过；非 0 为第一个失败阶段的退出码。
set -uo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
REPO_ROOT="$PWD"
WORKSPACE_ROOT="$(cd .. && pwd)"

FAST=0
STAGES=()
for arg in "$@"; do
  case "$arg" in
    --fast) FAST=1 ;;
    fmt|clippy|test|workspace) STAGES+=("$arg") ;;
    -h|--help) sed -n '2,6p' "$0"; exit 0 ;;
    *) echo "ci.sh: 未知参数 $arg" >&2; exit 2 ;;
  esac
done
if [ "${#STAGES[@]}" -eq 0 ]; then
  STAGES=(fmt clippy test workspace)
  [ "$FAST" -eq 1 ] && STAGES=(fmt clippy workspace)
fi

FAILED=()

run_stage() {
  local name="$1"; shift
  printf '\n\033[1m==> %s\033[0m\n' "$name"
  local start=$SECONDS
  "$@"
  local code=$?
  local took=$((SECONDS - start))
  if [ "$code" -eq 0 ]; then
    printf '\033[32m✓ %s (%ss)\033[0m\n' "$name" "$took"
  else
    printf '\033[31m✗ %s (%ss, exit %s)\033[0m\n' "$name" "$took" "$code"
    FAILED+=("$name")
  fi
  return 0   # 不中断，一次跑完看到全部问题
}

stage_fmt()     { cargo fmt --all -- --check; }
stage_clippy()  { cargo clippy --workspace --all-targets -- -D warnings; }
stage_test()    { cargo test --workspace; }
stage_workspace() {
  local checker="$WORKSPACE_ROOT/tools/check_workspace.py"
  if [ ! -f "$checker" ]; then
    echo "跳过：未找到 $checker"; return 0
  fi
  local py=""
  for cand in python3 python py; do
    command -v "$cand" >/dev/null 2>&1 || continue
    "$cand" -c "import sys" >/dev/null 2>&1 && { py="$cand"; break; }
  done
  if [ -z "$py" ]; then
    if command -v uv >/dev/null 2>&1; then
      uv run --no-project --python 3.12 python "$checker" "$WORKSPACE_ROOT"; return
    fi
    printf "\033[33m跳过 workspace 检查：无可用 python 且无 uv（此阶段未验证，非阻塞）\033[0m\n"; return 0
  fi
  "$py" "$checker" "$WORKSPACE_ROOT"
}

printf 'repo: %s\ntoolchain: %s\n' "$REPO_ROOT" "$(cat rust-toolchain.toml 2>/dev/null | sed -n 's/^channel = //p' | tr -d '\"')"
for stage in "${STAGES[@]}"; do
  run_stage "$stage" "stage_$stage"
done

printf '\n'
if [ "${#FAILED[@]}" -eq 0 ]; then
  printf '\033[32mCI 通过：%s\033[0m\n' "${STAGES[*]}"
  exit 0
fi
printf '\033[31mCI 失败：%s\033[0m\n' "${FAILED[*]}"
exit 1
