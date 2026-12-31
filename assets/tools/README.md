# Heron tool artwork

Open **设置 → 个性化 → 工具样式**. Choose a style separately for the scissors, cable tie, number tag and sticky note. Each row offers [黄铜](brass.png), [青瓷](sage.png), [钛灰](titanium.png) and **线稿** (the original vector drawings). See the [reference images](reference/) for the design direction.

## Import an individual tool

Try the [apricot note](examples/apricot-note.png) in the last row. Choose **导入 PNG** in the row you want to change. Use a transparent PNG with both dimensions from 32 to 2048 pixels, no larger than 8 MiB. Center the artwork with transparent padding on every side. Heron trims the padding. Match the proportions below for the best result.

| Tool | Artwork |
| --- | --- |
| 剪刀 | Open scissors pointing right, about twice as wide as tall |
| 扎带 | Upright cable tie clasp, about twice as tall as wide |
| 编号标签 | Square folded tag with a light blank center for live numbers |
| 便签 | Square note with a paperclip |

## Use the four-cell template

The [terracotta sample](examples/terracotta.png) contains four objects. Import it in any row to use just that object. Repeat in another row to use a second object. A sheet takes precedence over single-image detection when all four cells are valid.

Use an even square canvas from 256 to 2048 pixels per side. Divide it into equal quarters. Put scissors and clasp in the top row, tag and note in the bottom row, in that order. Leave a clear margin around each object, including at the center seams.

Heron keeps a local copy under the tool-skins folder in its data directory. Moving the original file is safe. Each row remembers one **自定义** choice even when you switch to a built-in. Another successful import in that row replaces its choice. Earlier files can remain on disk. These preferences do not travel with papers, source code or annotations.
