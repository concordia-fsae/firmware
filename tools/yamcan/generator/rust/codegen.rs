//! Shared interface for preparing artifact data.

/// Select and prepare typed data for an artifact generator.
///
/// The render module owns source spelling and file structure.
pub(crate) trait GenCodegen<Context: ?Sized>: Sized {
    fn build(self, context: &Context) -> Self;
}
