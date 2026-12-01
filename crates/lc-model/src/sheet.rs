#[derive(Debug, PartialEq, Eq)]
pub struct Sheet {
    pub id: u64,
    pub drawables: Vec<u64>,
    /// Name shown on the sheet tab, when the file has one.
    pub name: Option<String>,
}
