mod error;
mod outline;
mod text;

use std::fmt;
use std::fs::File;
use std::io::{Read, Take};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};

pub use error::PdfError;
pub use outline::{PdfBookmark, PdfOutline};
pub use text::{NormalizedPoint, NormalizedRect, PageText, TextMatch, TextRun};

pub const DEFAULT_MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;
pub const DEFAULT_MAX_RENDER_PIXELS: u64 = 32 * 1024 * 1024;
pub const DEFAULT_MAX_RENDER_SIDE: u32 = 8192;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageInfo {
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct RenderOptions {
    pub scale: f32,
    pub max_pixels: u64,
    pub max_side: u32,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            scale: 1.5,
            max_pixels: DEFAULT_MAX_RENDER_PIXELS,
            max_side: DEFAULT_MAX_RENDER_SIDE,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedPage {
    pub page_index: usize,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl RenderedPage {
    pub fn stride(&self) -> usize {
        self.width as usize * 4
    }
}

#[derive(Clone)]
pub struct PdfDocument {
    inner: Arc<Pdf>,
    pages: Arc<[PageInfo]>,
}

impl fmt::Debug for PdfDocument {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PdfDocument")
            .field("pages", &self.pages)
            .finish_non_exhaustive()
    }
}

impl PdfDocument {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, PdfError> {
        self::open_with_limit(path.as_ref(), DEFAULT_MAX_FILE_BYTES)
    }

    pub fn open_with_limit(path: impl AsRef<Path>, max_bytes: u64) -> Result<Self, PdfError> {
        open_with_limit(path.as_ref(), max_bytes)
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, PdfError> {
        Self::from_shared_bytes(Arc::new(bytes))
    }

    pub fn from_shared_bytes(bytes: Arc<Vec<u8>>) -> Result<Self, PdfError> {
        if bytes.len() as u64 > DEFAULT_MAX_FILE_BYTES {
            return Err(PdfError::TooLarge {
                size: bytes.len() as u64,
                max_bytes: DEFAULT_MAX_FILE_BYTES,
            });
        }
        Self::parse(bytes)
    }

    fn parse(bytes: Arc<Vec<u8>>) -> Result<Self, PdfError> {
        let parsed = catch_unwind(AssertUnwindSafe(|| Pdf::new(bytes)))
            .map_err(|_| PdfError::Processing("parsing the document"))?;
        let pdf = match parsed {
            Ok(pdf) => pdf,
            Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected)) => {
                return Err(PdfError::PasswordProtected);
            }
            Err(error) => return Err(PdfError::Invalid(error.to_string())),
        };
        let pages = catch_unwind(AssertUnwindSafe(|| {
            pdf.pages()
                .iter()
                .map(|page| {
                    let (width, height) = page.render_dimensions();
                    PageInfo { width, height }
                })
                .collect::<Vec<_>>()
        }))
        .map_err(|_| PdfError::Processing("reading page dimensions"))?;
        if pages.is_empty() || pages.iter().any(|page| !valid_dimensions(*page)) {
            return Err(PdfError::InvalidDimensions);
        }
        Ok(Self {
            inner: Arc::new(pdf),
            pages: pages.into(),
        })
    }

    pub fn source_bytes(&self) -> &[u8] {
        self.inner.data().as_ref()
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    pub fn pages(&self) -> &[PageInfo] {
        &self.pages
    }

    pub fn page(&self, index: usize) -> Result<PageInfo, PdfError> {
        self.pages
            .get(index)
            .copied()
            .ok_or(PdfError::PageOutOfBounds {
                index,
                page_count: self.page_count(),
            })
    }

    pub fn render_page(
        &self,
        index: usize,
        options: RenderOptions,
    ) -> Result<RenderedPage, PdfError> {
        let info = self.page(index)?;
        if !options.scale.is_finite() || options.scale <= 0.0 {
            return Err(PdfError::InvalidScale);
        }
        let width = (info.width * options.scale).ceil();
        let height = (info.height * options.scale).ceil();
        if !width.is_finite() || !height.is_finite() || width < 1.0 || height < 1.0 {
            return Err(PdfError::InvalidDimensions);
        }
        let width = width as u64;
        let height = height as u64;
        let max_side = u64::from(options.max_side.min(u16::MAX as u32));
        if width > max_side
            || height > max_side
            || width.saturating_mul(height) > options.max_pixels
        {
            return Err(PdfError::RenderTooLarge { width, height });
        }

        let pdf = self.inner.clone();
        let pixmap = catch_unwind(AssertUnwindSafe(move || {
            let page = &pdf.pages()[index];
            let cache = RenderCache::new();
            hayro::render(
                page,
                &cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: options.scale,
                    y_scale: options.scale,
                    bg_color: WHITE,
                },
            )
        }))
        .map_err(|_| PdfError::Processing("rendering a page"))?;
        let actual_width = u32::from(pixmap.width());
        let actual_height = u32::from(pixmap.height());
        let rgba = pixmap.data_as_u8_slice().to_vec();
        let expected = actual_width as usize * actual_height as usize * 4;
        if rgba.len() != expected {
            return Err(PdfError::Processing("validating the rendered page"));
        }
        Ok(RenderedPage {
            page_index: index,
            width: actual_width,
            height: actual_height,
            rgba,
        })
    }

    pub fn page_text(&self, index: usize) -> Result<PageText, PdfError> {
        self.page(index)?;
        let pdf = self.inner.clone();
        catch_unwind(AssertUnwindSafe(move || text::extract(&pdf, index)))
            .map_err(|_| PdfError::Processing("extracting page text"))
    }
}

pub fn open_with_limit(path: &Path, max_bytes: u64) -> Result<PdfDocument, PdfError> {
    let mut file = File::open(path).map_err(|source| PdfError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let metadata = file.metadata().map_err(|source| PdfError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if !metadata.is_file() {
        return Err(PdfError::Io {
            path: path.to_path_buf(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a regular file"),
        });
    }
    if metadata.len() > max_bytes {
        return Err(PdfError::TooLarge {
            size: metadata.len(),
            max_bytes,
        });
    }
    let mut reader: Take<&mut File> = (&mut file).take(max_bytes.saturating_add(1));
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    reader
        .read_to_end(&mut bytes)
        .map_err(|source| PdfError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    if bytes.len() as u64 > max_bytes {
        return Err(PdfError::TooLarge {
            size: bytes.len() as u64,
            max_bytes,
        });
    }
    PdfDocument::parse(Arc::new(bytes))
}

fn valid_dimensions(page: PageInfo) -> bool {
    page.width.is_finite() && page.height.is_finite() && page.width > 0.0 && page.height > 0.0
}
