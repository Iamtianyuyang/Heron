use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum EditorError {
    #[error("{0}")]
    Project(#[from] heron_app::AppError),
    #[error("无法访问 {}：{source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("文件超过 16 MiB 上限（{size} 字节）")]
    TooLarge { size: u64 },
    #[error("这是二进制文件，不能以文本方式打开")]
    Binary,
    #[error("文件内容不是受支持的文本编码")]
    InvalidEncoding,
    #[error("当前文件编码（{encoding}）无法表示修改后的字符，未保存")]
    Unrepresentable { encoding: &'static str },
    #[error("无效文本位置：第 {line} 行，第 {column} 列")]
    InvalidPosition { line: usize, column: usize },
    #[error("选区顺序无效")]
    InvalidRange,
    #[error("没有绑定保存路径")]
    NoPath,
    #[error("文件已被外部修改，未覆盖：{}", path.display())]
    FileChanged {
        path: PathBuf,
        expected: String,
        actual: String,
    },
    #[error("文件已被外部删除，未保存：{}", path.display())]
    FileRemoved { path: PathBuf },
    #[error("编辑分组已经开始")]
    GroupAlreadyActive,
    #[error("当前没有活动编辑分组")]
    NoActiveGroup,
    #[error("当前编辑器不拥有此操作的撤销历史")]
    HistoryOwner,
    #[error("组件输入包含不支持的换行符，未应用修改")]
    UnsupportedLineEnding,
}

impl EditorError {
    pub(crate) fn io(path: &std::path::Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}
