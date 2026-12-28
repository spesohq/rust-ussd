use std::fmt;

/// Any error. `?` turns every `std::error::Error`, `anyhow::Error` and `laravel::Error` into one.
pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// What screens, actions and callbacks return.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The problems that stop a flow from being built, each naming its screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildError {
    pub problems: Vec<String>,
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the USSD flow has problems: {}", self.problems.join(" "))
    }
}

impl std::error::Error for BuildError {}
