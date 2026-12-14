//! The "Generate Code" modal: compiles the active request the same way
//! Send does (except scripts/plugin hooks) and hands it to a code generator.

use super::environment::EnvState;
use super::{Rustrest, WorkspaceContent};
use crate::collection::collection::PostmanCollection;
use crate::collection::env::Environment;
use crate::message::Message;
use crate::ui::codegen_modal::{
    CodegenMessage, CodegenModalState, CodegenPrefs, GeneratorInfo, GeneratorKey,
    GeneratorOptionInfo,
};
use crate::ui::tab::Tab;
use crate::ui::toast::toast::ToastStatus;
use iced::Task;
use iced::widget::text_editor;
use rustrest_core::KeyValuePair;
use rustrest_core::codegen::{
    self, CodegenBody, CodegenRequest, FormPartValue, OptionValues, RequestParts,
};
use rustrest_plugin_host::PluginManager;

pub fn open(app: &mut Rustrest) -> Task<Message> {
    let is_http = app
        .tabs
        .get(app.active_tab_index)
        .is_some_and(|t| matches!(t.content, WorkspaceContent::HttpRequest));
    if !is_http {
        return Task::done(Message::ShowToast(
            "Open an HTTP request to generate code for it".to_string(),
            ToastStatus::Info,
        ));
    }

    let manager = &mut app.plugins.plugin_manager;
    let tab = &app.tabs[app.active_tab_index].tab;
    let resolved = build_request(&app.collections, &app.env, manager, tab, true);
    let unresolved = build_request(&app.collections, &app.env, manager, tab, false);

    let mut generators: Vec<GeneratorInfo> = codegen::generators()
        .iter()
        .map(|g| GeneratorInfo::builtin(*g))
        .collect();
    generators.extend(
        manager
            .code_generators()
            .into_iter()
            .map(|(plugin_id, def)| GeneratorInfo {
                key: GeneratorKey::Plugin {
                    plugin_id,
                    generator_id: def.id,
                },
                label: def.label,
                syntax: def.syntax,
                options: def
                    .options
                    .into_iter()
                    .map(|o| GeneratorOptionInfo {
                        key: o.key,
                        label: o.label,
                        description: o.description,
                        default: o.default,
                    })
                    .collect(),
            }),
    );

    let mut state = CodegenModalState {
        request_name: tab.name.clone(),
        resolved,
        unresolved,
        generators,
        snippet: Ok(String::new()),
        code: text_editor::Content::new(),
    };
    regenerate(&mut state, &app.overlays.codegen_prefs, manager);
    app.overlays.codegen_modal = Some(state);
    super::plugins::drain_plugin_logs(app);
    Task::none()
}

pub fn update(app: &mut Rustrest, msg: CodegenMessage) -> Task<Message> {
    let prefs = &mut app.overlays.codegen_prefs;
    let Some(modal) = app.overlays.codegen_modal.as_mut() else {
        return Task::none();
    };

    match msg {
        CodegenMessage::LanguageSelected(lang) => prefs.generator = lang.key,
        CodegenMessage::OptionToggled(key, value) => {
            let generator = modal.generator(prefs).key.clone();
            prefs
                .options
                .entry(generator)
                .or_default()
                .insert(key, value);
        }
        CodegenMessage::ResolveVariablesToggled(value) => prefs.resolve_variables = value,
        // selection/navigation only, the snippet is read-only
        CodegenMessage::EditorAction(action) => {
            if !action.is_edit() {
                modal.code.perform(action);
            }
            return Task::none();
        }
        CodegenMessage::Copy => {
            let Ok(code) = modal.snippet.clone() else {
                return Task::none();
            };
            let label = modal.generator(prefs).label.clone();
            return Task::batch([
                iced::clipboard::write(code),
                Task::done(Message::ShowToast(
                    format!("Copied {label} snippet to clipboard"),
                    ToastStatus::Success,
                )),
            ]);
        }
        CodegenMessage::Close => {
            app.overlays.codegen_modal = None;
            return Task::none();
        }
    }

    regenerate(modal, prefs, &mut app.plugins.plugin_manager);
    super::plugins::drain_plugin_logs(app);
    Task::none()
}

/// re-renders the snippet for the current prefs, through the built-in
/// generator or the plugin that declared it.
fn regenerate(modal: &mut CodegenModalState, prefs: &CodegenPrefs, plugins: &mut PluginManager) {
    let generator = modal.generator(prefs).clone();
    let values = prefs.option_values(&generator);
    let snippet = match modal.request(prefs) {
        Err(e) => Err(format!("Couldn't build the request: {e}")),
        Ok(request) => match &generator.key {
            GeneratorKey::Builtin(id) => match codegen::find(id) {
                Some(builtin) => {
                    let mut options = OptionValues::default();
                    for option in builtin.options() {
                        if let Some(value) = values.get(option.key) {
                            options.set(option.key, *value);
                        }
                    }
                    Ok(builtin.generate(request, &options))
                }
                None => Err(format!("Unknown code generator '{id}'")),
            },
            GeneratorKey::Plugin {
                plugin_id,
                generator_id,
            } => plugins
                .generate_code(plugin_id, generator_id, to_plugin_request(request), values)
                .map_err(|e| {
                    format!("The '{plugin_id}' plugin couldn't generate this snippet: {e}")
                }),
        },
    };
    modal.set_snippet(snippet);
}

/// the core request, in the plugin SDK's serializable shape.
fn to_plugin_request(request: &CodegenRequest) -> rustrest_plugin_host::CodegenRequest {
    use rustrest_plugin_host::{CodegenBody as PBody, CodegenFormPart, CodegenFormValue};
    let body = match &request.body {
        CodegenBody::None => PBody::None,
        CodegenBody::Raw(s) => PBody::Raw(s.clone()),
        CodegenBody::UrlEncoded(pairs) => PBody::UrlEncoded(pairs.clone()),
        CodegenBody::FormData(parts) => PBody::FormData(
            parts
                .iter()
                .map(|p| CodegenFormPart {
                    name: p.name.clone(),
                    value: match &p.value {
                        FormPartValue::Text(s) => CodegenFormValue::Text(s.clone()),
                        FormPartValue::File(s) => CodegenFormValue::File(s.clone()),
                    },
                    content_type: p.content_type.clone(),
                })
                .collect(),
        ),
        CodegenBody::Binary(path) => PBody::Binary(path.clone()),
    };
    rustrest_plugin_host::CodegenRequest {
        method: request.method.clone(),
        url: request.url.clone(),
        headers: request.headers.clone(),
        cookies: request.cookies.clone(),
        body,
    }
}

/// compiles `tab` into a generator-ready request. With `resolve`, variables
/// come from the active environment, the collection and globals (in Send's
/// precedence); without it, `{{var}}` placeholders are left as typed.
fn build_request(
    collections: &[PostmanCollection],
    env_state: &EnvState,
    plugins: &mut PluginManager,
    tab: &Tab,
    resolve: bool,
) -> Result<CodegenRequest, String> {
    let collection = tab
        .collection_id
        .and_then(|c_id| collections.iter().find(|c| c.id == c_id));
    let collection_auth = collection.and_then(|c| c.auth.as_ref());

    let (env, collection_vars) = if resolve {
        let collection_vars = collection.map(|c| c.get_native_variables());
        let mut env = env_state
            .active_env_index
            .and_then(|i| env_state.environments.get(i))
            .cloned()
            .unwrap_or_else(|| Environment::new("__codegen"));

        // globals are the lowest-precedence source, as in `send_request`
        let is_defined = |vars: &[KeyValuePair], k: &str| {
            vars.iter()
                .any(|kv| kv.is_active && kv.key.trim() == k.trim())
        };
        for global in env_state.globals.iter().filter(|g| g.is_active) {
            let shadowed = is_defined(&env.variables, &global.key)
                || collection_vars
                    .as_deref()
                    .is_some_and(|vars| is_defined(vars, &global.key));
            if !shadowed {
                env.variables.push(global.clone());
            }
        }
        (Some(env), collection_vars)
    } else {
        (None, None)
    };

    let (url, raw_body, form_data, headers, cookies) =
        tab.compile_request_fields(&env, collection_vars.as_deref(), collection_auth, plugins)?;

    Ok(CodegenRequest::from_parts(RequestParts {
        method: tab.method.to_string(),
        url,
        body_type: tab.body_type,
        raw_body,
        form_data,
        binary_file_path: tab.binary_file_path.clone(),
        headers,
        cookies,
    }))
}
