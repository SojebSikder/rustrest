//! Native wasm plugins (`rustrest-plugin-host`): the Manage Plugins tab
//! (install/uninstall/enable/browse-gallery), dispatching commands and
//! sidebar-panel-as-tab events, and the generic right-panel host (see
//! `rustrest_plugin_host::RightPanelAction` - any plugin declaring
//! `Capability::RightPanel` is driven through here, not just an AI-agent-style
//! plugin).

use super::{Rustrest, Tab, TabState, WorkspaceContent};
use crate::message::Message;
use crate::plugin_gallery::GalleryEntry;
use crate::ui::confirm_dialog::ConfirmDialogState;
use crate::ui::plugin_manager::{PluginManagerAction, PluginManagerView};
use crate::ui::plugin_panel::{MarkdownCache, autoscroll_id, contains_autoscroll};
use crate::ui::toast::toast::ToastStatus;
use iced::Task;
use rustrest_plugin_host::{
    CollectionOperation, CollectionSummary, FormatDef, GrpcMethodSummary, PluginManager,
    ProtocolLogEntry, ProtocolRequestContext, RequestPatch, RequestSummary, RightPanelAction,
    RightPanelContext, UiEvent, UiNode,
};
use std::collections::HashMap;

pub struct PluginsState {
    pub plugin_manager: PluginManager,
    /// last-rendered declarative UI tree for each open plugin panel,
    /// keyed by (plugin_id, panel_id); refreshed on open and after each event.
    pub plugin_panel_state: HashMap<(String, String), UiNode>,
    /// set while an install or uninstall is running on a background thread,
    /// so the plugin manager can show a spinner and disable other actions.
    pub plugin_manager_busy: Option<PluginManagerAction>,
    /// which sub-view of the Manage Plugins tab is showing (installed, browse).
    pub plugin_manager_view: PluginManagerView,
    /// cached result of the last plugin gallery index fetch; `None` until
    /// the Browse view has been opened at least once.
    pub plugin_gallery_entries: Option<Result<Vec<GalleryEntry>, String>>,
    /// current text in the Manage Plugins search box, applied to whichever
    /// of Installed/Browse is showing.
    pub plugin_manager_search: String,
    /// set while the user is choosing which installed export-format plugin
    /// to export a collection through (only shown when more than one
    /// plugin/format is available - a single option is used directly).
    pub export_plugin_picker: Option<(usize, Vec<(String, FormatDef)>)>,

    // right panel (generic dock for a plugin's `RightPanel` capability - e.g.
    // an AI agent plugin - independent of the tab strip)
    pub right_panel_width: f32,
    /// (plugin_id, panel_id) of the currently open right panel, if any.
    pub right_panel_open: Option<(String, String)>,
    /// last-rendered declarative UI tree for the open right panel.
    pub right_panel_tree: Option<UiNode>,
    /// `right_panel_context_fingerprint` of the context the open right panel
    /// was last rendered against - when it changes (a collection or
    /// environment added/renamed/removed, a different tab activated, a
    /// response arriving) the panel is re-rendered so it never shows stale context.
    pub right_panel_context_fingerprint: u64,
    /// parsed `UiNode::Markdown` content of every tree above - refresh with
    /// `refresh_markdown` after replacing any of them.
    pub markdown_cache: MarkdownCache,
}

impl PluginsState {
    /// re-syncs `markdown_cache` with the currently stored panel trees.
    pub fn refresh_markdown(&mut self) {
        self.markdown_cache.refresh(
            self.plugin_panel_state
                .values()
                .chain(self.right_panel_tree.as_ref()),
        );
    }
}

/// forwards any pending `host_log()` lines from plugins into the app's console panel
pub fn drain_plugin_logs(app: &mut Rustrest) {
    app.layout
        .console_logs
        .extend(app.plugins.plugin_manager.drain_logs());
}

/// snapshots the active tab (if it's an HTTP request tab) plus every
/// currently loaded collection/environment into the ambient context handed
/// to a `RightPanel` plugin on every render/event.
pub fn build_right_panel_context(app: &Rustrest) -> RightPanelContext {
    let http_tab = app
        .tabs
        .get(app.active_tab_index)
        .filter(|tab_state| matches!(tab_state.content, WorkspaceContent::HttpRequest))
        .map(|tab_state| &tab_state.tab);

    let active_request = http_tab.map(|tab| rustrest_plugin_host::RequestContext {
        method: tab.method.to_string(),
        url: tab.url.clone(),
        headers: tab
            .request_headers
            .iter()
            .filter(|h| h.is_active)
            .map(|h| (h.key.clone(), h.value.clone()))
            .collect(),
        body: tab.request_body.text(),
        variables: std::collections::HashMap::new(),
    });

    let active_response = http_tab.and_then(|tab| {
        tab.response.as_ref().map(|result| match result {
            Ok(resp) => rustrest_plugin_host::ResponseContext {
                status: resp.status,
                headers: resp.headers.clone(),
                body: resp.body.clone(),
                variables: std::collections::HashMap::new(),
                test_results: Vec::new(),
            },
            Err(err) => rustrest_plugin_host::ResponseContext {
                status: 0,
                headers: std::collections::HashMap::new(),
                body: err.clone(),
                variables: std::collections::HashMap::new(),
                test_results: Vec::new(),
            },
        })
    });

    let environments = app
        .env
        .environments
        .iter()
        .map(|env| rustrest_plugin_host::EnvSummary {
            name: env.name.clone(),
            variables: env
                .variables
                .iter()
                .filter(|v| v.is_active && !v.key.trim().is_empty())
                .map(|v| (v.key.clone(), v.value.clone()))
                .collect(),
        })
        .collect();

    RightPanelContext {
        active_request,
        active_response,
        collections: app.collections.iter().map(summarize_collection).collect(),
        environments,
        active_protocol_request: app
            .tabs
            .get(app.active_tab_index)
            .and_then(|tab_state| protocol_request_context(&tab_state.content)),
    }
}

/// a cheap hash of the parts of `build_right_panel_context` a right panel
/// shows outside its own events: the collection tree, environment names,
/// and which tab is active (plus whether it has a response). Deliberately
/// leaves out what changes per keystroke (URL, body, ...) - that's picked up
/// on the panel's next event anyway.
fn right_panel_context_fingerprint(app: &Rustrest) -> u64 {
    use std::hash::{Hash, Hasher};

    fn hash_items(items: &[crate::collection::collection::CollectionItem], h: &mut impl Hasher) {
        for item in items {
            match item {
                crate::collection::collection::CollectionItem::Folder(folder) => {
                    0u8.hash(h);
                    folder.name.hash(h);
                    hash_items(&folder.item, h);
                    1u8.hash(h);
                }
                crate::collection::collection::CollectionItem::Request(req) => {
                    2u8.hash(h);
                    req.id.hash(h);
                    req.name.hash(h);
                    req.request.method.hash(h);
                    req.protocol_request.is_some().hash(h);
                }
            }
        }
    }

    let mut h = std::collections::hash_map::DefaultHasher::new();
    for col in &app.collections {
        col.id.hash(&mut h);
        col.info.name.hash(&mut h);
        hash_items(&col.item, &mut h);
    }
    for env in &app.env.environments {
        env.name.hash(&mut h);
    }
    if let Some(tab_state) = app.tabs.get(app.active_tab_index) {
        tab_state.tab.id.hash(&mut h);
        std::mem::discriminant(&tab_state.content).hash(&mut h);
        tab_state
            .tab
            .response
            .as_ref()
            .map(|r| r.as_ref().map(|resp| resp.status).ok())
            .hash(&mut h);
    }
    h.finish()
}

/// re-renders the open right panel if the context it was last rendered
/// against has changed since - so e.g. a collection created or loaded while
/// the panel is open shows up in it right away, without closing and
/// reopening the panel.
pub fn refresh_right_panel_if_context_changed(app: &mut Rustrest) -> Task<Message> {
    let Some((plugin_id, panel_id)) = app.plugins.right_panel_open.clone() else {
        return Task::none();
    };
    let fingerprint = right_panel_context_fingerprint(app);
    if fingerprint == app.plugins.right_panel_context_fingerprint {
        return Task::none();
    }
    app.plugins.right_panel_context_fingerprint = fingerprint;
    let ctx = build_right_panel_context(app);
    let task = match app
        .plugins
        .plugin_manager
        .render_right_panel(&plugin_id, &panel_id, ctx)
    {
        Ok(action) => handle_right_panel_action(app, action),
        Err(_) => Task::none(),
    };
    drain_plugin_logs(app);
    task
}

/// most recent protocol log lines handed to a right panel plugin.
const MAX_PROTOCOL_LOG_ENTRIES: usize = 20;
/// longest single protocol log line body handed to a right panel plugin, in chars.
const MAX_PROTOCOL_LOG_BODY_CHARS: usize = 2000;

fn protocol_log(log: &[crate::ui::tab::protocol_common::LogEntry]) -> Vec<ProtocolLogEntry> {
    use crate::ui::tab::protocol_common::LogDirection;
    let skip = log.len().saturating_sub(MAX_PROTOCOL_LOG_ENTRIES);
    log.iter()
        .skip(skip)
        .map(|entry| {
            let mut body: String = entry
                .body
                .chars()
                .take(MAX_PROTOCOL_LOG_BODY_CHARS)
                .collect();
            if body.len() < entry.body.len() {
                body.push('\u{2026}');
            }
            ProtocolLogEntry {
                direction: match entry.direction {
                    LogDirection::Out => "out",
                    LogDirection::In => "in",
                    LogDirection::Info => "info",
                    LogDirection::Error => "error",
                }
                .to_string(),
                label: entry.label.clone(),
                body,
            }
        })
        .collect()
}

/// snapshots a WebSocket/GraphQL/gRPC tab for a right panel plugin; `None`
/// for any other kind of tab.
fn protocol_request_context(content: &WorkspaceContent) -> Option<ProtocolRequestContext> {
    match content {
        WorkspaceContent::WebSocket(state) => Some(ProtocolRequestContext::WebSocket {
            url: state.url.clone(),
            headers: state.active_headers(),
            message: state.compose.clone(),
            connected: state.connected,
            log: protocol_log(&state.log),
        }),
        WorkspaceContent::GraphQl(state) => Some(ProtocolRequestContext::GraphQl {
            url: state.url.clone(),
            headers: state.active_headers(),
            query: state.query.text(),
            variables: state.variables.text(),
            operation_name: state.operation_name.clone(),
            response: state.response.as_ref().map(|r| match r {
                Ok(body) | Err(body) => body.clone(),
            }),
            log: protocol_log(&state.subscription_log),
        }),
        WorkspaceContent::Grpc(state) => Some(ProtocolRequestContext::Grpc {
            endpoint: state.endpoint.clone(),
            use_tls: state.use_tls,
            metadata: crate::ui::tab::protocol_common::active_pairs(&state.metadata),
            service: state.selected_service.clone(),
            method: state.selected_method.clone(),
            request_json: state.request_json.text(),
            methods: state
                .target
                .iter()
                .flat_map(|target| &target.services)
                .flat_map(|service| {
                    service.methods.iter().map(|m| GrpcMethodSummary {
                        service: service.name.clone(),
                        method: m.name.clone(),
                        kind: match m.kind {
                            rustrest_grpc::MethodKind::Unary => "unary",
                            rustrest_grpc::MethodKind::ServerStreaming => "server_streaming",
                            rustrest_grpc::MethodKind::ClientStreaming => "client_streaming",
                            rustrest_grpc::MethodKind::Bidi => "bidi_streaming",
                        }
                        .to_string(),
                    })
                })
                .collect(),
            log: protocol_log(&state.log),
        }),
        _ => None,
    }
}

/// flattens a collection's tree into a read-only `CollectionSummary` a
/// `RightPanel` plugin can use to reference existing folders/requests by
/// id/name (e.g. to propose a `CollectionOperation` against something that
/// already exists instead of guessing ids).
fn summarize_collection(
    col: &crate::collection::collection::PostmanCollection,
) -> CollectionSummary {
    fn walk(
        items: &[crate::collection::collection::CollectionItem],
        path: &[String],
        folders: &mut Vec<Vec<String>>,
        requests: &mut Vec<RequestSummary>,
    ) {
        for item in items {
            match item {
                crate::collection::collection::CollectionItem::Folder(folder) => {
                    let mut folder_path = path.to_vec();
                    folder_path.push(folder.name.clone());
                    folders.push(folder_path.clone());
                    walk(&folder.item, &folder_path, folders, requests);
                }
                crate::collection::collection::CollectionItem::Request(req) => {
                    use crate::collection::collection::ProtocolRequestDetails;
                    let protocol = match &req.protocol_request {
                        Some(ProtocolRequestDetails::WebSocket(_)) => "websocket",
                        Some(ProtocolRequestDetails::GraphQl(_)) => "graphql",
                        Some(ProtocolRequestDetails::Grpc(_)) => "grpc",
                        None => "http",
                    };
                    requests.push(RequestSummary {
                        id: req.id,
                        name: req.name.clone(),
                        folder_path: path.to_vec(),
                        method: req.request.method.clone(),
                        url: req
                            .request
                            .url
                            .as_ref()
                            .map(|u| u.to_string())
                            .unwrap_or_default(),
                        protocol: protocol.to_string(),
                    });
                }
            }
        }
    }

    let mut folders = Vec::new();
    let mut requests = Vec::new();
    walk(&col.item, &[], &mut folders, &mut requests);

    CollectionSummary {
        id: col.id,
        name: col.info.name.clone(),
        folders,
        requests,
    }
}

fn parse_http_method(s: &str) -> crate::http_client::HttpMethod {
    use crate::http_client::HttpMethod;
    match s.trim().to_uppercase().as_str() {
        "GET" => HttpMethod::GET,
        "POST" => HttpMethod::POST,
        "PUT" => HttpMethod::PUT,
        "DELETE" => HttpMethod::DELETE,
        "PATCH" => HttpMethod::PATCH,
        "HEAD" => HttpMethod::HEAD,
        "OPTIONS" => HttpMethod::OPTIONS,
        other => HttpMethod::Custom(other.to_string()),
    }
}

/// applies a `RightPanelAction` returned by any of `render_right_panel`/
/// `on_right_panel_event` the same way, regardless of which call produced it.
pub fn handle_right_panel_action(app: &mut Rustrest, action: RightPanelAction) -> Task<Message> {
    match action {
        RightPanelAction::None => Task::none(),
        RightPanelAction::UpdateUi(tree) => set_right_panel_tree(app, tree),
        RightPanelAction::ApplyPatch(patch) => {
            apply_request_patch_to_active_tab(app, patch);
            Task::none()
        }
        RightPanelAction::UpdateUiAndApplyPatch(tree, patch) => {
            let scroll_task = set_right_panel_tree(app, tree);
            apply_request_patch_to_active_tab(app, patch);
            scroll_task
        }
        RightPanelAction::UpdateUiAndProposeCollectionOp(tree, op) => {
            let scroll_task = set_right_panel_tree(app, tree);
            Task::batch([scroll_task, propose_collection_op(app, op)])
        }
        RightPanelAction::UpdateUiAndProposeCollectionOps(tree, ops) => {
            let scroll_task = set_right_panel_tree(app, tree);
            Task::batch([scroll_task, propose_collection_ops(app, ops)])
        }
    }
}

/// stores `tree` as the open right panel's rendered UI and, if it contains
/// a `UiNode::AutoScroll`, snaps that region to the bottom - so a chat-style
/// panel's feed always shows its newest content without the user having to
/// scroll down themselves.
fn set_right_panel_tree(app: &mut Rustrest, tree: UiNode) -> Task<Message> {
    let scroll_task = if contains_autoscroll(&tree) {
        match app.plugins.right_panel_open.as_ref() {
            Some((plugin_id, panel_id)) => {
                iced::widget::operation::snap_to_end(autoscroll_id(plugin_id, panel_id))
            }
            None => Task::none(),
        }
    } else {
        Task::none()
    };
    app.plugins.right_panel_tree = Some(tree);
    app.plugins.refresh_markdown();
    scroll_task
}

/// either applies a plugin-proposed `CollectionOperation` immediately (for
/// non-destructive ops - create/rename) or, for destructive ones (delete,
/// move), asks the user to confirm first via the app's existing confirm
/// dialog before it's applied.
fn propose_collection_op(app: &mut Rustrest, op: CollectionOperation) -> Task<Message> {
    if op.is_destructive() {
        app.overlays.confirm_dialog = Some(ConfirmDialogState {
            title: "AI Agent Action".to_string(),
            message: op.describe(),
            confirm_label: "Apply".to_string(),
            on_confirm: Box::new(Message::ApplyPluginCollectionOp(op)),
        });
        Task::none()
    } else {
        apply_collection_op(app, op)
    }
}

/// batch version of `propose_collection_op`
fn propose_collection_ops(app: &mut Rustrest, mut ops: Vec<CollectionOperation>) -> Task<Message> {
    if ops.len() == 1 {
        return propose_collection_op(app, ops.remove(0));
    }
    if ops.iter().any(CollectionOperation::is_destructive) {
        let message = ops
            .iter()
            .map(|op| format!("\u{2022} {}", op.describe()))
            .collect::<Vec<_>>()
            .join("\n");

        app.overlays.confirm_dialog = Some(ConfirmDialogState {
            title: format!("AI Agent Actions ({})", ops.len()),
            message,
            confirm_label: "Apply All".to_string(),
            on_confirm: Box::new(Message::ApplyPluginCollectionOps(ops)),
        });

        Task::none()
    } else {
        apply_collection_ops(app, ops)
    }
}

/// applies `ops` in order, stopping at the first failure
pub fn apply_collection_ops(app: &mut Rustrest, ops: Vec<CollectionOperation>) -> Task<Message> {
    let total = ops.len();
    for (index, op) in ops.into_iter().enumerate() {
        if let Err(e) = super::plugin_collection_ops::apply(app, op) {
            let message = if index == 0 {
                format!("AI agent action failed: {e}")
            } else {
                format!(
                    "AI agent action {} of {total} failed (earlier ones were applied): {e}",
                    index + 1
                )
            };
            return Task::done(Message::ShowToast(message, ToastStatus::Error));
        }
    }
    Task::done(Message::ShowToast(
        format!("Applied {total} AI agent actions"),
        ToastStatus::Success,
    ))
}

pub fn apply_collection_op(app: &mut Rustrest, op: CollectionOperation) -> Task<Message> {
    match super::plugin_collection_ops::apply(app, op) {
        Ok(msg) => Task::done(Message::ShowToast(msg, ToastStatus::Success)),
        Err(e) => Task::done(Message::ShowToast(
            format!("AI agent action failed: {e}"),
            ToastStatus::Error,
        )),
    }
}

/// applies a `RequestPatch` a `RightPanel` plugin handed back onto the
/// active tab. A no-op if the active tab isn't an HTTP request tab.
fn apply_request_patch_to_active_tab(app: &mut Rustrest, patch: RequestPatch) {
    let Some(tab_state) = app.tabs.get_mut(app.active_tab_index) else {
        return;
    };
    if matches!(tab_state.content, WorkspaceContent::HttpRequest) {
        apply_request_patch_to_tab(&mut tab_state.tab, patch);
    } else if apply_patch_to_protocol_content(&mut tab_state.content, &patch) {
        tab_state.tab.dirty = true;
    }
}

fn key_value_rows(pairs: &[(String, String)]) -> Vec<crate::ui::tab::types::KeyValuePair> {
    let mut rows: Vec<_> = pairs
        .iter()
        .map(|(k, v)| crate::ui::tab::types::KeyValuePair::new(k, v))
        .collect();
    if rows.is_empty() {
        rows.push(crate::ui::tab::types::KeyValuePair::new("", ""));
    }
    rows
}

/// applies `patch` onto a WebSocket/GraphQL/gRPC request's state - see
/// `RequestPatch` for how its fields map onto each protocol. Returns
/// `false` (and changes nothing) for any other kind of content.
pub(super) fn apply_patch_to_protocol_content(
    content: &mut WorkspaceContent,
    patch: &RequestPatch,
) -> bool {
    use iced::widget::text_editor::Content;
    match content {
        WorkspaceContent::WebSocket(state) => {
            if let Some(url) = &patch.url {
                state.url = url.clone();
            }
            if let Some(headers) = &patch.headers {
                state.headers = key_value_rows(headers);
            }
            if let Some(message) = &patch.body {
                state.compose = message.clone();
            }
        }
        WorkspaceContent::GraphQl(state) => {
            if let Some(url) = &patch.url {
                state.url = url.clone();
            }
            if let Some(headers) = &patch.headers {
                state.headers = key_value_rows(headers);
            }
            if let Some(query) = patch.query.as_ref().or(patch.body.as_ref()) {
                state.query = Content::with_text(query);
            }
            if let Some(variables) = &patch.variables {
                state.variables = Content::with_text(variables);
            }
            if let Some(name) = &patch.operation_name {
                state.operation_name = name.clone();
            }
        }
        WorkspaceContent::Grpc(state) => {
            if let Some(endpoint) = &patch.url {
                state.endpoint = endpoint.clone();
            }
            if let Some(use_tls) = patch.use_tls {
                state.use_tls = use_tls;
            }
            if let Some(metadata) = &patch.headers {
                state.metadata = key_value_rows(metadata);
            }
            if let Some(service) = &patch.grpc_service {
                state.selected_service = (!service.is_empty()).then(|| service.clone());
            }
            if let Some(method) = &patch.grpc_method {
                state.selected_method = (!method.is_empty()).then(|| method.clone());
            }
            if let Some(json) = &patch.body {
                state.request_json = Content::with_text(json);
            }
        }
        _ => return false,
    }
    true
}

/// applies `patch` onto an open request tab
pub(super) fn apply_request_patch_to_tab(tab: &mut Tab, patch: rustrest_plugin_host::RequestPatch) {
    if let Some(method) = patch.method {
        tab.method = parse_http_method(&method);
    }
    if let Some(url) = patch.url {
        tab.url = url;
    }
    if let Some(headers) = patch.headers {
        tab.request_headers = headers
            .into_iter()
            .map(|(k, v)| crate::ui::tab::types::KeyValuePair::new(&k, &v))
            .collect();
        tab.request_headers_values = crate::ui::tab::contents_for(&tab.request_headers);
    }
    if let Some(body) = patch.body {
        tab.request_body = iced::widget::text_editor::Content::with_text(&body);
    }
    if let Some(script) = patch.pre_request_script {
        tab.pre_request_script = crate::ui::script_editor::ScriptContent::with_text(&script);
    }
    if let Some(script) = patch.post_response_script {
        tab.post_response_script = crate::ui::script_editor::ScriptContent::with_text(&script);
    }
    tab.dirty = true;
}

pub fn open_manager_pressed(app: &mut Rustrest) -> Task<Message> {
    let existing = app
        .tabs
        .iter()
        .position(|t| matches!(t.content, WorkspaceContent::PluginManager));
    if let Some(idx) = existing {
        app.active_tab_index = idx;
        return Task::none();
    }

    let mut tab = Tab::new(app.next_tab_id);
    tab.name = "Manage Plugins".to_string();
    app.next_tab_id += 1;
    app.tabs.push(TabState {
        tab,
        content: WorkspaceContent::PluginManager,
        is_editing_name: false,
    });
    app.active_tab_index = app.tabs.len() - 1;
    iced::widget::operation::snap_to_end(crate::ui::workspace::tab_bar_scroll_id())
}

pub fn toggle_enabled(app: &mut Rustrest, plugin_id: String, enabled: bool) -> Task<Message> {
    app.plugins.plugin_manager.set_enabled(&plugin_id, enabled);
    crate::plugin_auth::sync(&app.plugins.plugin_manager);
    // extension's themes come and go with it
    super::theme::reload(app);
    Task::none()
}

pub fn install_pressed(app: &mut Rustrest) -> Task<Message> {
    if app.plugins.plugin_manager_busy.is_some() {
        return Task::none();
    }
    // set busy immediately (not just once a file is picked) so the
    // spinner shows right away and the plugin-manager modal's
    // outside-click-to-close is suppressed for the whole file-picker
    // + install duration - opening the native dialog can otherwise
    // cause a spurious "click outside" event once focus returns.
    app.plugins.plugin_manager_busy = Some(PluginManagerAction::Installing);
    iced::Task::perform(
        async move {
            let folder = rfd::AsyncFileDialog::new().pick_folder().await?;
            Some(folder.path().to_path_buf())
        },
        Message::PluginInstallFolderPicked,
    )
}

pub fn install_folder_picked(
    app: &mut Rustrest,
    path: Option<std::path::PathBuf>,
) -> Task<Message> {
    let Some(source) = path else {
        app.plugins.plugin_manager_busy = None;
        return Task::none();
    };
    // the actual wasm compilation (the slow part of an install) runs
    // on a background thread via `prepare_install`, so it doesn't
    // freeze the UI; `PluginInstallPrepared` finishes on the main
    // thread with the already-compiled module.
    let engine = app.plugins.plugin_manager.engine_handle();
    let plugins_dir = app.plugins.plugin_manager.plugins_dir().to_path_buf();
    iced::Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                rustrest_plugin_host::PluginManager::prepare_install(&engine, &plugins_dir, &source)
                    .map_err(|e| e.to_string())
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        },
        Message::PluginInstallPrepared,
    )
}

type PrepareResult = Result<
    (
        String,
        rustrest_plugin_host::PluginManifest,
        Option<rustrest_plugin_host::Module>,
    ),
    String,
>;

pub fn install_prepared(app: &mut Rustrest, result: PrepareResult) -> Task<Message> {
    app.plugins.plugin_manager_busy = None;
    let task = match result {
        Ok((dir_name, manifest, module)) => {
            match app
                .plugins
                .plugin_manager
                .finish_install(dir_name, manifest, module)
            {
                Ok(id) => {
                    super::theme::reload(app);
                    crate::plugin_auth::sync(&app.plugins.plugin_manager);
                    Task::done(Message::ShowToast(
                        format!("Plugin '{id}' installed successfully"),
                        ToastStatus::Success,
                    ))
                }
                Err(e) => Task::done(Message::ShowToast(
                    format!("Failed to install plugin: {e}"),
                    ToastStatus::Error,
                )),
            }
        }
        Err(e) => Task::done(Message::ShowToast(
            format!("Failed to install plugin: {e}"),
            ToastStatus::Error,
        )),
    };
    drain_plugin_logs(app);
    task
}

pub fn uninstall_pressed(app: &mut Rustrest, plugin_id: String) -> Task<Message> {
    if app.plugins.plugin_manager_busy.is_some() {
        return Task::none();
    }
    app.overlays.confirm_dialog = Some(crate::ui::confirm_dialog::ConfirmDialogState {
        title: "Uninstall Plugin".to_string(),
        message: format!("Uninstall '{plugin_id}'? This removes it from disk and can't be undone."),
        confirm_label: "Uninstall".to_string(),
        on_confirm: Box::new(Message::UninstallPluginConfirmed(plugin_id)),
    });
    Task::none()
}

pub fn uninstall_confirmed(app: &mut Rustrest, plugin_id: String) -> Task<Message> {
    let Some(dir_name) = app.plugins.plugin_manager.dir_name_for(&plugin_id) else {
        return Task::done(Message::ShowToast(
            format!("Plugin '{plugin_id}' not found"),
            ToastStatus::Error,
        ));
    };
    let plugin_dir = app.plugins.plugin_manager.plugins_dir().join(&dir_name);
    app.plugins.plugin_manager_busy = Some(PluginManagerAction::Uninstalling(plugin_id.clone()));
    iced::Task::perform(
        async move {
            tokio::task::spawn_blocking(move || std::fs::remove_dir_all(&plugin_dir))
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()))
        },
        move |result| Message::PluginUninstallFinished(plugin_id.clone(), result),
    )
}

pub fn uninstall_finished(
    app: &mut Rustrest,
    plugin_id: String,
    result: Result<(), String>,
) -> Task<Message> {
    app.plugins.plugin_manager_busy = None;
    let task = match result {
        Ok(()) => {
            app.plugins.plugin_manager.drop_plugin(&plugin_id);
            crate::plugin_auth::sync(&app.plugins.plugin_manager);
            super::theme::reload(app);
            Task::done(Message::ShowToast(
                format!("Plugin '{plugin_id}' uninstalled"),
                ToastStatus::Success,
            ))
        }
        Err(e) => Task::done(Message::ShowToast(
            format!("Failed to uninstall plugin: {e}"),
            ToastStatus::Error,
        )),
    };
    drain_plugin_logs(app);
    task
}

pub fn show_manager_view(app: &mut Rustrest, view: PluginManagerView) -> Task<Message> {
    app.plugins.plugin_manager_view = view;
    if view == PluginManagerView::Browse && app.plugins.plugin_gallery_entries.is_none() {
        return super::update(app, Message::FetchPluginGallery);
    }
    Task::none()
}

pub fn fetch_gallery(app: &mut Rustrest) -> Task<Message> {
    if app.plugins.plugin_manager_busy.is_some() {
        return Task::none();
    }
    app.plugins.plugin_manager_busy = Some(PluginManagerAction::FetchingGallery);
    iced::Task::perform(
        async {
            tokio::task::spawn_blocking(crate::plugin_gallery::fetch_index)
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
        },
        Message::GalleryIndexFetched,
    )
}

pub fn gallery_index_fetched(
    app: &mut Rustrest,
    result: Result<Vec<GalleryEntry>, String>,
) -> Task<Message> {
    app.plugins.plugin_manager_busy = None;
    let task = if let Err(e) = &result {
        Task::done(Message::ShowToast(
            format!("Failed to fetch plugin gallery: {e}"),
            ToastStatus::Error,
        ))
    } else {
        Task::none()
    };
    app.plugins.plugin_gallery_entries = Some(result);
    task
}

pub fn install_from_gallery_pressed(app: &mut Rustrest, entry: GalleryEntry) -> Task<Message> {
    if app.plugins.plugin_manager_busy.is_some() {
        return Task::none();
    }
    app.plugins.plugin_manager_busy =
        Some(PluginManagerAction::InstallingFromGallery(entry.id.clone()));
    let engine = app.plugins.plugin_manager.engine_handle();
    let plugins_dir = app.plugins.plugin_manager.plugins_dir().to_path_buf();
    iced::Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                crate::plugin_gallery::download_and_prepare(&engine, &plugins_dir, &entry)
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        },
        Message::PluginInstallPrepared,
    )
}

pub fn search_changed(app: &mut Rustrest, query: String) -> Task<Message> {
    app.plugins.plugin_manager_search = query;
    Task::none()
}

pub fn command(app: &mut Rustrest, plugin_id: String, command_id: String) -> Task<Message> {
    // reserved convention letting a command
    // open a right panel directly, without a wasm round-trip: opening a
    // panel is a host-only action anyway.
    if let Some(panel_id) = command_id.strip_prefix("open-right-panel:") {
        return open_right_panel(app, plugin_id, panel_id.to_string());
    }

    let task = match app
        .plugins
        .plugin_manager
        .run_command(&plugin_id, &command_id)
    {
        Ok(Some(msg)) => Task::done(Message::ShowToast(msg, ToastStatus::Info)),
        Ok(None) => Task::none(),
        Err(e) => Task::done(Message::ShowToast(
            format!("Plugin command failed: {e}"),
            ToastStatus::Error,
        )),
    };
    drain_plugin_logs(app);
    task
}

pub fn open_panel(app: &mut Rustrest, plugin_id: String, panel_id: String) -> Task<Message> {
    let existing = app.tabs.iter().position(|t| {
        matches!(
            &t.content,
            WorkspaceContent::Plugin { plugin_id: p, panel_id: pa }
                if *p == plugin_id && *pa == panel_id
        )
    });
    if let Some(idx) = existing {
        app.active_tab_index = idx;
        return Task::none();
    }

    match app
        .plugins
        .plugin_manager
        .render_panel(&plugin_id, &panel_id)
    {
        Ok(tree) => {
            let title = app
                .plugins
                .plugin_manager
                .sidebar_panels()
                .into_iter()
                .find(|(pid, panel)| *pid == plugin_id && panel.id == panel_id)
                .map(|(_, panel)| panel.title)
                .unwrap_or_else(|| panel_id.clone());

            app.plugins
                .plugin_panel_state
                .insert((plugin_id.clone(), panel_id.clone()), tree);
            app.plugins.refresh_markdown();

            let mut tab = Tab::new(app.next_tab_id);
            tab.name = title;
            app.next_tab_id += 1;
            app.tabs.push(TabState {
                tab,
                content: WorkspaceContent::Plugin {
                    plugin_id,
                    panel_id,
                },
                is_editing_name: false,
            });
            app.active_tab_index = app.tabs.len() - 1;
            Task::none()
        }
        Err(e) => Task::done(Message::ShowToast(
            format!("Failed to open plugin panel: {e}"),
            ToastStatus::Error,
        )),
    }
}

pub fn panel_event(
    app: &mut Rustrest,
    plugin_id: String,
    panel_id: String,
    event: UiEvent,
) -> Task<Message> {
    let task = match app
        .plugins
        .plugin_manager
        .panel_event(&plugin_id, &panel_id, event)
    {
        Ok(Some(tree)) => {
            app.plugins
                .plugin_panel_state
                .insert((plugin_id, panel_id), tree);
            app.plugins.refresh_markdown();
            Task::none()
        }
        Ok(None) => Task::none(),
        Err(e) => Task::done(Message::ShowToast(
            format!("Plugin panel action failed: {e}"),
            ToastStatus::Error,
        )),
    };
    drain_plugin_logs(app);
    task
}

const DOWNLOAD_STATUS_ID: &str = "plugin-downloads";

/// mirrors the plugins' in-flight downloads into the status bar
fn update_download_status(app: &mut Rustrest) {
    let downloads = rustrest_plugin_host::active_downloads();
    let Some(first) = downloads.first() else {
        app.status_bar.clear(DOWNLOAD_STATUS_ID);
        return;
    };

    let label = if downloads.len() == 1 {
        let plugin = app
            .plugins
            .plugin_manager
            .installed()
            .iter()
            .find(|p| p.id() == first.plugin_id)
            .and_then(|p| p.manifest.as_ref())
            .map(|m| m.name.clone())
            .unwrap_or_else(|| first.plugin_id.clone());
        format!(
            "{plugin}: downloading {} {}",
            first.file_name,
            progress_text(first.downloaded, first.total)
        )
    } else {
        let downloaded = downloads.iter().map(|d| d.downloaded).sum();
        // only a total when every download knows its size
        let total = downloads.iter().map(|d| d.total).sum::<Option<u64>>();
        format!(
            "Plugins: downloading {} files {}",
            downloads.len(),
            progress_text(downloaded, total)
        )
    };
    app.status_bar.set(DOWNLOAD_STATUS_ID, label, true);
}

/// "42% (12.3 / 29.0 MB)", or just "12.3 MB" without a known size
fn progress_text(downloaded: u64, total: Option<u64>) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let mb = |bytes: u64| bytes as f64 / MB;
    match total.filter(|t| *t > 0) {
        Some(total) => format!(
            "{}% ({:.1} / {:.1} MB)",
            (downloaded * 100 / total).min(100),
            mb(downloaded),
            mb(total)
        ),
        None => format!("({:.1} MB)", mb(downloaded)),
    }
}

pub fn process_tick(app: &mut Rustrest) -> Task<Message> {
    update_download_status(app);
    let mut touched = app.plugins.plugin_manager.pump_processes();
    touched.extend(app.plugins.plugin_manager.pump_network());
    touched.extend(app.plugins.plugin_manager.pump_files());
    if !touched.is_empty() {
        let open_panels: Vec<(String, String)> = app
            .tabs
            .iter()
            .filter_map(|t| match &t.content {
                WorkspaceContent::Plugin {
                    plugin_id,
                    panel_id,
                } if touched.contains(plugin_id) => Some((plugin_id.clone(), panel_id.clone())),
                _ => None,
            })
            .collect();
        for (plugin_id, panel_id) in open_panels {
            if let Ok(tree) = app
                .plugins
                .plugin_manager
                .render_panel(&plugin_id, &panel_id)
            {
                app.plugins
                    .plugin_panel_state
                    .insert((plugin_id, panel_id), tree);
            }
        }
        app.plugins.refresh_markdown();
        let mut right_panel_task = Task::none();
        if let Some((plugin_id, panel_id)) = app.plugins.right_panel_open.clone()
            && touched.contains(&plugin_id)
        {
            let ctx = build_right_panel_context(app);
            if let Ok(action) = app
                .plugins
                .plugin_manager
                .render_right_panel(&plugin_id, &panel_id, ctx)
            {
                right_panel_task = handle_right_panel_action(app, action);
            }
        }
        drain_plugin_logs(app);
        return right_panel_task;
    }
    Task::none()
}

/// opens (never closes) a plugin's right panel - the semantics a command
/// palette entry wants, as opposed to `toggle_right_panel`'s toggle.
pub fn open_right_panel(app: &mut Rustrest, plugin_id: String, panel_id: String) -> Task<Message> {
    if app.plugins.right_panel_open.as_ref() == Some(&(plugin_id.clone(), panel_id.clone())) {
        return Task::none();
    }
    toggle_right_panel(app, plugin_id, panel_id)
}

pub fn toggle_right_panel(
    app: &mut Rustrest,
    plugin_id: String,
    panel_id: String,
) -> Task<Message> {
    if app.plugins.right_panel_open.as_ref() == Some(&(plugin_id.clone(), panel_id.clone())) {
        app.plugins.right_panel_open = None;
        app.plugins.right_panel_tree = None;
        app.plugins.refresh_markdown();
        return Task::none();
    }
    let ctx = build_right_panel_context(app);
    let task = match app
        .plugins
        .plugin_manager
        .render_right_panel(&plugin_id, &panel_id, ctx)
    {
        Ok(action) => {
            app.plugins.right_panel_open = Some((plugin_id, panel_id));
            handle_right_panel_action(app, action)
        }
        Err(e) => Task::done(Message::ShowToast(
            format!("Failed to open right panel: {e}"),
            ToastStatus::Error,
        )),
    };
    drain_plugin_logs(app);
    task
}

pub fn right_panel_event(
    app: &mut Rustrest,
    plugin_id: String,
    panel_id: String,
    event: UiEvent,
) -> Task<Message> {
    let ctx = build_right_panel_context(app);
    let task = match app
        .plugins
        .plugin_manager
        .right_panel_event(&plugin_id, &panel_id, ctx, event)
    {
        Ok(action) => handle_right_panel_action(app, action),
        Err(e) => Task::done(Message::ShowToast(
            format!("Right panel action failed: {e}"),
            ToastStatus::Error,
        )),
    };
    drain_plugin_logs(app);
    task
}
