use serde::{Deserialize, Serialize};

/// One command a plugin contributes to the command palette / menu bar.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandDef {
    /// stable id, unique within the plugin, passed back via `Plugin::on_command`.
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
}

/// One entry a plugin contributes to the top menu bar.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuItemDef {
    /// menu group to append to (e.g. "File"); groups that don't already
    /// exist are created as a new top-level "Plugins" group by the host.
    pub group: String,
    pub label: String,
    /// command id, dispatched the same way as a command-palette entry.
    pub command_id: String,
}

/// A sidebar-hosted panel a plugin contributes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanelDef {
    pub id: String,
    pub title: String,
}

/// One entry a plugin contributes to the bottom status bar. Static: read
/// once from the manifest at load time
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusBarItemDef {
    /// stable id, unique within the plugin.
    pub id: String,
    pub label: String,
    /// command id, dispatched the same way as a command-palette entry
    /// (via `Plugin::on_command`) when the item is clicked. `None` renders
    /// it as plain, non-interactive text.
    #[serde(default)]
    pub command_id: Option<String>,
}

/// A collection import format a plugin can decode into Rustrest's own
/// collection JSON model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormatDef {
    pub id: String,
    pub title: String,
    /// file-picker filter extensions, e.g. `["yaml", "yml"]`.
    pub extensions: Vec<String>,
}

/// A language server plugin, the plugin only says how to launch it,
/// the host runs it and speaks LSP.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanguageServerDef {
    /// stable id, passed back to `Plugin::language_server_command`.
    pub id: String,
    pub name: String,
    /// language ids it serves (e.g. `javascript` for the script editors).
    pub languages: Vec<String>,
}

/// A code-snippet target a plugin adds to the "Generate Code" dialog.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeGeneratorDef {
    /// stable id, unique within the plugin, passed back to `Plugin::generate_code`.
    pub id: String,
    /// shown in the language picker, e.g. `Python - requests`.
    pub label: String,
    /// a syntax-highlighting token (file extension or language name), e.g. `py`.
    #[serde(default)]
    pub syntax: String,
    #[serde(default)]
    pub options: Vec<CodegenOptionDef>,
}

/// a boolean setting a code generator exposes as a checkbox.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodegenOptionDef {
    /// stable id, unique within its generator.
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub default: bool,
}

/// A custom authorization type a plugin adds to the Authorization tab.
/// The host renders `fields` as a form, stores what the user typed with the
/// request/collection, and calls `Plugin::apply_auth` when the request is sent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthProviderDef {
    /// stable id, unique within the plugin, passed back to `Plugin::apply_auth`.
    pub id: String,
    /// shown in the auth type picker, e.g. `AWS Signature`.
    pub label: String,
    /// shown above the fields.
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub fields: Vec<AuthFieldDef>,
}

/// one input in an auth provider's form.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthFieldDef {
    /// stable id, the key in `AuthContext::fields`.
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub placeholder: String,
    /// initial value when the user picks this auth type.
    #[serde(default)]
    pub default: String,
    /// masks the input, for passwords/secrets.
    #[serde(default)]
    pub secret: bool,
}

/// Declared once by `Plugin::manifest`; the host only ever calls into
/// capabilities a plugin actually opted into.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data")]
pub enum Capability {
    /// participate in every outgoing request / incoming response.
    RequestHooks,
    Commands(Vec<CommandDef>),
    MenuItems(Vec<MenuItemDef>),
    SidebarPanel(PanelDef),
    /// a panel docked in the app's right-hand panel (distinct from
    /// `SidebarPanel`, which opens as a tab): rendered with ambient
    /// `RightPanelContext` (the active request/response, if any) and able to
    /// hand back a `RequestPatch` the host applies to the active tab.
    RightPanel(PanelDef),
    ImportFormat(FormatDef),
    ExportFormat(FormatDef),
    /// an entry in the bottom status bar
    StatusBarItem(StatusBarItemDef),
    /// unlocks the `which` / `download_file` / `make_executable` /
    /// `storage_dir` / `run_command` / `process_*` host calls. Declared separately from the other
    /// capabilities because it's the one that lets a plugin touch the
    /// outside world (network, filesystem under its storage dir, processes).
    ExternalProcess,
    /// a language server the host launches (via `Plugin::language_server_command`)
    /// to power the script editors for the languages it declares.
    LanguageServer(LanguageServerDef),
    /// a target in the "Generate Code" dialog, rendered by `Plugin::generate_code`.
    CodeGenerator(CodeGeneratorDef),
    /// an entry in the Authorization tab's type picker, applied by `Plugin::apply_auth`.
    AuthProvider(AuthProviderDef),
}

/// manifest schema version
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    /// stable, unique id (also the plugin's directory name under the plugins dir).
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    /// manifest schema version the plugin was written against
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub capabilities: Vec<Capability>,
}

fn default_schema_version() -> u32 {
    1
}
