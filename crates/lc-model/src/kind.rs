//! Kind hints never turn an unknown root into an editable spreadsheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentKind {
    Spreadsheet,
    WordProcessing,
    Presentation,
    Unknown,
}
impl DocumentKind {
    pub fn from_path(path: &std::path::Path) -> Self {
        match path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("pages") => Self::WordProcessing,
            Some("key") => Self::Presentation,
            _ => Self::Unknown,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Spreadsheet => "스프레드시트",
            Self::WordProcessing => "문서",
            Self::Presentation => "발표",
            Self::Unknown => "알 수 없음",
        }
    }
}
