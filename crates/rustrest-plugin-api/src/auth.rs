//! Types handed to a plugin's auth provider (see
//! [`crate::Capability::AuthProvider`] and [`crate::Plugin::apply_auth`]).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// the request being authorized, plus the values the user entered into the provider's fields.
/// Called every time the request is sent (and when code is generated for it),
/// after variables are resolved and before any `RequestHooks` plugin runs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuthContext {
    /// upper-cased HTTP method, e.g. `POST`.
    pub method: String,
    /// fully resolved URL, query string included.
    pub url: String,
    /// headers the request already carries, in order.
    pub headers: Vec<(String, String)>,
    /// raw body text (empty for form-data and binary bodies), for
    /// providers that sign over the payload.
    pub body: String,
    /// `AuthFieldDef::key` -> value, with `{{variables}}` already
    /// substituted. Every field the provider declared is present.
    pub fields: HashMap<String, String>,
}

impl AuthContext {
    /// the value of field `key`, or `""` if it's unset.
    pub fn field(&self, key: &str) -> &str {
        self.fields.get(key).map(String::as_str).unwrap_or("")
    }
}

/// what an auth provider adds to the request. Headers are appended
/// (an existing header with the same name is not removed).
/// query params are appended to the URL.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuthResult {
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    #[serde(default)]
    pub query_params: Vec<(String, String)>,
}

impl AuthResult {
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn query_param(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.query_params.push((name.into(), value.into()));
        self
    }
}
