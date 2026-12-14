use crate::error::PluginError;
use crate::files::FileEvent;
use crate::instance::{LoadedPlugin, compile, instantiate, load_from_module};
use crate::manifest_toml::{self, THEMES_DIR_NAME, WASM_FILE_NAME};
use crate::network::{NetworkEvent, NetworkTable};
use crate::process::{ProcessEvent, ProcessTable};
use rustrest_plugin_api::{
    AuthContext, AuthProviderDef, AuthResult, Capability, CodeGeneratorDef, CodegenBody,
    CodegenFormValue, CodegenOptions, CodegenRequest, CommandDef, FormatDef, LanguageServerCommand,
    LanguageServerDef, MenuItemDef, PanelDef, PluginManifest, RequestContext, ResponseContext,
    RightPanelAction, RightPanelContext, StatusBarItemDef, UiEvent, UiNode,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use wasmtime::{Config, Engine, Module};

const APP_NAME: &str = "Rustrest";

#[derive(Debug, Default, Serialize, Deserialize)]
struct PersistedState {
    #[serde(default)]
    disabled: HashSet<String>,
}

/// output of `PluginManager::prepare_load_all`'s background-thread-safe
/// discover+compile step; see `PluginManager::finish_load_all`.
#[derive(Debug, Clone)]
pub struct PreparedPlugin {
    dir_name: String,
    plugin_dir: PathBuf,
    enabled: bool,
    manifest: Option<PluginManifest>,
    module: Option<Module>,
    load_error: Option<String>,
    /// a wasm-less extension that only ships themes.
    theme_only: bool,
}

/// Discovers, loads, and drives every wasm plugin under the plugins
/// directory. Owns one `wasmtime::Engine` shared by all plugin instances.
pub struct PluginManager {
    engine: Option<Engine>,
    plugins_dir: PathBuf,
    state_path: PathBuf,
    plugins: Vec<LoadedPlugin>,
}

impl PluginManager {
    pub fn new() -> Result<Self, PluginError> {
        let data_dir = dirs::data_dir()
            .ok_or_else(|| {
                PluginError::Manifest("no data directory available on this platform".to_string())
            })?
            .join(APP_NAME);
        Self::with_dirs(data_dir.join("plugins"), data_dir.join("plugins.json"))
    }

    pub fn with_dirs(plugins_dir: PathBuf, state_path: PathBuf) -> Result<Self, PluginError> {
        Ok(Self {
            engine: None,
            plugins_dir,
            state_path,
            plugins: Vec::new(),
        })
    }

    pub fn plugins_dir(&self) -> &Path {
        &self.plugins_dir
    }

    pub fn state_path(&self) -> &Path {
        &self.state_path
    }

    fn new_engine() -> Engine {
        let mut config = Config::new();
        config.consume_fuel(true);
        Engine::new(&config).expect("default wasmtime config is always valid")
    }

    /// returns a cloned handle to the shared wasmtime engine, creating it if
    /// this is the first plugin operation. `Engine` clones are cheap (an
    /// `Arc` handle) and `Send`, so this can be moved to a background thread
    /// to compile a plugin (the expensive part of an install) without
    /// blocking the UI.
    pub fn engine_handle(&mut self) -> Engine {
        self.engine.get_or_insert_with(Self::new_engine).clone()
    }

    /// discovers and (re)loads every plugin under the plugins directory.
    /// Safe to call again to pick up newly dropped-in plugin directories.
    /// A directory is only considered a plugin if it has a `plugin.toml` -
    /// that file alone is enough to list/validate it, no wasm is compiled
    /// or run just to discover what's installed.
    pub fn load_all(&mut self) {
        let engine = self.engine_handle();
        let prepared = Self::prepare_load_all(&self.plugins_dir, &self.state_path, &engine);
        self.finish_load_all(prepared);
    }

    /// discovery + manifest-parsing + wasm-compile step of `load_all`,
    /// taking explicit paths (rather than `&self`) and no other borrow of
    /// the manager, so it can run on a background thread ahead of
    /// constructing/owning a `PluginManager` there - the compile is the
    /// slow part of startup, and running it before the window paints is the
    /// main cause of slow app startup when plugins are installed. Pass the
    /// result to `finish_load_all` on the main thread to activate it.
    pub fn prepare_load_all(
        plugins_dir: &Path,
        state_path: &Path,
        engine: &Engine,
    ) -> Vec<PreparedPlugin> {
        let disabled = Self::read_disabled_at(state_path);
        fs::create_dir_all(plugins_dir).ok();

        let mut discovered = Vec::new();
        if let Ok(entries) = fs::read_dir(plugins_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                if manifest_toml::manifest_path(&path).is_none() {
                    continue;
                }
                let Some(dir_name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                discovered.push((dir_name.to_string(), path));
            }
        }

        discovered
            .into_iter()
            .map(|(dir_name, plugin_dir)| {
                let enabled = !disabled.contains(&dir_name);
                let manifest = match manifest_toml::read_from_dir(&plugin_dir) {
                    Ok(m) => m,
                    Err(e) => {
                        return PreparedPlugin {
                            dir_name,
                            plugin_dir,
                            enabled: false,
                            manifest: None,
                            module: None,
                            load_error: Some(e.to_string()),
                            theme_only: false,
                        };
                    }
                };
                if manifest.id != dir_name {
                    return PreparedPlugin {
                        load_error: Some(format!(
                            "manifest id '{}' does not match plugin directory name '{}'",
                            manifest.id, dir_name
                        )),
                        dir_name,
                        plugin_dir,
                        enabled: false,
                        manifest: Some(manifest),
                        module: None,
                        theme_only: false,
                    };
                }
                let wasm_path = plugin_dir.join(WASM_FILE_NAME);
                // a theme extension has no wasm to compile, it's loaded for its theme files.
                if !wasm_path.is_file() && !manifest_toml::theme_files(&plugin_dir).is_empty() {
                    return PreparedPlugin {
                        dir_name,
                        plugin_dir,
                        enabled,
                        manifest: Some(manifest),
                        module: None,
                        load_error: None,
                        theme_only: true,
                    };
                }
                // a disabled plugin can't run anything, so skip the
                // (potentially slow) wasm compile entirely - `set_enabled`
                // compiles+instantiates it lazily if re-enabled later.
                if !enabled {
                    return PreparedPlugin {
                        dir_name,
                        plugin_dir,
                        enabled: false,
                        manifest: Some(manifest),
                        module: None,
                        load_error: None,
                        theme_only: false,
                    };
                }
                match compile(engine, &wasm_path) {
                    Ok(module) => PreparedPlugin {
                        dir_name,
                        plugin_dir,
                        enabled: true,
                        manifest: Some(manifest),
                        module: Some(module),
                        load_error: None,
                        theme_only: false,
                    },
                    Err(e) => PreparedPlugin {
                        dir_name,
                        plugin_dir,
                        enabled: false,
                        manifest: Some(manifest),
                        module: None,
                        load_error: Some(e.to_string()),
                        theme_only: false,
                    },
                }
            })
            .collect()
    }

    /// finishes `prepare_load_all`'s output: instantiates each compiled
    /// module (cheap, in-memory linking, safe to run on the main thread)
    /// and installs the result as the active plugin list.
    pub fn finish_load_all(&mut self, prepared: Vec<PreparedPlugin>) {
        let engine = self.engine.get_or_insert_with(Self::new_engine).clone();
        self.plugins = prepared
            .into_iter()
            .map(|p| match (p.manifest, p.module) {
                (Some(manifest), Some(module)) => load_from_module(
                    &p.dir_name,
                    &engine,
                    &module,
                    &manifest,
                    &p.plugin_dir,
                    p.enabled,
                ),
                (manifest, _) => LoadedPlugin {
                    theme_files: if p.theme_only {
                        manifest_toml::theme_files(&p.plugin_dir)
                    } else {
                        Vec::new()
                    },
                    dir_name: p.dir_name,
                    manifest,
                    enabled: p.theme_only && p.enabled,
                    load_error: p.load_error,
                    runtime: None,
                },
            })
            .collect();
    }

    /// `(extension id, theme file)` for every enabled extension, straight
    /// from disk - no wasm is compiled - so the app can resolve an
    /// extension's theme before the first frame, ahead of the (slow)
    /// `prepare_load_all`. Same result as `theme_files` once loading is done.
    pub fn scan_theme_files(plugins_dir: &Path, state_path: &Path) -> Vec<(String, PathBuf)> {
        let disabled = Self::read_disabled_at(state_path);
        let mut dirs: Vec<PathBuf> = fs::read_dir(plugins_dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();

        dirs.sort();

        dirs.into_iter()
            .filter_map(|dir| {
                let manifest = manifest_toml::read_from_dir(&dir).ok()?;
                let dir_name = dir.file_name()?.to_str()?.to_string();
                (manifest.id == dir_name && !disabled.contains(&dir_name))
                    .then(|| (dir_name, manifest_toml::theme_files(&dir)))
            })
            .flat_map(|(id, files)| files.into_iter().map(move |f| (id.clone(), f)))
            .collect()
    }

    fn read_disabled_at(state_path: &Path) -> HashSet<String> {
        fs::read_to_string(state_path)
            .ok()
            .and_then(|s| serde_json::from_str::<PersistedState>(&s).ok())
            .map(|s| s.disabled)
            .unwrap_or_default()
    }

    fn save_state(&self) {
        let disabled: HashSet<String> = self
            .plugins
            .iter()
            .filter(|p| !p.enabled)
            .map(|p| p.id().to_string())
            .collect();
        if let Ok(json) = serde_json::to_string_pretty(&PersistedState { disabled }) {
            if let Some(parent) = self.state_path.parent() {
                fs::create_dir_all(parent).ok();
            }
            fs::write(&self.state_path, json).ok();
        }
    }

    pub fn installed(&self) -> &[LoadedPlugin] {
        &self.plugins
    }

    pub fn set_enabled(&mut self, plugin_id: &str, enabled: bool) {
        // theme extension has nothing to instantiate, toggling it only decides whether its themes are offered.
        if let Some(plugin) = self
            .plugins
            .iter_mut()
            .find(|p| p.id() == plugin_id && p.is_theme_only())
        {
            plugin.enabled = enabled;
            self.save_state();
            return;
        }

        // a plugin that was disabled at startup never got its wasm instantiated (see `PluginManager::prepare_load_all`),
        // if it's being turned back on, instantiate it now instead of leaving it permanently inert.
        if enabled
            && let Some(dir_name) = self.plugins.iter().find_map(|p| {
                (p.id() == plugin_id && p.runtime.is_none() && p.load_error.is_none())
                    .then(|| p.dir_name.clone())
            })
        {
            let plugin_dir = self.plugins_dir.join(&dir_name);
            let engine = self.engine.get_or_insert_with(Self::new_engine).clone();
            let manifest = self
                .plugins
                .iter()
                .find(|p| p.dir_name == dir_name)
                .and_then(|p| p.manifest.clone());
            if let Some(manifest) = manifest {
                let wasm_path = plugin_dir.join(WASM_FILE_NAME);
                let result = instantiate(&engine, &dir_name, &wasm_path, &manifest, &plugin_dir);
                if let Some(plugin) = self.plugins.iter_mut().find(|p| p.dir_name == dir_name) {
                    match result {
                        Ok(runtime) => {
                            plugin.runtime = Some(runtime);
                            plugin.load_error = None;
                        }
                        Err(e) => plugin.load_error = Some(e.to_string()),
                    }
                }
            }
        }

        if let Some(plugin) = self.plugins.iter_mut().find(|p| p.id() == plugin_id) {
            plugin.enabled = enabled && plugin.runtime.is_some();
            if !plugin.enabled
                && let Some(runtime) = &plugin.runtime
            {
                ProcessTable::kill_all(&runtime.processes);
            }
        }
        self.save_state();
    }

    /// validates the plugin folder at `source` (must contain `plugin.toml`
    /// or a Zed `extension.toml`, plus `plugin.wasm` and/or a `themes/`
    /// directory), compiles its wasm if it has one, and copies it into
    /// `plugins_dir` under a directory named after the manifest id. The
    /// module is `None` for a theme-only extension.
    pub fn prepare_install(
        engine: &Engine,
        plugins_dir: &Path,
        source: &Path,
    ) -> Result<(String, PluginManifest, Option<Module>), PluginError> {
        let manifest = manifest_toml::read_from_dir(source)?;
        let manifest_path =
            manifest_toml::manifest_path(source).expect("read_from_dir just found a manifest");
        let wasm_path = source.join(WASM_FILE_NAME);
        let theme_files = manifest_toml::theme_files(source);

        let module = if wasm_path.is_file() {
            Some(compile(engine, &wasm_path)?)
        } else if theme_files.is_empty() {
            return Err(PluginError::Manifest(format!(
                "missing {WASM_FILE_NAME} (or a {THEMES_DIR_NAME}/ folder of theme files) in plugin folder"
            )));
        } else {
            None
        };

        fs::create_dir_all(plugins_dir)?;
        let dest_dir = plugins_dir.join(&manifest.id);
        if dest_dir.exists() {
            return Err(PluginError::Manifest(format!(
                "a plugin with id '{}' is already installed",
                manifest.id
            )));
        }
        fs::create_dir_all(&dest_dir)?;
        fs::copy(
            &manifest_path,
            dest_dir.join(manifest_path.file_name().expect("manifest has a file name")),
        )?;
        if module.is_some() {
            fs::copy(&wasm_path, dest_dir.join(WASM_FILE_NAME))?;
        }
        if !theme_files.is_empty() {
            let themes_dir = dest_dir.join(THEMES_DIR_NAME);
            fs::create_dir_all(&themes_dir)?;
            for file in &theme_files {
                fs::copy(
                    file,
                    themes_dir.join(file.file_name().expect("theme file name")),
                )?;
            }
        }

        Ok((manifest.id.clone(), manifest, module))
    }

    /// finishes an install prepared by `prepare_install`, instantiates the already-compiled module (if any) and activates it.
    pub fn finish_install(
        &mut self,
        dir_name: String,
        manifest: PluginManifest,
        module: Option<Module>,
    ) -> Result<String, PluginError> {
        let engine = self.engine.get_or_insert_with(Self::new_engine);
        let plugin_dir = self.plugins_dir.join(&dir_name);
        let loaded = match module {
            Some(module) => {
                load_from_module(&dir_name, engine, &module, &manifest, &plugin_dir, true)
            }
            None => LoadedPlugin {
                dir_name: dir_name.clone(),
                manifest: Some(manifest),
                enabled: true,
                load_error: None,
                theme_files: manifest_toml::theme_files(&plugin_dir),
                runtime: None,
            },
        };
        let id = loaded.id().to_string();
        let error = loaded.load_error.clone();

        self.plugins.push(loaded);
        self.save_state();

        match error {
            Some(e) => Err(PluginError::Manifest(e)),
            None => Ok(id),
        }
    }

    pub fn install_from_dir(&mut self, source: &Path) -> Result<String, PluginError> {
        let engine = self.engine_handle();
        let (dir_name, manifest, module) =
            Self::prepare_install(&engine, &self.plugins_dir, source)?;
        self.finish_install(dir_name, manifest, module)
    }

    /// looks up the on-disk directory name for an installed plugin by its
    /// manifest id (or dir name, for plugins that failed to load).
    pub fn dir_name_for(&self, plugin_id: &str) -> Option<String> {
        self.plugins
            .iter()
            .find(|p| p.id() == plugin_id)
            .map(|p| p.dir_name.clone())
    }

    /// drops a plugin from the active list and persists state, without touching disk
    pub fn drop_plugin(&mut self, plugin_id: &str) {
        if let Some(plugin) = self.plugins.iter().find(|p| p.id() == plugin_id)
            && let Some(runtime) = &plugin.runtime
        {
            ProcessTable::kill_all(&runtime.processes);
        }
        self.plugins.retain(|p| p.id() != plugin_id);
        self.save_state();
    }

    /// synchronous convenience wrapper that removes an installed plugin's
    /// directory from disk and drops it from the in-memory list.
    pub fn uninstall(&mut self, plugin_id: &str) -> Result<(), PluginError> {
        let dir_name = self
            .dir_name_for(plugin_id)
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))?;
        fs::remove_dir_all(self.plugins_dir.join(&dir_name))?;
        self.drop_plugin(plugin_id);
        Ok(())
    }

    /// `(plugin id, theme file)` for every enabled plugin's `themes/*.json`.
    pub fn theme_files(&self) -> Vec<(String, PathBuf)> {
        self.plugins
            .iter()
            .filter(|p| p.enabled)
            .flat_map(|p| {
                p.theme_files
                    .iter()
                    .map(move |f| (p.id().to_string(), f.clone()))
            })
            .collect()
    }

    fn find_active(&mut self, plugin_id: &str) -> Result<&mut LoadedPlugin, PluginError> {
        self.plugins
            .iter_mut()
            .find(|p| p.is_active() && p.id() == plugin_id)
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))
    }

    /// drains every plugin's pending `host_log()` lines (already prefixed
    /// with the emitting plugin's id) for the caller to forward into its own
    /// log/console UI.
    pub fn drain_logs(&mut self) -> Vec<String> {
        let mut all = Vec::new();
        for plugin in &self.plugins {
            if let Some(runtime) = &plugin.runtime
                && let Ok(mut logs) = runtime.logs.lock()
            {
                all.append(&mut logs);
            }
        }
        all
    }

    /// drains buffered process output/exit events across every active
    /// plugin with a spawned process, delivering each into the owning
    /// plugin via the same synchronous call path `run_command`/
    /// `on_panel_event` already use, and returns which plugin ids had
    /// activity so the caller can re-render an open panel for one of them.
    pub fn pump_processes(&mut self) -> Vec<String> {
        let mut touched = Vec::new();
        for plugin in self.plugins.iter_mut().filter(|p| p.is_active()) {
            let plugin_id = plugin.id().to_string();
            let dir_name = plugin.dir_name.clone();
            let runtime = plugin.runtime.as_mut().expect("checked active");
            let events = ProcessTable::drain_events(&runtime.processes);
            if events.is_empty() {
                continue;
            }
            touched.push(plugin_id);
            for event in events {
                let result = match event {
                    ProcessEvent::Output(handle, stream, chunk) => {
                        runtime.handles.call_json::<_, ()>(
                            &mut runtime.store,
                            "on_process_output",
                            (handle, stream, chunk),
                        )
                    }
                    ProcessEvent::Exit(handle, code) => runtime.handles.call_json::<_, ()>(
                        &mut runtime.store,
                        "on_process_exit",
                        (handle, code),
                    ),
                };
                if let Err(e) = result {
                    log_hook_error(runtime, &dir_name, "process-event", &e);
                }
            }
        }
        touched
    }

    /// mirror of `pump_processes` for outbound HTTP requests started via
    /// `http_request`: drains buffered `NetworkEvent`s and delivers each into
    /// the owning plugin's `on_http_response`, returning which plugin ids had
    /// activity so the caller can re-render an open panel for one of them.
    pub fn pump_network(&mut self) -> Vec<String> {
        let mut touched = Vec::new();
        for plugin in self.plugins.iter_mut().filter(|p| p.is_active()) {
            let plugin_id = plugin.id().to_string();
            let dir_name = plugin.dir_name.clone();
            let runtime = plugin.runtime.as_mut().expect("checked active");
            let events = NetworkTable::drain_events(&runtime.network);
            if events.is_empty() {
                continue;
            }
            touched.push(plugin_id);
            for event in events {
                let call_result = match event {
                    NetworkEvent::Chunk(handle, chunk) => runtime.handles.call_json::<_, ()>(
                        &mut runtime.store,
                        "on_http_response_chunk",
                        (handle, chunk),
                    ),
                    NetworkEvent::Response(handle, result) => runtime.handles.call_json::<_, ()>(
                        &mut runtime.store,
                        "on_http_response",
                        (handle, result),
                    ),
                    NetworkEvent::Download(handle, result) => runtime.handles.call_json::<_, ()>(
                        &mut runtime.store,
                        "on_download_finished",
                        (handle, result),
                    ),
                };
                if let Err(e) = call_result {
                    log_hook_error(runtime, &dir_name, "http-response", &e);
                }
            }
        }
        touched
    }

    /// mirror of `pump_network` for file-picker dialogs started via
    /// `pick_files`: drains buffered `FileEvent`s and delivers each into the
    /// owning plugin's `on_files_picked`, returning which plugin ids had
    /// activity so the caller can re-render an open panel for one of them.
    pub fn pump_files(&mut self) -> Vec<String> {
        let mut touched = Vec::new();
        for plugin in self.plugins.iter_mut().filter(|p| p.is_active()) {
            let plugin_id = plugin.id().to_string();
            let dir_name = plugin.dir_name.clone();
            let runtime = plugin.runtime.as_mut().expect("checked active");
            let events = crate::files::FileTable::drain_events(&runtime.files);
            if events.is_empty() {
                continue;
            }
            touched.push(plugin_id);
            for event in events {
                let FileEvent::Picked(handle, result) = event;
                let call_result = runtime.handles.call_json::<_, ()>(
                    &mut runtime.store,
                    "on_files_picked",
                    (handle, result),
                );
                if let Err(e) = call_result {
                    log_hook_error(runtime, &dir_name, "files-picked", &e);
                }
            }
        }
        touched
    }

    pub fn commands(&self) -> Vec<(String, CommandDef)> {
        let mut out = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.is_active()) {
            let Some(manifest) = &plugin.manifest else {
                continue;
            };
            for cap in &manifest.capabilities {
                if let Capability::Commands(cmds) = cap {
                    out.extend(cmds.iter().cloned().map(|c| (plugin.id().to_string(), c)));
                }
            }
        }
        out
    }

    pub fn menu_items(&self) -> Vec<(String, MenuItemDef)> {
        let mut out = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.is_active()) {
            let Some(manifest) = &plugin.manifest else {
                continue;
            };
            for cap in &manifest.capabilities {
                if let Capability::MenuItems(items) = cap {
                    out.extend(items.iter().cloned().map(|i| (plugin.id().to_string(), i)));
                }
            }
        }
        out
    }

    pub fn sidebar_panels(&self) -> Vec<(String, PanelDef)> {
        let mut out = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.is_active()) {
            let Some(manifest) = &plugin.manifest else {
                continue;
            };
            for cap in &manifest.capabilities {
                if let Capability::SidebarPanel(panel) = cap {
                    out.push((plugin.id().to_string(), panel.clone()));
                }
            }
        }
        out
    }

    pub fn right_panels(&self) -> Vec<(String, PanelDef)> {
        let mut out = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.is_active()) {
            let Some(manifest) = &plugin.manifest else {
                continue;
            };
            for cap in &manifest.capabilities {
                if let Capability::RightPanel(panel) = cap {
                    out.push((plugin.id().to_string(), panel.clone()));
                }
            }
        }
        out
    }

    pub fn status_bar_items(&self) -> Vec<(String, StatusBarItemDef)> {
        let mut out = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.is_active()) {
            let Some(manifest) = &plugin.manifest else {
                continue;
            };
            for cap in &manifest.capabilities {
                if let Capability::StatusBarItem(item) = cap {
                    out.push((plugin.id().to_string(), item.clone()));
                }
            }
        }
        out
    }

    pub fn import_formats(&self) -> Vec<(String, FormatDef)> {
        let mut out = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.is_active()) {
            let Some(manifest) = &plugin.manifest else {
                continue;
            };
            for cap in &manifest.capabilities {
                if let Capability::ImportFormat(format) = cap {
                    out.push((plugin.id().to_string(), format.clone()));
                }
            }
        }
        out
    }

    pub fn export_formats(&self) -> Vec<(String, FormatDef)> {
        let mut out = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.is_active()) {
            let Some(manifest) = &plugin.manifest else {
                continue;
            };
            for cap in &manifest.capabilities {
                if let Capability::ExportFormat(format) = cap {
                    out.push((plugin.id().to_string(), format.clone()));
                }
            }
        }
        out
    }

    pub fn run_command(
        &mut self,
        plugin_id: &str,
        command_id: &str,
    ) -> Result<Option<String>, PluginError> {
        let plugin = self.find_active(plugin_id)?;
        let runtime = plugin.runtime.as_mut().expect("checked active");
        runtime
            .handles
            .call_json(&mut runtime.store, "on_command", command_id)
    }

    pub fn render_panel(&mut self, plugin_id: &str, panel_id: &str) -> Result<UiNode, PluginError> {
        let plugin = self.find_active(plugin_id)?;
        let runtime = plugin.runtime.as_mut().expect("checked active");
        runtime
            .handles
            .call_json(&mut runtime.store, "render_panel", panel_id)
    }

    pub fn panel_event(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        event: UiEvent,
    ) -> Result<Option<UiNode>, PluginError> {
        let plugin = self.find_active(plugin_id)?;
        let runtime = plugin.runtime.as_mut().expect("checked active");
        runtime
            .handles
            .call_json(&mut runtime.store, "on_panel_event", (panel_id, event))
    }

    pub fn render_right_panel(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        ctx: RightPanelContext,
    ) -> Result<RightPanelAction, PluginError> {
        let plugin = self.find_active(plugin_id)?;
        let runtime = plugin.runtime.as_mut().expect("checked active");
        runtime
            .handles
            .call_json(&mut runtime.store, "render_right_panel", (panel_id, ctx))
    }

    pub fn right_panel_event(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        ctx: RightPanelContext,
        event: UiEvent,
    ) -> Result<RightPanelAction, PluginError> {
        let plugin = self.find_active(plugin_id)?;
        let runtime = plugin.runtime.as_mut().expect("checked active");
        runtime.handles.call_json(
            &mut runtime.store,
            "on_right_panel_event",
            (panel_id, ctx, event),
        )
    }

    pub fn import(
        &mut self,
        plugin_id: &str,
        format_id: &str,
        bytes: Vec<u8>,
    ) -> Result<serde_json::Value, PluginError> {
        let plugin = self.find_active(plugin_id)?;
        let runtime = plugin.runtime.as_mut().expect("checked active");
        let fuel = crate::codec::data_call_fuel(bytes.len());
        runtime
            .handles
            .call_json_with_fuel(&mut runtime.store, "import", (format_id, bytes), fuel)
    }

    pub fn export(
        &mut self,
        plugin_id: &str,
        format_id: &str,
        collection: serde_json::Value,
    ) -> Result<Vec<u8>, PluginError> {
        let plugin = self.find_active(plugin_id)?;
        let runtime = plugin.runtime.as_mut().expect("checked active");
        let input_len = serde_json::to_vec(&collection)
            .map(|v| v.len())
            .unwrap_or(0);
        let fuel = crate::codec::data_call_fuel(input_len);
        runtime.handles.call_json_with_fuel(
            &mut runtime.store,
            "export",
            (format_id, collection),
            fuel,
        )
    }

    /// every language server declared by an active plugin, as (plugin id, server).
    pub fn language_servers(&self) -> Vec<(String, LanguageServerDef)> {
        let mut out = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.is_active()) {
            let Some(manifest) = &plugin.manifest else {
                continue;
            };
            for cap in &manifest.capabilities {
                if let Capability::LanguageServer(server) = cap {
                    out.push((plugin.id().to_string(), server.clone()));
                }
            }
        }
        out
    }

    /// asks the plugin how to launch `server_id`; `Ok(None)` while it's still being installed.
    pub fn language_server_command(
        &mut self,
        plugin_id: &str,
        server_id: &str,
    ) -> Result<Option<LanguageServerCommand>, PluginError> {
        let plugin = self.find_active(plugin_id)?;
        let runtime = plugin.runtime.as_mut().expect("checked active");
        runtime
            .handles
            .call_json(&mut runtime.store, "language_server_command", server_id)
    }

    pub fn language_server_initialization_options(
        &mut self,
        plugin_id: &str,
        server_id: &str,
    ) -> Result<Option<serde_json::Value>, PluginError> {
        let plugin = self.find_active(plugin_id)?;
        let runtime = plugin.runtime.as_mut().expect("checked active");
        runtime.handles.call_json(
            &mut runtime.store,
            "language_server_initialization_options",
            server_id,
        )
    }

    /// every code generator declared by an active plugin, as (plugin id, generator).
    pub fn code_generators(&self) -> Vec<(String, CodeGeneratorDef)> {
        let mut out = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.is_active()) {
            let Some(manifest) = &plugin.manifest else {
                continue;
            };
            for cap in &manifest.capabilities {
                if let Capability::CodeGenerator(generator) = cap {
                    out.push((plugin.id().to_string(), generator.clone()));
                }
            }
        }
        out
    }

    pub fn generate_code(
        &mut self,
        plugin_id: &str,
        generator_id: &str,
        request: CodegenRequest,
        options: CodegenOptions,
    ) -> Result<String, PluginError> {
        let plugin = self.find_active(plugin_id)?;
        let runtime = plugin.runtime.as_mut().expect("checked active");
        let fuel = crate::codec::data_call_fuel(request_size(&request));
        runtime.handles.call_json_with_fuel(
            &mut runtime.store,
            "generate_code",
            (generator_id, request, options),
            fuel,
        )
    }

    /// every auth provider declared by an active plugin, as (plugin id, provider).
    pub fn auth_providers(&self) -> Vec<(String, AuthProviderDef)> {
        let mut out = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.is_active()) {
            let Some(manifest) = &plugin.manifest else {
                continue;
            };
            for cap in &manifest.capabilities {
                if let Capability::AuthProvider(provider) = cap {
                    out.push((plugin.id().to_string(), provider.clone()));
                }
            }
        }
        out
    }

    /// asks the plugin which headers/query params authorize this request.
    /// Fails if the plugin isn't active or doesn't declare `provider_id`.
    pub fn apply_auth(
        &mut self,
        plugin_id: &str,
        provider_id: &str,
        ctx: AuthContext,
    ) -> Result<AuthResult, PluginError> {
        let declared = self
            .plugins
            .iter()
            .filter(|p| p.is_active() && p.id() == plugin_id)
            .filter_map(|p| p.manifest.as_ref())
            .flat_map(|m| &m.capabilities)
            .any(|c| matches!(c, Capability::AuthProvider(p) if p.id == provider_id));
        if !declared {
            return Err(PluginError::NotFound(format!("{plugin_id}/{provider_id}")));
        }
        let plugin = self.find_active(plugin_id)?;
        let runtime = plugin.runtime.as_mut().expect("checked active");
        let fuel = crate::codec::data_call_fuel(ctx.body.len() + ctx.url.len());
        runtime.handles.call_json_with_fuel(
            &mut runtime.store,
            "apply_auth",
            (provider_id, ctx),
            fuel,
        )
    }

    /// runs every enabled `RequestHooks` plugin's pre-request hook in order,
    /// threading the request context through each. A plugin error is logged
    /// (visible via `drain_logs`) and that plugin's step is skipped rather
    /// than aborting the request or the rest of the chain.
    pub fn run_pre_request_hooks(&mut self, mut ctx: RequestContext) -> RequestContext {
        for plugin in self.plugins.iter_mut().filter(|p| p.is_active()) {
            let has_hook = plugin.manifest.as_ref().is_some_and(|m| {
                m.capabilities
                    .iter()
                    .any(|c| matches!(c, Capability::RequestHooks))
            });
            if !has_hook {
                continue;
            }
            let runtime = plugin.runtime.as_mut().expect("checked active");
            match runtime.handles.call_json::<_, RequestContext>(
                &mut runtime.store,
                "on_pre_request",
                ctx.clone(),
            ) {
                Ok(updated) => ctx = updated,
                Err(e) => log_hook_error(runtime, plugin.dir_name.as_str(), "pre-request", &e),
            }
        }
        ctx
    }

    /// mirror of `run_pre_request_hooks` for the response side.
    pub fn run_post_response_hooks(&mut self, mut ctx: ResponseContext) -> ResponseContext {
        for plugin in self.plugins.iter_mut().filter(|p| p.is_active()) {
            let has_hook = plugin.manifest.as_ref().is_some_and(|m| {
                m.capabilities
                    .iter()
                    .any(|c| matches!(c, Capability::RequestHooks))
            });
            if !has_hook {
                continue;
            }
            let runtime = plugin.runtime.as_mut().expect("checked active");
            match runtime.handles.call_json::<_, ResponseContext>(
                &mut runtime.store,
                "on_post_response",
                ctx.clone(),
            ) {
                Ok(updated) => ctx = updated,
                Err(e) => log_hook_error(runtime, plugin.dir_name.as_str(), "post-response", &e),
            }
        }
        ctx
    }
}

/// rough payload size of a codegen request, for its fuel budget.
fn request_size(request: &CodegenRequest) -> usize {
    let pairs = |p: &[(String, String)]| p.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>();
    let body = match &request.body {
        CodegenBody::None => 0,
        CodegenBody::Raw(s) | CodegenBody::Binary(s) => s.len(),
        CodegenBody::UrlEncoded(p) => pairs(p),
        CodegenBody::FormData(parts) => parts
            .iter()
            .map(|p| {
                p.name.len()
                    + match &p.value {
                        CodegenFormValue::Text(s) | CodegenFormValue::File(s) => s.len(),
                    }
            })
            .sum(),
    };
    request.url.len() + pairs(&request.headers) + pairs(&request.cookies) + body
}

fn log_hook_error(
    runtime: &crate::instance::PluginRuntime,
    plugin_id: &str,
    hook: &str,
    error: &PluginError,
) {
    if let Ok(mut logs) = runtime.logs.lock() {
        logs.push(format!("[plugin:{plugin_id}] {hook} hook failed: {error}"));
    }
}
