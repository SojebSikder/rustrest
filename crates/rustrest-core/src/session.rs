use crate::collection::model::{CollectionItem, PostmanFolder, PostmanRequestNode};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SavedTabEntry {
    HttpRequest {
        request_id: Option<usize>,
        collection_id: Option<usize>,
        node: PostmanRequestNode,
        /// where the linked request sits in its collection. Request and
        /// collection ids are runtime-only (reassigned on every load), so
        /// this is what re-links the tab after a restart. `None` for
        /// standalone tabs and for sessions written by older versions.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        location: Option<RequestLocation>,
    },
    CollectionRoot {
        collection_id: usize,
    },
}

/// a restart-stable address for a request inside a persisted collection.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RequestLocation {
    /// index into the workspace's `collection_sources`.
    pub collection_index: usize,
    /// child indices walked from the collection root down to the request.
    pub item_path: Vec<usize>,
    /// the request's name, to verify the path still points at the same request.
    pub name: String,
}

/// a request that was added to a collection but never saved to disk, so it
/// wouldn't otherwise survive reloading the collection on the next start.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnsavedRequest {
    /// index into the workspace's `collection_sources`.
    pub collection_index: usize,
    /// names of the folders containing the request.
    pub folder_path: Vec<String>,
    /// position of the request among its parent's children.
    pub index: usize,
    pub node: PostmanRequestNode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedSession {
    pub tabs: Vec<SavedTabEntry>,
    pub active_tab_index: usize,
    pub next_tab_id: usize,
    pub next_request_id: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsaved_requests: Vec<UnsavedRequest>,
}

/// finds the request with `req_id` and returns its index path and name.
pub fn locate_request(items: &[CollectionItem], req_id: usize) -> Option<(Vec<usize>, String)> {
    for (i, item) in items.iter().enumerate() {
        match item {
            CollectionItem::Request(node) if node.id == req_id => {
                return Some((vec![i], node.name.clone()));
            }
            CollectionItem::Folder(folder) => {
                if let Some((mut path, name)) = locate_request(&folder.item, req_id) {
                    path.insert(0, i);
                    return Some((path, name));
                }
            }
            _ => {}
        }
    }
    None
}

/// resolves an index path from `locate_request` back to a request id, as
/// long as the request found there still has the expected `name`.
pub fn resolve_request(items: &[CollectionItem], item_path: &[usize], name: &str) -> Option<usize> {
    let (head, rest) = item_path.split_first()?;
    match items.get(*head)? {
        CollectionItem::Request(node) if rest.is_empty() && node.name == name => Some(node.id),
        CollectionItem::Folder(folder) if !rest.is_empty() => {
            resolve_request(&folder.item, rest, name)
        }
        _ => None,
    }
}

/// every request under `items` flagged unsaved, in tree order, as
/// `(folder_path, index_in_parent, node)`.
pub fn collect_unsaved_requests(
    items: &[CollectionItem],
) -> Vec<(Vec<String>, usize, PostmanRequestNode)> {
    fn walk(
        items: &[CollectionItem],
        path: &mut Vec<String>,
        out: &mut Vec<(Vec<String>, usize, PostmanRequestNode)>,
    ) {
        for (i, item) in items.iter().enumerate() {
            match item {
                CollectionItem::Request(node) if node.unsaved => {
                    out.push((path.clone(), i, node.clone()));
                }
                CollectionItem::Folder(folder) => {
                    path.push(folder.name.clone());
                    walk(&folder.item, path, out);
                    path.pop();
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(items, &mut Vec::new(), &mut out);
    out
}

/// puts an unsaved request back at `index` under `folder_path`, creating
/// (unsaved) folders along the path that no longer exist. Requests must be
/// restored in the order `collect_unsaved_requests` returned them so each
/// lands at its original position.
pub fn restore_unsaved_request(
    items: &mut Vec<CollectionItem>,
    folder_path: &[String],
    index: usize,
    mut node: PostmanRequestNode,
) {
    let mut target = items;
    for name in folder_path {
        let pos = match target
            .iter()
            .position(|i| matches!(i, CollectionItem::Folder(f) if f.name == *name))
        {
            Some(pos) => pos,
            None => {
                target.push(CollectionItem::Folder(PostmanFolder {
                    name: name.clone(),
                    uid: None,
                    protocol_profile_behavior: None,
                    item: Vec::new(),
                    event: None,
                    description: None,
                    unsaved: true,
                }));
                target.len() - 1
            }
        };
        let CollectionItem::Folder(folder) = &mut target[pos] else {
            unreachable!()
        };
        target = &mut folder.item;
    }
    node.unsaved = true;
    let index = index.min(target.len());
    target.insert(index, CollectionItem::Request(node));
}

fn session_path(app_name: &str) -> Option<PathBuf> {
    let dir = dirs::data_dir()?.join(app_name);
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("session.json"))
}

pub fn save(session: &SavedSession, app_name: &str) {
    if let Some(path) = session_path(app_name) {
        if let Ok(json) = serde_json::to_string_pretty(session) {
            let _ = std::fs::write(path, json);
        }
    }
}

pub fn load(app_name: &str) -> Option<SavedSession> {
    let path = session_path(app_name)?;
    let content = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}
