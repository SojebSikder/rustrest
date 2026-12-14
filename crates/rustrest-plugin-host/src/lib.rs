//! Host-side runtime that discovers, sandboxes (via `wasmtime`), and drives
//! Rustrest native plugins built against `rustrest-plugin-api`.

mod codec;
mod error;
mod files;
mod hostcall;
mod instance;
mod manager;
mod manifest_toml;
mod network;
mod platform;
mod process;
mod state;

pub use error::PluginError;
pub use instance::LoadedPlugin;
pub use manager::{PluginManager, PreparedPlugin};
pub use network::{DownloadProgress, active_downloads};

pub use wasmtime::{Engine, Module};

pub use rustrest_plugin_api::{
    API_VERSION as PLUGIN_API_VERSION, AuthContext, AuthFieldDef, AuthProviderDef, AuthResult,
    ButtonVariant, CURRENT_SCHEMA_VERSION as PLUGIN_SCHEMA_VERSION, Capability, CodeGeneratorDef,
    CodegenBody, CodegenFormPart, CodegenFormValue, CodegenOptionDef, CodegenOptions,
    CodegenRequest, CollectionOperation, CollectionSummary, CommandDef, DropdownItem, EnvSummary,
    FormatDef, GrpcMethodSummary, HttpResponseData, LanguageServerCommand, LanguageServerDef,
    MenuItemDef, PanelDef, PickFilesResult, PickedFile, PluginManifest, ProcessStream,
    ProtocolLogEntry, ProtocolRequestContext, RequestContext, RequestPatch, RequestSummary,
    ResponseContext, RightPanelAction, RightPanelContext, StatusBarItemDef, TextTone, UiEvent,
    UiLength, UiNode, UiStyle,
};
