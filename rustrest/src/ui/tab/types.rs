use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestSubTab {
    Params,
    Auth,
    Headers,
    Body,
    Cookies,
    Scripts,
    Docs,
}

impl RequestSubTab {
    pub const ALL: [Self; 7] = [
        Self::Docs,
        Self::Params,
        Self::Auth,
        Self::Headers,
        Self::Body,
        Self::Cookies,
        Self::Scripts,
    ];

    pub fn name(&self) -> &str {
        match self {
            Self::Docs => "Docs",
            Self::Params => "Params",
            Self::Auth => "Authorization",
            Self::Headers => "Headers",
            Self::Body => "Body",
            Self::Cookies => "Cookies",
            Self::Scripts => "Scripts",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptTab {
    PreRequest,
    PostResponse,
}

impl ScriptTab {
    pub const ALL: [Self; 2] = [Self::PreRequest, Self::PostResponse];

    pub fn label(&self) -> &str {
        match self {
            Self::PreRequest => "Pre-request",
            Self::PostResponse => "Post-response",
        }
    }
}

pub use rustrest_core::http::PhaseTimings;
pub use rustrest_core::{BodyType, FormDataRow, FormDataType, KeyValuePair};

/// a saved snapshot of a response
#[derive(Debug, Clone)]
pub struct SavedResponse {
    pub name: String,
    pub status: u16,
    pub body: String,
    pub headers: std::collections::HashMap<String, String>,
    pub elapsed_ms: u128,
    pub timings: PhaseTimings,
    pub request_size: u64,
    pub response_size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawType {
    Text,
    JavaScript,
    Json,
    Html,
    Xml,
}

impl RawType {
    pub const ALL: [Self; 5] = [
        Self::Text,
        Self::JavaScript,
        Self::Json,
        Self::Html,
        Self::Xml,
    ];

    /// syntax-highlighting token for the raw body editor. `None` for plain text
    pub fn syntax(&self) -> Option<&'static str> {
        match self {
            Self::Text => None,
            Self::JavaScript => Some("js"),
            Self::Json => Some("json"),
            Self::Html => Some("html"),
            Self::Xml => Some("xml"),
        }
    }
}

impl std::fmt::Display for RawType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text => write!(f, "Text"),
            Self::JavaScript => write!(f, "JavaScript"),
            Self::Json => write!(f, "JSON"),
            Self::Html => write!(f, "HTML"),
            Self::Xml => write!(f, "XML"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseView {
    Raw,
    Json,
    /// the rendered body: an image for image/SVG responses, a summary for
    /// other binary ones, the plain text otherwise
    Preview,
    /// hex dump of the raw bytes
    Hex,
    /// the raw bytes Base64-encoded
    Base64,
}

impl ResponseView {
    /// the formats offered by the Pretty tab's dropdown
    pub const PRETTY_FORMATS: [ResponseView; 3] =
        [ResponseView::Json, ResponseView::Hex, ResponseView::Base64];

    /// which Pretty / Raw / Preview tab this view belongs to
    pub fn mode(self) -> ResponseMode {
        match self {
            ResponseView::Raw => ResponseMode::Raw,
            ResponseView::Preview => ResponseMode::Preview,
            ResponseView::Json | ResponseView::Hex | ResponseView::Base64 => ResponseMode::Pretty,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            ResponseView::Raw => "Raw",
            ResponseView::Json => "JSON",
            ResponseView::Preview => "Preview",
            ResponseView::Hex => "Hex",
            ResponseView::Base64 => "Base64",
        }
    }
}

impl fmt::Display for ResponseView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.label())
    }
}

/// the Postman-style Pretty / Raw / Preview tabs above the response body
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseMode {
    /// formatted body; the format (JSON, Hex, Base64) is picked in a dropdown
    Pretty,
    Raw,
    Preview,
}

impl ResponseMode {
    pub const ALL: [ResponseMode; 3] = [
        ResponseMode::Pretty,
        ResponseMode::Raw,
        ResponseMode::Preview,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ResponseMode::Pretty => "Pretty",
            ResponseMode::Raw => "Raw",
            ResponseMode::Preview => "Preview",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseSubTab {
    Body,
    Cookies,
    Headers,
    TestResults,
}

impl ResponseSubTab {
    pub const ALL: [ResponseSubTab; 4] = [
        ResponseSubTab::Body,
        ResponseSubTab::Cookies,
        ResponseSubTab::Headers,
        ResponseSubTab::TestResults,
    ];

    pub fn label(&self) -> &str {
        match self {
            ResponseSubTab::Body => "Body",
            ResponseSubTab::Cookies => "Cookies",
            ResponseSubTab::Headers => "Headers",
            ResponseSubTab::TestResults => "Test Results",
        }
    }
}
