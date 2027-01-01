#!/usr/bin/env bash
# 把 docs/architecture-zh.tex 编译为 PDF，并投放到外层 deliverables/。
# 用法（在 Git Bash 中，任意目录均可）：
#     bash docs/build-pdf.sh
# 产物：
#     docs/build/heron-architecture-zh.pdf
#     ../deliverables/heron-architecture-zh.pdf
set -euo pipefail

# 切到本脚本所在目录（docs/），使相对路径不依赖调用者的当前目录。
cd "$(dirname "$0")"

SOURCE="architecture-zh.tex"
OUTNAME="heron-architecture-zh"          # 决定产物名：<OUTNAME>.pdf
BUILD="build"
TARGET="../../deliverables/${OUTNAME}.pdf"  # 相对仓库根是 ../deliverables/，本脚本在 docs/ 里运行

# 固定 PDF 元数据里的时间戳，使同一份源文件重复编译得到完全相同的字节，
# 重复跑不会把已入库的 PDF 改成另一个文件。需要真实时间时可以自行覆盖。
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-1700000000}"

if ! command -v xelatex >/dev/null 2>&1; then
  echo "错误：PATH 上没有 xelatex，请确认 MiKTeX/TeX Live 已安装。" >&2
  exit 1
fi

mkdir -p "$BUILD"

# 复制成目标文件名再编译，PDF 名跟着输入名走。
cp -f "$SOURCE" "$BUILD/${OUTNAME}.tex"

# 清掉上一轮的中间产物，避免旧 .toc 影响目录页码。
rm -f "$BUILD/${OUTNAME}.aux" "$BUILD/${OUTNAME}.toc" \
      "$BUILD/${OUTNAME}.out" "$BUILD/${OUTNAME}.log" "$BUILD/${OUTNAME}.pdf"

# 两遍：第一遍写 .aux/.toc，第二遍把它们读回来，目录与交叉引用才有页码。
for pass in 1 2; do
  echo "==> xelatex 第 ${pass}/2 遍"
  xelatex -interaction=nonstopmode -halt-on-error \
          -output-directory="$BUILD" "$BUILD/${OUTNAME}.tex" > /dev/null
done

if [ ! -s "$BUILD/${OUTNAME}.pdf" ]; then
  echo "错误：未生成 $BUILD/${OUTNAME}.pdf" >&2
  exit 1
fi

mkdir -p "$(dirname "$TARGET")"
cp -f "$BUILD/${OUTNAME}.pdf" "$TARGET"

echo "生成：$BUILD/${OUTNAME}.pdf（$(wc -c < "$BUILD/${OUTNAME}.pdf") 字节）"
echo "投放：$TARGET（$(wc -c < "$TARGET") 字节）"

# 成功后清掉中间产物，只留 PDF。失败时 set -e 已提前退出，日志留在 build/ 里供排查。
rm -f "$BUILD/${OUTNAME}.aux" "$BUILD/${OUTNAME}.toc" "$BUILD/${OUTNAME}.log" "$BUILD/${OUTNAME}.tex"
