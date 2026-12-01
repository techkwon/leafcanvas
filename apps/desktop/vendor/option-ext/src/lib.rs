// MIT OR Apache-2.0. Independently implemented from dirs-sys 0.5.0 call sites.
//! Minimal adapter required by dirs-sys; no upstream option-ext source was used.
#![forbid(unsafe_code)]
/// Membership comparison used by the dirs-sys XDG directory selector.
pub trait OptionExt<T> {
    /// Returns whether this option holds the supplied value.
    fn contains(&self, value: &T) -> bool;
}
impl<T: PartialEq> OptionExt<T> for Option<T> {
    fn contains(&self, value: &T) -> bool {
        self.as_ref().is_some_and(|item| item == value)
    }
}
#[cfg(test)]
mod tests {
    use super::OptionExt;
    #[test]
    fn dirs_sys_directory_selection() {
        let key = "DESKTOP";
        assert!(Some("DESKTOP").contains(&key));
        assert!(!Some("DOWNLOAD").contains(&key));
        assert!(!None::<&str>.contains(&key));
    }
}
