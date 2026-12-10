use crate::app::{CollectionSubTab, NewTabProtocol};
use crate::collection::collection::{PostmanCollection, PostmanRequestNode};
use crate::collection::git_ops::{GitRemoteOp, GitStatusSnapshot};
use crate::http_client::HttpResponse;
use crate::plugin_gallery::GalleryEntry;
use crate::ui::command_palette::AppCommand;
use crate::ui::confirm_dialog::ConfirmDialogState;
use crate::ui::context_menu::FieldTarget;
use crate::ui::menu::menu::DropdownMessage;
use crate::ui::menu::menu_message::MenuMessage;
use crate::ui::remote::RemoteAuthKind;
use crate::ui::tab::TabMessage;
use crate::ui::toast::toast::ToastStatus;
use crate::updater::UpdateInfo;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeKind {
    Sidebar,
    RequestPane,
    ConsolePanel,
    RightPanel,
    MultilineField(MultilineFieldKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MultilineFieldKind {
    Auth(usize),
    AuthJwtPayload(usize),
    RawBody(usize),
    GraphQlQuery(usize),
    GraphQlVariables(usize),
    GrpcRequestJson(usize),
    CommitMessage,
    EnvVarValue {
        env_idx: usize,
        var_idx: usize,
    },
    KvValue {
        tab_id: usize,
        field: KvValueField,
        row: usize,
    },
    FormDataValue {
        tab_id: usize,
        row: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KvValueField {
    Param,
    PathVariable,
    Header,
    Cookie,
    Urlencoded,
}

/// identifies the sidebar item currently being dragged.
#[derive(Debug, Clone)]
pub enum SidebarDragItem {
    Request {
        collection_id: usize,
        parent_path: Vec<String>,
        request_id: usize,
    },
    Folder {
        collection_id: usize,
        path: Vec<String>,
    },
}

/// identifies a single collection/folder/request row in the sidebar, used to
/// track the current multi-selection (Ctrl/Cmd-click toggle, Shift-click range).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SidebarItemKey {
    Collection(usize),
    Folder {
        collection_id: usize,
        path: Vec<String>,
    },
    Request {
        collection_id: usize,
        parent_path: Vec<String>,
        request_id: usize,
    },
}

impl SidebarItemKey {
    pub fn from_drag_item(item: &SidebarDragItem) -> Self {
        match item {
            SidebarDragItem::Request {
                collection_id,
                parent_path,
                request_id,
            } => SidebarItemKey::Request {
                collection_id: *collection_id,
                parent_path: parent_path.clone(),
                request_id: *request_id,
            },
            SidebarDragItem::Folder {
                collection_id,
                path,
            } => SidebarItemKey::Folder {
                collection_id: *collection_id,
                path: path.clone(),
            },
        }
    }

    /// folders and requests can be dragged/moved; a whole collection can't.
    pub fn as_drag_item(&self) -> Option<SidebarDragItem> {
        match self {
            SidebarItemKey::Folder {
                collection_id,
                path,
            } => Some(SidebarDragItem::Folder {
                collection_id: *collection_id,
                path: path.clone(),
            }),
            SidebarItemKey::Request {
                collection_id,
                parent_path,
                request_id,
            } => Some(SidebarDragItem::Request {
                collection_id: *collection_id,
                parent_path: parent_path.clone(),
                request_id: *request_id,
            }),
            SidebarItemKey::Collection(_) => None,
        }
    }
}

/// identifies where a dragged sidebar item was dropped.
#[derive(Debug, Clone)]
pub enum SidebarDropTarget {
    /// dropped onto a folder header - moves the item into that folder.
    Folder {
        collection_id: usize,
        folder_path: Vec<String>,
    },
    /// dropped onto a collection header - moves the item to that collection's root.
    CollectionRoot(usize),
    /// dropped onto a request row - slots the item in right before that sibling.
    Request {
        collection_id: usize,
        parent_path: Vec<String>,
        request_id: usize,
    },
}

#[derive(Debug, Clone)]
pub enum Message {
    /// wraps a context menu option's message so pressing it always closes
    /// the menu, whether or not the action itself does so.
    ContextMenuAction(Box<Message>),
    NewTabPressed,
    NewTerminalTabPressed,
    /// widget -> app: write encoded key bytes to a terminal's PTY.
    TerminalInput(u64, Vec<u8>),
    /// widget -> app: the terminal widget was resized to this cell grid.
    TerminalResized(u64, usize, usize, u16, u16),
    /// PTY subscription -> app: a session needs a redraw, or has exited.
    TerminalNotice(u64, rustrest_terminal::TerminalNotice),
    SidebarCollectionRootClicked(usize),
    CloseTabPressed(usize),
    ActiveTabMessage(TabMessage),
    SendPressed,
    ResponseReceived(usize, Result<HttpResponse, String>),
    TabNameDoubleClick(usize),
    TabNameChanged(usize, String),
    TabNameSave(usize),
    TabRenameBlur,
    TabRenameInputHover(bool),
    ImportCollectionPressed,
    ExportCollectionPressed(usize),

    CollectionLoaded(Option<std::path::PathBuf>, String),
    SaveCollectionPressed(usize),
    CollectionFirstSaved(usize, std::path::PathBuf),

    /// the active workspace's collections finished loading on a background
    /// thread after startup (the window is already showing by this point).
    StartupWorkspaceLoaded(Vec<Result<PostmanCollection, String>>),
    /// installed plugins finished discovering/compiling on a background
    /// thread after startup; instantiating them is still done on the main
    /// thread (cheap, in-memory linking) by the handler.
    StartupPluginsLoaded(Vec<rustrest_plugin_host::PreparedPlugin>),

    SidebarRequestClicked {
        req_node: PostmanRequestNode,
        collection_id: usize,
        parent_path: Vec<String>,
    },

    // saved response ("example") sidebar actions
    SidebarSavedResponseClicked {
        req_node: PostmanRequestNode,
        collection_id: usize,
        index: usize,
    },
    ShowSavedResponseContextMenu {
        collection_id: usize,
        request_id: usize,
        index: usize,
    },
    RenameSavedResponsePressed {
        collection_id: usize,
        request_id: usize,
        index: usize,
    },
    SavedResponseNameChanged {
        collection_id: usize,
        request_id: usize,
        index: usize,
        new_name: String,
    },
    SaveSavedResponseNamePressed,
    DeleteSavedResponsePressed {
        collection_id: usize,
        request_id: usize,
        index: usize,
    },

    // sidebar drag-and-drop (reorder / move requests & folders)
    SidebarDragStarted(SidebarDragItem),
    SidebarDropped(SidebarDropTarget),

    // sidebar multi-select (Ctrl/Cmd-click toggle, Shift-click range) + batch ops
    SidebarItemToggleSelect(SidebarItemKey),
    SidebarItemRangeSelect(SidebarItemKey),
    /// the sidebar row the cursor is currently over, for hover highlighting
    SidebarItemHovered(Option<SidebarItemKey>),
    ClearSidebarSelection,
    /// any left mouse press; clears the sidebar selection unless it landed on a row
    SidebarOutsidePress,
    /// sidebar collection search box text changed (empty clears the filter)
    SidebarSearchChanged(String),
    /// focuses the sidebar search box (Ctrl/Cmd+F)
    SidebarSearchFocus,
    BatchDeleteSelectedPressed,
    BatchDeleteConfirmed,
    ModifiersChanged(iced::keyboard::Modifiers),

    // sidebar collapse/expand
    ToggleCollectionCollapsed(usize),
    /// collapses / expands a collection and every folder in it
    CollapseAllInCollection(usize),
    ExpandAllInCollection(usize),
    ToggleFolderCollapsed {
        collection_id: usize,
        folder_path: Vec<String>,
    },

    // tab bar drag-to-reorder
    TabDragStarted(usize),
    TabDragEntered(usize),
    TabDragEnded,

    // environment Actions
    EditEnvironmentPressed(usize),
    CloseEnvEditorPressed,
    /// index into the environments, None = no environment
    EnvSelected(Option<usize>),
    CreateEnvironmentPressed,
    DeleteEnvironmentPressed(usize),
    AddEnvVariablePressed(usize),
    DeleteEnvVariablePressed {
        env_idx: usize,
        var_idx: usize,
    },
    EnvVariableKeyChanged {
        env_idx: usize,
        var_idx: usize,
        key: String,
    },
    EnvVariableValueEditorAction {
        env_idx: usize,
        var_idx: usize,
        action: iced::widget::text_editor::Action,
    },
    EnvVariableToggled {
        env_idx: usize,
        var_idx: usize,
        is_active: bool,
    },
    /// whether the variable's value syncs to the cloud (false = stays local)
    EnvVariableSyncToggled {
        env_idx: usize,
        var_idx: usize,
        sync: bool,
    },
    /// opens the cloud modal to upload this environment
    OpenCloudEnvUpload(usize),
    /// stops syncing the environment, keeping it as a local one
    CloudUnlinkEnvironment(usize),

    RenameEnvironmentPressed(usize),
    EnvNameChanged(usize, String),
    SaveEnvNamePressed(usize),

    // workspace actions
    WorkspaceSelected(String),
    CreateWorkspacePressed,
    DeleteWorkspacePressed(usize),
    RenameWorkspacePressed(usize),
    WorkspaceNameChanged(usize, String),
    SaveWorkspaceNamePressed(usize),

    // collection viewer actions
    CollectionSubTabSelected(CollectionSubTab),
    /// an edit in a collection root tab's Authorization sub-tab
    CollectionAuth(usize, crate::ui::tab::messages::AuthMessage),
    CollectionScriptTabChanged(usize, crate::ui::tab::types::ScriptTab),
    CollectionScriptAction(
        usize,
        crate::ui::tab::types::ScriptTab,
        crate::ui::script_editor::ScriptEditorEvent,
    ),
    CollectionVariableChanged {
        collection_id: usize,
        index: usize,
        key: String,
        value: String,
    },
    CollectionVariableToggled {
        collection_id: usize,
        index: usize,
        is_active: bool,
    },
    AddCollectionVariablePressed(usize),
    DeleteCollectionVariablePressed(usize, usize),

    // collection CRUD actions
    CreateNewCollectionPressed,
    DeleteCollectionPressed(usize),
    DeleteCollectionConfirmed(usize),
    DuplicateCollectionPressed(usize),

    // folder CRUD actions
    AddFolderPressed {
        collection_id: usize,
        parent_folder_path: Vec<String>,
    },
    DeleteFolderPressed {
        collection_id: usize,
        folder_path: Vec<String>,
    },
    DuplicateFolderPressed {
        collection_id: usize,
        folder_path: Vec<String>,
    },

    AddRequestPressed {
        collection_id: usize,
        parent_folder_path: Vec<String>,
    },

    DeleteRequestPressed {
        collection_id: usize,
        request_id: usize,
        parent_folder_path: Vec<String>,
    },
    DuplicateRequestPressed {
        collection_id: usize,
        request_id: usize,
        parent_folder_path: Vec<String>,
    },

    // request rename actions
    RenameRequestPressed {
        collection_id: usize,
        request_id: usize,
    },
    RequestNameChanged {
        collection_id: usize,
        request_id: usize,
        new_name: String,
    },
    SaveRequestNamePressed {
        collection_id: usize,
        request_id: usize,
    },

    // sidebar collapse/expand of a request's saved-responses list
    ToggleSavedResponsesCollapsed(usize),

    // collection Rename Actions
    RenameCollectionPressed(usize),       // trigger edit mode
    CollectionNameChanged(usize, String), // inline text change
    SaveCollectionNamePressed(usize),

    // folder Rename Actions
    RenameFolderPressed {
        collection_id: usize,
        folder_path: Vec<String>, // current path to target folder
    },
    FolderNameChanged {
        collection_id: usize,
        folder_path: Vec<String>,
        new_name: String,
    },
    SaveFolderNamePressed {
        collection_id: usize,
        folder_path: Vec<String>,
    },

    // save request model action
    SaveRequestPressed(usize), // tab index, opens the chooser
    SaveRequestModalCollectionSelected(usize), // pick target collection
    SaveRequestModalFolderSelected(Vec<String>), // pick target folder (optional)
    SaveRequestNameChanged(String),
    SaveRequestConfirmed,
    CloseSaveRequestModal,

    // response timing modal
    CloseResponseTimingModal,

    // "Generate Code" modal for the active request
    ShowCodegenModal,
    Codegen(crate::ui::codegen_modal::CodegenMessage),

    // "Import cURL" modal
    ShowCurlImportModal,
    CurlImport(crate::ui::curl_import_modal::CurlImportMessage),
    /// opens the "Publish Docs" modal for a collection
    OpenDocsPublish(usize),
    DocsPublish(crate::ui::docs_publish::DocsPublishMessage),

    // Help > About modal
    ShowAboutModal,
    CloseAboutModal,
    AboutModalAction(iced::widget::text_editor::Action),

    // Help > View Release Notes tab
    ViewReleaseNotes,
    ReleaseNotesLoaded(Result<String, String>),
    ReleaseNotesLinkClicked(String),

    // Help menu links and welcome tab
    FileBugReport,
    RequestFeature,
    OpenDocumentation,
    OpenRepository,
    ViewLicense,
    ShowWelcome,

    //
    ShowCollectionContextMenu(usize),
    ShowGitActionsMenu(usize),
    ShowFolderContextMenu {
        collection_id: usize,
        folder_path: Vec<String>,
    },
    ShowRequestContextMenu {
        collection_id: usize,
        folder_path: Vec<String>,
        request_id: usize,
    },
    CloseContextMenu,
    CursorMoved(iced::Point),

    // reusable text field context menu (Copy/Paste)
    ShowTextFieldContextMenu(FieldTarget, String),
    /// Copy-only context menu for read-only plugin-panel text
    ShowPluginTextContextMenu(String),
    CopyToClipboard(String),
    PasteIntoField(FieldTarget),
    /// copies the given selection and deletes it from the field
    CutFromField(FieldTarget, String),
    TextFieldPasteResolved(FieldTarget, Option<String>),

    MenuInteraction(DropdownMessage<MenuMessage>),
    SaveActiveRequestShortcut,
    CloseActiveTabShortcut,

    // panel resizing
    ResizeDragStarted(ResizeKind),
    ResizeDragEnded,

    // console panel
    ToggleConsolePanel,
    ClearConsoleLogs,

    // git
    InitGitCollectionPressed(usize), // "Save as git folder" on a collection
    GitCollectionDirChosen(usize, Option<std::path::PathBuf>),
    ImportGitCollectionPressed,
    GitCollectionLoaded(
        Option<std::path::PathBuf>,
        Result<PostmanCollection, String>,
    ),
    /// an import target an already-open collection's storage_dir; user must
    /// confirm before we discard in-memory state and reload from disk.
    ReplaceCollectionConfirmed(usize, Box<PostmanCollection>),
    /// local collection files/folders changed on disk (from the file watcher)
    CollectionFilesChanged(Vec<std::path::PathBuf>),
    /// a collection re-read from disk after `CollectionFilesChanged`
    CollectionDiskLoaded(usize, Result<Box<PostmanCollection>, String>),

    // git status/diff panel (collection root "Git" sub-tab)
    GitStatusRequested(usize),
    GitStatusLoaded(usize, Result<GitStatusSnapshot, String>),
    GitDiffRequested(usize, std::path::PathBuf),
    GitDiffLoaded(usize, std::path::PathBuf, Result<String, String>),

    // git remote sync (push/pull/fetch)
    GitPushPressed(usize),
    GitPullPressed(usize),
    GitFetchPressed(usize),
    GitRemoteOpResult(usize, GitRemoteOp, Result<String, String>),

    // commit modal
    CommitChangesPressed(usize),
    CommitStatusLoaded(usize, String, GitStatusSnapshot),
    CommitMessageChanged(iced::widget::text_editor::Action),
    CommitConfirmed,
    CommitCancelled,
    CommitResult(usize, Result<(), String>),

    // generic reusable confirm dialog
    ShowConfirmDialog(ConfirmDialogState),
    ConfirmDialogAccepted,
    ConfirmDialogCancelled,
    // end git

    // temporary data stores
    AutosaveTick,
    // advances the loading-spinner animation frame; only subscribed to while
    // `Rustrest::any_spinner_active()` is true.
    SpinnerTick,

    ShowToast(String, ToastStatus),
    DismissToast(usize),
    ToastActionPressed(usize),

    // self update
    CheckForUpdate,
    CheckForUpdateSilently,
    UpdateCheckResult(Result<Option<UpdateInfo>, String>),
    SilentUpdateCheckResult(Result<Option<UpdateInfo>, String>),
    InstallUpdate,
    UpdateInstallProgress(crate::updater::UpdateProgress),
    UpdateInstallResult(Result<String, String>),
    /// relaunch the (freshly updated) executable and exit this process
    RestartApp,

    // remote development (SSH) - inline "add host" form
    RemoteProfileNameChanged(String),
    RemoteProfileHostChanged(String),
    RemoteProfilePortChanged(String),
    RemoteProfileUsernameChanged(String),
    RemoteProfileAuthKindChanged(RemoteAuthKind),
    RemoteProfileKeyPathChanged(String),
    RemoteAddProfilePressed,
    RemoteDeleteProfilePressed(usize), // profile id

    // remote development (SSH) - connecting
    RemoteConnectPressed(usize), // profile id
    RemoteConnectSecretChanged(String),
    RemoteConnectConfirmed,
    RemoteConnectCancelled,
    RemoteConnected(usize, Result<Arc<rustrest_remote::RemoteSession>, String>), // profile id
    RemoteDisconnectPressed(usize),                                              // profile id

    // remote development (SSH) - terminal
    RemoteOpenTerminalPressed(usize), // profile id
    /// a `ShellChannel` isn't `Clone`, but `Message` derives it; the
    /// mutex-guarded option is a take-once box so this variant can still be
    /// constructed once and handled once, same as any other message.
    RemoteShellReady(
        usize,
        Result<Arc<std::sync::Mutex<Option<rustrest_remote::ShellChannel>>>, String>,
    ),

    // remote development (SSH) - file explorer
    RemoteExplorerToggled(usize), // profile id
    RemoteExplorerPathChanged(usize, String),
    RemoteExplorerGoPressed(usize),
    RemoteDirListingLoaded(
        usize,
        String,
        Result<Vec<rustrest_remote::RemoteEntry>, String>,
    ),
    RemoteEntryClicked(usize, String), // profile id, absolute path
    RemoteFileLoaded(usize, String, Result<Vec<u8>, String>), // profile id, path, bytes

    // remote development (SSH) - remote collections
    /// import an existing remote directory (in the dir-collection format) as
    /// a collection. profile id, absolute remote path.
    RemoteImportDirAsCollectionPressed(usize, String),
    RemoteCollectionImported(usize, String, Result<Box<PostmanCollection>, String>), // profile id, root path, result
    /// (re)loads a remote-backed collection already in `app.collections`
    /// (e.g. right after connecting). collection id, result.
    RemoteCollectionLoaded(usize, Result<Box<PostmanCollection>, String>),
    /// asks before deleting a remote-backed collection's folder on the host
    DeleteCollectionFromRemotePressed(usize),
    DeleteCollectionFromRemoteConfirmed(usize),
    RemoteCollectionDeleted(usize, Result<(), String>),
    RemoteNewCollectionNameChanged(usize, String), // profile id, name
    RemoteNewCollectionPressed(usize),             // profile id

    // remote development (SSH) - open remote file tab
    RemoteFileContentChanged(usize, iced::widget::text_editor::Action), // tab id
    RemoteFileSavePressed(usize),                                       // tab id
    RemoteFileSaved(usize, Result<(), String>),                         // tab id

    // command palette (Ctrl+Shift+P)
    ToggleCommandPalette,
    CommandPaletteQueryChanged(String),
    CommandPaletteMoveSelection(i32),
    CommandPaletteConfirm,
    CommandPaletteClosed,
    CommandPaletteItemClicked(AppCommand),

    // remote development (SSH) - configuration modal
    OpenRemoteConfig,
    CloseRemoteConfigPressed,

    // Rustrest Cloud
    OpenCloudModal,
    /// opens the cloud modal to upload this collection
    OpenCloudUpload(usize),
    CloseCloudModal,
    /// switch to a server from the list
    CloudServerPicked(String),
    /// open or close the "Add server" form
    CloudAddServerToggled(bool),
    CloudNewServerUrlChanged(String),
    CloudNewServerNameChanged(String),
    CloudAddServer,
    /// remove a server (and its kept sign-in) from the list
    CloudForgetServer(String),
    CloudNameChanged(String),
    CloudEmailChanged(String),
    CloudPasswordChanged(String),
    CloudToggleSignUp,
    CloudSubmitAuth,
    CloudSignedIn(Result<Box<(rustrest_cloud::CloudClient, String)>, String>),
    /// signed up. the server emailed a confirmation link (message to show)
    CloudVerifyEmailSent(String),
    CloudSignOut,
    /// the realtime socket connected (true) or couldn't reach the server (false)
    CloudConnectionChanged(bool),
    /// the server rejected the refresh token
    CloudSessionExpired,
    CloudTeamsLoaded(Result<Vec<rustrest_cloud::wire::Team>, String>),
    CloudTeamSelected(String),
    CloudCollectionsLoaded(Result<Vec<rustrest_cloud::wire::CloudCollection>, String>),
    CloudNewTeamNameChanged(String),
    CloudCreateTeam,
    CloudTeamCreated(Result<rustrest_cloud::wire::Team, String>),
    CloudInviteEmailChanged(String),
    CloudInvite,
    CloudInvited(Result<String, String>),
    CloudInviteRoleChanged(rustrest_cloud::wire::Role),
    /// opens the inline rename field for the selected team
    CloudStartRenameTeam,
    CloudRenameTeamChanged(String),
    CloudSubmitRenameTeam,
    CloudCancelRenameTeam,
    /// first press arms the confirmation, second press deletes
    CloudDeleteTeam,
    CloudCancelDeleteTeam,
    /// Ok carries the toast to show
    CloudTeamUpdated(Result<String, String>),
    CloudMembersLoaded(
        String,
        Result<Vec<rustrest_cloud::wire::TeamMember>, String>,
    ),
    /// (user id, new role)
    CloudSetMemberRole(String, rustrest_cloud::wire::Role),
    /// first press arms the confirmation, second press removes
    CloudRemoveMember(String),
    CloudCancelRemoveMember,
    /// Ok carries the toast to show
    CloudMembersChanged(Result<String, String>),
    /// (cloud collection id, destination team id), picks the target to confirm
    CloudMoveTargetPicked(String, String),
    CloudCancelMove,
    CloudConfirmMove,
    CloudCollectionMoved(Result<rustrest_cloud::wire::CloudCollection, String>),
    CloudUpload,
    CloudUploaded(usize, Result<Box<rustrest_cloud::SyncState>, String>),
    /// cloud collection id
    CloudOpenCollection(String),
    CloudDownloaded(Result<Box<(PostmanCollection, rustrest_cloud::SyncState)>, String>),
    /// app collection id; a no-op for collections that aren't cloud-backed
    CloudSync(usize),
    CloudSyncAll,
    CloudPulled(
        usize,
        Result<Box<rustrest_cloud::wire::ChangeSet>, rustrest_cloud::CloudError>,
    ),
    CloudPushed(
        usize,
        Box<(
            rustrest_cloud::sync::PushPlan,
            rustrest_cloud::sync::PushOutcome,
        )>,
    ),
    /// cloud collection id, its new change seq
    CloudRealtimeChanged(String, i64),
    /// asks before deleting a synced collection from the cloud
    CloudDeleteCollectionPressed(usize),
    CloudDeleteCollectionConfirmed(usize),
    CloudCollectionDeleted(usize, Result<(), String>),
    /// cloud collection id
    CloudRealtimeDeleted(String),
    /// app collection id, item uid (None = the collection settings)
    CloudResolve(usize, Option<String>, rustrest_cloud::Resolution),
    /// team id, its environments
    CloudEnvironmentsLoaded(
        String,
        Result<Vec<rustrest_cloud::wire::CloudEnvironment>, String>,
    ),
    CloudUploadEnvironment,
    /// cloud environment id
    CloudOpenEnvironment(String),
    /// cloud environment id; the first press only asks for confirmation
    CloudDeleteEnvironment(String),
    CloudCancelDeleteEnvironment,
    /// cloud environment id, toast
    CloudEnvironmentDeleted(String, Result<String, String>),
    /// team id: sync its linked environments
    CloudEnvSync(String),
    CloudEnvSynced(
        String,
        Result<
            Vec<(
                rustrest_cloud::env_sync::EnvJob,
                rustrest_cloud::env_sync::EnvOutcome,
            )>,
            rustrest_cloud::CloudError,
        >,
    ),
    /// team id, environment id, its new rev
    CloudRealtimeEnvChanged(String, String, i64),
    /// team id, environment id (None = every environment of the team)
    CloudRealtimeEnvDeleted(String, Option<String>),
    // Rustrest Cloud notification center
    ToggleNotificationCenter,
    CloseNotificationCenter,
    /// refetch the inbox, e.g. after the realtime socket (re)connects
    CloudNotificationsRefresh,
    CloudNotificationsLoaded(Result<rustrest_cloud::wire::NotificationPage, String>),
    CloudNotificationReceived(Box<rustrest_cloud::wire::Notification>),
    /// a notification row was clicked
    CloudNotificationPressed(String),
    /// notification id, accept (true) or decline
    CloudRespondInvite(String, bool),
    /// notification id, accepted, the team's name
    CloudInviteResponded(String, bool, Result<String, String>),
    CloudMarkNotificationRead(String),
    CloudMarkAllNotificationsRead,
    CloudDismissNotification(String),
    CloudClearNotifications,
    /// result of a read/delete sent to the server
    CloudNotificationsSynced(Result<(), String>),
    WindowCloseRequested(iced::window::Id),

    // native plugins (wasm)
    /// plugin_id, command_id - dispatched from the command palette or menu.
    PluginCommand(String, String),
    /// plugin_id, panel_id, event - a widget interaction inside an open
    /// plugin panel tab.
    PluginPanelEvent(String, String, rustrest_plugin_host::UiEvent),
    /// opens (or focuses) a tab for the given plugin's sidebar panel.
    OpenPluginPanel(String, String),
    /// opens (or focuses) the "Manage Plugins" tab.
    OpenPluginManagerPressed,
    TogglePluginEnabled(String, bool),
    /// opens a folder dialog to pick a local plugin directory (containing
    /// `plugin.toml` + `plugin.wasm`) to install.
    InstallPluginPressed,
    /// the folder picked by `InstallPluginPressed` (or `None` if cancelled).
    PluginInstallFolderPicked(Option<std::path::PathBuf>),
    /// background thread finished compiling the picked plugin's wasm (none for a theme-only extension)
    /// and copying it into the plugins directory (or failed)
    PluginInstallPrepared(
        Result<
            (
                String,
                rustrest_plugin_host::PluginManifest,
                Option<rustrest_plugin_host::Module>,
            ),
            String,
        >,
    ),
    /// driven by a timer; drains buffered output from any process a plugin
    /// spawned via the `ExternalProcess` capability and delivers it into the
    /// owning plugin. Also drains any outbound HTTP requests started via
    /// `http_request` (same capability).
    PluginProcessTick,
    /// relaunches the script editors' language server
    RestartLanguageServer,
    /// opens the given plugin's right panel, or closes it if it's already
    /// the one open (a single generic toggle, not specific to any plugin).
    ToggleRightPanel(String, String),
    /// plugin_id, panel_id, event - a widget interaction inside the open
    /// right panel.
    RightPanelEvent(String, String, rustrest_plugin_host::UiEvent),
    /// applies a collection-tree operation a `RightPanel` plugin proposed
    /// (immediately for non-destructive ops, or after the user accepts the
    /// confirm dialog shown for destructive ones).
    ApplyPluginCollectionOp(rustrest_plugin_host::CollectionOperation),
    /// a confirmed batch of plugin-proposed collection operations, applied in order
    ApplyPluginCollectionOps(Vec<rustrest_plugin_host::CollectionOperation>),
    /// a link clicked in a plugin panel's `UiNode::Markdown`
    PluginLinkClicked(String),
    /// plugin_id - shows a confirmation dialog before uninstalling.
    UninstallPluginPressed(String),
    /// plugin_id - the uninstall confirmation was accepted.
    UninstallPluginConfirmed(String),
    /// plugin_id, result - a background thread finished deleting the
    /// plugin's directory from disk (or failed).
    PluginUninstallFinished(String, Result<(), String>),

    /// switches the Manage Plugins tab between the installed list and the
    /// remote gallery; fetches the index the first time Browse is shown.
    ShowPluginManagerView(crate::ui::plugin_manager::PluginManagerView),
    /// fetches the remote plugin gallery index.
    FetchPluginGallery,
    /// a background thread finished fetching the gallery index (or failed).
    GalleryIndexFetched(Result<Vec<GalleryEntry>, String>),
    /// the "Install" button was pressed for a gallery entry.
    InstallFromGalleryPressed(GalleryEntry),
    /// the Manage Plugins search box changed; filters whichever of
    /// Installed/Browse is currently showing.
    PluginManagerSearchChanged(String),

    /// plugin_id, format_id, file-picker extensions - opens a file dialog
    /// and routes the picked file through `PluginManager::import`.
    ImportCollectionViaPluginPressed(String, String, Vec<String>),
    /// plugin_id, format_id, path, raw file bytes - the file picked by
    /// `ImportCollectionViaPluginPressed` has been read from disk.
    PluginImportFileLoaded(String, String, Option<std::path::PathBuf>, Vec<u8>),
    /// collection_id, plugin_id, format_id, file-picker extensions.
    ExportCollectionViaPluginPressed(usize, String, String, Vec<String>),
    /// collection_id - either exports directly (a single installed
    /// plugin/format) or opens `export_plugin_picker` (more than one).
    ExportViaPluginPressed(usize),
    CloseExportPluginPicker,

    // settings
    OpenSettingsPressed,
    CloseSettingsPressed,
    SettingsTabSelected(crate::ui::settings::SettingsTab),

    // themes
    /// pick a theme for whichever light/dark slot is showing (as Zed's selector does)
    ThemeSelected(String),
    /// set the light or dark slot of a `"mode"`-style theme setting
    ThemeSelectedFor(crate::theme::Appearance, String),
    ThemeModeSelected(crate::theme::ThemeMode),
    SystemThemeChanged(iced::theme::Mode),
    /// a theme file, extension or settings.json changed on disk
    ThemeFilesChanged(Vec<std::path::PathBuf>),
    ReloadThemesPressed,
    OpenThemesFolderPressed,
    ImportThemePressed,
    ThemeFilePicked(Option<std::path::PathBuf>),
    /// Ctrl+K - the first half of a two-key chord
    ChordStarted,
    ChordCancelled,
    ToggleThemeSelector,
    ThemeSelectorQueryChanged(String),
    ThemeSelectorMoveSelection(i32),
    ThemeSelectorConfirm,
    ThemeSelectorClosed,
    ThemeSelectorItemClicked(String),
    CloseOnOutsideClickToggled(bool),
    ProxySettingChanged(crate::ui::settings::ProxyEdit),
    SslVerificationToggled(bool),
    AutoUpdateToggled(bool),
    /// Settings > General > "Clear Cache"
    ClearCachePressed,
    /// bytes freed, or why nothing could be removed
    CacheCleared(Result<u64, String>),

    // new tab protocol picker
    ShowNewTabMenu,
    /// sidebar toolbar: "New" / "Import" dropdowns
    ShowSidebarNewMenu,
    ShowSidebarImportMenu,
    /// sidebar toolbar: add a request/folder to the selected or active collection
    SidebarNewRequestPressed,
    SidebarNewFolderPressed,
    /// sidebar toolbar: collapse every collection
    CollapseAllCollections,
    NewProtocolTabPressed(NewTabProtocol),

    // websocket
    ActiveWsMessage(crate::ui::tab::ws::WsTabMessage),
    WsEvent(usize, rustrest_ws::WsEvent),
    WsClosed(usize),

    // server-sent events (SSE): a streaming mode on a regular HTTP request tab
    SseEvent(usize, rustrest_sse::SseEvent),

    // graphql
    ActiveGraphQlMessage(crate::ui::tab::graphql::GraphQlTabMessage),
    GraphQlResponseReceived(usize, Result<rustrest_graphql::GraphQlResponse, String>),
    GraphQlSchemaLoaded(usize, Result<rustrest_graphql::GraphQlResponse, String>),
    GraphQlSubscriptionEvent(usize, rustrest_graphql::SubscriptionEvent),

    // grpc
    ActiveGrpcMessage(crate::ui::tab::grpc::GrpcTabMessage),
    GrpcDiscovered(usize, Result<rustrest_grpc::GrpcTarget, String>),
    GrpcResponse(usize, Result<String, String>),
    GrpcInvokeFinished(usize),

    /// opens (or focuses) the folder's tab
    SidebarFolderClicked {
        collection_id: usize,
        folder_path: Vec<String>,
    },
    /// routed to the active collection/folder tab's docs pane
    Docs(crate::ui::docs_view::DocsMessage),

    AppExit,
    None,

    // custom titlebar window controls
    TitleBarDragStarted,
    TitleBarMinimizePressed,
    TitleBarMaximizePressed,
    TitleBarClosePressed,
    /// sent back when `window::is_maximized` resolves
    WindowIsMaximized(bool),
    /// check maximized status after window manager resize/movement
    CheckWindowMaximized(iced::window::Id),
    /// initiate edge/corner drag-resize for undecorated window
    WindowResizeDrag(iced::window::Direction),
}
