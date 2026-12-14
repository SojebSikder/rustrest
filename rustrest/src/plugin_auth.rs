//! Auth types contributed by plugins (`Capability::AuthProvider`).
//!
//! The Authorization form is rendered deep inside tab views that never see
//! the `PluginManager`, so the active providers are mirrored into a
//! process-wide snapshot (like the theme colors), refreshed by `sync`
//! whenever plugins are loaded, toggled, installed or removed.

use rustrest_core::{AppliedAuth, RequestAuth};
use rustrest_plugin_host::{AuthContext, AuthProviderDef, PluginManager};
use std::sync::RwLock;

#[derive(Debug, Clone)]
pub struct PluginAuthProvider {
    pub plugin_id: String,
    pub def: AuthProviderDef,
}

impl PluginAuthProvider {
    /// each declared field paired with its default value, in order.
    pub fn default_fields(&self) -> Vec<(String, String)> {
        self.def
            .fields
            .iter()
            .map(|f| (f.key.clone(), f.default.clone()))
            .collect()
    }
}

static PROVIDERS: RwLock<Vec<PluginAuthProvider>> = RwLock::new(Vec::new());

/// refreshes the snapshot from the manager's active plugins.
pub fn sync(manager: &PluginManager) {
    let providers = manager
        .auth_providers()
        .into_iter()
        .map(|(plugin_id, def)| PluginAuthProvider { plugin_id, def })
        .collect();
    if let Ok(mut guard) = PROVIDERS.write() {
        *guard = providers;
    }
}

/// every auth provider an active plugin offers.
pub fn providers() -> Vec<PluginAuthProvider> {
    PROVIDERS.read().map(|p| p.clone()).unwrap_or_default()
}

pub fn find(plugin_id: &str, provider_id: &str) -> Option<PluginAuthProvider> {
    PROVIDERS.read().ok().and_then(|p| {
        p.iter()
            .find(|p| p.plugin_id == plugin_id && p.def.id == provider_id)
            .cloned()
    })
}

/// runs `auth` (an already variable-resolved `AuthType::Plugin` config)
/// through its plugin. Declared fields the user never filled in are sent
/// with their defaults.
pub fn apply(
    manager: &mut PluginManager,
    auth: &RequestAuth,
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &str,
) -> Result<AppliedAuth, String> {
    let provider = manager
        .auth_providers()
        .into_iter()
        .find(|(plugin_id, def)| *plugin_id == auth.plugin_id && def.id == auth.plugin_provider)
        .map(|(_, def)| def)
        .ok_or_else(|| {
            format!(
                "the auth type '{}' needs plugin '{}', which isn't installed or is disabled",
                auth.plugin_provider, auth.plugin_id
            )
        })?;

    let fields = provider
        .fields
        .iter()
        .map(|field| {
            let value = auth
                .plugin_fields
                .iter()
                .find(|(k, _)| *k == field.key)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| field.default.clone());
            (field.key.clone(), value)
        })
        .collect();

    let ctx = AuthContext {
        method: method.to_uppercase(),
        url: url.to_string(),
        headers: headers.to_vec(),
        body: body.to_string(),
        fields,
    };
    let result = manager
        .apply_auth(&auth.plugin_id, &auth.plugin_provider, ctx)
        .map_err(|e| format!("{} auth failed: {e}", provider.label))?;
    Ok(AppliedAuth {
        headers: result.headers,
        query_params: result.query_params,
    })
}
