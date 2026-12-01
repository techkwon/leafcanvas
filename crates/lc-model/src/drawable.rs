use lc_schema as s;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawableKind {
    Shape,
    Image,
    Media,
    Group,
    Table,
    Chart,
    Unknown,
}
impl DrawableKind {
    pub fn from_type(id: u64) -> Self {
        match id {
            s::shape_item::TYPE_ID => Self::Shape,
            s::image_item::TYPE_ID => Self::Image,
            s::media_item::TYPE_ID => Self::Media,
            s::group_item::TYPE_ID => Self::Group,
            s::table_item::TYPE_ID => Self::Table,
            s::chart_item::TYPE_ID => Self::Chart,
            _ => Self::Unknown,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Shape => "도형",
            Self::Image => "이미지",
            Self::Media => "동영상·소리",
            Self::Group => "그룹",
            Self::Table => "표",
            Self::Chart => "차트",
            Self::Unknown => "모르는 형식",
        }
    }
}
#[derive(Debug)]
pub struct Drawable {
    pub id: u64,
    pub type_id: u64,
    pub kind: DrawableKind,
    pub children: Vec<u64>,
    pub editable: bool,
    pub observation: crate::geometry::Observation,
    pub shape: Option<crate::shape::Shape>,
    /// Explicit list order is authoritative; ownership-only strokes have no inferred z order.
    pub owned_strokes: Vec<u64>,
}
#[derive(Debug)]
pub struct Unsupported {
    pub object_id: u64,
    pub sheet: Option<u64>,
    pub kind: DrawableKind,
    pub reason: &'static str,
    pub bbox: Option<[f64; 4]>,
}
