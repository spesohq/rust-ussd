//! Events your application can listen to, for logging and analytics. They never hold an answer.

use laravel::event::Event;

/// A customer saw a screen.
#[derive(Debug, Clone, Event)]
pub struct ScreenShown {
    pub session_id: String,
    pub phone: String,
    /// The [name](crate::State::name) of the screen.
    pub screen: String,
}

/// A session ended, after its last screen or because of an error.
#[derive(Debug, Clone, Event)]
pub struct SessionEnded {
    pub session_id: String,
    pub phone: String,
    pub failed: bool,
}

pub(crate) async fn dispatch(event: crate::Event) {
    let dispatched = match event {
        crate::Event::ScreenShown { session_id, phone, screen } => {
            ScreenShown { session_id, phone, screen }.dispatch().await
        }
        crate::Event::SessionEnded { session_id, phone, failed } => {
            SessionEnded { session_id, phone, failed }.dispatch().await
        }
    };

    // The customer still gets their screen when a listener fails.
    if let Err(error) = dispatched {
        laravel::report(error);
    }
}
