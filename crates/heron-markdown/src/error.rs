#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MarkdownError {
    #[error("Markdown 超过 16 MiB 上限（{size} 字节）")]
    TooLarge { size: usize },
    #[error("Markdown 事件数量超过安全上限")]
    TooManyEvents,
    #[error("Markdown 嵌套层级超过安全上限")]
    TooDeep,
}
