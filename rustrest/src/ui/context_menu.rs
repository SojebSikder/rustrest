use crate::app::Rustrest;
use crate::http_client::HttpMethod;
use crate::message::{Message, SidebarItemKey};
use crate::ui::menu::menu::{item_style, panel_style};
use crate::ui::script_editor::ScriptEditorEvent;
use crate::ui::tab::messages::{TabMessage, ValueField};
use crate::ui::tab::types::{FormDataRow, KeyValuePair};
use iced::widget::text_editor::{Action, Edit};
use iced::widget::{
    button, column, container, mouse_area, opaque, responsive, row, scrollable, text, text_editor,
};
use iced::{Element, Length};
use std::sync::Arc;

/// identifies an addressable field that belongs to the currently active tab.
#[derive(Debug, Clone, PartialEq)]
pub enum TabFieldTarget {
    Url,
    CustomMethod,
    AuthCustom,
    AuthJwtPayload,
    HeaderKey(usize),
    HeaderValue(usize),
    ParamKey(usize),
    ParamValue(usize),
    PathVariableValue(usize),
    CookieKey(usize),
    CookieValue(usize),
    UrlencodedKey(usize),
    UrlencodedValue(usize),
    FormDataKey(usize),
    FormDataValue(usize),
    BodyEditor,
    GraphQlQueryEditor,
    GraphQlVariablesEditor,
    PreRequestScriptEditor,
    PostResponseScriptEditor,
    /// read-only; only "Copy" is offered for this target.
    ResponseBodyEditor,
    /// read-only; a header/cookie key or value cell in the response pane.
    /// only "Copy" is offered for this target.
    ResponseField,
    /// the request's markdown docs editor
    DocsEditor,
    /// read-only; the request's rendered docs preview.
    DocsPreview,
}

impl TabFieldTarget {
    /// read-only fields never offer "Paste" in their context menu.
    fn is_read_only(&self) -> bool {
        matches!(
            self,
            TabFieldTarget::ResponseBodyEditor
                | TabFieldTarget::ResponseField
                | TabFieldTarget::DocsPreview
        )
    }
}

/// identifies any addressable text field in the app.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldTarget {
    Tab(TabFieldTarget),
    CollectionName(usize),
    FolderName {
        collection_id: usize,
        folder_path: Vec<String>,
    },
    WorkspaceName(usize),
    SidebarSearch,
    TabName(usize),
    EnvName(usize),
    EnvVarKey {
        env_idx: usize,
        var_idx: usize,
    },
    EnvVarValue {
        env_idx: usize,
        var_idx: usize,
    },
    CollectionVarKey {
        collection_id: usize,
        index: usize,
    },
    CollectionVarValue {
        collection_id: usize,
        index: usize,
    },
    SaveRequestName,
    CommitMessage,
    /// the active collection/folder tab's markdown docs editor
    DocsEditor,
    /// read-only; the active collection/folder tab's rendered docs.
    DocsPreview,
}

impl FieldTarget {
    /// read-only fields never offer "Paste" in their context menu.
    fn is_read_only(&self) -> bool {
        match self {
            FieldTarget::Tab(t) => t.is_read_only(),
            FieldTarget::DocsPreview => true,
            _ => false,
        }
    }
}

/// the live editor behind a docs editor target in the active tab.
fn docs_editor_content<'a>(
    app: &'a Rustrest,
    target: &FieldTarget,
) -> Option<&'a text_editor::Content> {
    let tab_state = app.tabs.get(app.active_tab_index)?;
    match target {
        FieldTarget::Tab(TabFieldTarget::DocsEditor) => Some(&tab_state.tab.docs.editor),
        FieldTarget::DocsEditor => match &tab_state.content {
            crate::app::WorkspaceContent::Folder(state)
            | crate::app::WorkspaceContent::CollectionRoot {
                docs: Some(state), ..
            } => Some(&state.doc.editor),
            _ => None,
        },
        _ => None,
    }
}

/// the message that applies `action` to a docs editor target, routed through
/// the editor's own handler so unsaved tracking stays in one place.
pub fn docs_editor_action(target: &FieldTarget, action: Action) -> Option<Message> {
    match target {
        FieldTarget::Tab(TabFieldTarget::DocsEditor) => {
            Some(Message::ActiveTabMessage(TabMessage::DocsAction(action)))
        }
        FieldTarget::DocsEditor => Some(Message::Docs(
            crate::ui::docs_view::DocsMessage::EditorAction(action),
        )),
        _ => None,
    }
}

pub enum ContextMenu {
    Collection(usize),
    Folder {
        col_id: usize,
        path: Vec<String>,
    },
    Request {
        col_id: usize,
        folder_path: Vec<String>,
        req_id: usize,
    },
    SavedResponse {
        col_id: usize,
        req_id: usize,
        index: usize,
    },
    /// the git panel's button: fetch/pull/push for a collection.
    GitActions(usize),
    /// a plain text field/editor; `current_value` is captured at the moment
    /// the menu was opened so "Copy" doesn't need to re-look up the field.
    TextField {
        target: FieldTarget,
        current_value: String,
    },
    /// right-clicked one of 2+ currently multi-selected sidebar rows; offers
    /// batch actions (e.g. delete) across the whole selection.
    MultiSelection(Vec<SidebarItemKey>),
    /// right-clicked a read-only text node inside a plugin panel (e.g. an AI
    /// agent chat message) - Copy only, no Paste
    PluginText(String),
    NewTab,
    /// the sidebar toolbar's "New" dropdown
    SidebarNew,
    /// the sidebar toolbar's "Import" dropdown
    SidebarImport,
}

/// wraps any widget with a right-click handler that opens the shared context menu.
///
/// this is the single reusable primitive every input field/text editor uses to
/// gain a Copy/Paste context menu
pub fn with_context_menu<'a, Message>(
    content: impl Into<Element<'a, Message>>,
    on_right_click: Message,
) -> Element<'a, Message>
where
    Message: Clone + 'a,
{
    mouse_area(content).on_right_press(on_right_click).into()
}

/// renders the floating Copy/Paste (or CRUD, for sidebar items) dropdown, positioned
/// at `app.overlays.context_menu_position`, if a context menu is currently open.
pub fn render_context_menu_overlay<'a>(app: &Rustrest) -> Option<Element<'a, Message>> {
    let context_menu = app.overlays.active_context_menu.as_ref()?;

    // suppress the panel while the targeted item is mid-rename, since its
    // row is showing a text input instead of the label the menu anchors to
    let is_editing = match context_menu {
        ContextMenu::Collection(id) => app.sidebar.editing_collection_id == Some(*id),
        ContextMenu::Folder { col_id, path } => {
            app.sidebar.editing_folder_collection_id == Some(*col_id)
                && app.sidebar.editing_folder_path == *path
        }
        ContextMenu::Request { col_id, req_id, .. } => {
            app.sidebar.editing_request_collection_id == Some(*col_id)
                && app.sidebar.editing_request_id == Some(*req_id)
        }
        ContextMenu::SavedResponse {
            col_id,
            req_id,
            index,
        } => app.sidebar.editing_saved_response == Some((*col_id, *req_id, *index)),
        ContextMenu::GitActions(_) => false,
        ContextMenu::TextField { .. } => false,
        ContextMenu::MultiSelection(_) => false,
        ContextMenu::PluginText(_) => false,
        ContextMenu::NewTab | ContextMenu::SidebarNew | ContextMenu::SidebarImport => false,
    };
    if is_editing {
        return None;
    }

    if let ContextMenu::MultiSelection(items) = context_menu {
        let count = items.len();
        let options = vec![(
            format!("Delete {count} Items"),
            Message::ContextMenuAction(Box::new(Message::BatchDeleteSelectedPressed)),
        )];
        return Some(position_dropdown(
            app.overlays.context_menu_position,
            options,
        ));
    }

    if let ContextMenu::SidebarImport = context_menu {
        // built-in importers, then one entry per plugin import format
        // (same list as File > Import)
        let mut options: Vec<(String, Message)> = vec![
            ("Collection File...".into(), Message::ImportCollectionPressed),
            ("Git Folder...".into(), Message::ImportGitCollectionPressed),
            ("cURL...".into(), Message::ShowCurlImportModal),
        ];
        for (plugin_id, format) in app.plugins.plugin_manager.import_formats() {
            options.push((
                format.title,
                Message::ImportCollectionViaPluginPressed(plugin_id, format.id, format.extensions),
            ));
        }
        let options = options
            .into_iter()
            .map(|(label, message)| (label, Message::ContextMenuAction(Box::new(message))))
            .collect();
        return Some(position_dropdown(
            app.overlays.context_menu_position,
            options,
        ));
    }

    let options: Vec<(&'a str, Message)> = match context_menu {
        ContextMenu::Collection(id) => {
            let col_id = *id;
            let is_git_backed = app.is_git_backed(col_id);
            let is_remote = app
                .collections
                .iter()
                .any(|c| c.id == col_id && c.remote_dir.is_some());

            let mut opts = vec![
                ("Rename", Message::RenameCollectionPressed(col_id)),
                (
                    "New Folder",
                    Message::AddFolderPressed {
                        collection_id: col_id,
                        parent_folder_path: Vec::new(),
                    },
                ),
                (
                    "New Request",
                    Message::AddRequestPressed {
                        collection_id: col_id,
                        parent_folder_path: Vec::new(),
                    },
                ),
                ("Save Collection", Message::SaveCollectionPressed(col_id)),
                (
                    "Save as git folder...",
                    Message::InitGitCollectionPressed(col_id),
                ),
            ];
            if is_git_backed {
                opts.push(("Commit changes...", Message::CommitChangesPressed(col_id)));
            }
            if app.cloud.linked.contains_key(&col_id) {
                opts.push(("Sync with Cloud", Message::CloudSync(col_id)));
            } else if let Some(server) = app.cloud.other_server.get(&col_id) {
                opts.push((
                    "Switch to Its Cloud Server",
                    Message::CloudServerPicked(server.clone()),
                ));
            } else {
                opts.push(("Upload to Cloud...", Message::OpenCloudUpload(col_id)));
            }
            opts.push(("Publish Docs...", Message::OpenDocsPublish(col_id)));
            opts.push(("Export As...", Message::ExportCollectionPressed(col_id)));
            if !app.plugins.plugin_manager.export_formats().is_empty() {
                opts.push((
                    "Export via Plugin...",
                    Message::ExportViaPluginPressed(col_id),
                ));
            }
            opts.push(("Duplicate", Message::DuplicateCollectionPressed(col_id)));
            opts.push(("Collapse All", Message::CollapseAllInCollection(col_id)));
            opts.push(("Expand All", Message::ExpandAllInCollection(col_id)));
            opts.push(("Delete", Message::DeleteCollectionPressed(col_id)));

            if app.cloud.linked.contains_key(&col_id) {
                opts.push((
                    "Delete from Cloud...",
                    Message::CloudDeleteCollectionPressed(col_id),
                ));
            }
            if is_remote {
                opts.push((
                    "Delete from Remote Host...",
                    Message::DeleteCollectionFromRemotePressed(col_id),
                ));
            }
            opts
        }
        ContextMenu::Folder { col_id, path } => {
            let collection_id = *col_id;
            vec![
                (
                    "Rename",
                    Message::RenameFolderPressed {
                        collection_id,
                        folder_path: path.clone(),
                    },
                ),
                (
                    "New Folder",
                    Message::AddFolderPressed {
                        collection_id,
                        parent_folder_path: path.clone(),
                    },
                ),
                (
                    "New Request",
                    Message::AddRequestPressed {
                        collection_id,
                        parent_folder_path: path.clone(),
                    },
                ),
                (
                    "Duplicate",
                    Message::DuplicateFolderPressed {
                        collection_id,
                        folder_path: path.clone(),
                    },
                ),
                (
                    "Delete",
                    Message::DeleteFolderPressed {
                        collection_id,
                        folder_path: path.clone(),
                    },
                ),
            ]
        }
        ContextMenu::Request {
            col_id,
            folder_path,
            req_id,
        } => vec![
            (
                "Rename",
                Message::RenameRequestPressed {
                    collection_id: *col_id,
                    request_id: *req_id,
                },
            ),
            (
                "Duplicate",
                Message::DuplicateRequestPressed {
                    collection_id: *col_id,
                    parent_folder_path: folder_path.clone(),
                    request_id: *req_id,
                },
            ),
            (
                "Delete",
                Message::DeleteRequestPressed {
                    collection_id: *col_id,
                    parent_folder_path: folder_path.clone(),
                    request_id: *req_id,
                },
            ),
        ],
        ContextMenu::SavedResponse {
            col_id,
            req_id,
            index,
        } => vec![
            (
                "Rename",
                Message::RenameSavedResponsePressed {
                    collection_id: *col_id,
                    request_id: *req_id,
                    index: *index,
                },
            ),
            (
                "Delete",
                Message::DeleteSavedResponsePressed {
                    collection_id: *col_id,
                    request_id: *req_id,
                    index: *index,
                },
            ),
        ],
        ContextMenu::GitActions(id) => {
            let col_id = *id;
            match app.git.git_remote_op_running.get(&col_id).copied() {
                Some(crate::collection::git_ops::GitRemoteOp::Fetch) => {
                    vec![("Fetching...", Message::GitStatusRequested(col_id))]
                }
                Some(crate::collection::git_ops::GitRemoteOp::Pull) => {
                    vec![("Pulling...", Message::GitStatusRequested(col_id))]
                }
                Some(crate::collection::git_ops::GitRemoteOp::Push) => {
                    vec![("Pushing...", Message::GitStatusRequested(col_id))]
                }
                None => vec![
                    ("Fetch", Message::GitFetchPressed(col_id)),
                    ("Pull", Message::GitPullPressed(col_id)),
                    ("Push", Message::GitPushPressed(col_id)),
                ],
            }
        }
        ContextMenu::TextField { target, .. } if docs_editor_content(app, target).is_some() => {
            let editor = docs_editor_content(app, target).expect("checked by the guard");
            let selection = editor.selection();
            let mut opts = Vec::new();
            if let Some(selected) = &selection {
                opts.push((
                    "Cut",
                    Message::CutFromField(target.clone(), selected.clone()),
                ));
            }
            opts.push((
                "Copy",
                Message::CopyToClipboard(selection.unwrap_or_else(|| editor.text())),
            ));
            opts.push(("Paste", Message::PasteIntoField(target.clone())));
            if let Some(select_all) = docs_editor_action(target, Action::SelectAll) {
                opts.push(("Select All", select_all));
            }
            opts
        }
        ContextMenu::TextField {
            target,
            current_value,
        } => {
            let mut opts = vec![("Copy", Message::CopyToClipboard(current_value.clone()))];
            if !target.is_read_only() {
                opts.push(("Paste", Message::PasteIntoField(target.clone())));
            }
            opts
        }
        ContextMenu::MultiSelection(_) => unreachable!("handled by the early return above"),
        ContextMenu::PluginText(text) => {
            vec![("Copy", Message::CopyToClipboard(text.clone()))]
        }
        ContextMenu::NewTab => vec![
            (
                "HTTP Request",
                Message::NewProtocolTabPressed(crate::app::NewTabProtocol::Http),
            ),
            (
                "WebSocket",
                Message::NewProtocolTabPressed(crate::app::NewTabProtocol::WebSocket),
            ),
            (
                "GraphQL",
                Message::NewProtocolTabPressed(crate::app::NewTabProtocol::GraphQl),
            ),
            (
                "gRPC",
                Message::NewProtocolTabPressed(crate::app::NewTabProtocol::Grpc),
            ),
        ],
        ContextMenu::SidebarNew => {
            let mut opts = vec![
                ("HTTP Request", Message::SidebarNewRequestPressed),
                ("Collection", Message::CreateNewCollectionPressed),
                ("Folder", Message::SidebarNewFolderPressed),
                (
                    "WebSocket",
                    Message::NewProtocolTabPressed(crate::app::NewTabProtocol::WebSocket),
                ),
                (
                    "GraphQL",
                    Message::NewProtocolTabPressed(crate::app::NewTabProtocol::GraphQl),
                ),
                (
                    "gRPC",
                    Message::NewProtocolTabPressed(crate::app::NewTabProtocol::Grpc),
                ),
                ("Environment", Message::CreateEnvironmentPressed),
                ("Workspace", Message::CreateWorkspacePressed),
                ("Terminal", Message::NewTerminalTabPressed),
            ];
            if app.collections.is_empty() {
                // "Folder" would have to invent a collection; keep it simple
                opts.retain(|(label, _)| *label != "Folder");
            }
            opts
        }
        ContextMenu::SidebarImport => unreachable!("handled by the early return above"),
    };

    // wrap every option so clicking it always closes the menu
    let options: Vec<(&'a str, Message)> = options
        .into_iter()
        .map(|(label, message)| (label, Message::ContextMenuAction(Box::new(message))))
        .collect();

    Some(position_dropdown(
        app.overlays.context_menu_position,
        options,
    ))
}

const DROPDOWN_WIDTH: f32 = 210.0;
const DROPDOWN_PANEL_PADDING: f32 = 6.0;
// approximate rendered height of one option row (13px text + 6px vertical padding on each side + line spacing)
// plus the 2px column spacing.
const DROPDOWN_ITEM_HEIGHT: f32 = 31.0;
const DROPDOWN_EDGE_MARGIN: f32 = 8.0;

/// floats the dropdown at `pos`, clamped so it never spills outside the
/// overlay bounds: it shifts left/up when near the right/bottom edge, and
/// becomes scrollable when the options don't fit in the available height.
fn position_dropdown<'a, S: Into<String> + Clone + 'a>(
    pos: iced::Point,
    options: Vec<(S, Message)>,
) -> Element<'a, Message> {
    responsive(move |size| {
        let count = options.len() as f32;
        let natural_height = count * DROPDOWN_ITEM_HEIGHT + DROPDOWN_PANEL_PADDING * 2.0;
        let max_height = (size.height - DROPDOWN_EDGE_MARGIN * 2.0).max(DROPDOWN_ITEM_HEIGHT);
        let height = natural_height.min(max_height);

        // spacer trick: pad down/right to the captured cursor position so the
        // panel appears to float at the click site instead of shifting layout.
        let top = if pos.y + height + DROPDOWN_EDGE_MARGIN <= size.height {
            pos.y
        } else {
            (size.height - height - DROPDOWN_EDGE_MARGIN).max(0.0)
        };
        let left = pos
            .x
            .min(size.width - DROPDOWN_WIDTH - DROPDOWN_EDGE_MARGIN)
            .max(0.0);

        let dropdown = render_dropdown(options.clone(), max_height);

        column![
            container(text("")).height(Length::Fixed(top)),
            row![
                container(text("")).width(Length::Fixed(left)),
                opaque(dropdown)
            ]
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    })
    .into()
}

fn render_dropdown<'a, S: Into<String>>(
    options: Vec<(S, Message)>,
    max_height: f32,
) -> Element<'a, Message> {
    let mut menu = column![].spacing(2);

    for (label, message) in options {
        menu = menu.push(
            button(text(label.into()).size(13))
                .on_press(message)
                .padding([6, 10])
                .style(item_style)
                .width(Length::Fill),
        );
    }

    let menu = scrollable(menu).direction(scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(4)
            .scroller_width(4)
            .spacing(2),
    ));

    container(menu)
        .padding(DROPDOWN_PANEL_PADDING)
        .width(Length::Fixed(DROPDOWN_WIDTH))
        .max_height(max_height)
        .style(panel_style)
        .into()
}

/// writes `text` into the field addressed by `target`, once a "Paste" action's
/// async clipboard read resolves. reuses the exact same update paths the
/// field's own `on_input` handler would take, so side effects (e.g. syncing
/// query params back into the URL) stay in one place.
pub fn apply_field_paste(app: &mut Rustrest, target: FieldTarget, text: String) {
    if let Some(message) =
        docs_editor_action(&target, Action::Edit(Edit::Paste(Arc::new(text.clone()))))
    {
        let _ = crate::app::update(app, message);
        return;
    }
    match target {
        FieldTarget::Tab(tab_target) => {
            let Some(tab_state) = app.tabs.get_mut(app.active_tab_index) else {
                return;
            };
            let tab = &mut tab_state.tab;

            match tab_target {
                TabFieldTarget::Url => tab.update(TabMessage::UrlChanged(text)),
                TabFieldTarget::CustomMethod => {
                    tab.update(TabMessage::MethodChanged(HttpMethod::Custom(text)))
                }
                TabFieldTarget::AuthCustom => tab.update(TabMessage::Auth(
                    crate::ui::tab::messages::AuthMessage::CustomRawAction(Action::Edit(
                        Edit::Paste(Arc::new(text)),
                    )),
                )),
                TabFieldTarget::AuthJwtPayload => tab.update(TabMessage::Auth(
                    crate::ui::tab::messages::AuthMessage::JwtPayloadAction(Action::Edit(
                        Edit::Paste(Arc::new(text)),
                    )),
                )),

                TabFieldTarget::HeaderKey(idx) => {
                    if let Some(updated) = kv_key_paste(&tab.request_headers, idx, text) {
                        tab.update(TabMessage::HeaderRowChanged(idx, updated));
                    }
                }
                TabFieldTarget::HeaderValue(idx) => tab.update(TabMessage::ValueEditorAction(
                    ValueField::Header,
                    idx,
                    Action::Edit(Edit::Paste(Arc::new(text))),
                )),
                TabFieldTarget::ParamKey(idx) => {
                    if let Some(updated) = kv_key_paste(&tab.request_params, idx, text) {
                        tab.update(TabMessage::ParamRowChanged(idx, updated));
                    }
                }
                TabFieldTarget::ParamValue(idx) => tab.update(TabMessage::ValueEditorAction(
                    ValueField::Param,
                    idx,
                    Action::Edit(Edit::Paste(Arc::new(text))),
                )),
                TabFieldTarget::PathVariableValue(idx) => {
                    tab.update(TabMessage::ValueEditorAction(
                        ValueField::PathVariable,
                        idx,
                        Action::Edit(Edit::Paste(Arc::new(text))),
                    ))
                }
                TabFieldTarget::CookieKey(idx) => {
                    if let Some(updated) = kv_key_paste(&tab.request_cookies, idx, text) {
                        tab.update(TabMessage::CookieRowChanged(idx, updated));
                    }
                }
                TabFieldTarget::CookieValue(idx) => tab.update(TabMessage::ValueEditorAction(
                    ValueField::Cookie,
                    idx,
                    Action::Edit(Edit::Paste(Arc::new(text))),
                )),
                TabFieldTarget::UrlencodedKey(idx) => {
                    if let Some(updated) = kv_key_paste(&tab.body_urlencoded, idx, text) {
                        tab.update(TabMessage::UrlencodedRowChanged(idx, updated));
                    }
                }
                TabFieldTarget::UrlencodedValue(idx) => tab.update(TabMessage::ValueEditorAction(
                    ValueField::Urlencoded,
                    idx,
                    Action::Edit(Edit::Paste(Arc::new(text))),
                )),
                TabFieldTarget::FormDataKey(idx) => {
                    if let Some(row) = tab.body_form_data.get(idx) {
                        let updated = FormDataRow {
                            key: text,
                            ..row.clone()
                        };
                        tab.update(TabMessage::FormDataRowChanged(idx, updated));
                    }
                }
                TabFieldTarget::FormDataValue(idx) => tab.update(TabMessage::ValueEditorAction(
                    ValueField::FormData,
                    idx,
                    Action::Edit(Edit::Paste(Arc::new(text))),
                )),

                TabFieldTarget::BodyEditor => tab.update(TabMessage::BodyChanged(Action::Edit(
                    Edit::Paste(Arc::new(text)),
                ))),
                TabFieldTarget::GraphQlQueryEditor => tab.update(TabMessage::GraphQlQueryAction(
                    Action::Edit(Edit::Paste(Arc::new(text))),
                )),
                TabFieldTarget::GraphQlVariablesEditor => tab.update(
                    TabMessage::GraphQlVariablesAction(Action::Edit(Edit::Paste(Arc::new(text)))),
                ),
                TabFieldTarget::PreRequestScriptEditor => {
                    tab.update(TabMessage::PreRequestScriptChanged(
                        ScriptEditorEvent::Action(Action::Edit(Edit::Paste(Arc::new(text)))),
                    ))
                }
                TabFieldTarget::PostResponseScriptEditor => {
                    tab.update(TabMessage::PostResponseScriptChanged(
                        ScriptEditorEvent::Action(Action::Edit(Edit::Paste(Arc::new(text)))),
                    ))
                }
                TabFieldTarget::ResponseBodyEditor
                | TabFieldTarget::ResponseField
                | TabFieldTarget::DocsPreview => {
                    // read-only; the menu never offers "Paste" for this target
                }
                // routed through `docs_editor_action` above
                TabFieldTarget::DocsEditor => {}
            }
        }

        FieldTarget::CollectionName(col_id) => {
            let _ = crate::app::update(app, Message::CollectionNameChanged(col_id, text));
        }
        FieldTarget::FolderName {
            collection_id,
            folder_path,
        } => {
            let _ = crate::app::update(
                app,
                Message::FolderNameChanged {
                    collection_id,
                    folder_path,
                    new_name: text,
                },
            );
        }
        FieldTarget::WorkspaceName(id) => {
            let _ = crate::app::update(app, Message::WorkspaceNameChanged(id, text));
        }
        FieldTarget::SidebarSearch => {
            let _ = crate::app::update(app, Message::SidebarSearchChanged(text));
        }
        FieldTarget::TabName(idx) => {
            let _ = crate::app::update(app, Message::TabNameChanged(idx, text));
        }
        FieldTarget::SaveRequestName => {
            let _ = crate::app::update(app, Message::SaveRequestNameChanged(text));
        }
        FieldTarget::CommitMessage => {
            let _ = crate::app::update(
                app,
                Message::CommitMessageChanged(Action::Edit(Edit::Paste(Arc::new(text)))),
            );
        }
        FieldTarget::EnvName(idx) => {
            let _ = crate::app::update(app, Message::EnvNameChanged(idx, text));
        }
        FieldTarget::EnvVarKey { env_idx, var_idx } => {
            let _ = crate::app::update(
                app,
                Message::EnvVariableKeyChanged {
                    env_idx,
                    var_idx,
                    key: text,
                },
            );
        }
        FieldTarget::EnvVarValue { env_idx, var_idx } => {
            let _ = crate::app::update(
                app,
                Message::EnvVariableValueEditorAction {
                    env_idx,
                    var_idx,
                    action: Action::Edit(Edit::Paste(Arc::new(text))),
                },
            );
        }
        FieldTarget::CollectionVarKey {
            collection_id,
            index,
        } => {
            let current_value = collection_var_value(app, collection_id, index);
            let _ = crate::app::update(
                app,
                Message::CollectionVariableChanged {
                    collection_id,
                    index,
                    key: text,
                    value: current_value,
                },
            );
        }
        // routed through `docs_editor_action` above / read-only
        FieldTarget::DocsEditor | FieldTarget::DocsPreview => {}
        FieldTarget::CollectionVarValue {
            collection_id,
            index,
        } => {
            let current_key = collection_var_key(app, collection_id, index);
            let _ = crate::app::update(
                app,
                Message::CollectionVariableChanged {
                    collection_id,
                    index,
                    key: current_key,
                    value: text,
                },
            );
        }
    }
}

fn collection_var_value(app: &Rustrest, collection_id: usize, index: usize) -> String {
    app.collections
        .iter()
        .find(|c| c.id == collection_id)
        .and_then(|c| c.variable.as_ref())
        .and_then(|vars| vars.get(index))
        .map(|var| match &var.value {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(other) => other.to_string().trim_matches('"').to_string(),
            None => String::new(),
        })
        .unwrap_or_default()
}

fn collection_var_key(app: &Rustrest, collection_id: usize, index: usize) -> String {
    app.collections
        .iter()
        .find(|c| c.id == collection_id)
        .and_then(|c| c.variable.as_ref())
        .and_then(|vars| vars.get(index))
        .map(|var| var.key.clone())
        .unwrap_or_default()
}

fn kv_key_paste(pairs: &[KeyValuePair], idx: usize, text: String) -> Option<KeyValuePair> {
    pairs.get(idx).map(|row| KeyValuePair {
        is_active: row.is_active,
        key: text,
        value: row.value.clone(),
    })
}
