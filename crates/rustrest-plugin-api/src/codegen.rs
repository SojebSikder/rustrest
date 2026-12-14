//! Types handed to a plugin's code generator (see
//! [`crate::Capability::CodeGenerator`] and [`crate::Plugin::generate_code`]).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// a request, already compiled the way Send compiles it (auth applied,
/// variables resolved unless the user turned that off), ready to be turned
/// into a snippet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodegenRequest {
    /// upper-cased, e.g. `GET` or a custom `PURGE`.
    pub method: String,
    pub url: String,
    /// non-blank header names, trimmed, in the user's order.
    pub headers: Vec<(String, String)>,
    /// non-blank cookie names, trimmed. Emit them as a `Cookie` header or
    /// through whatever API is idiomatic for the target.
    pub cookies: Vec<(String, String)>,
    pub body: CodegenBody,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum CodegenBody {
    /// no body; always the case for GET and HEAD.
    #[default]
    None,
    /// raw text, GraphQL payloads included.
    Raw(String),
    /// decoded `x-www-form-urlencoded` pairs, so the generator can encode
    /// them in whatever way is idiomatic for the target.
    UrlEncoded(Vec<(String, String)>),
    /// multipart parts. Any user-set `Content-Type` header has already been
    /// removed, since the encoder sets its own boundary.
    FormData(Vec<CodegenFormPart>),
    /// path to the file sent as the body.
    Binary(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodegenFormPart {
    pub name: String,
    pub value: CodegenFormValue,
    /// explicit part `Content-Type`, if the user set one.
    #[serde(default)]
    pub content_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum CodegenFormValue {
    Text(String),
    /// path to a file on the user's machine.
    File(String),
}

/// the user's choices for a generator's boolean options, keyed by
/// `CodegenOptionDef::key`. Every option the generator declared is present,
/// with its default filled in if the user never touched it.
pub type CodegenOptions = HashMap<String, bool>;
