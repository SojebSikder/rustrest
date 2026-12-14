pub mod cloud;
pub mod cloud_env;
mod cloud_notifications;
mod codegen;
mod collection_settings;
mod collections;
mod curl_import;
mod docs;
mod docs_publish;
mod environment;
pub mod file_watch;
mod git;
mod graphql;
mod grpc;
mod help;
mod layout;
mod overlays;
mod plugin_collection_ops;
mod plugins;
mod release_notes;
mod remote;
pub mod script_intel;
mod settings;
mod sidebar;
mod terminal;
pub mod theme;
mod workbench;
mod workspace;
mod ws;

use crate::collection::collection::{CollectionInfo, PostmanCollection, RemoteDirRef};
use crate::collection::env::Environment;
use crate::collection_adapter::{
    create_tab_from_request, examples_to_saved_responses, saved_responses_to_examples,
};
use crate::message::{Message, SidebarDragItem, SidebarItemKey};
use crate::session::{RequestLocation, SavedSession, SavedTabEntry, UnsavedRequest};
use crate::ui::confirm_dialog::ConfirmDialogState;
use crate::ui::settings::SettingsTab;
use crate::ui::tab::Tab;
use crate::ui::tab::types::{KeyValuePair, ResponseSubTab};
use crate::ui::toast::toast::ToastStatus;
use crate::utils::{contains_request_node_by_id, find_request_mut, update_node};
use crate::workspace::{CollectionSource, SavedWorkspace, WorkspaceManifest};
use crate::{APP_NAME, APP_VERSION};
use iced::Task;
use rustrest_terminal::TerminalManager;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub enum CollectionSubTab {
    Authorization,
    Scripts,
    Variables,
    Documentation,
    Git,
}

#[derive(Debug, Clone)]
pub enum WorkspaceContent {
    HttpRequest,
    CollectionRoot {
        collection_id: usize,
        collection_name: String,
        active_sub_tab: CollectionSubTab,
        /// built when the Docs sub-tab is opened
        docs: Option<Box<crate::ui::docs_view::DocsState>>,
        /// built when the Authorization or Scripts sub-tab is opened
        settings: Option<Box<crate::ui::collection_settings::CollectionSettingsState>>,
    },
    /// a folder's own tab; currently just its docs
    Folder(Box<crate::ui::docs_view::DocsState>),
    Terminal {
        terminal_id: u64,
        widget_id: iced::widget::Id,
    },
    RemoteFile {
        profile_id: usize,
        path: String,
        contents: iced::widget::text_editor::Content,
        dirty: bool,
    },
    /// a sidebar panel contributed by a plugin, identified by the plugin's
    /// id and the panel id it declared via `Capability::SidebarPanel`.
    Plugin {
        plugin_id: String,
        panel_id: String,
    },
    PluginManager,
    /// Help > View Release Notes: the running version's notes, fetched from GitHub
    ReleaseNotes(crate::ui::release_notes::ReleaseNotesState),
    /// Help > Show Welcome: the getting-started page shown when no tabs are open
    Welcome,
    WebSocket(crate::ui::tab::ws::WsTabState),
    GraphQl(crate::ui::tab::graphql::GraphQlTabState),
    Grpc(crate::ui::tab::grpc::GrpcTabState),
}

/// when user opens a new request tab choose which protocol to create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewTabProtocol {
    Http,
    WebSocket,
    GraphQl,
    Grpc,
}

pub struct TabState {
    pub tab: Tab,
    pub content: WorkspaceContent,
    pub is_editing_name: bool,
}

pub struct Rustrest {
    pub collections: Vec<PostmanCollection>,
    pub env: environment::EnvState,
    pub tabs: Vec<TabState>,
    pub active_tab_index: usize,
    pub next_tab_id: usize,
    pub next_request_id: usize,

    pub workspace: workspace::WorkspacesState,

    pub cursor_position: iced::Point,
    pub workbench: workbench::WorkbenchState,

    pub overlays: overlays::OverlaysState,
    pub layout: layout::LayoutState,
    pub git: git::GitState,
    pub sidebar: sidebar::SidebarState,
    pub terminal: terminal::TerminalState,
    pub remote: remote::RemoteState,

    // the id of the always-open main window
    pub main_window_id: iced::window::Id,

    // advances every tick of `spinner_sub` (only running while
    // `any_spinner_active()` is true) to animate loading spinners.
    pub spinner_tick: u64,

    pub plugins: plugins::PluginsState,

    pub settings: settings::SettingsState,
    pub theme: theme::ThemeState,

    pub status_bar: crate::ui::status_bar::StatusBarState,

    pub file_watch: file_watch::FileWatchState,
    pub script_intel: script_intel::ScriptIntelState,
    pub cloud: cloud::CloudState,

    /// tracks whether the main window is currently maximized so the custom
    /// titlebar can show the correct restore/maximize icon.
    pub is_window_maximized: bool,
}

impl Rustrest {
    /// whether any spinner-driven loading indicator is currently shown, so
    /// the animation tick subscription only runs while it's actually needed.
    pub fn any_spinner_active(&self) -> bool {
        self.remote.remote_connecting.is_some()
            || self.remote.remote_explorers.values().any(|e| e.loading)
            || self.tabs.iter().any(|t| t.tab.is_loading)
            || self
                .tabs
                .iter()
                .any(|t| t.tab.request_auth.oauth2_fetching_token)
            || self.tabs.iter().any(|t| {
                matches!(
                    &t.content,
                    WorkspaceContent::CollectionRoot { settings: Some(s), .. }
                        if s.auth.oauth2_fetching_token
                )
            })
            || self.git.commit_modal.as_ref().is_some_and(|m| m.committing)
            || self.plugins.plugin_manager_busy.is_some()
            || !self.git.git_remote_op_running.is_empty()
            || self.overlays.toast_manager.has_pending()
            || self.status_bar.has_active_spinner()
            || self.tabs.iter().any(|t| {
                matches!(
                    t.content,
                    WorkspaceContent::ReleaseNotes(
                        crate::ui::release_notes::ReleaseNotesState::Loading
                    )
                )
            })
            || self.tabs.iter().any(|t| {
                matches!(
                    &t.content,
                    WorkspaceContent::CollectionRoot { collection_id, active_sub_tab, .. }
                        if *active_sub_tab == CollectionSubTab::Git
                            && !self.git.git_status_cache.contains_key(collection_id)
                )
            })
    }

    /// index of collection `col_id` within the `collection_sources` that
    /// `snapshot_active_workspace` writes (collections with no save
    /// location are skipped there, so they're skipped here too).
    fn persisted_collection_index(&self, col_id: usize) -> Option<usize> {
        self.collections
            .iter()
            .filter(|c| c.storage_dir.is_some() || c.file_path.is_some() || c.remote_dir.is_some())
            .position(|c| c.id == col_id)
    }

    pub fn build_session_snapshot(&self) -> SavedSession {
        let tabs =
            self.tabs
                .iter()
                .filter_map(|t| match &t.content {
                    WorkspaceContent::HttpRequest
                    | WorkspaceContent::WebSocket(_)
                    | WorkspaceContent::GraphQl(_)
                    | WorkspaceContent::Grpc(_) => {
                        let req_id = t.tab.request_id.unwrap_or(0);
                        let mut node = t.tab.to_postman_request_node(req_id, &t.tab.name);
                        // WebSocket/GraphQL/gRPC tabs keep their live state
                        // outside `tab`; capture it the same way saving one
                        // into a collection does, so it reopens as that kind.
                        crate::collection_adapter::update_protocol_node_from_content(
                            &mut node,
                            &t.tab.name,
                            &t.content,
                        );
                        let location = t.tab.request_id.zip(t.tab.collection_id).and_then(
                            |(req_id, col_id)| {
                                let collection_index = self.persisted_collection_index(col_id)?;
                                let col = self.collections.iter().find(|c| c.id == col_id)?;
                                let (item_path, name) =
                                    rustrest_core::session::locate_request(&col.item, req_id)?;
                                Some(RequestLocation {
                                    collection_index,
                                    item_path,
                                    name,
                                })
                            },
                        );
                        Some(SavedTabEntry::HttpRequest {
                            request_id: t.tab.request_id,
                            collection_id: t.tab.collection_id,
                            node,
                            location,
                        })
                    }
                    WorkspaceContent::CollectionRoot { collection_id, .. } => {
                        Some(SavedTabEntry::CollectionRoot {
                            collection_id: *collection_id,
                        })
                    }
                    // shell sessions can't be serialized; terminal tabs simply
                    // don't come back after a restart.
                    WorkspaceContent::Terminal { .. } => None,
                    // remote file tabs are tied to a live RemoteSession, which
                    // also doesn't survive a restart.
                    WorkspaceContent::RemoteFile { .. } => None,
                    // plugin panels are re-derived from the plugin on demand;
                    // nothing to persist.
                    WorkspaceContent::Plugin { .. } => None,
                    WorkspaceContent::PluginManager
                    | WorkspaceContent::ReleaseNotes(_)
                    | WorkspaceContent::Welcome => None,
                    WorkspaceContent::Folder(_) => None,
                })
                .collect();

        // requests added to a collection but not yet written to disk only
        // exist in memory; keep them so reloading the collection on the next
        // start doesn't drop them. remote collections are skipped: they load
        // as empty placeholders that get replaced wholesale on connect.
        let unsaved_requests = self
            .collections
            .iter()
            .filter(|c| c.remote_dir.is_none())
            .filter_map(|c| Some((self.persisted_collection_index(c.id)?, c)))
            .flat_map(|(collection_index, c)| {
                rustrest_core::session::collect_unsaved_requests(&c.item)
                    .into_iter()
                    .map(move |(folder_path, index, node)| UnsavedRequest {
                        collection_index,
                        folder_path,
                        index,
                        node,
                    })
            })
            .collect();

        SavedSession {
            tabs,
            active_tab_index: self.active_tab_index,
            next_tab_id: self.next_tab_id,
            next_request_id: self.next_request_id,
            unsaved_requests,
        }
    }

    /// builds a `SavedWorkspace` record for the currently active workspace
    /// from the live app state. Collections that were never saved to a file
    /// or git folder have no known location to reload from, so they're
    /// dropped from the snapshot
    pub fn snapshot_active_workspace(&self) -> (SavedWorkspace, usize) {
        let mut collection_sources = Vec::new();
        let mut dropped = 0;
        for c in &self.collections {
            if let Some(dir) = &c.storage_dir {
                collection_sources.push(CollectionSource::Dir(dir.clone()));
            } else if let Some(path) = &c.file_path {
                collection_sources.push(CollectionSource::File(path.clone()));
            } else if let Some(remote) = &c.remote_dir {
                collection_sources.push(CollectionSource::Remote {
                    profile_id: remote.profile_id,
                    root: remote.root.clone(),
                });
            } else {
                dropped += 1;
            }
        }

        let name = self
            .workspace
            .workspaces
            .iter()
            .find(|w| w.id == self.workspace.active_workspace_id)
            .map(|w| w.name.clone())
            .unwrap_or_else(|| "Workspace".to_string());

        let ws = SavedWorkspace {
            id: self.workspace.active_workspace_id,
            name,
            collection_sources,
            environments: self.env.environments.clone(),
            active_env_index: self.env.active_env_index,
            globals: self.env.globals.clone(),
            collapsed_collections: self.sidebar.collapsed_collections.clone(),
            collapsed_folders: self.sidebar.collapsed_folders.clone(),
            collapsed_saved_responses: self.sidebar.collapsed_saved_responses.clone(),
            remote_profiles: self.remote.remote_profiles.clone(),
            session: self.build_session_snapshot(),
        };
        (ws, dropped)
    }

    /// snapshots the active workspace and writes it back into `self.workspace.workspaces`
    pub fn commit_active_workspace_snapshot(&mut self) -> usize {
        let (ws, dropped) = self.snapshot_active_workspace();
        if let Some(existing) = self.workspace.workspaces.iter_mut().find(|w| w.id == ws.id) {
            *existing = ws;
        } else {
            self.workspace.workspaces.push(ws);
        }
        dropped
    }

    pub fn build_workspace_manifest(&self) -> WorkspaceManifest {
        WorkspaceManifest {
            workspaces: self.workspace.workspaces.clone(),
            active_workspace_id: self.workspace.active_workspace_id,
            next_workspace_id: self.workspace.next_workspace_id,
        }
    }

    /// makes `ws` the live workspace: clears current collections/tabs, reloads
    /// `ws`'s collections from their remembered file/folder locations, adopts
    /// its environments and restores its tabs
    pub fn apply_workspace(&mut self, ws: &SavedWorkspace) -> Vec<String> {
        let loaded = ws
            .collection_sources
            .iter()
            .map(load_collection_from_source)
            .collect();
        self.apply_workspace_with_loaded_collections(ws, loaded)
    }

    /// same as `apply_workspace`, but for collections that were already
    /// loaded from disk elsewhere (at startup, on a background thread, so
    /// the window can paint before the load completes).
    pub fn apply_workspace_with_loaded_collections(
        &mut self,
        ws: &SavedWorkspace,
        loaded: Vec<Result<PostmanCollection, String>>,
    ) -> Vec<String> {
        self.collections.clear();
        for tab in &self.tabs {
            if let WorkspaceContent::Terminal { terminal_id, .. } = tab.content {
                self.terminal.terminal_manager.close(terminal_id);
            }
        }
        self.tabs.clear();
        self.active_tab_index = 0;

        // remote sessions (and their explorer state) belong to the
        // workspace being left; the new workspace has its own profile list.
        self.remote.remote_sessions.clear();
        self.remote.remote_explorers.clear();
        self.remote.remote_connect_pending = None;
        self.sidebar.selected_sidebar_items.clear();
        self.sidebar.sidebar_selection_anchor = None;

        self.file_watch.clear();
        let mut errors = Vec::new();
        // collection id assigned to each entry of `collection_sources` (by position),
        // `None` where loading it failed.
        let mut source_ids = Vec::with_capacity(loaded.len());
        for (source_index, result) in loaded.into_iter().enumerate() {
            match result {
                Ok(mut collection) => {
                    collection.id = self.next_tab_id;
                    self.next_tab_id += 1;
                    collection.assign_request_ids(&mut self.next_request_id);
                    // the baseline is the on-disk state, so record it before
                    // putting back any unsaved requests.
                    file_watch::record_baseline(self, collection.id, &collection);
                    if collection.remote_dir.is_none() {
                        for unsaved in ws
                            .session
                            .unsaved_requests
                            .iter()
                            .filter(|u| u.collection_index == source_index)
                        {
                            let mut node = unsaved.node.clone();
                            node.id = self.next_request_id;
                            self.next_request_id += 1;
                            rustrest_core::session::restore_unsaved_request(
                                &mut collection.item,
                                &unsaved.folder_path,
                                unsaved.index,
                                node,
                            );
                        }
                    }
                    source_ids.push(Some(collection.id));
                    self.collections.push(collection);
                }
                Err(err) => {
                    source_ids.push(None);
                    errors.push(err);
                }
            }
        }

        self.env.environments = ws.environments.clone();
        self.env.active_env_index = ws.active_env_index;
        self.env.globals = ws.globals.clone();
        self.remote.remote_profiles = ws.remote_profiles.clone();
        self.sidebar.collapsed_collections = ws.collapsed_collections.clone();
        self.sidebar.collapsed_folders = ws.collapsed_folders.clone();
        self.sidebar.collapsed_saved_responses = ws.collapsed_saved_responses.clone();

        restore_session_into_app(self, &ws.session, &source_ids);

        errors
    }

    // syncs the collection tabs to the collection's current state,
    // pushing any in-memory changes back into the collection tree.
    pub fn sync_collection_tabs(&mut self, col_id: usize) {
        for idx in 0..self.tabs.len() {
            let belongs = match &self.tabs[idx].content {
                WorkspaceContent::HttpRequest
                | WorkspaceContent::WebSocket(_)
                | WorkspaceContent::GraphQl(_)
                | WorkspaceContent::Grpc(_) => self.tabs[idx].tab.collection_id == Some(col_id),
                WorkspaceContent::CollectionRoot { collection_id, .. } => *collection_id == col_id,
                WorkspaceContent::Terminal { .. } => false,
                WorkspaceContent::RemoteFile { .. } => false,
                WorkspaceContent::Plugin { .. } => false,
                WorkspaceContent::PluginManager
                | WorkspaceContent::ReleaseNotes(_)
                | WorkspaceContent::Welcome => false,
                WorkspaceContent::Folder(_) => false,
            };
            if belongs {
                self.sync_tab_to_collection(idx);
            }
        }
    }

    pub fn sync_active_tab_to_collection(&mut self) {
        self.sync_tab_to_collection(self.active_tab_index);
    }

    /// pushes a tab's current in-memory state (name, headers, body, etc.)
    /// back into the collection tree that owns it, so the sidebar and any
    /// exported/saved output stay in sync with what's shown in the tab.
    pub fn sync_tab_to_collection(&mut self, idx: usize) {
        if let Some(tab_state) = self.tabs.get(idx) {
            match &tab_state.content {
                WorkspaceContent::HttpRequest => {
                    if let (Some(req_id), Some(col_id)) =
                        (tab_state.tab.request_id, tab_state.tab.collection_id)
                    {
                        if let Some(col) = self.collections.iter_mut().find(|c| c.id == col_id) {
                            update_node(&mut col.item, req_id, &tab_state.tab);
                        }
                    }
                }
                WorkspaceContent::CollectionRoot { collection_id, .. } => {
                    let col_id = *collection_id;
                    let new_name = tab_state.tab.name.clone();
                    if let Some(col) = self.collections.iter_mut().find(|c| c.id == col_id) {
                        col.info.name = new_name.clone();
                    }
                    // keep any other open CollectionRoot tabs for the same collection in sync
                    for t in &mut self.tabs {
                        if let WorkspaceContent::CollectionRoot {
                            collection_id,
                            collection_name,
                            ..
                        } = &mut t.content
                        {
                            if *collection_id == col_id {
                                *collection_name = new_name.clone();
                            }
                        }
                    }
                }
                WorkspaceContent::Terminal { .. } => {}
                WorkspaceContent::RemoteFile { .. } => {}
                WorkspaceContent::Plugin { .. } => {}
                WorkspaceContent::PluginManager
                | WorkspaceContent::ReleaseNotes(_)
                | WorkspaceContent::Welcome => {}
                WorkspaceContent::Folder(_) => {}
                WorkspaceContent::WebSocket(_)
                | WorkspaceContent::GraphQl(_)
                | WorkspaceContent::Grpc(_) => {
                    if let (Some(req_id), Some(col_id)) =
                        (tab_state.tab.request_id, tab_state.tab.collection_id)
                    {
                        if let Some(col) = self.collections.iter_mut().find(|c| c.id == col_id) {
                            if let Some(node) = find_request_mut(&mut col.item, req_id) {
                                crate::collection_adapter::update_protocol_node_from_content(
                                    node,
                                    &tab_state.tab.name,
                                    &tab_state.content,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    /// after saving/deleting a response snapshot from an open tab's response
    /// pane, mirrors that tab's saved responses into the collection tree
    pub fn sync_active_tab_saved_responses_to_collection(&mut self, idx: usize) {
        let Some(tab_state) = self.tabs.get(idx) else {
            return;
        };
        let (Some(req_id), Some(col_id)) = (tab_state.tab.request_id, tab_state.tab.collection_id)
        else {
            return;
        };
        let saved = tab_state.tab.saved_responses.clone();

        if let Some(col) = self.collections.iter_mut().find(|c| c.id == col_id) {
            if let Some(node) = find_request_mut(&mut col.item, req_id) {
                node.response = saved_responses_to_examples(&saved);
                node.unsaved = true;
            }
        }
    }

    /// re-reads a request's saved responses from the collection tree into any
    /// currently open tab for that request
    pub fn refresh_open_tab_saved_responses(&mut self, collection_id: usize, request_id: usize) {
        let examples = self
            .collections
            .iter_mut()
            .find(|c| c.id == collection_id)
            .and_then(|c| find_request_mut(&mut c.item, request_id))
            .and_then(|node| node.response.clone())
            .unwrap_or_default();
        let saved = examples_to_saved_responses(&examples);

        for tab_state in self.tabs.iter_mut() {
            if tab_state.tab.collection_id == Some(collection_id)
                && tab_state.tab.request_id == Some(request_id)
            {
                tab_state.tab.saved_responses = saved.clone();
                if let Some(viewing) = tab_state.tab.viewing_saved_response {
                    if viewing >= tab_state.tab.saved_responses.len() {
                        tab_state.tab.viewing_saved_response = None;
                    }
                }
            }
        }
    }
}

pub fn init() -> (Rustrest, Task<Message>) {
    let (terminal_event_tx, terminal_event_rx) = tokio::sync::mpsc::unbounded_channel();

    // as a daemon, iced won't open a window on our behalf; open the main
    // window ourselves so `Rustrest` can be constructed with a real id (the
    // id is returned synchronously - only the window actually appearing on
    // screen is asynchronous, tracked by `open_main_window` below).
    let icon = iced::window::icon::from_file_data(crate::APP_ICON, None).ok();
    let (main_window_id, open_main_window) = iced::window::open(iced::window::Settings {
        size: iced::Size::new(1250.0, 850.0),
        icon,
        exit_on_close_request: false,
        decorations: false,
        ..Default::default()
    });

    let persisted_settings = crate::app_settings::load();
    crate::http_client::set_proxy_config(persisted_settings.proxy.clone());
    crate::http_client::set_ssl_verification(persisted_settings.ssl_verification);

    let mut app = Rustrest {
        collections: Vec::new(),
        env: environment::EnvState {
            environments: Vec::new(),
            active_env_index: None,
            editing_env_index: None,
            editing_env_name: false,
            env_var_value_contents: Vec::new(),
            globals: Vec::new(),
        },
        tabs: vec![],
        active_tab_index: 0,
        next_tab_id: 2,
        next_request_id: 1,
        workspace: workspace::WorkspacesState {
            workspaces: Vec::new(),
            active_workspace_id: 1,
            next_workspace_id: 2,
            editing_workspace_id: None,
        },
        cursor_position: iced::Point::ORIGIN,
        workbench: workbench::WorkbenchState {
            dragging_tab_index: None,
            last_tab_name_click: None,
            tab_rename_input_hovered: false,
            save_request_model: None,
        },
        overlays: overlays::OverlaysState::default(),
        layout: layout::LayoutState {
            sidebar_width: 260.0,
            request_pane_height: 320.0,
            resize_drag: None,
            console_logs: Vec::new(),
            console_collapsed: true,
            console_panel_height: 220.0,
            multiline_heights: std::collections::HashMap::new(),
        },
        git: git::GitState {
            git_status_cache: std::collections::HashMap::new(),
            git_selected_file: None,
            git_diff_cache: None,
            git_remote_op_running: std::collections::HashMap::new(),
            commit_modal: None,
        },
        sidebar: sidebar::SidebarState {
            editing_collection_id: None,
            editing_folder_collection_id: None,
            editing_folder_path: Vec::new(),
            editing_request_collection_id: None,
            editing_request_id: None,
            editing_saved_response: None,
            sidebar_drag: None,
            collapsed_collections: std::collections::HashSet::new(),
            collapsed_folders: std::collections::HashSet::new(),
            collapsed_saved_responses: std::collections::HashSet::new(),
            selected_sidebar_items: std::collections::HashSet::new(),
            sidebar_selection_anchor: None,
            current_modifiers: iced::keyboard::Modifiers::default(),
            hovered_sidebar_item: None,
            search_query: String::new(),
        },
        terminal: terminal::TerminalState {
            terminal_manager: TerminalManager::new(),
            terminal_event_tx,
            terminal_event_rx: Arc::new(tokio::sync::Mutex::new(terminal_event_rx)),
        },
        remote: remote::RemoteState {
            remote_profiles: Vec::new(),
            remote_sessions: std::collections::HashMap::new(),
            remote_profile_form: crate::ui::remote::RemoteProfileForm::default(),
            remote_connect_pending: None,
            remote_explorers: std::collections::HashMap::new(),
            remote_connecting: None,
            remote_config_open: false,
        },
        main_window_id,
        spinner_tick: 0,
        plugins: plugins::PluginsState {
            plugin_manager: rustrest_plugin_host::PluginManager::new().unwrap_or_else(|e| {
                eprintln!("plugin manager unavailable: {e}");
                rustrest_plugin_host::PluginManager::with_dirs(
                    std::env::temp_dir().join("rustrest-plugins-fallback"),
                    std::env::temp_dir().join("rustrest-plugins-fallback.json"),
                )
                .expect("PluginManager::with_dirs with a temp-dir fallback never fails")
            }),
            plugin_panel_state: std::collections::HashMap::new(),
            plugin_manager_busy: None,
            plugin_manager_view: crate::ui::plugin_manager::PluginManagerView::default(),
            plugin_gallery_entries: None,
            plugin_manager_search: String::new(),
            export_plugin_picker: None,
            right_panel_width: 380.0,
            right_panel_open: None,
            right_panel_tree: None,
            right_panel_context_fingerprint: 0,
            markdown_cache: Default::default(),
        },
        settings: settings::SettingsState {
            settings_open: false,
            settings_tab: SettingsTab::default(),
            close_on_outside_click: persisted_settings.close_on_outside_click,
            show_form_data_content_type: persisted_settings.show_form_data_content_type,
            proxy_port_input: persisted_settings.proxy.port.to_string(),
            proxy: persisted_settings.proxy.clone(),
            ssl_verification: persisted_settings.ssl_verification,
            auto_update: persisted_settings.auto_update,
            clearing_cache: false,
        },
        theme: theme::ThemeState::new(
            persisted_settings.theme.clone(),
            persisted_settings.theme_overrides.clone(),
            &[],
        ),
        status_bar: crate::ui::status_bar::StatusBarState::default(),
        file_watch: file_watch::FileWatchState::default(),
        script_intel: script_intel::ScriptIntelState::default(),
        cloud: cloud::CloudState::load(),
        is_window_maximized: false,
    };
    theme::reload(&mut app);
    // ensure at least one tab exists right away - `view()` indexes
    // `app.tabs[app.active_tab_index]` unconditionally, and the real tabs
    // (restored from the saved session) aren't available until the
    // workspace's collections finish loading below, in the background.
    app.tabs.push(TabState {
        tab: Tab::new(app.next_tab_id),
        content: WorkspaceContent::HttpRequest,
        is_editing_name: false,
    });
    app.next_tab_id += 1;

    // resolving which workspace is active is a single small JSON file read -
    // cheap, kept on the main thread. Loading *its collections* is the
    // actually slow part (a directory-backed collection can mean reading
    // hundreds of files), so that step - and installed-plugin discovery,
    // which involves compiling each plugin's wasm - run on a background
    // thread and get applied via `StartupWorkspaceLoaded` /
    // `StartupPluginsLoaded` once done, instead of blocking the window from
    // painting.
    let active_workspace = if let Some(manifest) = crate::workspace::load() {
        app.workspace.workspaces = manifest.workspaces;
        app.workspace.active_workspace_id = manifest.active_workspace_id;
        app.workspace.next_workspace_id = manifest.next_workspace_id;

        if app.workspace.workspaces.is_empty() {
            let default_ws = default_workspace(1, None);
            app.workspace.workspaces.push(default_ws);
            app.workspace.active_workspace_id = 1;
            app.workspace.next_workspace_id = 2;
        }

        let active = app
            .workspace
            .workspaces
            .iter()
            .find(|w| w.id == app.workspace.active_workspace_id)
            .or_else(|| app.workspace.workspaces.first())
            .cloned();
        if let Some(active) = &active {
            app.workspace.active_workspace_id = active.id;
        }
        active
    } else {
        // first run, or upgrading from a pre-workspace install: best-effort
        // migrate any tabs from the legacy session.json into a new default
        // workspace, then persist the manifest so this only runs once.
        // (a fresh workspace never has any collection sources yet, so this
        // path has nothing slow to defer.)
        let legacy_session = crate::session::load();
        let default_ws = default_workspace(1, legacy_session);
        app.workspace.workspaces = vec![default_ws.clone()];
        app.workspace.active_workspace_id = 1;
        app.workspace.next_workspace_id = 2;
        crate::workspace::save(&app.build_workspace_manifest());
        Some(default_ws)
    };

    let workspace_load_task = match active_workspace {
        Some(ws) if !ws.collection_sources.is_empty() => {
            app.status_bar
                .set("startup-workspace", "Loading workspace...", true);
            let sources = ws.collection_sources.clone();
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        sources.iter().map(load_collection_from_source).collect()
                    })
                    .await
                    .unwrap_or_default()
                },
                Message::StartupWorkspaceLoaded,
            )
        }
        // nothing slow to load, but the workspace's saved tabs,
        // environments, etc. still have to be applied.
        Some(_) => Task::done(Message::StartupWorkspaceLoaded(Vec::new())),
        None => Task::none(),
    };

    app.status_bar
        .set("startup-plugins", "Loading plugins...", true);
    let plugin_engine = app.plugins.plugin_manager.engine_handle();
    let plugins_dir = app.plugins.plugin_manager.plugins_dir().to_path_buf();
    let state_path = app.plugins.plugin_manager.state_path().to_path_buf();
    let plugin_load_task = Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                rustrest_plugin_host::PluginManager::prepare_load_all(
                    &plugins_dir,
                    &state_path,
                    &plugin_engine,
                )
            })
            .await
            .unwrap_or_default()
        },
        Message::StartupPluginsLoaded,
    );

    // silently check for updates on startup; surfaces a toast only if one is found
    let update_check_task = Task::done(Message::CheckForUpdateSilently);

    let startup_task = Task::batch([
        // round the window corners once it exists
        open_main_window.then(|id| {
            iced::window::run(id, crate::ui::titlebar::apply_rounded_corners).map(|_| Message::None)
        }),
        iced::system::theme().map(Message::SystemThemeChanged),
        update_check_task,
        workspace_load_task,
        plugin_load_task,
    ]);

    (app, startup_task)
}

fn default_workspace(id: usize, legacy_session: Option<SavedSession>) -> SavedWorkspace {
    let mut demo_env = Environment::new("Default");
    if !demo_env.variables.is_empty() {
        demo_env.variables[0].is_active = true;
    }

    SavedWorkspace {
        id,
        name: "Default".to_string(),
        collection_sources: Vec::new(),
        environments: vec![demo_env],
        active_env_index: None,
        globals: Vec::new(),
        collapsed_collections: std::collections::HashSet::new(),
        collapsed_folders: std::collections::HashSet::new(),
        collapsed_saved_responses: std::collections::HashSet::new(),
        remote_profiles: Vec::new(),
        session: legacy_session.unwrap_or(SavedSession {
            tabs: Vec::new(),
            active_tab_index: 0,
            next_tab_id: 0,
            next_request_id: 0,
            unsaved_requests: Vec::new(),
        }),
    }
}

fn load_collection_from_source(source: &CollectionSource) -> Result<PostmanCollection, String> {
    match source {
        CollectionSource::File(path) => {
            let content = std::fs::read_to_string(path)
                .map_err(|e| format!("Failed to read {:?}: {e}", path))?;
            let mut collection = serde_json::from_str::<PostmanCollection>(&content)
                .map_err(|e| format!("Failed to parse {:?}: {e}", path))?;
            collection.file_path = Some(path.clone());
            Ok(collection)
        }
        CollectionSource::Dir(dir) => crate::collection::dir_storage::load_collection_from_dir(dir),
        // the real tree lives on the remote host; this placeholder shows up
        // immediately in the sidebar (dimmed, until connected) and gets
        // replaced once `RemoteConnected` manages to load it.
        CollectionSource::Remote { profile_id, root } => {
            Ok(placeholder_remote_collection(*profile_id, root.clone()))
        }
    }
}

fn placeholder_remote_collection(profile_id: usize, root: String) -> PostmanCollection {
    let name = root
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(&root)
        .to_string();

    PostmanCollection {
        id: 0,
        file_path: None,
        storage_dir: None,
        remote_dir: Some(RemoteDirRef { profile_id, root }),
        unsaved: false,
        auth: None,
        event: None,
        info: CollectionInfo {
            name,
            postman_id: None,
            schema: "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
                .to_string(),
            description: None,
        },
        item: Vec::new(),
        variable: Some(Vec::new()),
    }
}

/// restores tabs from a saved session into `app`. `source_ids` maps each
/// index of the workspace's `collection_sources` to the id its collection
/// was loaded under (`None` if it failed to load).
fn restore_session_into_app(
    app: &mut Rustrest,
    saved: &SavedSession,
    source_ids: &[Option<usize>],
) {
    for entry in &saved.tabs {
        match entry {
            SavedTabEntry::HttpRequest {
                collection_id,
                request_id,
                node,
                location,
            } => {
                // ids are reassigned on every load, so re-link the tab
                // through its saved location. If that request can't be
                // found any more, keep the tab as a standalone one rather
                // than risk pointing it at an unrelated request.
                let (collection_id, request_id) = match location {
                    Some(loc) => source_ids
                        .get(loc.collection_index)
                        .copied()
                        .flatten()
                        .and_then(|col_id| {
                            let col = app.collections.iter().find(|c| c.id == col_id)?;
                            if col.remote_dir.is_some() {
                                // tree isn't loaded until connected; keep
                                // the collection link only.
                                return Some((Some(col_id), *request_id));
                            }
                            let req_id = rustrest_core::session::resolve_request(
                                &col.item,
                                &loc.item_path,
                                &loc.name,
                            )?;
                            Some((Some(col_id), Some(req_id)))
                        })
                        .unwrap_or((None, None)),
                    // written by an older version: best effort, as before
                    None => (*collection_id, *request_id),
                };
                let mut tab = create_tab_from_request(app.next_tab_id, node, collection_id);
                tab.request_id = request_id;
                app.tabs.push(TabState {
                    tab,
                    content: crate::collection_adapter::workspace_content_for_request(node),
                    is_editing_name: false,
                });
                app.next_tab_id += 1;
            }
            SavedTabEntry::CollectionRoot { collection_id } => {
                let collection_id = *collection_id;
                if let Some(col) = app.collections.iter().find(|c| c.id == collection_id) {
                    let mut root_tab = Tab::new(app.next_tab_id);
                    root_tab.name = col.info.name.clone();
                    app.tabs.push(TabState {
                        tab: root_tab,
                        content: WorkspaceContent::CollectionRoot {
                            collection_id,
                            collection_name: col.info.name.clone(),
                            active_sub_tab: CollectionSubTab::Variables,
                            docs: None,
                            settings: None,
                        },
                        is_editing_name: false,
                    });
                    app.next_tab_id += 1;
                }
            }
        }
    }
    app.active_tab_index = saved.active_tab_index.min(app.tabs.len().saturating_sub(1));
    app.next_request_id = saved.next_request_id.max(app.next_request_id);
}

fn active_tab_id(app: &Rustrest) -> Option<usize> {
    app.tabs.get(app.active_tab_index).map(|t| t.tab.id)
}

/// re-applies the active tab's remembered response-body scroll offset.
fn restore_response_scroll(app: &Rustrest) -> Task<Message> {
    match app.tabs.get(app.active_tab_index) {
        Some(t) => iced::widget::operation::scroll_to(
            crate::ui::tab::protocol_common::response_body_id(t.tab.id),
            t.tab.response_scroll,
        ),
        None => Task::none(),
    }
}

/// where SSH host keys seen by the remote-development feature are recorded
/// (trust-on-first-use), separate from any system-wide `~/.ssh/known_hosts`.
pub fn update(app: &mut Rustrest, message: Message) -> Task<Message> {
    let tab_before = active_tab_id(app);
    let reselects_body = matches!(
        &message,
        Message::ActiveTabMessage(
            crate::ui::tab::TabMessage::ResponseSubTabSelected(ResponseSubTab::Body)
                | crate::ui::tab::TabMessage::ViewSavedResponse(None)
        )
    );
    let task = update_inner(app, message);
    let task = Task::batch([task, plugins::refresh_right_panel_if_context_changed(app)]);
    if reselects_body || active_tab_id(app) != tab_before {
        Task::batch([task, restore_response_scroll(app)])
    } else {
        task
    }
}

fn update_inner(app: &mut Rustrest, message: Message) -> Task<Message> {
    match message {
        Message::ContextMenuAction(inner) => {
            app.overlays.active_context_menu = None;
            update(app, *inner)
        }
        Message::None => Task::none(),

        // Rustrest Cloud
        Message::OpenCloudModal => cloud::open_modal(app, None),
        Message::OpenCloudUpload(col_id) => cloud::open_modal(app, Some(col_id)),
        Message::CloseCloudModal => cloud::close_modal(app),
        Message::CloudServerPicked(url) => cloud::switch_server(app, url),
        Message::CloudAddServerToggled(open) => cloud::edit_modal(app, |m| {
            m.adding_server = open;
            m.error = None;
        }),
        Message::CloudNewServerUrlChanged(v) => cloud::edit_modal(app, |m| m.new_server_url = v),
        Message::CloudNewServerNameChanged(v) => cloud::edit_modal(app, |m| m.new_server_name = v),
        Message::CloudAddServer => cloud::add_server(app),
        Message::CloudForgetServer(url) => cloud::forget_server(app, url),
        Message::CloudNameChanged(v) => cloud::edit_modal(app, |m| m.name = v),
        Message::CloudEmailChanged(v) => cloud::edit_modal(app, |m| m.email = v),
        Message::CloudPasswordChanged(v) => cloud::edit_modal(app, |m| m.password = v),
        Message::CloudToggleSignUp => cloud::edit_modal(app, |m| {
            m.sign_up = !m.sign_up;
            m.error = None;
            m.notice = None;
        }),
        Message::CloudNewTeamNameChanged(v) => cloud::edit_modal(app, |m| m.new_team_name = v),
        Message::CloudInviteEmailChanged(v) => cloud::edit_modal(app, |m| m.invite_email = v),
        Message::CloudSubmitAuth => cloud::submit_auth(app),
        Message::CloudSignedIn(result) => cloud::signed_in(app, result),
        Message::CloudVerifyEmailSent(notice) => cloud::verify_email_sent(app, notice),
        Message::CloudSignOut => cloud::sign_out(app),
        Message::CloudConnectionChanged(online) => cloud::connection_changed(app, online),
        Message::CloudSessionExpired => cloud::session_expired(app),
        Message::CloudTeamsLoaded(result) => cloud::teams_loaded(app, result),
        Message::CloudTeamSelected(team_id) => cloud::select_team(app, team_id),
        Message::CloudCollectionsLoaded(result) => cloud::collections_loaded(app, result),
        Message::CloudCreateTeam => cloud::create_team(app),
        Message::CloudTeamCreated(result) => cloud::team_created(app, result),
        Message::CloudInvite => cloud::invite(app),
        Message::CloudInvited(result) => cloud::invited(app, result),
        Message::CloudInviteRoleChanged(role) => cloud::edit_modal(app, |m| m.invite_role = role),
        Message::CloudStartRenameTeam => cloud::start_rename_team(app),
        Message::CloudRenameTeamChanged(v) => cloud::edit_modal(app, |m| m.rename_team = Some(v)),
        Message::CloudSubmitRenameTeam => cloud::rename_team(app),
        Message::CloudCancelRenameTeam => cloud::edit_modal(app, |m| m.rename_team = None),
        Message::CloudDeleteTeam => cloud::delete_team(app),
        Message::CloudCancelDeleteTeam => cloud::edit_modal(app, |m| m.confirm_delete_team = false),
        Message::CloudTeamUpdated(result) => cloud::team_updated(app, result),
        Message::CloudMembersLoaded(team_id, result) => cloud::members_loaded(app, team_id, result),
        Message::CloudSetMemberRole(user_id, role) => cloud::set_member_role(app, user_id, role),
        Message::CloudRemoveMember(user_id) => cloud::remove_member(app, user_id),
        Message::CloudCancelRemoveMember => {
            cloud::edit_modal(app, |m| m.confirm_remove_member = None)
        }
        Message::CloudMembersChanged(result) => cloud::members_changed(app, result),
        Message::CloudMoveTargetPicked(collection_id, team_id) => {
            cloud::edit_modal(app, |m| m.move_target = Some((collection_id, team_id)))
        }
        Message::CloudCancelMove => cloud::edit_modal(app, |m| m.move_target = None),
        Message::CloudConfirmMove => cloud::move_collection(app),
        Message::CloudCollectionMoved(result) => cloud::collection_moved(app, result),
        Message::CloudUpload => cloud::upload(app),
        Message::CloudUploaded(col_id, result) => cloud::uploaded(app, col_id, result),
        Message::CloudOpenCollection(collection_id) => cloud::open_collection(app, collection_id),
        Message::CloudDownloaded(result) => cloud::downloaded(app, result),
        Message::CloudSync(col_id) => cloud::sync(app, col_id),
        Message::CloudSyncAll => cloud::sync_all(app),
        Message::CloudPulled(col_id, result) => cloud::pulled(app, col_id, result),
        Message::CloudPushed(col_id, pushed) => cloud::pushed(app, col_id, pushed),
        Message::CloudRealtimeChanged(collection_id, seq) => {
            cloud::realtime_changed(app, collection_id, seq)
        }
        Message::CloudDeleteCollectionPressed(col_id) => {
            cloud::delete_collection_pressed(app, col_id)
        }
        Message::CloudDeleteCollectionConfirmed(col_id) => cloud::delete_collection(app, col_id),
        Message::CloudCollectionDeleted(col_id, result) => {
            cloud::collection_deleted(app, col_id, result)
        }
        Message::DeleteCollectionFromRemotePressed(col_id) => {
            remote::delete_collection_pressed(app, col_id)
        }
        Message::DeleteCollectionFromRemoteConfirmed(col_id) => {
            remote::delete_collection(app, col_id)
        }
        Message::RemoteCollectionDeleted(col_id, result) => {
            remote::collection_deleted(app, col_id, result)
        }
        Message::CloudRealtimeDeleted(collection_id) => cloud::realtime_deleted(app, collection_id),
        Message::CloudResolve(col_id, uid, resolution) => {
            cloud::resolve(app, col_id, uid, resolution)
        }
        Message::CloudEnvironmentsLoaded(team_id, result) => {
            cloud_env::environments_loaded(app, team_id, result)
        }
        Message::OpenCloudEnvUpload(idx) => cloud_env::open_upload(app, idx),
        Message::CloudUploadEnvironment => cloud_env::upload(app),
        Message::CloudOpenEnvironment(env_id) => cloud_env::open(app, env_id),
        Message::CloudDeleteEnvironment(env_id) => cloud_env::delete(app, env_id),
        Message::CloudCancelDeleteEnvironment => {
            cloud::edit_modal(app, |m| m.confirm_delete_environment = None)
        }
        Message::CloudEnvironmentDeleted(env_id, result) => cloud_env::deleted(app, env_id, result),
        Message::CloudUnlinkEnvironment(idx) => cloud_env::unlink(app, idx),
        Message::CloudEnvSync(team_id) => cloud_env::sync_team(app, team_id),
        Message::CloudEnvSynced(team_id, result) => cloud_env::synced(app, team_id, result),
        Message::CloudRealtimeEnvChanged(team_id, env_id, rev) => {
            cloud_env::realtime_changed(app, team_id, env_id, rev)
        }
        Message::CloudRealtimeEnvDeleted(team_id, env_id) => {
            cloud_env::realtime_deleted(app, team_id, env_id)
        }
        Message::ToggleNotificationCenter => cloud_notifications::toggle(app),
        Message::CloseNotificationCenter => cloud_notifications::close(app),
        Message::CloudNotificationsRefresh => cloud_notifications::refresh(app),
        Message::CloudNotificationsLoaded(result) => cloud_notifications::loaded(app, result),
        Message::CloudNotificationReceived(notification) => {
            cloud_notifications::received(app, *notification)
        }
        Message::CloudNotificationPressed(id) => cloud_notifications::pressed(app, id),
        Message::CloudRespondInvite(id, accept) => {
            cloud_notifications::respond_invite(app, id, accept)
        }
        Message::CloudInviteResponded(id, accept, result) => {
            cloud_notifications::invite_responded(app, id, accept, result)
        }
        Message::CloudMarkNotificationRead(id) => cloud_notifications::mark_read(app, id),
        Message::CloudMarkAllNotificationsRead => cloud_notifications::mark_all_read(app),
        Message::CloudDismissNotification(id) => cloud_notifications::dismiss(app, id),
        Message::CloudClearNotifications => cloud_notifications::clear(app),
        Message::CloudNotificationsSynced(result) => cloud_notifications::synced(app, result),
        Message::ImportCollectionPressed => collections::import_pressed(),
        // process file contents once loaded from disk
        Message::CollectionLoaded(path, content) => collections::loaded(app, path, content),

        Message::ImportCollectionViaPluginPressed(plugin_id, format_id, extensions) => {
            let mut dialog = rfd::AsyncFileDialog::new();
            if !extensions.is_empty() {
                let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                dialog = dialog.add_filter("Supported files", &ext_refs);
            }
            iced::Task::perform(
                async move {
                    let file_handle = dialog.pick_file().await?;
                    let path = file_handle.path().to_path_buf();
                    let bytes = tokio::fs::read(&path).await.ok()?;
                    Some((path, bytes))
                },
                move |result| match result {
                    Some((path, bytes)) => {
                        Message::PluginImportFileLoaded(plugin_id, format_id, Some(path), bytes)
                    }
                    None => Message::None,
                },
            )
        }

        Message::PluginImportFileLoaded(plugin_id, format_id, path, bytes) => {
            let result = app
                .plugins
                .plugin_manager
                .import(&plugin_id, &format_id, bytes);
            plugins::drain_plugin_logs(app);
            match result {
                Ok(value) => match serde_json::from_value::<PostmanCollection>(value) {
                    Ok(mut collection) => {
                        let col_name = collection.info.name.clone();
                        collection.id = app.next_tab_id;
                        collection.file_path = path;
                        app.next_tab_id += 1;
                        collection.assign_request_ids(&mut app.next_request_id);

                        let default_headers: Vec<KeyValuePair> = vec![
                            KeyValuePair::new("Content-Type", "application/json"),
                            KeyValuePair::new(
                                "User-Agent",
                                &format!("{}/{}", APP_NAME, APP_VERSION),
                            ),
                            KeyValuePair::new("Accept", "*/*"),
                            KeyValuePair::new("Connection", "keep-alive"),
                        ];
                        collection.set_headers(default_headers);

                        let col_id = collection.id;
                        app.collections.push(collection);
                        sidebar::collapse_collection_tree(app, col_id);
                        iced::Task::done(Message::ShowToast(
                            format!("Collection '{}' imported successfully", col_name),
                            ToastStatus::Success,
                        ))
                    }
                    Err(e) => iced::Task::done(Message::ShowToast(
                        format!("Plugin returned an invalid collection: {e}"),
                        ToastStatus::Error,
                    )),
                },
                Err(e) => iced::Task::done(Message::ShowToast(
                    format!("Import failed: {e}"),
                    ToastStatus::Error,
                )),
            }
        }

        // simple inline disk overwrite action
        Message::SaveCollectionPressed(col_id) => collections::save_pressed(app, col_id),
        Message::CollectionFirstSaved(col_id, path) => collections::first_saved(app, col_id, path),

        // git
        // Point an existing (or new) collection at a git-friendly folder on disk.
        Message::InitGitCollectionPressed(col_id) => iced::Task::perform(
            async {
                rfd::AsyncFileDialog::new()
                    .set_title("Choose folder for git collection")
                    .pick_folder()
                    .await
                    .map(|h| h.path().to_path_buf())
            },
            move |path| Message::GitCollectionDirChosen(col_id, path),
        ),

        Message::GitCollectionDirChosen(col_id, Some(dir)) => {
            app.sync_collection_tabs(col_id);
            file_watch::record_current_as_baseline(app, col_id);

            if let Some(collection) = app.collections.iter_mut().find(|c| c.id == col_id) {
                collection.storage_dir = Some(dir.clone());
                match crate::collection::dir_storage::save_collection_to_dir_clean(collection, &dir)
                {
                    Ok(()) => {
                        collection.clear_unsaved();
                        for tab_state in &mut app.tabs {
                            let belongs = match &tab_state.content {
                                WorkspaceContent::HttpRequest => {
                                    tab_state.tab.collection_id == Some(col_id)
                                }
                                WorkspaceContent::CollectionRoot { collection_id, .. } => {
                                    *collection_id == col_id
                                }
                                WorkspaceContent::Terminal { .. } => false,
                                WorkspaceContent::RemoteFile { .. } => false,
                                WorkspaceContent::Plugin { .. } => false,
                                WorkspaceContent::PluginManager
                                | WorkspaceContent::ReleaseNotes(_)
                                | WorkspaceContent::Welcome => false,
                                WorkspaceContent::Folder(_) => false,
                                WorkspaceContent::WebSocket(_)
                                | WorkspaceContent::GraphQl(_)
                                | WorkspaceContent::Grpc(_) => false,
                            };
                            if belongs {
                                tab_state.tab.dirty = false;
                            }
                        }

                        let was_already_repo = crate::collection::git_ops::is_git_repo(&dir);
                        if let Err(e) =
                            crate::collection::git_ops::write_default_gitignore_if_missing(&dir)
                        {
                            return Task::done(Message::ShowToast(
                                format!("Collection saved, but failed to write .gitignore: {e}"),
                                ToastStatus::Error,
                            ));
                        }

                        let dir_for_init = dir.clone();
                        return Task::perform(
                            async move { crate::collection::git_ops::git_init(&dir_for_init).await },
                            move |result| match result {
                                Ok(()) => {
                                    let msg = if was_already_repo {
                                        format!("Collection now stored at {dir:?}")
                                    } else {
                                        format!(
                                            "Collection now stored at {dir:?} (git repo initialized)"
                                        )
                                    };
                                    Message::ShowToast(msg, ToastStatus::Success)
                                }
                                Err(e) => Message::ShowToast(
                                    format!("Collection saved, but git init failed: {e}"),
                                    ToastStatus::Error,
                                ),
                            },
                        );
                    }
                    Err(e) => {
                        return Task::done(Message::ShowToast(
                            format!("Failed to initialize git folder: {e}"),
                            ToastStatus::Error,
                        ));
                    }
                }
            }
            Task::none()
        }
        Message::GitCollectionDirChosen(_, None) => Task::none(),

        // Import: pick a folder, try to load it as a directory-backed collection.
        Message::ImportGitCollectionPressed => iced::Task::perform(
            async {
                let dir = rfd::AsyncFileDialog::new()
                    .set_title("Open git collection folder")
                    .pick_folder()
                    .await
                    .map(|h| h.path().to_path_buf());

                match dir {
                    Some(path) => {
                        let result =
                            crate::collection::dir_storage::load_collection_from_dir(&path);
                        (Some(path), result)
                    }
                    None => (None, Err("No folder selected".to_string())),
                }
            },
            |(path, result)| Message::GitCollectionLoaded(path, result),
        ),

        Message::GitCollectionLoaded(Some(path), Ok(mut collection)) => {
            let canon_path = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            let existing_id = app.collections.iter().find_map(|c| {
                let dir = c.storage_dir.as_ref()?;
                let canon_dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
                (canon_dir == canon_path).then_some(c.id)
            });

            if let Some(existing_id) = existing_id {
                app.sync_collection_tabs(existing_id);
                let existing = app
                    .collections
                    .iter()
                    .find(|c| c.id == existing_id)
                    .expect("looked up by id above");
                let has_unsaved = crate::collection::dir_storage::plan_dir_sync(existing, &path)
                    .map(|plan| !plan.is_empty())
                    .unwrap_or(false);
                let existing_name = existing.info.name.clone();

                collection.id = existing_id;
                let message = if has_unsaved {
                    format!(
                        "\"{existing_name}\" is already open with unsaved changes. Reloading will discard them."
                    )
                } else {
                    format!("\"{existing_name}\" is already open. Reload it from disk?")
                };

                return Task::done(Message::ShowConfirmDialog(ConfirmDialogState {
                    title: "Reload collection from disk?".to_string(),
                    message,
                    confirm_label: "Reload".to_string(),
                    on_confirm: Box::new(Message::ReplaceCollectionConfirmed(
                        existing_id,
                        Box::new(collection),
                    )),
                }));
            }

            let col_name = collection.info.name.clone();
            collection.id = app.next_tab_id;
            app.next_tab_id += 1;
            collection.assign_request_ids(&mut app.next_request_id);
            file_watch::record_baseline(app, collection.id, &collection);
            let col_id = collection.id;
            app.collections.push(collection);
            sidebar::collapse_collection_tree(app, col_id);

            Task::done(Message::ShowToast(
                format!("Collection '{}' loaded from {:?}", col_name, path),
                ToastStatus::Success,
            ))
        }
        Message::GitCollectionLoaded(_, Err(e)) => Task::done(Message::ShowToast(
            format!("Failed to load git collection: {e}"),
            ToastStatus::Error,
        )),
        Message::GitCollectionLoaded(None, _) => Task::none(),

        Message::ReplaceCollectionConfirmed(col_id, new_collection) => {
            file_watch::replace_confirmed(app, col_id, new_collection)
        }
        Message::CollectionFilesChanged(paths) => file_watch::files_changed(app, paths),
        Message::CollectionDiskLoaded(col_id, result) => {
            file_watch::disk_loaded(app, col_id, result)
        }

        // git status/diff panel
        Message::GitStatusRequested(col_id) => git::status_requested(app, col_id),
        Message::GitStatusLoaded(col_id, result) => git::status_loaded(app, col_id, result),
        Message::GitDiffRequested(col_id, file) => git::diff_requested(app, col_id, file),
        Message::GitDiffLoaded(_col_id, file, result) => git::diff_loaded(app, file, result),

        // git remote sync (push/pull/fetch)
        Message::GitPushPressed(col_id) => {
            git::start_remote_op(app, col_id, crate::collection::git_ops::GitRemoteOp::Push)
        }
        Message::GitPullPressed(col_id) => {
            git::start_remote_op(app, col_id, crate::collection::git_ops::GitRemoteOp::Pull)
        }
        Message::GitFetchPressed(col_id) => {
            git::start_remote_op(app, col_id, crate::collection::git_ops::GitRemoteOp::Fetch)
        }
        Message::GitRemoteOpResult(col_id, op, result) => {
            git::remote_op_result(app, col_id, op, result)
        }

        // commit modal
        Message::CommitChangesPressed(col_id) => git::commit_changes_pressed(app, col_id),
        Message::CommitStatusLoaded(col_id, collection_name, snapshot) => {
            git::commit_status_loaded(app, col_id, collection_name, snapshot)
        }
        Message::CommitMessageChanged(action) => git::commit_message_changed(app, action),
        Message::CommitCancelled => git::commit_cancelled(app),
        Message::CommitConfirmed => git::commit_confirmed(app),
        Message::CommitResult(col_id, result) => git::commit_result(app, col_id, result),

        // generic reusable confirm dialog
        Message::ShowConfirmDialog(state) => overlays::show_confirm_dialog(app, state),
        Message::ConfirmDialogAccepted => overlays::confirm_dialog_accepted(app),
        Message::ConfirmDialogCancelled => overlays::confirm_dialog_cancelled(app),
        // end git
        Message::ExportCollectionPressed(col_id) => collections::export_pressed(app, col_id),

        Message::ExportViaPluginPressed(col_id) => {
            let mut formats = app.plugins.plugin_manager.export_formats();
            match formats.len() {
                0 => iced::Task::done(Message::ShowToast(
                    "No export plugins installed".to_string(),
                    ToastStatus::Info,
                )),
                1 => {
                    let (plugin_id, format) = formats.remove(0);
                    iced::Task::done(Message::ExportCollectionViaPluginPressed(
                        col_id,
                        plugin_id,
                        format.id,
                        format.extensions,
                    ))
                }
                _ => {
                    app.plugins.export_plugin_picker = Some((col_id, formats));
                    iced::Task::none()
                }
            }
        }

        Message::CloseExportPluginPicker => {
            app.plugins.export_plugin_picker = None;
            iced::Task::none()
        }

        Message::ExportCollectionViaPluginPressed(col_id, plugin_id, format_id, extensions) => {
            app.plugins.export_plugin_picker = None;
            app.sync_collection_tabs(col_id);
            let Some(collection) = app.collections.iter().find(|c| c.id == col_id) else {
                return iced::Task::none();
            };
            let value = match serde_json::to_value(collection) {
                Ok(v) => v,
                Err(e) => {
                    return iced::Task::done(Message::ShowToast(
                        format!("Export failed: {e}"),
                        ToastStatus::Error,
                    ));
                }
            };
            let default_ext = extensions.first().cloned().unwrap_or_default();
            let default_name = if default_ext.is_empty() {
                collection.info.name.clone()
            } else {
                format!("{}.{}", collection.info.name, default_ext)
            };

            let result = app
                .plugins
                .plugin_manager
                .export(&plugin_id, &format_id, value);
            plugins::drain_plugin_logs(app);
            let bytes = match result {
                Ok(bytes) => bytes,
                Err(e) => {
                    return iced::Task::done(Message::ShowToast(
                        format!("Export failed: {e}"),
                        ToastStatus::Error,
                    ));
                }
            };

            let mut dialog = rfd::AsyncFileDialog::new().set_file_name(&default_name);
            if !extensions.is_empty() {
                let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                dialog = dialog.add_filter("Supported files", &ext_refs);
            }
            iced::Task::perform(
                async move {
                    let file_handle = dialog.save_file().await?;
                    let path = file_handle.path().to_path_buf();
                    tokio::fs::write(&path, bytes).await.ok()?;
                    Some(path)
                },
                |result| match result {
                    Some(path) => Message::ShowToast(
                        format!("Collection exported to {:?}", path),
                        ToastStatus::Success,
                    ),
                    None => Message::None,
                },
            )
        }

        Message::SidebarCollectionRootClicked(col_id) => {
            sidebar::select_single(app, SidebarItemKey::Collection(col_id));

            let existing_tab_idx = app.tabs.iter().position(|t| {
                if let WorkspaceContent::CollectionRoot { collection_id, .. } = t.content {
                    collection_id == col_id
                } else {
                    false
                }
            });

            if let Some(idx) = existing_tab_idx {
                app.active_tab_index = idx;
                Task::none()
            } else if let Some(col) = app.collections.iter().find(|c| c.id == col_id) {
                let mut root_tab = Tab::new(app.next_tab_id);
                root_tab.name = col.info.name.clone();

                app.tabs.push(TabState {
                    tab: root_tab,
                    content: WorkspaceContent::CollectionRoot {
                        collection_id: col_id,
                        collection_name: col.info.name.clone(),
                        active_sub_tab: CollectionSubTab::Variables,
                        docs: None,
                        settings: None,
                    },
                    is_editing_name: false,
                });
                app.next_tab_id += 1;
                app.active_tab_index = app.tabs.len() - 1;
                iced::widget::operation::snap_to_end(crate::ui::workspace::tab_bar_scroll_id())
            } else {
                Task::none()
            }
        }

        Message::SidebarRequestClicked {
            req_node,
            collection_id,
            parent_path,
        } => {
            sidebar::select_single(
                app,
                SidebarItemKey::Request {
                    collection_id,
                    parent_path: parent_path.clone(),
                    request_id: req_node.id,
                },
            );

            app.sidebar.sidebar_drag = Some(SidebarDragItem::Request {
                collection_id,
                parent_path,
                request_id: req_node.id,
            });

            let existing_tab_idx = app
                .tabs
                .iter()
                .position(|t| t.tab.request_id == Some(req_node.id));

            if let Some(idx) = existing_tab_idx {
                app.active_tab_index = idx;
                Task::none()
            } else {
                let associated_collection_id = app
                    .collections
                    .iter()
                    .find(|c| contains_request_node_by_id(&c.item, req_node.id))
                    .map(|c| c.id);

                let new_tab =
                    create_tab_from_request(app.next_tab_id, &req_node, associated_collection_id);
                let content = crate::collection_adapter::workspace_content_for_request(&req_node);

                app.tabs.push(TabState {
                    tab: new_tab,
                    content,
                    is_editing_name: false,
                });
                app.next_tab_id += 1;
                app.active_tab_index = app.tabs.len() - 1;
                iced::widget::operation::snap_to_end(crate::ui::workspace::tab_bar_scroll_id())
            }
        }

        Message::SidebarSavedResponseClicked {
            req_node,
            collection_id,
            index,
        } => {
            let existing_tab_idx = app.tabs.iter().position(|t| {
                t.tab.request_id == Some(req_node.id)
                    && matches!(t.content, WorkspaceContent::HttpRequest)
            });

            let (tab_idx, opened_new_tab) = match existing_tab_idx {
                Some(idx) => {
                    app.active_tab_index = idx;
                    (idx, false)
                }
                None => {
                    let new_tab =
                        create_tab_from_request(app.next_tab_id, &req_node, Some(collection_id));
                    app.tabs.push(TabState {
                        tab: new_tab,
                        content: WorkspaceContent::HttpRequest,
                        is_editing_name: false,
                    });
                    app.next_tab_id += 1;
                    app.active_tab_index = app.tabs.len() - 1;
                    (app.active_tab_index, true)
                }
            };

            if let Some(tab_state) = app.tabs.get_mut(tab_idx) {
                if index < tab_state.tab.saved_responses.len() {
                    tab_state.tab.viewing_saved_response = Some(index);
                    tab_state.tab.active_response_tab = ResponseSubTab::Body;
                }
            }

            if opened_new_tab {
                iced::widget::operation::snap_to_end(crate::ui::workspace::tab_bar_scroll_id())
            } else {
                Task::none()
            }
        }

        Message::ShowSavedResponseContextMenu {
            collection_id,
            request_id,
            index,
        } => sidebar::show_saved_response_context_menu(app, collection_id, request_id, index),
        Message::RenameSavedResponsePressed {
            collection_id,
            request_id,
            index,
        } => sidebar::rename_saved_response_pressed(app, collection_id, request_id, index),
        Message::SavedResponseNameChanged {
            collection_id,
            request_id,
            index,
            new_name,
        } => sidebar::saved_response_name_changed(app, collection_id, request_id, index, new_name),
        Message::SaveSavedResponseNamePressed => sidebar::save_saved_response_name_pressed(app),
        Message::DeleteSavedResponsePressed {
            collection_id,
            request_id,
            index,
        } => sidebar::delete_saved_response_pressed(app, collection_id, request_id, index),

        Message::NewTabPressed => workbench::new_tab_pressed(app),
        Message::ShowNewTabMenu => overlays::show_new_tab_menu(app),
        Message::ShowSidebarNewMenu => {
            overlays::show_menu_at_cursor(app, crate::ui::context_menu::ContextMenu::SidebarNew)
        }
        Message::ShowSidebarImportMenu => overlays::show_menu_at_cursor(
            app,
            crate::ui::context_menu::ContextMenu::SidebarImport,
        ),
        Message::SidebarNewRequestPressed => sidebar::new_request_pressed(app),
        Message::SidebarNewFolderPressed => sidebar::new_folder_pressed(app),
        Message::CollapseAllCollections => sidebar::collapse_all_collections(app),
        Message::NewProtocolTabPressed(protocol) => {
            workbench::new_protocol_tab_pressed(app, protocol)
        }

        Message::ActiveWsMessage(msg) => ws::active_ws_message(app, msg),
        Message::SidebarFolderClicked {
            collection_id,
            folder_path,
        } => docs::folder_clicked(app, collection_id, folder_path),
        Message::Docs(msg) => docs::update(app, msg),
        Message::WsEvent(tab_id, event) => ws::ws_event(app, tab_id, event),
        Message::WsClosed(tab_id) => ws::ws_closed(app, tab_id),

        Message::SseEvent(tab_id, event) => workbench::sse_stream_event(app, tab_id, event),

        Message::ActiveGraphQlMessage(msg) => graphql::active_graphql_message(app, msg),
        Message::GraphQlResponseReceived(tab_id, res) => {
            graphql::response_received(app, tab_id, res)
        }
        Message::GraphQlSchemaLoaded(tab_id, res) => graphql::schema_loaded(app, tab_id, res),
        Message::GraphQlSubscriptionEvent(tab_id, event) => {
            graphql::subscription_event(app, tab_id, event)
        }

        Message::ActiveGrpcMessage(msg) => grpc::active_grpc_message(app, msg),
        Message::GrpcDiscovered(tab_id, res) => grpc::discovered(app, tab_id, res),
        Message::GrpcResponse(tab_id, res) => grpc::response(app, tab_id, res),
        Message::GrpcInvokeFinished(tab_id) => grpc::invoke_finished(app, tab_id),
        Message::CloseTabPressed(index) => workbench::close_tab_pressed(app, index),
        Message::NewTerminalTabPressed => workbench::new_terminal_tab_pressed(app),
        Message::TerminalInput(id, bytes) => workbench::terminal_input(app, id, bytes),
        Message::TerminalResized(id, columns, rows, cell_width, cell_height) => {
            workbench::terminal_resized(app, id, columns, rows, cell_width, cell_height)
        }
        Message::TerminalNotice(id, notice) => workbench::terminal_notice(app, id, notice),
        Message::CloseActiveTabShortcut => workbench::close_active_tab_shortcut(app),
        Message::ActiveTabMessage(tab_msg) => workbench::active_tab_message(app, tab_msg),

        // script engine used
        Message::SendPressed => workbench::send_pressed(app),
        // script engine used
        Message::ResponseReceived(tab_id, res) => workbench::response_received(app, tab_id, res),

        Message::TabNameDoubleClick(idx) => workbench::tab_name_double_click(app, idx),
        Message::TabNameChanged(idx, new_name) => workbench::tab_name_changed(app, idx, new_name),
        Message::TabNameSave(idx) => workbench::tab_name_save(app, idx),
        Message::TabRenameBlur => workbench::tab_rename_blur(app),
        Message::TabRenameInputHover(is_hovered) => {
            workbench::tab_rename_input_hover(app, is_hovered)
        }

        Message::EnvSelected(idx) => environment::selected(app, idx),
        Message::CreateEnvironmentPressed => environment::create_pressed(app),
        Message::DeleteEnvironmentPressed(idx) => environment::delete_pressed(app, idx),

        Message::CollectionSubTabSelected(sub_tab) => collections::sub_tab_selected(app, sub_tab),
        Message::CollectionAuth(collection_id, msg) => {
            collection_settings::auth_message(app, collection_id, msg)
        }
        Message::CollectionScriptTabChanged(collection_id, tab) => {
            collection_settings::script_tab_changed(app, collection_id, tab)
        }
        Message::CollectionScriptAction(collection_id, tab, action) => {
            collection_settings::script_action(app, collection_id, tab, action)
        }
        Message::CollectionVariableChanged {
            collection_id,
            index,
            key,
            value,
        } => collections::variable_changed(app, collection_id, index, key, value),
        Message::CollectionVariableToggled {
            collection_id,
            index,
            is_active,
        } => collections::variable_toggled(app, collection_id, index, is_active),
        Message::AddCollectionVariablePressed(collection_id) => {
            collections::add_variable_pressed(app, collection_id)
        }
        Message::DeleteCollectionVariablePressed(collection_id, index) => {
            collections::delete_variable_pressed(app, collection_id, index)
        }
        Message::CreateNewCollectionPressed => collections::create_new_pressed(app),
        Message::DeleteCollectionPressed(col_id) => collections::delete_pressed(app, col_id),
        Message::DeleteCollectionConfirmed(col_id) => collections::delete(app, col_id),
        Message::DuplicateCollectionPressed(col_id) => collections::duplicate_pressed(app, col_id),

        Message::RenameCollectionPressed(col_id) => sidebar::rename_collection_pressed(app, col_id),
        Message::CollectionNameChanged(col_id, new_name) => {
            sidebar::collection_name_changed(app, col_id, new_name)
        }
        Message::SaveCollectionNamePressed(_col_id) => sidebar::save_collection_name_pressed(app),
        Message::RenameFolderPressed {
            collection_id,
            folder_path,
        } => sidebar::rename_folder_pressed(app, collection_id, folder_path),
        Message::FolderNameChanged {
            collection_id,
            folder_path,
            new_name,
        } => sidebar::folder_name_changed(app, collection_id, folder_path, new_name),
        Message::SaveFolderNamePressed { .. } => sidebar::save_folder_name_pressed(app),

        Message::AddFolderPressed {
            collection_id,
            parent_folder_path,
        } => collections::add_folder_pressed(app, collection_id, parent_folder_path),
        Message::DeleteFolderPressed {
            collection_id,
            folder_path,
        } => collections::delete_folder_pressed(app, collection_id, folder_path),
        Message::DuplicateFolderPressed {
            collection_id,
            folder_path,
        } => collections::duplicate_folder_pressed(app, collection_id, folder_path),
        Message::AddRequestPressed {
            collection_id,
            parent_folder_path,
        } => collections::add_request_pressed(app, collection_id, parent_folder_path),
        Message::DeleteRequestPressed {
            collection_id,
            parent_folder_path,
            request_id,
        } => {
            collections::delete_request_pressed(app, collection_id, parent_folder_path, request_id)
        }
        Message::DuplicateRequestPressed {
            collection_id,
            parent_folder_path,
            request_id,
        } => collections::duplicate_request_pressed(
            app,
            collection_id,
            parent_folder_path,
            request_id,
        ),

        // request rename actions
        Message::RenameRequestPressed {
            collection_id,
            request_id,
        } => sidebar::rename_request_pressed(app, collection_id, request_id),
        Message::RequestNameChanged {
            collection_id,
            request_id,
            new_name,
        } => sidebar::request_name_changed(app, collection_id, request_id, new_name),
        Message::SaveRequestNamePressed { .. } => sidebar::save_request_name_pressed(app),
        Message::ToggleSavedResponsesCollapsed(request_id) => {
            sidebar::toggle_saved_responses_collapsed(app, request_id)
        }

        // context menu
        Message::ShowCollectionContextMenu(col_id) => {
            overlays::show_collection_context_menu(app, col_id)
        }
        Message::ShowGitActionsMenu(col_id) => overlays::show_git_actions_menu(app, col_id),
        Message::ShowFolderContextMenu {
            collection_id,
            folder_path,
        } => overlays::show_folder_context_menu(app, collection_id, folder_path),
        Message::ShowRequestContextMenu {
            collection_id,
            folder_path,
            request_id,
        } => overlays::show_request_context_menu(app, collection_id, folder_path, request_id),
        Message::CloseContextMenu => overlays::close_context_menu(app),
        Message::ShowTextFieldContextMenu(target, current_value) => {
            overlays::show_text_field_context_menu(app, target, current_value)
        }
        Message::ShowPluginTextContextMenu(text) => {
            overlays::show_plugin_text_context_menu(app, text)
        }
        Message::CopyToClipboard(text) => overlays::copy_to_clipboard(app, text),
        Message::PasteIntoField(target) => overlays::paste_into_field(app, target),
        Message::CutFromField(target, text) => overlays::cut_from_field(app, target, text),
        Message::TextFieldPasteResolved(target, clipboard_text) => {
            overlays::text_field_paste_resolved(app, target, clipboard_text)
        }

        Message::CursorMoved(position) => layout::cursor_moved(app, position),
        Message::ResizeDragStarted(kind) => layout::resize_drag_started(app, kind),
        Message::ResizeDragEnded => layout::resize_drag_ended(app),

        Message::SidebarDragStarted(item) => sidebar::drag_started(app, item),
        Message::SidebarDropped(target) => sidebar::dropped(app, target),
        Message::SidebarItemToggleSelect(key) => sidebar::item_toggle_select(app, key),
        Message::SidebarItemRangeSelect(key) => sidebar::item_range_select(app, key),
        Message::SidebarItemHovered(key) => sidebar::item_hovered(app, key),
        Message::ClearSidebarSelection => sidebar::clear_selection(app),
        Message::SidebarOutsidePress => sidebar::outside_press(app),
        Message::SidebarSearchChanged(query) => sidebar::search_changed(app, query),
        Message::SidebarSearchFocus => sidebar::search_focus(app),
        Message::BatchDeleteSelectedPressed => sidebar::batch_delete_selected_pressed(app),
        Message::BatchDeleteConfirmed => sidebar::batch_delete_confirmed(app),
        Message::ModifiersChanged(modifiers) => sidebar::modifiers_changed(app, modifiers),
        Message::ToggleCollectionCollapsed(col_id) => {
            sidebar::toggle_collection_collapsed(app, col_id)
        }
        Message::ToggleFolderCollapsed {
            collection_id,
            folder_path,
        } => sidebar::toggle_folder_collapsed(app, collection_id, folder_path),
        Message::CollapseAllInCollection(col_id) => sidebar::collapse_all(app, col_id),
        Message::ExpandAllInCollection(col_id) => sidebar::expand_all(app, col_id),

        Message::TabDragStarted(idx) => workbench::tab_drag_started(app, idx),
        Message::TabDragEntered(idx) => workbench::tab_drag_entered(app, idx),
        Message::TabDragEnded => workbench::tab_drag_ended(app),

        Message::ToggleConsolePanel => layout::toggle_console_panel(app),
        Message::ClearConsoleLogs => layout::clear_console_logs(app),

        Message::ShowToast(msg, status) => overlays::show_toast(app, msg, status),

        // env actions
        Message::EditEnvironmentPressed(idx) => environment::edit_pressed(app, idx),
        Message::CloseEnvEditorPressed => environment::close_editor_pressed(app),
        Message::AddEnvVariablePressed(env_idx) => environment::add_variable_pressed(app, env_idx),
        Message::DeleteEnvVariablePressed { env_idx, var_idx } => {
            environment::delete_variable_pressed(app, env_idx, var_idx)
        }
        Message::EnvVariableKeyChanged {
            env_idx,
            var_idx,
            key,
        } => environment::variable_key_changed(app, env_idx, var_idx, key),
        Message::EnvVariableValueEditorAction {
            env_idx,
            var_idx,
            action,
        } => environment::variable_value_editor_action(app, env_idx, var_idx, action),
        Message::EnvVariableSyncToggled {
            env_idx,
            var_idx,
            sync,
        } => environment::variable_sync_toggled(app, env_idx, var_idx, sync),
        Message::EnvVariableToggled {
            env_idx,
            var_idx,
            is_active,
        } => environment::variable_toggled(app, env_idx, var_idx, is_active),
        Message::RenameEnvironmentPressed(idx) => environment::rename_pressed(app, idx),
        Message::EnvNameChanged(idx, new_name) => environment::name_changed(app, idx, new_name),
        Message::SaveEnvNamePressed(idx) => environment::save_name_pressed(app, idx),

        // workspace actions
        Message::WorkspaceSelected(name) => workspace::selected(app, name),
        Message::CreateWorkspacePressed => workspace::create_pressed(app),
        Message::DeleteWorkspacePressed(id) => workspace::delete_pressed(app, id),
        Message::RenameWorkspacePressed(id) => workspace::rename_pressed(app, id),
        Message::WorkspaceNameChanged(id, new_name) => workspace::name_changed(app, id, new_name),
        Message::SaveWorkspaceNamePressed(id) => workspace::save_name_pressed(app, id),

        // menu actions
        Message::MenuInteraction(dropdown_msg) => overlays::menu_interaction(app, dropdown_msg),

        // request model actions
        Message::SaveRequestPressed(tab_idx) => workbench::save_request_pressed(app, tab_idx),
        Message::SaveRequestModalCollectionSelected(col_id) => {
            workbench::save_request_modal_collection_selected(app, col_id)
        }
        Message::SaveRequestModalFolderSelected(path) => {
            workbench::save_request_modal_folder_selected(app, path)
        }
        Message::SaveRequestNameChanged(name) => workbench::save_request_name_changed(app, name),
        Message::CloseSaveRequestModal => workbench::close_save_request_modal(app),
        Message::CloseResponseTimingModal => overlays::close_response_timing_modal(app),
        Message::ShowCodegenModal => codegen::open(app),
        Message::Codegen(msg) => codegen::update(app, msg),
        Message::ShowCurlImportModal => curl_import::open(app),
        Message::CurlImport(msg) => curl_import::update(app, msg),
        Message::OpenDocsPublish(col_id) => docs_publish::open(app, col_id),
        Message::DocsPublish(msg) => docs_publish::update(app, msg),
        Message::ShowAboutModal => overlays::show_about_modal(app),
        Message::CloseAboutModal => overlays::close_about_modal(app),
        Message::AboutModalAction(action) => overlays::about_modal_action(app, action),
        Message::ViewReleaseNotes => release_notes::view_release_notes(app),
        Message::ReleaseNotesLoaded(result) => release_notes::release_notes_loaded(app, result),
        Message::ReleaseNotesLinkClicked(uri) => docs::link_clicked(uri),
        Message::FileBugReport => help::file_bug_report(),
        Message::RequestFeature => help::request_feature(),
        Message::OpenDocumentation => help::open_url(help::DOCS_URL),
        Message::OpenRepository => help::open_url(help::REPO_URL),
        Message::ViewLicense => help::open_url(help::LICENSE_URL),
        Message::ShowWelcome => help::show_welcome(app),
        Message::SaveRequestConfirmed => workbench::save_request_confirmed(app),
        Message::SaveActiveRequestShortcut => workbench::save_active_request_shortcut(app), // end save_request_model actions

        // temporary data stores
        Message::AutosaveTick => {
            cloud::refresh_links(app);
            app.commit_active_workspace_snapshot();
            crate::workspace::save(&app.build_workspace_manifest());
            Task::none()
        }
        Message::SpinnerTick => {
            app.spinner_tick = app.spinner_tick.wrapping_add(1);
            Task::none()
        }

        // self update
        Message::StartupWorkspaceLoaded(loaded) => {
            app.status_bar.clear("startup-workspace");
            let Some(ws) = app
                .workspace
                .workspaces
                .iter()
                .find(|w| w.id == app.workspace.active_workspace_id)
                .cloned()
            else {
                return Task::none();
            };
            let load_errors = app.apply_workspace_with_loaded_collections(&ws, loaded);
            if app.tabs.is_empty() {
                app.tabs.push(TabState {
                    tab: Tab::new(app.next_tab_id),
                    content: WorkspaceContent::HttpRequest,
                    is_editing_name: false,
                });
                app.next_tab_id += 1;
            }
            let mut tasks: Vec<Task<Message>> = load_errors
                .into_iter()
                .map(|err| Task::done(Message::ShowToast(err, ToastStatus::Error)))
                .collect();
            tasks.push(remote::auto_connect_remote_collections(app));
            Task::batch(tasks)
        }
        Message::StartupPluginsLoaded(prepared) => {
            app.status_bar.clear("startup-plugins");
            app.plugins.plugin_manager.finish_load_all(prepared);
            crate::plugin_auth::sync(&app.plugins.plugin_manager);
            Task::batch(
                app.plugins
                    .plugin_manager
                    .installed()
                    .iter()
                    .filter_map(|p| {
                        p.load_error.as_ref().map(|e| {
                            Task::done(Message::ShowToast(
                                format!("Plugin '{}' failed to load: {e}", p.dir_name),
                                ToastStatus::Error,
                            ))
                        })
                    })
                    .collect::<Vec<_>>(),
            )
        }
        Message::CheckForUpdate => overlays::check_for_update(app),
        // check on startup: same lookup, but stays quiet on "up to date" or errors instead of toasting on every launch
        Message::CheckForUpdateSilently => overlays::check_for_update_silently(),
        Message::SilentUpdateCheckResult(result) => {
            overlays::silent_update_check_result(app, result)
        }
        Message::UpdateCheckResult(result) => overlays::update_check_result(app, result),
        Message::ToastActionPressed(id) => overlays::toast_action_pressed(app, id),
        Message::InstallUpdate => overlays::install_update(app),
        Message::UpdateInstallProgress(progress) => {
            overlays::update_install_progress(app, progress)
        }
        Message::UpdateInstallResult(result) => overlays::update_install_result(app, result),
        Message::RestartApp => {
            app.commit_active_workspace_snapshot();
            crate::workspace::save(&app.build_workspace_manifest());
            match crate::updater::spawn_restarted() {
                // same hard-exit reasoning as `AppExit`
                Ok(()) => std::process::exit(0),
                Err(e) => crate::ui::toast::toast::show_sticky(
                    &mut app.overlays.toast_manager,
                    format!("Could not restart automatically ({e}). Please restart the app."),
                    ToastStatus::Error,
                ),
            }
        }
        // end self update

        // remote development (SSH) - inline "add host" form
        Message::RemoteProfileNameChanged(name) => remote::profile_name_changed(app, name),
        Message::RemoteProfileHostChanged(host) => remote::profile_host_changed(app, host),
        Message::RemoteProfilePortChanged(port) => remote::profile_port_changed(app, port),
        Message::RemoteProfileUsernameChanged(username) => {
            remote::profile_username_changed(app, username)
        }
        Message::RemoteProfileAuthKindChanged(kind) => remote::profile_auth_kind_changed(app, kind),
        Message::RemoteProfileKeyPathChanged(path) => remote::profile_key_path_changed(app, path),
        Message::RemoteAddProfilePressed => remote::add_profile_pressed(app),
        Message::RemoteDeleteProfilePressed(profile_id) => {
            remote::delete_profile_pressed(app, profile_id)
        }

        // remote development (SSH) - connecting
        Message::RemoteConnectPressed(profile_id) => remote::connect_pressed(app, profile_id),
        Message::RemoteConnectSecretChanged(secret) => remote::connect_secret_changed(app, secret),
        Message::RemoteConnectCancelled => remote::connect_cancelled(app),
        Message::RemoteConnectConfirmed => remote::connect_confirmed(app),
        Message::RemoteConnected(profile_id, Ok(session)) => {
            remote::connected_ok(app, profile_id, session)
        }
        Message::RemoteConnected(profile_id, Err(err)) => {
            remote::connected_err(app, profile_id, err)
        }
        Message::RemoteDisconnectPressed(profile_id) => remote::disconnect_pressed(app, profile_id),

        // remote development (SSH) - terminal
        Message::RemoteOpenTerminalPressed(profile_id) => {
            remote::open_terminal_pressed(app, profile_id)
        }
        Message::RemoteShellReady(profile_id, Ok(shell_holder)) => {
            remote::shell_ready_ok(app, profile_id, shell_holder)
        }
        Message::RemoteShellReady(_, Err(err)) => remote::shell_ready_err(err),

        // remote development (SSH) - file explorer
        Message::RemoteExplorerToggled(profile_id) => remote::explorer_toggled(app, profile_id),
        Message::RemoteExplorerPathChanged(profile_id, path) => {
            remote::explorer_path_changed(app, profile_id, path)
        }
        Message::RemoteExplorerGoPressed(profile_id) => {
            remote::explorer_go_pressed(app, profile_id)
        }
        Message::RemoteDirListingLoaded(profile_id, path, result) => {
            remote::dir_listing_loaded(app, profile_id, path, result)
        }
        Message::RemoteEntryClicked(profile_id, path) => {
            remote::entry_clicked(app, profile_id, path)
        }
        Message::RemoteFileLoaded(profile_id, path, result) => {
            remote::file_loaded(app, profile_id, path, result)
        }

        // remote development (SSH) - remote collections
        Message::RemoteImportDirAsCollectionPressed(profile_id, path) => {
            remote::import_dir_as_collection_pressed(app, profile_id, path)
        }
        Message::RemoteCollectionImported(profile_id, root, Ok(collection)) => {
            remote::collection_imported_ok(app, profile_id, root, collection)
        }
        Message::RemoteCollectionImported(profile_id, _, Err(err)) => {
            remote::collection_imported_err(app, profile_id, err)
        }
        Message::RemoteCollectionLoaded(collection_id, Ok(collection)) => {
            remote::collection_loaded_ok(app, collection_id, collection)
        }
        Message::RemoteCollectionLoaded(_, Err(err)) => remote::collection_loaded_err(err),
        Message::RemoteNewCollectionNameChanged(profile_id, name) => {
            remote::new_collection_name_changed(app, profile_id, name)
        }
        Message::RemoteNewCollectionPressed(profile_id) => {
            remote::new_collection_pressed(app, profile_id)
        }

        // remote development (SSH) - open remote file tab
        Message::RemoteFileContentChanged(tab_id, action) => {
            remote::file_content_changed(app, tab_id, action)
        }
        Message::RemoteFileSavePressed(tab_id) => remote::file_save_pressed(app, tab_id),
        Message::RemoteFileSaved(tab_id, result) => remote::file_saved(app, tab_id, result),

        // remote development (SSH)
        Message::OpenRemoteConfig => remote::open_config(app),
        Message::CloseRemoteConfigPressed => remote::close_config_pressed(app),
        Message::WindowCloseRequested(_window_id) => update(app, Message::AppExit),
        // end remote development (SSH)

        // command palette (Ctrl+Shift+P)
        Message::ToggleCommandPalette => overlays::toggle_command_palette(app),
        Message::CommandPaletteQueryChanged(query) => {
            overlays::command_palette_query_changed(app, query)
        }
        Message::CommandPaletteMoveSelection(delta) => {
            overlays::command_palette_move_selection(app, delta)
        }
        Message::CommandPaletteConfirm => overlays::command_palette_confirm(app),
        Message::CommandPaletteClosed => overlays::command_palette_closed(app),
        Message::CommandPaletteItemClicked(action) => {
            overlays::command_palette_item_clicked(app, action)
        }

        // native plugins (wasm)
        Message::OpenPluginManagerPressed => plugins::open_manager_pressed(app),

        // settings (reusable preferences modal)
        Message::OpenSettingsPressed => settings::open_pressed(app),
        Message::CloseSettingsPressed => settings::close_pressed(app),
        Message::SettingsTabSelected(tab) => settings::tab_selected(app, tab),
        Message::ThemeSelected(name) => theme::selected(app, name),
        Message::ThemeSelectedFor(appearance, name) => theme::selected_for(app, appearance, name),
        Message::ThemeModeSelected(mode) => theme::mode_selected(app, mode),
        Message::SystemThemeChanged(mode) => theme::system_changed(app, mode),
        Message::ThemeFilesChanged(paths) => theme::files_changed(app, paths),
        Message::ReloadThemesPressed => theme::reload_pressed(app),
        Message::OpenThemesFolderPressed => theme::open_folder_pressed(app),
        Message::ImportThemePressed => theme::import_pressed(app),
        Message::ThemeFilePicked(path) => theme::file_picked(app, path),
        Message::ChordStarted => theme::chord_started(app),
        Message::ChordCancelled => theme::chord_cancelled(app),
        Message::ToggleThemeSelector => theme::toggle_selector(app),
        Message::ThemeSelectorQueryChanged(query) => theme::selector_query_changed(app, query),
        Message::ThemeSelectorMoveSelection(delta) => theme::selector_move(app, delta),
        Message::ThemeSelectorConfirm => theme::selector_confirm(app),
        Message::ThemeSelectorClosed => theme::close_selector(app),
        Message::ThemeSelectorItemClicked(name) => theme::selector_item_clicked(app, name),
        Message::CloseOnOutsideClickToggled(enabled) => {
            settings::close_on_outside_click_toggled(app, enabled)
        }
        Message::ProxySettingChanged(edit) => settings::proxy_changed(app, edit),
        Message::SslVerificationToggled(enabled) => {
            settings::ssl_verification_toggled(app, enabled)
        }
        Message::AutoUpdateToggled(enabled) => settings::auto_update_toggled(app, enabled),
        Message::ClearCachePressed => settings::clear_cache_pressed(app),
        Message::CacheCleared(result) => settings::cache_cleared(app, result),
        Message::TogglePluginEnabled(plugin_id, enabled) => {
            plugins::toggle_enabled(app, plugin_id, enabled)
        }
        Message::InstallPluginPressed => plugins::install_pressed(app),
        Message::PluginInstallFolderPicked(path) => plugins::install_folder_picked(app, path),
        Message::PluginInstallPrepared(result) => plugins::install_prepared(app, result),
        Message::UninstallPluginPressed(plugin_id) => plugins::uninstall_pressed(app, plugin_id),
        Message::UninstallPluginConfirmed(plugin_id) => {
            plugins::uninstall_confirmed(app, plugin_id)
        }
        Message::PluginUninstallFinished(plugin_id, result) => {
            plugins::uninstall_finished(app, plugin_id, result)
        }
        Message::ShowPluginManagerView(view) => plugins::show_manager_view(app, view),
        Message::FetchPluginGallery => plugins::fetch_gallery(app),
        Message::GalleryIndexFetched(result) => plugins::gallery_index_fetched(app, result),
        Message::InstallFromGalleryPressed(entry) => {
            plugins::install_from_gallery_pressed(app, entry)
        }
        Message::PluginManagerSearchChanged(query) => plugins::search_changed(app, query),
        Message::PluginCommand(plugin_id, command_id) => {
            plugins::command(app, plugin_id, command_id)
        }
        Message::OpenPluginPanel(plugin_id, panel_id) => {
            plugins::open_panel(app, plugin_id, panel_id)
        }
        Message::PluginPanelEvent(plugin_id, panel_id, event) => {
            plugins::panel_event(app, plugin_id, panel_id, event)
        }
        Message::PluginProcessTick => script_intel::tick(app),
        Message::RestartLanguageServer => script_intel::restart(app),
        Message::ToggleRightPanel(plugin_id, panel_id) => {
            plugins::toggle_right_panel(app, plugin_id, panel_id)
        }
        Message::RightPanelEvent(plugin_id, panel_id, event) => {
            plugins::right_panel_event(app, plugin_id, panel_id, event)
        }
        Message::ApplyPluginCollectionOp(op) => plugins::apply_collection_op(app, op),
        Message::ApplyPluginCollectionOps(ops) => plugins::apply_collection_ops(app, ops),
        Message::PluginLinkClicked(uri) => docs::link_clicked(uri),

        Message::DismissToast(id) => overlays::dismiss_toast(app, id),
        // exit the application
        Message::AppExit => {
            app.commit_active_workspace_snapshot();
            crate::workspace::save(&app.build_workspace_manifest());
            // hard-exit instead of `iced::exit()`: iced's graceful shutdown
            // drops its internal tokio runtime, which blocks the whole
            // process until every in-flight `spawn_blocking` closure
            // finishes - including an uncancellable wasm compile from
            // startup plugin loading, an update check, etc. Everything that
            // matters is already persisted above, so there's nothing left
            // worth waiting for.
            std::process::exit(0);
        }

        // custom titlebar window controls
        Message::TitleBarDragStarted => iced::window::drag(app.main_window_id),
        Message::TitleBarMinimizePressed => iced::window::minimize(app.main_window_id, true),
        Message::TitleBarMaximizePressed => {
            let target = !app.is_window_maximized;
            app.is_window_maximized = target;
            Task::batch([
                iced::window::maximize(app.main_window_id, target),
                iced::window::is_maximized(app.main_window_id).map(Message::WindowIsMaximized),
            ])
        }
        Message::TitleBarClosePressed => update(app, Message::AppExit),
        Message::WindowIsMaximized(maximized) => {
            app.is_window_maximized = maximized;
            Task::none()
        }
        Message::CheckWindowMaximized(id) => {
            iced::window::is_maximized(id).map(Message::WindowIsMaximized)
        }
        Message::WindowResizeDrag(direction) => {
            if !app.is_window_maximized {
                iced::window::drag_resize(app.main_window_id, direction)
            } else {
                Task::none()
            }
        }
    }
}
