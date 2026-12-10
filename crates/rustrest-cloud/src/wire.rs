//! request/response shapes of the cloud API, in the `{"success","message","data"}` envelope.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Deserialize)]
pub(crate) struct Envelope<T> {
    #[serde(default)]
    pub message: String,
    pub data: Option<T>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Session {
    pub access_token: String,
    pub refresh_token: String,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct TokenPair {
    pub access_token: String,
    pub refresh_token: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct User {
    pub id: String,
    pub email: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    #[default]
    Editor,
    Viewer,
}

impl Role {
    pub const ALL: [Role; 3] = [Role::Viewer, Role::Editor, Role::Owner];

    pub fn can_edit(self) -> bool {
        matches!(self, Role::Owner | Role::Editor)
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Role::Owner => "Owner",
            Role::Editor => "Editor",
            Role::Viewer => "Viewer",
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub role: Role,
    #[serde(default)]
    pub is_personal: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TeamMember {
    pub user_id: String,
    pub role: Role,
    pub email: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CloudCollection {
    pub id: String,
    pub team_id: String,
    pub name: String,
    #[serde(default)]
    pub meta: Value,
    pub rev: i64,
    pub seq: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    Folder,
    Request,
}

/// folder/request as stored on the server
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireItem {
    pub uid: String,
    pub parent_uid: Option<String>,
    pub kind: ItemKind,
    #[serde(default)]
    pub sort_key: String,
    pub data: Value,
    pub rev: i64,
    #[serde(default)]
    pub seq: i64,
    #[serde(default)]
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Snapshot {
    pub collection: CloudCollection,
    pub items: Vec<WireItem>,
    pub seq: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChangeSet {
    /// present only when the collection's name/meta changed
    pub collection: Option<CloudCollection>,
    pub items: Vec<WireItem>,
    pub seq: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NewItem {
    pub uid: String,
    pub parent_uid: Option<String>,
    pub kind: ItemKind,
    pub sort_key: String,
    pub data: Value,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CreateCollection<'a> {
    pub name: &'a str,
    pub meta: &'a Value,
    pub items: &'a [NewItem],
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct UpdateCollection<'a> {
    pub base_rev: i64,
    pub name: &'a str,
    pub meta: &'a Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum ItemOp {
    Create {
        uid: String,
        parent_uid: Option<String>,
        kind: ItemKind,
        sort_key: String,
        data: Value,
    },
    Update {
        uid: String,
        base_rev: i64,
        parent_uid: Option<String>,
        sort_key: String,
        data: Value,
    },
    Delete {
        uid: String,
        base_rev: i64,
    },
}

impl ItemOp {
    pub fn uid(&self) -> &str {
        match self {
            ItemOp::Create { uid, .. }
            | ItemOp::Update { uid, .. }
            | ItemOp::Delete { uid, .. } => uid,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Batch<'a> {
    pub ops: &'a [ItemOp],
}

#[derive(Debug, Clone, Deserialize)]
pub struct OpResult {
    pub op: String,
    pub uid: String,
    /// 0 when the op was a no-op (e.g. deleting something already deleted)
    pub rev: i64,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BatchResult {
    pub results: Vec<OpResult>,
    pub seq: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConflictReason {
    Stale,
    Deleted,
    Missing,
    Exists,
    Invalid,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WireConflict {
    pub index: usize,
    pub uid: String,
    pub reason: ConflictReason,
    #[serde(default)]
    pub message: String,
    /// the server's copy, when it has one
    pub current: Option<WireItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ConflictBody {
    pub conflicts: Vec<WireConflict>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HistoryEntry {
    pub seq: i64,
    pub op: String,
    pub rev: i64,
    pub item_uid: Option<String>,
    pub actor_id: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CloudEnvironment {
    pub id: String,
    pub team_id: String,
    pub name: String,
    pub data: Value,
    pub rev: i64,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct EnvironmentBody<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<&'a str>,
    pub name: &'a str,
    pub data: &'a Value,
    pub base_rev: i64,
}

/// one entry of the user's notification center. `title` and `body` are
/// rendered by the server, `data` carries ids to act on (`team_id`, ...)
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Notification {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub data: Value,
    pub actor_id: Option<String>,
    pub read_at: Option<String>,
    pub created_at: String,
}

impl Notification {
    pub fn is_read(&self) -> bool {
        self.read_at.is_some()
    }

    /// the team this notification is about, if any
    pub fn team_id(&self) -> Option<&str> {
        self.data.get("team_id").and_then(Value::as_str)
    }

    /// the pending invite this notification asks to accept or decline
    pub fn invite_id(&self) -> Option<&str> {
        if self.kind != "team.invite" {
            return None;
        }
        self.data.get("invite_id").and_then(Value::as_str)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct NotificationPage {
    #[serde(default)]
    pub notifications: Vec<Notification>,
    #[serde(default)]
    pub unread_count: usize,
}

// ---- published docs ----

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocVisibility {
    #[default]
    Public,
    Password,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocLink {
    pub label: String,
    pub url: String,
}

/// white-label settings of a published docs site
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocBranding {
    #[serde(default)]
    pub site_title: String,
    #[serde(default)]
    pub logo_url: String,
    #[serde(default)]
    pub favicon_url: String,
    /// `#rrggbb`, empty for the default accent
    #[serde(default)]
    pub primary_color: String,
    /// `auto`, `light` or `dark`
    #[serde(default)]
    pub theme: String,
    #[serde(default)]
    pub footer_text: String,
    #[serde(default)]
    pub header_links: Vec<DocLink>,
    #[serde(default)]
    pub custom_css: String,
    #[serde(default)]
    pub hide_powered_by: bool,
}

/// DNS records that point a custom domain at the docs server
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct DocDnsSetup {
    pub cname_name: String,
    pub cname_target: String,
    pub txt_name: String,
    pub txt_value: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DocSite {
    pub id: String,
    pub collection_id: String,
    pub slug: String,
    pub published: bool,
    #[serde(default)]
    pub published_at: Option<String>,
    pub visibility: DocVisibility,
    #[serde(default)]
    pub has_password: bool,
    #[serde(default)]
    pub custom_domain: Option<String>,
    #[serde(default)]
    pub domain_verified: bool,
    #[serde(default)]
    pub branding: DocBranding,
    /// public link at /docs/{slug}
    pub url: String,
    /// https link on the custom domain, once verified
    #[serde(default)]
    pub domain_url: Option<String>,
    #[serde(default)]
    pub dns: Option<DocDnsSetup>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocSiteSettings {
    /// empty keeps the current slug (or picks one for a new site)
    pub slug: String,
    pub visibility: DocVisibility,
    /// None keeps the stored password, Some("") removes it
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub custom_domain: String,
    pub branding: DocBranding,
}
