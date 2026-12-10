//! Help menu actions: links to the project on GitHub and the Welcome tab.

use super::{Rustrest, Tab, TabState, WorkspaceContent};
use crate::APP_VERSION;
use crate::message::Message;
use crate::ui::toast::toast::ToastStatus;
use iced::Task;

pub const REPO_URL: &str = "https://github.com/SojebSikder/rustrest";
pub const DOCS_URL: &str = "https://github.com/SojebSikder/rustrest/tree/main/docs";
pub const LICENSE_URL: &str = "https://github.com/SojebSikder/rustrest/blob/main/LICENSE";

/// opens `url` in the browser; if that fails, copies it so the user can paste it themselves.
pub fn open_url(url: &str) -> Task<Message> {
    match crate::utils::open_url(url) {
        Ok(()) => Task::none(),
        Err(e) => Task::batch([
            iced::clipboard::write(url.to_string()),
            Task::done(Message::ShowToast(
                format!("Couldn't open browser ({e}); link copied to clipboard"),
                ToastStatus::Error,
            )),
        ]),
    }
}

/// a new GitHub issue from the bug-report form, with the version and OS fields pre-filled.
pub fn file_bug_report() -> Task<Message> {
    let os = format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH);
    open_url(&new_issue_url(
        "bug_report.yml",
        &[("version", APP_VERSION), ("os", &os)],
    ))
}

/// a new GitHub issue from the feature-request form.
pub fn request_feature() -> Task<Message> {
    open_url(&new_issue_url("feature_request.yml", &[]))
}

/// `template` names a form in `.github/ISSUE_TEMPLATE`; `fields` pre-fill
/// form inputs by their `id`. The form itself applies the issue labels.
fn new_issue_url(template: &str, fields: &[(&str, &str)]) -> String {
    let mut url = format!(
        "{REPO_URL}/issues/new?template={}",
        urlencoding::encode(template)
    );
    for (id, value) in fields {
        url.push_str(&format!("&{id}={}", urlencoding::encode(value)));
    }
    url
}

/// opens (or focuses) the Welcome tab.
pub fn show_welcome(app: &mut Rustrest) -> Task<Message> {
    if let Some(idx) = app
        .tabs
        .iter()
        .position(|t| matches!(t.content, WorkspaceContent::Welcome))
    {
        app.active_tab_index = idx;
        return Task::none();
    }

    let mut tab = Tab::new(app.next_tab_id);
    tab.name = "Welcome".to_string();
    app.next_tab_id += 1;
    app.tabs.push(TabState {
        tab,
        content: WorkspaceContent::Welcome,
        is_editing_name: false,
    });
    app.active_tab_index = app.tabs.len() - 1;
    iced::widget::operation::snap_to_end(crate::ui::workspace::tab_bar_scroll_id())
}
