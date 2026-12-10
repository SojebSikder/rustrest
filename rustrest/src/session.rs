pub use rustrest_core::session::{RequestLocation, SavedSession, SavedTabEntry, UnsavedRequest};

pub fn load() -> Option<SavedSession> {
    rustrest_core::session::load(crate::APP_NAME)
}
