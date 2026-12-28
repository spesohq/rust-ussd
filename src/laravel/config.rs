use laravel::config::Section;

/// The package's settings. Change them in `.env`, or with `section_mut` in `with_config`.
#[derive(Clone, Section)]
pub struct UssdConfig {
    /// Signs Speso's requests. Copy it from your extension's page.
    #[env("SPESO_USSD_SECRET")]
    pub speso_secret: Option<String>,
    /// The cache store that keeps sessions. Without it, your default store does.
    #[env("USSD_STORE")]
    pub store: Option<String>,
    /// How many seconds a session lasts with no answer.
    #[env("USSD_SESSION_TTL", default = 300)]
    pub session_ttl: u64,
}

impl std::fmt::Debug for UssdConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UssdConfig")
            .field("store", &self.store)
            .field("session_ttl", &self.session_ttl)
            .finish_non_exhaustive()
    }
}
