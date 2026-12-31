//! Tag model.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tag {
    pub name: String,
    pub is_annotated: bool,
    /// Object directly stored in the ref, before peeling a tag.
    pub object: String,
    /// Commit SHA (peeled for annotated tags).
    pub sha: String,
    pub creator_name: String,
    pub creator_email: String,
    pub creator_date: i64,
    pub message: Option<String>,
}
