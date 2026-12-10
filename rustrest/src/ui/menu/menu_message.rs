#[derive(Debug, Clone)]
pub enum MenuMessage {
    FileNew,
    FileOpen,
    FileOpenGitFolder,
    FileImportCurl,
    FileExit,
    CommandPalette,
    ThemeSelector,
    HelpAbout,
    ViewReleaseNotes,
    CheckForUpdate,
    FileBugReport,
    RequestFeature,
    OpenDocumentation,
    OpenRepository,
    ViewLicense,
    ShowWelcome,
    OpenPluginManager,
    OpenSettings,
    OpenCloud,
    /// plugin_id, command_id.
    Plugin(String, String),
    /// plugin_id, format_id, file-picker extensions.
    ImportViaPlugin(String, String, Vec<String>),
}
