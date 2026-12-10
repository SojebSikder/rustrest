//! "Publish Docs": hosts a cloud collection's documentation on Rustrest Cloud
//! as a white-labeled site. The client builds the content snapshot from the
//! collection as it is on screen (unsaved edits included); the server stores
//! it with the site's settings and renders the public pages.

use super::Rustrest;
use crate::message::Message;
use crate::ui::docs_publish::{DocsPublishMessage, DocsPublishState};
use crate::ui::toast::toast::ToastStatus;
use iced::Task;
use rustrest_cloud::wire::{DocSite, DocSiteSettings, DocVisibility};
use rustrest_cloud::{CloudClient, CloudError};

type SiteResult = Result<Option<Box<DocSite>>, String>;

pub fn open(app: &mut Rustrest, collection_id: usize) -> Task<Message> {
    let Some(collection) = app.collections.iter().find(|c| c.id == collection_id) else {
        return Task::none();
    };
    let cloud_id = app
        .cloud
        .linked
        .get(&collection_id)
        .map(|(_, state)| state.collection_id.clone());
    let client = app.cloud.client.clone();
    let mut state = DocsPublishState::new(
        collection_id,
        collection.info.name.clone(),
        cloud_id.clone(),
        client.is_some(),
    );
    state.other_server = app.cloud.other_server.get(&collection_id).cloned();
    app.overlays.docs_publish = Some(state);

    let (Some(client), Some(cloud_id)) = (client, cloud_id) else {
        return Task::none();
    };
    Task::perform(async move { client.doc_site(&cloud_id).await }, |result| {
        Message::DocsPublish(DocsPublishMessage::Loaded(boxed(result.map_err(err))))
    })
}

pub fn update(app: &mut Rustrest, msg: DocsPublishMessage) -> Task<Message> {
    let Some(state) = app.overlays.docs_publish.as_mut() else {
        return Task::none();
    };

    match msg {
        DocsPublishMessage::Loaded(result) => {
            state.loading = false;
            match result {
                Ok(site) => state.apply_site(site.map(|s| *s)),
                Err(e) => state.error = Some(e),
            }
        }
        DocsPublishMessage::TabSelected(tab) => state.tab = tab,
        DocsPublishMessage::SlugChanged(v) => edited(state).slug = v,
        DocsPublishMessage::VisibilityChanged(v) => edited(state).password_protected = v,
        DocsPublishMessage::PasswordChanged(v) => edited(state).password = v,
        DocsPublishMessage::DomainChanged(v) => edited(state).custom_domain = v,
        DocsPublishMessage::SiteTitleChanged(v) => edited(state).site_title = v,
        DocsPublishMessage::LogoChanged(v) => edited(state).logo_url = v,
        DocsPublishMessage::FaviconChanged(v) => edited(state).favicon_url = v,
        DocsPublishMessage::ColorChanged(v) => edited(state).primary_color = v,
        DocsPublishMessage::ThemeChanged(v) => edited(state).theme = v,
        DocsPublishMessage::FooterChanged(v) => edited(state).footer_text = v,
        DocsPublishMessage::HidePoweredByToggled(v) => edited(state).hide_powered_by = v,
        DocsPublishMessage::LinksAction(action) => {
            if action.is_edit() {
                state.error = None;
            }
            state.links.perform(action);
        }
        DocsPublishMessage::CssAction(action) => {
            if action.is_edit() {
                state.error = None;
            }
            state.custom_css.perform(action);
        }
        DocsPublishMessage::OptionsChanged(options) => state.options = options,
        DocsPublishMessage::CancelDelete => state.confirm_delete = false,

        DocsPublishMessage::Save => {
            let settings = settings(state);
            return request(app, "Docs settings saved", move |client, id| async move {
                client.save_doc_site(&id, &settings).await.map(Some)
            });
        }
        DocsPublishMessage::Publish => {
            let collection_id = state.collection_id;
            let settings = settings(state);
            let options = state.options;
            // pull unsaved edits from open request tabs into the collection first
            app.sync_collection_tabs(collection_id);
            let Some(collection) = app.collections.iter().find(|c| c.id == collection_id) else {
                return Task::none();
            };
            let snapshot = rustrest_core::docs::snapshot(collection, &options);
            return request(app, "Docs published", move |client, id| async move {
                client.save_doc_site(&id, &settings).await?;
                client.publish_docs(&id, &snapshot).await.map(Some)
            });
        }
        DocsPublishMessage::Unpublish => {
            return request(app, "Docs unpublished", |client, id| async move {
                client.unpublish_docs(&id).await.map(Some)
            });
        }
        DocsPublishMessage::VerifyDomain => {
            return request(app, "Custom domain verified", |client, id| async move {
                client.verify_docs_domain(&id).await.map(Some)
            });
        }
        DocsPublishMessage::Delete => {
            if !state.confirm_delete {
                state.confirm_delete = true;
                return Task::none();
            }
            return request(app, "Docs site deleted", |client, id| async move {
                client.delete_doc_site(&id).await.map(|_| None)
            });
        }
        DocsPublishMessage::Done(result, notice) => {
            state.busy = false;
            match result {
                Ok(site) => {
                    state.error = None;
                    state.apply_site(site.map(|s| *s));
                    return Task::done(Message::ShowToast(
                        notice.to_string(),
                        ToastStatus::Success,
                    ));
                }
                Err(e) => state.error = Some(e),
            }
        }
        DocsPublishMessage::CopyLink(value) => {
            return Task::batch([
                iced::clipboard::write(value),
                Task::done(Message::ShowToast(
                    "Copied to clipboard".to_string(),
                    ToastStatus::Success,
                )),
            ]);
        }
        DocsPublishMessage::OpenLink(url) => return super::help::open_url(&url),
        DocsPublishMessage::OpenCloud => {
            let collection_id = state.collection_id;
            app.overlays.docs_publish = None;
            return super::cloud::open_modal(app, Some(collection_id));
        }
        DocsPublishMessage::SwitchServer(server) => {
            let collection_id = state.collection_id;
            app.overlays.docs_publish = None;
            let switched = super::cloud::switch_server(app, server);
            // a kept sign-in resumes at once; otherwise the sign-in form is up
            if app.cloud.client.is_some() {
                return Task::batch([switched, open(app, collection_id)]);
            }
            return switched;
        }
        DocsPublishMessage::Close => app.overlays.docs_publish = None,
    }
    Task::none()
}

/// clears a stale error as the user edits the form.
fn edited(state: &mut DocsPublishState) -> &mut DocsPublishState {
    state.error = None;
    state
}

fn settings(state: &DocsPublishState) -> DocSiteSettings {
    let password =
        (state.password_protected && !state.password.is_empty()).then(|| state.password.clone());
    DocSiteSettings {
        slug: state.slug.trim().to_lowercase(),
        visibility: if state.password_protected {
            DocVisibility::Password
        } else {
            DocVisibility::Public
        },
        password,
        custom_domain: state.custom_domain.trim().to_lowercase(),
        branding: state.branding(),
    }
}

/// runs `call` against the modal's cloud collection, reporting back through `Done`.
fn request<F, Fut>(app: &mut Rustrest, notice: &'static str, call: F) -> Task<Message>
where
    F: FnOnce(CloudClient, String) -> Fut,
    Fut: std::future::Future<Output = Result<Option<DocSite>, CloudError>> + Send + 'static,
{
    let client = app.cloud.client.clone();
    let Some(state) = app.overlays.docs_publish.as_mut() else {
        return Task::none();
    };
    let (Some(client), Some(id)) = (client, state.cloud_collection_id.clone()) else {
        state.error = Some("Sign in to Rustrest Cloud first".to_string());
        return Task::none();
    };
    state.busy = true;
    state.error = None;
    let fut = call(client, id);
    Task::perform(fut, move |result| {
        Message::DocsPublish(DocsPublishMessage::Done(boxed(result.map_err(err)), notice))
    })
}

fn boxed(result: Result<Option<DocSite>, String>) -> SiteResult {
    result.map(|site| site.map(Box::new))
}

fn err(e: CloudError) -> String {
    match e {
        CloudError::Api { status: 403, .. } => {
            "You need the editor role in this collection's team to publish its docs".to_string()
        }
        CloudError::Api { message, .. } => message,
        other => other.to_string(),
    }
}
