use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogEntry {
    pub id: String,
    #[serde(default)]
    pub asset_id: String,
    #[serde(default)]
    pub root_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub relative_path: String,
    #[serde(default)]
    pub extension: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub last_modified: u64,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default = "default_present")]
    pub health: String,
    #[serde(default = "default_original")]
    pub kind: String,
    #[serde(default)]
    pub asset_revision: Option<u64>,
    #[serde(default)]
    pub fingerprint_status: Option<String>,
    #[serde(default)]
    pub fingerprint_sha256: Option<String>,
}

fn default_present() -> String {
    "present".into()
}
fn default_original() -> String {
    "original".into()
}

impl CatalogEntry {
    pub fn is_raw(&self) -> bool {
        let ext = self.extension.to_ascii_lowercase();
        let name = self.name.to_ascii_lowercase();
        ext == ".nef" || ext == "nef" || name.ends_with(".nef")
    }

    pub fn is_virtual(&self) -> bool {
        self.kind == "virtual"
    }

    pub fn label(&self) -> &str {
        self.display_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.name)
    }

    pub fn parent_folder(&self) -> &str {
        match self.relative_path.rfind('/') {
            Some(idx) => &self.relative_path[..idx],
            None => "",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryMetadata {
    #[serde(default = "default_none_pick")]
    pub pick: String,
    #[serde(default)]
    pub rating: u8,
    #[serde(default)]
    pub color_label: Option<String>,
    #[serde(default)]
    pub develop: Option<Value>,
    #[serde(default)]
    pub updated_at: Option<u64>,
    #[serde(default)]
    pub develop_updated_at: Option<u64>,
}

fn default_none_pick() -> String {
    "none".into()
}

impl Default for EntryMetadata {
    fn default() -> Self {
        Self {
            pick: "none".into(),
            rating: 0,
            color_label: None,
            develop: None,
            updated_at: None,
            develop_updated_at: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CatalogView {
    All,
    Quick,
    Duplicates,
    Folder(String),
    Album(String),
    Smart(String),
    Archive,
}

impl Default for CatalogView {
    fn default() -> Self {
        Self::All
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionNode {
    pub id: String,
    pub kind: String, // "set" | "album" | "smart"
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub order: i64,
    #[serde(default)]
    pub entry_ids: Vec<String>,
    #[serde(default)]
    pub rule: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeywordNode {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub synonyms: Vec<String>,
    #[serde(default = "default_true")]
    pub export: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoStack {
    pub id: String,
    pub cover_entry_id: String,
    pub member_entry_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryWorkspaceState {
    #[serde(default = "default_one_u32")]
    pub version: u32,
    #[serde(default)]
    pub collections: Vec<CollectionNode>,
    #[serde(default)]
    pub keywords: Vec<KeywordNode>,
    #[serde(default)]
    pub entry_keyword_ids: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub stacks: Vec<PhotoStack>,
    #[serde(default)]
    pub quick_entry_ids: Vec<String>,
    #[serde(default)]
    pub target_album_id: Option<String>,
    #[serde(default)]
    pub excluded_entry_ids: Vec<String>,
    #[serde(default)]
    pub analysis_by_entry_id: HashMap<String, Value>,
    #[serde(default)]
    pub metadata_overrides_by_entry_id: HashMap<String, Value>,
    #[serde(default)]
    pub metadata_presets: Vec<Value>,
    #[serde(default)]
    pub metadata_sync_by_entry_id: HashMap<String, Value>,
}

fn default_one_u32() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryViewSettings {
    #[serde(default = "default_sort")]
    pub sort: String, // "name" | "date" | "rating" | "pick"
    #[serde(default = "default_sort_dir")]
    pub sort_direction: String, // "ascending" | "descending"
    #[serde(default = "default_all")]
    pub format_filter: String, // "all" | "raw" | "standard"
    #[serde(default = "default_all")]
    pub curation_filter: String, // "all" | "picked" | "rejected" | "unpicked" | "rated" | "rating-1..5" | "label-red..purple"
    #[serde(default)]
    pub text_query: String,
    #[serde(default = "default_thumb_size")]
    pub thumb_size: u32,
    #[serde(default = "default_view_mode")]
    pub view_mode: String, // "dynamic" | "grid"
    #[serde(default)]
    pub expanded_stack_ids: Vec<String>,
    #[serde(default)]
    pub expanded_collection_ids: Vec<String>,
    #[serde(default)]
    pub auto_advance: bool,
    #[serde(default = "default_true")]
    pub show_filmstrip: bool,
    #[serde(default = "default_true")]
    pub linked_compare: bool,
    #[serde(default)]
    pub experimental_tools: bool,
}

fn default_sort() -> String {
    "date".into()
}
fn default_sort_dir() -> String {
    "descending".into()
}
fn default_all() -> String {
    "all".into()
}
fn default_thumb_size() -> u32 {
    180
}
fn default_view_mode() -> String {
    "dynamic".into()
}

impl Default for LibraryViewSettings {
    fn default() -> Self {
        Self {
            sort: "date".into(),
            sort_direction: "descending".into(),
            format_filter: "all".into(),
            curation_filter: "all".into(),
            text_query: String::new(),
            thumb_size: 180,
            view_mode: "dynamic".into(),
            expanded_stack_ids: Vec::new(),
            expanded_collection_ids: Vec::new(),
            auto_advance: false,
            show_filmstrip: true,
            linked_compare: true,
            experimental_tools: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FolderNode {
    pub name: String,
    pub path: String,
    pub photo_count: usize,
    pub children: Vec<FolderNode>,
}

pub fn build_folder_tree(entries: &[CatalogEntry]) -> (usize, Vec<FolderNode>) {
    let mut root_count = 0usize;
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut all_dirs: HashSet<String> = HashSet::new();

    for entry in entries {
        let parent = entry.parent_folder();
        if parent.is_empty() {
            root_count += 1;
            continue;
        }
        *counts.entry(parent.to_owned()).or_insert(0) += 1;
        let mut prefix = String::new();
        for seg in parent.split('/') {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(seg);
            all_dirs.insert(prefix.clone());
        }
    }

    fn build_level(
        prefix: &str,
        all_dirs: &HashSet<String>,
        counts: &HashMap<String, usize>,
    ) -> Vec<FolderNode> {
        let mut direct: Vec<String> = all_dirs
            .iter()
            .filter(|dir| {
                if prefix.is_empty() {
                    !dir.contains('/')
                } else if let Some(rest) = dir.strip_prefix(prefix).and_then(|s| s.strip_prefix('/'))
                {
                    !rest.contains('/')
                } else {
                    false
                }
            })
            .cloned()
            .collect();
        direct.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
        direct
            .into_iter()
            .map(|path| {
                let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
                let photo_count = *counts.get(&path).unwrap_or(&0);
                let children = build_level(&path, all_dirs, counts);
                FolderNode {
                    name,
                    path,
                    photo_count,
                    children,
                }
            })
            .collect()
    }

    (root_count, build_level("", &all_dirs, &counts))
}

pub fn normalize_search(text: &str) -> String {
    text.nfkd()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub fn entry_is_edited(meta: Option<&EntryMetadata>) -> bool {
    let Some(m) = meta else {
        return false;
    };
    let Some(dev) = &m.develop else {
        return false;
    };
    crate::v3::DevelopDocumentV3::from_json(dev)
        .map(|d| d.is_edited())
        .unwrap_or(false)
}

pub fn entry_capture_time(entry: &CatalogEntry, workspace: &LibraryWorkspaceState) -> Option<u64> {
    if let Some(ov) = workspace.metadata_overrides_by_entry_id.get(&entry.id) {
        if let Some(ct) = ov.get("captureTime") {
            if let Some(ts) = ct.as_u64() {
                return Some(ts);
            }
            if ct.get("kind").and_then(Value::as_str) == Some("clear") {
                return None;
            }
            if let Some(sk) = ct.get("value").and_then(|v| v.get("sortKey")).and_then(Value::as_u64) {
                return Some(sk);
            }
        }
    }
    if let Some(an) = workspace.analysis_by_entry_id.get(&entry.id)
        && let Some(ts) = an
            .get("captureTime")
            .and_then(Value::as_u64)
            .or_else(|| an.get("captureTimestamp").and_then(Value::as_u64))
    {
        return Some(ts);
    }
    if entry.last_modified > 0 {
        Some(entry.last_modified)
    } else {
        None
    }
}

fn entry_search_text(
    entry: &CatalogEntry,
    workspace: &LibraryWorkspaceState,
    kw_names: &HashMap<&str, String>,
    album_names_by_entry: &HashMap<&str, Vec<&str>>,
) -> String {
    let mut parts = Vec::<String>::new();
    parts.push(entry.name.clone());
    if let Some(dn) = &entry.display_name {
        parts.push(dn.clone());
    }
    parts.push(entry.relative_path.clone());
    if let Some(an) = workspace.analysis_by_entry_id.get(&entry.id) {
        for key in ["camera", "lens", "make", "model", "city", "state", "country", "title", "caption"] {
            if let Some(s) = an.get(key).and_then(Value::as_str) {
                parts.push(s.to_owned());
            }
        }
    }
    if let Some(ov) = workspace.metadata_overrides_by_entry_id.get(&entry.id) {
        for key in ["title", "caption", "copyright"] {
            if let Some(s) = ov.get(key).and_then(Value::as_str) {
                parts.push(s.to_owned());
            }
        }
    }
    if let Some(kw_ids) = workspace.entry_keyword_ids.get(&entry.id) {
        for kid in kw_ids {
            if let Some(name) = kw_names.get(kid.as_str()) {
                parts.push(name.clone());
            }
        }
    }
    if let Some(albums) = album_names_by_entry.get(entry.id.as_str()) {
        for a in albums {
            parts.push((*a).to_owned());
        }
    }
    normalize_search(&parts.join(" "))
}

pub fn evaluate_smart_rule(
    rule: &Value,
    entry: &CatalogEntry,
    meta: Option<&EntryMetadata>,
    workspace: &LibraryWorkspaceState,
    search_text: &str,
) -> bool {
    let Some(obj) = rule.as_object() else {
        return true;
    };
    if let Some(children) = obj
        .get("children")
        .and_then(Value::as_array)
        .or_else(|| obj.get("rules").and_then(Value::as_array))
    {
        let match_any = obj.get("match").and_then(Value::as_str) == Some("any");
        if children.is_empty() {
            return true;
        }
        return if match_any {
            children
                .iter()
                .any(|r| evaluate_smart_rule(r, entry, meta, workspace, search_text))
        } else {
            children
                .iter()
                .all(|r| evaluate_smart_rule(r, entry, meta, workspace, search_text))
        };
    }
    let field = obj.get("field").and_then(Value::as_str).unwrap_or("");
    let op = obj.get("operator").and_then(Value::as_str).unwrap_or("contains");
    let val = obj.get("value");

    match field {
        "filename" | "path" | "format" | "camera" | "lens" | "location" | "album" | "keyword" => {
            let actual = match field {
                "filename" => Some(entry.name.clone()),
                "path" => Some(entry.relative_path.clone()),
                "format" => Some(if entry.is_raw() { "raw" } else { "standard" }.into()),
                "camera" => workspace
                    .analysis_by_entry_id
                    .get(&entry.id)
                    .and_then(|a| a.get("camera").and_then(Value::as_str))
                    .map(str::to_owned),
                "lens" => workspace
                    .analysis_by_entry_id
                    .get(&entry.id)
                    .and_then(|a| a.get("lens").and_then(Value::as_str))
                    .map(str::to_owned),
                "location" => workspace
                    .analysis_by_entry_id
                    .get(&entry.id)
                    .and_then(|a| {
                        let parts: Vec<&str> = ["city", "state", "country"]
                            .into_iter()
                            .filter_map(|k| a.get(k).and_then(Value::as_str))
                            .filter(|s| !s.is_empty())
                            .collect();
                        if parts.is_empty() {
                            None
                        } else {
                            Some(parts.join(" "))
                        }
                    }),
                "album" => {
                    let names: Vec<&str> = workspace
                        .collections
                        .iter()
                        .filter(|c| c.kind == "album" && c.entry_ids.iter().any(|id| id == &entry.id))
                        .map(|c| c.name.as_str())
                        .collect();
                    if names.is_empty() {
                        None
                    } else {
                        Some(names.join(" "))
                    }
                }
                "keyword" => {
                    let kw_ids = workspace.entry_keyword_ids.get(&entry.id);
                    let names: Vec<&str> = kw_ids
                        .map(|ids| {
                            ids.iter()
                                .filter_map(|kid| {
                                    workspace.keywords.iter().find(|k| &k.id == kid).map(|k| k.name.as_str())
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if names.is_empty() {
                        None
                    } else {
                        Some(names.join(" "))
                    }
                }
                _ => Some(search_text.to_owned()),
            };
            if op == "missing" {
                return actual.as_deref().is_none_or(|s| s.trim().is_empty());
            }
            let target = normalize_search(val.and_then(Value::as_str).unwrap_or(""));
            let actual_norm = normalize_search(actual.as_deref().unwrap_or(""));
            match op {
                "equals" => actual_norm == target,
                "notEquals" => actual_norm != target,
                "notContains" => !actual_norm.contains(&target),
                _ => actual_norm.contains(&target),
            }
        }
        "rating" | "iso" | "focalLength" | "captureTime" => {
            let actual = match field {
                "rating" => Some(meta.map_or(0.0, |m| m.rating as f64)),
                "iso" => workspace
                    .analysis_by_entry_id
                    .get(&entry.id)
                    .and_then(|a| a.get("iso").and_then(Value::as_f64)),
                "focalLength" => workspace
                    .analysis_by_entry_id
                    .get(&entry.id)
                    .and_then(|a| a.get("focalLength").and_then(Value::as_f64)),
                "captureTime" => entry_capture_time(entry, workspace).map(|t| t as f64),
                _ => None,
            };
            if op == "missing" {
                return actual.is_none();
            }
            let Some(a) = actual else {
                return false;
            };
            let target = val
                .and_then(Value::as_f64)
                .or_else(|| val.and_then(Value::as_str).and_then(|s| s.parse::<f64>().ok()))
                .unwrap_or(0.0);
            match op {
                "equals" => (a - target).abs() < 1e-6,
                "notEquals" => (a - target).abs() >= 1e-6,
                "atLeast" => a >= target,
                "atMost" => a <= target,
                _ => true,
            }
        }
        "pick" | "label" | "edited" => {
            if field == "edited" {
                let is_ed = entry_is_edited(meta);
                if op == "missing" {
                    return !is_ed;
                }
                let target_bool = val
                    .and_then(Value::as_bool)
                    .unwrap_or_else(|| val.and_then(Value::as_str) != Some("unedited") && val.and_then(Value::as_str) != Some("false"));
                return if op == "notEquals" {
                    is_ed != target_bool
                } else {
                    is_ed == target_bool
                };
            }
            let actual = match field {
                "pick" => Some(meta.map_or("none", |m| m.pick.as_str()).to_owned()),
                "label" => meta.and_then(|m| m.color_label.clone()),
                _ => None,
            };
            if op == "missing" {
                return actual.is_none() || actual.as_deref() == Some("none");
            }
            let target = val.and_then(Value::as_str).unwrap_or("");
            if op == "notEquals" {
                actual.as_deref() != Some(target)
            } else {
                actual.as_deref() == Some(target)
            }
        }
        _ => true,
    }
}

pub fn count_smart_rule_matches(
    rule: &Value,
    entries: &[CatalogEntry],
    entry_metadata: &HashMap<String, EntryMetadata>,
    archived_ids: &HashSet<String>,
    workspace: &LibraryWorkspaceState,
) -> usize {
    let excluded: HashSet<&str> = workspace
        .excluded_entry_ids
        .iter()
        .map(String::as_str)
        .collect();
    let mut kw_names: HashMap<&str, String> = HashMap::new();
    for kw in &workspace.keywords {
        let mut s = kw.name.clone();
        if !kw.synonyms.is_empty() {
            s.push(' ');
            s.push_str(&kw.synonyms.join(" "));
        }
        kw_names.insert(&kw.id, s);
    }
    let mut album_names_by_entry: HashMap<&str, Vec<&str>> = HashMap::new();
    for col in &workspace.collections {
        if col.kind == "album" {
            for eid in &col.entry_ids {
                album_names_by_entry
                    .entry(eid.as_str())
                    .or_default()
                    .push(col.name.as_str());
            }
        }
    }
    entries
        .iter()
        .filter(|entry| {
            if archived_ids.contains(&entry.id) || excluded.contains(entry.id.as_str()) {
                return false;
            }
            let search = entry_search_text(entry, workspace, &kw_names, &album_names_by_entry);
            evaluate_smart_rule(
                rule,
                entry,
                entry_metadata.get(&entry.id),
                workspace,
                &search,
            )
        })
        .count()
}

#[derive(Clone, Debug)]
pub struct LibraryQueryResult {
    pub visible_entry_ids: Vec<String>,
    pub viewer_entry_ids: Vec<String>,
    pub stack_counts: HashMap<String, usize>,
    pub photo_count: usize,
}

pub fn resolve_library_result(
    entries: &[CatalogEntry],
    entry_metadata: &HashMap<String, EntryMetadata>,
    archived_ids: &HashSet<String>,
    workspace: &LibraryWorkspaceState,
    view: &CatalogView,
    settings: &LibraryViewSettings,
) -> LibraryQueryResult {
    let excluded: HashSet<&str> = workspace
        .excluded_entry_ids
        .iter()
        .map(String::as_str)
        .collect();
    let quick_set: HashSet<&str> = workspace
        .quick_entry_ids
        .iter()
        .map(String::as_str)
        .collect();

    let mut kw_names: HashMap<&str, String> = HashMap::new();
    for kw in &workspace.keywords {
        let mut s = kw.name.clone();
        if !kw.synonyms.is_empty() {
            s.push(' ');
            s.push_str(&kw.synonyms.join(" "));
        }
        kw_names.insert(&kw.id, s);
    }
    let mut album_names_by_entry: HashMap<&str, Vec<&str>> = HashMap::new();
    for col in &workspace.collections {
        if col.kind == "album" {
            for eid in &col.entry_ids {
                album_names_by_entry
                    .entry(eid.as_str())
                    .or_default()
                    .push(col.name.as_str());
            }
        }
    }

    let album_member_set: Option<HashSet<&str>> = match view {
        CatalogView::Album(id) => workspace
            .collections
            .iter()
            .find(|c| c.id == *id)
            .map(|c| c.entry_ids.iter().map(String::as_str).collect()),
        _ => None,
    };
    let smart_rule: Option<&Value> = match view {
        CatalogView::Smart(id) => workspace
            .collections
            .iter()
            .find(|c| c.id == *id)
            .and_then(|c| c.rule.as_ref()),
        _ => None,
    };

    let query_tokens: Vec<String> = normalize_search(&settings.text_query)
        .split_whitespace()
        .map(str::to_owned)
        .collect();

    let mut matched: Vec<&CatalogEntry> = Vec::new();
    for entry in entries {
        if excluded.contains(entry.id.as_str()) {
            continue;
        }
        let is_archived = archived_ids.contains(&entry.id);
        match view {
            CatalogView::Archive => {
                if !is_archived {
                    continue;
                }
            }
            _ => {
                if is_archived {
                    continue;
                }
            }
        }

        // Scope filter
        match view {
            CatalogView::All | CatalogView::Archive | CatalogView::Duplicates => {}
            CatalogView::Quick => {
                if !quick_set.contains(entry.id.as_str()) {
                    continue;
                }
            }
            CatalogView::Folder(folder) => {
                if folder.is_empty() {
                    if !entry.parent_folder().is_empty() {
                        continue;
                    }
                } else {
                    let parent = entry.parent_folder();
                    if parent != folder
                        && !parent
                            .strip_prefix(folder.as_str())
                            .is_some_and(|r| r.starts_with('/'))
                    {
                        continue;
                    }
                }
            }
            CatalogView::Album(_) => {
                if !album_member_set
                    .as_ref()
                    .is_some_and(|set| set.contains(entry.id.as_str()))
                {
                    continue;
                }
            }
            CatalogView::Smart(_) => {
                let search =
                    entry_search_text(entry, workspace, &kw_names, &album_names_by_entry);
                if let Some(rule) = smart_rule
                    && !evaluate_smart_rule(
                        rule,
                        entry,
                        entry_metadata.get(&entry.id),
                        workspace,
                        &search,
                    )
                {
                    continue;
                }
            }
        }

        // Format filter
        match settings.format_filter.as_str() {
            "raw" if !entry.is_raw() => continue,
            "standard" if entry.is_raw() => continue,
            _ => {}
        }

        // Curation filter
        let meta = entry_metadata.get(&entry.id);
        let pick = meta.map_or("none", |m| m.pick.as_str());
        let rating = meta.map_or(0, |m| m.rating);
        let color_label = meta.and_then(|m| m.color_label.as_deref());
        let curation_ok = match settings.curation_filter.as_str() {
            "all" => true,
            "picked" => pick == "pick",
            "rejected" => pick == "reject",
            "unpicked" => pick == "none",
            "rated" => rating > 0,
            "rating-1" => rating == 1,
            "rating-2" => rating == 2,
            "rating-3" => rating == 3,
            "rating-4" => rating == 4,
            "rating-5" => rating == 5,
            "label-red" => color_label == Some("red"),
            "label-yellow" => color_label == Some("yellow"),
            "label-green" => color_label == Some("green"),
            "label-blue" => color_label == Some("blue"),
            "label-purple" => color_label == Some("purple"),
            _ => true,
        };
        if !curation_ok {
            continue;
        }

        // Text search
        if !query_tokens.is_empty() {
            let search = entry_search_text(entry, workspace, &kw_names, &album_names_by_entry);
            if !query_tokens.iter().all(|tok| search.contains(tok.as_str())) {
                continue;
            }
        }

        matched.push(entry);
    }

    // Sort deterministically
    let desc = settings.sort_direction == "descending";
    matched.sort_by(|a, b| {
        let ord = match settings.sort.as_str() {
            "date" => {
                let ta = entry_capture_time(a, workspace);
                let tb = entry_capture_time(b, workspace);
                match (ta, tb) {
                    (Some(x), Some(y)) => {
                        let o = x.cmp(&y);
                        if desc { o.reverse() } else { o }
                    }
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => Ordering::Equal,
                }
            }
            "rating" => {
                let ra = entry_metadata.get(&a.id).map_or(0, |m| m.rating);
                let rb = entry_metadata.get(&b.id).map_or(0, |m| m.rating);
                let o = ra.cmp(&rb);
                if desc { o.reverse() } else { o }
            }
            "pick" => {
                let rank = |id: &str| match entry_metadata.get(id).map_or("none", |m| m.pick.as_str()) {
                    "pick" => 0,
                    "none" => 1,
                    _ => 2,
                };
                let o = rank(&a.id).cmp(&rank(&b.id));
                if desc { o.reverse() } else { o }
            }
            _ => {
                let o = a.name.to_lowercase().cmp(&b.name.to_lowercase());
                if desc { o.reverse() } else { o }
            }
        };
        ord.then_with(|| a.relative_path.cmp(&b.relative_path))
            .then_with(|| a.id.cmp(&b.id))
    });

    let viewer_entry_ids: Vec<String> = matched.iter().map(|e| e.id.clone()).collect();
    let photo_count = viewer_entry_ids.len();

    // Collapse unexpanded stacks for grid display while preserving flat viewer_entry_ids.
    let expanded: HashSet<&str> = settings
        .expanded_stack_ids
        .iter()
        .map(String::as_str)
        .collect();
    let mut stack_by_member: HashMap<&str, &PhotoStack> = HashMap::new();
    for st in &workspace.stacks {
        for m in &st.member_entry_ids {
            stack_by_member.insert(m.as_str(), st);
        }
    }

    let mut visible_entry_ids = Vec::with_capacity(viewer_entry_ids.len());
    let mut stack_counts = HashMap::new();
    let mut seen_stacks = HashSet::<&str>::new();
    let matched_set: HashSet<&str> = viewer_entry_ids.iter().map(String::as_str).collect();

    for id in &viewer_entry_ids {
        if let Some(st) = stack_by_member.get(id.as_str()) {
            let matching_in_stack: Vec<&str> = st
                .member_entry_ids
                .iter()
                .map(String::as_str)
                .filter(|m| matched_set.contains(*m))
                .collect();
            if matching_in_stack.len() > 1 && !expanded.contains(st.id.as_str()) {
                if seen_stacks.insert(st.id.as_str()) {
                    let cover = if matched_set.contains(st.cover_entry_id.as_str()) {
                        st.cover_entry_id.clone()
                    } else {
                        id.clone()
                    };
                    stack_counts.insert(cover.clone(), matching_in_stack.len());
                    visible_entry_ids.push(cover);
                }
                continue;
            }
        }
        visible_entry_ids.push(id.clone());
    }

    LibraryQueryResult {
        visible_entry_ids,
        viewer_entry_ids,
        stack_counts,
        photo_count,
    }
}

#[derive(Clone, Debug)]
pub struct DuplicateGroup {
    pub key: String,
    pub sha256: String,
    pub size: u64,
    pub member_ids: Vec<String>,
    pub default_keeper_id: String,
    pub reclaimable_bytes: u64,
}

pub fn build_exact_duplicate_groups(
    entries: &[CatalogEntry],
    archived_ids: &HashSet<String>,
) -> Vec<DuplicateGroup> {
    let mut by_asset: HashMap<&str, &CatalogEntry> = HashMap::new();
    for e in entries {
        if e.health != "present" {
            continue;
        }
        let key = if e.asset_id.is_empty() {
            e.id.as_str()
        } else {
            e.asset_id.as_str()
        };
        by_asset
            .entry(key)
            .and_modify(|existing| {
                if existing.is_virtual() && !e.is_virtual() {
                    *existing = e;
                }
            })
            .or_insert(e);
    }

    let mut groups_map: HashMap<String, Vec<&CatalogEntry>> = HashMap::new();
    for entry in by_asset.values() {
        if entry.fingerprint_status.as_deref() == Some("valid")
            && let Some(sha) = &entry.fingerprint_sha256
            && !sha.is_empty()
        {
            let key = format!("{}:{sha}", entry.size);
            groups_map.entry(key).or_default().push(*entry);
        }
    }

    let mut groups: Vec<DuplicateGroup> = groups_map
        .into_iter()
        .filter(|(_, members)| members.len() > 1)
        .map(|(key, mut members)| {
            members.sort_by(|a, b| {
                archived_ids
                    .contains(&a.id)
                    .cmp(&archived_ids.contains(&b.id))
                    .then_with(|| a.relative_path.cmp(&b.relative_path))
                    .then_with(|| a.id.cmp(&b.id))
            });
            let size = members[0].size;
            let sha256 = members[0].fingerprint_sha256.clone().unwrap_or_default();
            let default_keeper_id = members[0].id.clone();
            let reclaimable_bytes = size.saturating_mul((members.len() - 1) as u64);
            let member_ids = members.into_iter().map(|m| m.id.clone()).collect();
            DuplicateGroup {
                key,
                sha256,
                size,
                member_ids,
                default_keeper_id,
                reclaimable_bytes,
            }
        })
        .collect();

    groups.sort_by(|a, b| {
        b.reclaimable_bytes
            .cmp(&a.reclaimable_bytes)
            .then_with(|| a.key.cmp(&b.key))
    });
    groups
}


#[derive(Clone, Debug, Default)]
pub struct ParsedCatalogSnapshot {
    pub catalog_id: Option<String>,
    pub display_name: Option<String>,
    pub revision: Option<u64>,
    pub roots: Option<Vec<Value>>,
    pub entries: Option<Vec<CatalogEntry>>,
    pub entry_metadata: Option<HashMap<String, EntryMetadata>>,
    pub archived_ids: Option<HashSet<String>>,
    pub workspace: Option<LibraryWorkspaceState>,
    pub albums: Vec<CollectionNode>,
    pub fingerprint_coverage: Option<Value>,
}

/// Parses a `darkroom:catalog-query` response (`{ catalog, roots, assets, albums, libraryStateJson, fingerprintCoverage }`)
/// into strongly-typed Darkroom library structures.
pub fn parse_catalog_query_snapshot(snapshot: &Value) -> ParsedCatalogSnapshot {
    let mut out = ParsedCatalogSnapshot::default();

    if let Some(cat) = snapshot.get("catalog").and_then(Value::as_object) {
        if let Some(id) = cat.get("catalogId").and_then(Value::as_str) {
            out.catalog_id = Some(id.to_owned());
        }
        if let Some(name) = cat.get("displayName").and_then(Value::as_str) {
            out.display_name = Some(name.to_owned());
        }
        if let Some(rev) = cat.get("revision").and_then(Value::as_u64) {
            out.revision = Some(rev);
        }
    }

    if let Some(roots) = snapshot.get("roots").and_then(Value::as_array) {
        out.roots = Some(roots.clone());
    }

    if let Some(assets) = snapshot.get("assets").and_then(Value::as_array) {
        let mut entries = Vec::with_capacity(assets.len());
        let mut meta_map = HashMap::with_capacity(assets.len());
        let mut archived = HashSet::new();

        for row in assets {
            let Some(entry_id) = row.get("entryId").and_then(Value::as_str) else {
                continue;
            };
            let asset_id = row
                .get("assetId")
                .and_then(Value::as_str)
                .unwrap_or(entry_id)
                .to_owned();
            let root_id = row
                .get("rootId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let rel_path = row
                .get("relativePath")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let file_name = std::path::Path::new(&rel_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&rel_path)
                .to_owned();
            let ext = std::path::Path::new(&file_name)
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| format!(".{}", s.to_ascii_lowercase()))
                .unwrap_or_default();
            let obs = row.get("observation");
            let size = obs
                .and_then(|o| o.get("byteLength"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let last_modified = obs
                .and_then(|o| o.get("modifiedAt"))
                .and_then(Value::as_u64)
                .unwrap_or(0);

            entries.push(CatalogEntry {
                id: entry_id.to_owned(),
                asset_id,
                root_id,
                name: file_name,
                display_name: row
                    .get("displayName")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                relative_path: rel_path,
                extension: ext,
                size,
                last_modified,
                width: None,
                height: None,
                health: row
                    .get("health")
                    .and_then(Value::as_str)
                    .unwrap_or("present")
                    .to_owned(),
                kind: row
                    .get("entryKind")
                    .and_then(Value::as_str)
                    .unwrap_or("original")
                    .to_owned(),
                asset_revision: row.get("revision").and_then(Value::as_u64),
                fingerprint_status: row
                    .get("fingerprintStatus")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                fingerprint_sha256: row
                    .get("fingerprintSha256")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            });

            if let Some(m) = row.get("metadata").and_then(Value::as_object) {
                if m.get("archive").and_then(Value::as_bool) == Some(true) {
                    archived.insert(entry_id.to_owned());
                }
                let develop = m
                    .get("developJson")
                    .and_then(Value::as_str)
                    .and_then(|s| serde_json::from_str::<Value>(s).ok());
                meta_map.insert(
                    entry_id.to_owned(),
                    EntryMetadata {
                        pick: m
                            .get("pick")
                            .and_then(Value::as_str)
                            .unwrap_or("none")
                            .to_owned(),
                        rating: m
                            .get("rating")
                            .and_then(Value::as_u64)
                            .unwrap_or(0)
                            .min(5) as u8,
                        color_label: m
                            .get("colorLabel")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        develop,
                        updated_at: m.get("updatedAt").and_then(Value::as_u64),
                        develop_updated_at: m.get("developUpdatedAt").and_then(Value::as_u64),
                    },
                );
            }
        }

        out.entries = Some(entries);
        out.entry_metadata = Some(meta_map);
        out.archived_ids = Some(archived);
    }

    if let Some(ws_str) = snapshot.get("libraryStateJson").and_then(Value::as_str)
        && let Ok(ws) = serde_json::from_str::<LibraryWorkspaceState>(ws_str)
    {
        out.workspace = Some(ws);
    }

    if let Some(albums) = snapshot.get("albums").and_then(Value::as_array) {
        for (idx, alb) in albums.iter().enumerate() {
            if let (Some(id), Some(name)) = (
                alb.get("albumId")
                    .or_else(|| alb.get("id"))
                    .and_then(Value::as_str),
                alb.get("name").and_then(Value::as_str),
            ) {
                let entry_ids = alb
                    .get("entryIds")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                out.albums.push(CollectionNode {
                    id: id.to_owned(),
                    kind: "album".into(),
                    name: name.to_owned(),
                    parent_id: None,
                    order: alb
                        .get("position")
                        .and_then(Value::as_i64)
                        .unwrap_or(idx as i64),
                    entry_ids,
                    rule: None,
                });
            }
        }
    }

    if let Some(cov) = snapshot.get("fingerprintCoverage") {
        out.fingerprint_coverage = Some(cov.clone());
    }

    out
}
