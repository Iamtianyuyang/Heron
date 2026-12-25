use std::io;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum PdfError {
    #[error("failed to read PDF {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("PDF is {size} bytes, exceeding the {max_bytes}-byte limit")]
    TooLarge { size: u64, max_bytes: u64 },
    #[error("PDF is password protected")]
    PasswordProtected,
    #[error("invalid PDF: {0}")]
    Invalid(String),
    #[error("PDF page {index} is out of bounds for {page_count} pages")]
    PageOutOfBounds { index: usize, page_count: usize },
    #[error("PDF render scale must be finite and greater than zero")]
    InvalidScale,
    #[error("PDF page dimensions are invalid")]
    InvalidDimensions,
    #[error("rendered PDF page is {width}x{height}, exceeding the configured limit")]
    RenderTooLarge { width: u64, height: u64 },
    #[error("PDF processing failed while {0}")]
    Processing(&'static str),
}
