//! Remote configuration model.

#[derive(Clone, PartialEq, Eq, Default)]
pub struct Remote {
    pub name: String,
    /// First configured fetch URL, followed by any additional values in order.
    pub url: String,
    pub additional_urls: Vec<String>,
    pub push_url: Option<String>,
    pub additional_push_urls: Vec<String>,
    pub private_ssh_key: Option<String>,
    pub disable_auto_fetch: bool,
}

impl std::fmt::Debug for Remote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Remote")
            .field("name", &self.name)
            .field("disable_auto_fetch", &self.disable_auto_fetch)
            .finish_non_exhaustive()
    }
}
