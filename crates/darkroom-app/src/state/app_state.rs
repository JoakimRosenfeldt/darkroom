use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use chrono::{TimeZone, Utc};
use darkroom_engine::export_runner::{ExportBatchSummary, ExportOptions, ExportProgress};
use darkroom_engine::image_pipeline::{DETAIL_TILE_EDGE, ImagePipeline, fit_dimensions};
use darkroom_engine::library_query::{
    CatalogEntry, CatalogView, CollectionNode, DuplicateGroup, EntryMetadata, FolderNode,
    KeywordNode, LibraryQueryResult, LibraryViewSettings, LibraryWorkspaceState, PhotoStack,
    build_exact_duplicate_groups, build_folder_tree, count_smart_rule_matches, entry_capture_time,
    parse_catalog_query_snapshot, resolve_library_result,
};
use darkroom_engine::v3::{
    AutoToneProposal, CanonicalGeometry, DevelopDocumentV3, DisplayAnalysis, HdrHeadroomResult,
    MaskRasterMatte, OutputPixelFormat, RenderQuality, RenderRegion, RenderSource,
    analyze_tone_input_and_propose_auto_tone, cropped_output_dimensions,
    propose_neutral_white_balance, resolve_manual_white_balance,
};
use darkroom_engine::{Backend, user_data_path};
use gpui::{
    AppContext, Bounds, Context, Entity, FocusHandle, Focusable, ListAlignment, ListOffset,
    ListState, Pixels, Point, RenderImage, ScrollHandle, Window, px,
};

pub const ZOOM_ANIMATION_MS: f32 = 180.0;

#[derive(Clone, Copy, Debug)]
pub struct ZoomAnimation {
    pub start: std::time::Instant,
    pub duration_ms: f32,
    pub from_scale: f32,
    pub from_pan: (f32, f32),
    pub to_scale: f32,
    pub to_pan: (f32, f32),
}

/// Exact CSS `cubic-bezier(0.22, 1, 0.36, 1)` ease-out curve matching Tauri `DevelopCanvas.tsx`.
pub fn cubic_bezier_ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let x1 = 0.22f32;
    let x2 = 0.36f32;
    let mut u = t;
    for _ in 0..6 {
        let inv = 1.0 - u;
        let x = 3.0 * inv * inv * u * x1 + 3.0 * inv * u * u * x2 + u * u * u;
        let dx = 3.0 * inv * inv * x1 + 6.0 * inv * u * (x2 - x1) + 3.0 * u * u * (1.0 - x2);
        if dx.abs() < 1e-6 {
            break;
        }
        u = (u - (x - t) / dx).clamp(0.0, 1.0);
    }
    let inv = 1.0 - u;
    (3.0 * inv * inv * u + 3.0 * inv * u * u + u * u * u).clamp(0.0, 1.0)
}

impl ZoomAnimation {
    pub fn new(
        from_scale: f32,
        from_pan: (f32, f32),
        to_scale: f32,
        to_pan: (f32, f32),
    ) -> Self {
        Self {
            start: std::time::Instant::now(),
            duration_ms: ZOOM_ANIMATION_MS,
            from_scale,
            from_pan,
            to_scale,
            to_pan,
        }
    }

    pub fn sample(&self) -> (f32, (f32, f32), bool) {
        let elapsed = self.start.elapsed().as_secs_f32() * 1000.0;
        let raw = (elapsed / self.duration_ms.max(1.0)).clamp(0.0, 1.0);
        let e = cubic_bezier_ease_out(raw);
        let scale = self.from_scale + (self.to_scale - self.from_scale) * e;
        let pan = (
            self.from_pan.0 + (self.to_pan.0 - self.from_pan.0) * e,
            self.from_pan.1 + (self.to_pan.1 - self.from_pan.1) * e,
        );
        (scale, pan, raw >= 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CropDragHandle {
    Move,
    NW,
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
}

#[derive(Clone, Debug)]
pub enum DevelopDragMode {
    ZoomOrPan {
        start: Point<Pixels>,
        base_pan: (f32, f32),
        scale: f32,
        started_at_fit: bool,
        moved: bool,
    },
    Crop {
        handle: CropDragHandle,
        start_norm: (f64, f64),
        orig_crop: (f64, f64, f64, f64),
    },
    BrushStroke {
        mask_id: String,
    },
    LinearGradient {
        mask_id: String,
    },
    RadialGradient {
        mask_id: String,
        center: (f64, f64),
    },
    CleanupDrag {
        comp_id: String,
        is_source: bool,
        center: (f64, f64),
    },
}

#[derive(Clone, Copy, Debug)]
pub struct CompareDragState {
    pub pane: ComparePane,
    pub start: Point<Pixels>,
    pub base_pan: (f32, f32),
    pub scale: f32,
    pub started_at_fit: bool,
    pub moved: bool,
}

pub fn fit_image_in_viewport(
    viewport: Bounds<Pixels>,
    img_w: f32,
    img_h: f32,
    pad: f32,
) -> (f32, f32) {
    let vw: f32 = viewport.size.width.into();
    let vh: f32 = viewport.size.height.into();
    let aspect = (img_w / img_h.max(1.0)).max(0.05);
    let avail_w = (vw - pad * 2.0).max(32.0);
    let avail_h = (vh - pad * 2.0).max(32.0);
    if avail_w / avail_h > aspect {
        (avail_h * aspect, avail_h)
    } else {
        (avail_w, avail_w / aspect)
    }
}

pub fn clamp_pan_px(
    pan: (f32, f32),
    scale: f32,
    fit_w: f32,
    fit_h: f32,
    vw: f32,
    vh: f32,
) -> (f32, f32) {
    if scale <= 1.001 {
        return (0.0, 0.0);
    }
    let max_x = ((fit_w * scale - vw) * 0.5).max(0.0);
    let max_y = ((fit_h * scale - vh) * 0.5).max(0.0);
    (pan.0.clamp(-max_x, max_x), pan.1.clamp(-max_y, max_y))
}

#[derive(Clone, Debug)]
pub struct GridLayoutRow {
    pub section_header: Option<(String, usize)>,
    pub is_section_gap: bool,
    pub row_height: f32,
    pub gap: f32,
    pub is_square_sheet: bool,
    pub items: Vec<(String, f32)>,
}

pub fn quantized_thumb_edge(thumb_size: f32) -> u32 {
    if thumb_size <= 192.0 { 384 } else { 640 }
}

fn format_grid_date_header(ts_ms: Option<u64>) -> String {
    let Some(ms) = ts_ms else {
        return "UNDATED".into();
    };
    let secs = if ms > 10_000_000_000 {
        (ms / 1000) as i64
    } else {
        ms as i64
    };
    Utc.timestamp_opt(secs, 0)
        .single()
        .map(|dt| dt.format("%d %b %Y").to_string().to_uppercase())
        .unwrap_or_else(|| "UNDATED".into())
}
use serde_json::{Value, json};

use crate::ui::text_input::{TextInput, TextInputEvent};
use crate::ui::theme::{bgra_frame_to_render_image, bgra_vec_to_render_image};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppRoute {
    Library,
    Develop {
        entry_id: String,
        ordered_ids: Vec<String>,
    },
    Compare {
        select_id: String,
        candidate_id: String,
        ordered_ids: Vec<String>,
        active_pane: ComparePane,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComparePane {
    Select,
    Candidate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevelopPanelMode {
    Edit,
    Crop,
    Masking,
    Cleanup,
    History,
    Defaults,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditTab {
    Presets,
    Basic,
    Color,
    Detail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixerMode {
    Hue,
    Saturation,
    Luminance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveChannel {
    Rgb,
    Red,
    Green,
    Blue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasTool {
    None,
    WhiteBalance,
    PointColor,
    MaskBrush,
    MaskLinear,
    MaskRadial,
    CleanupTarget,
    CleanupSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreferencesTab {
    Library,
    Workspace,
    Export,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardPopover {
    Copy,
    PasteSettings,
}

#[derive(Clone, Debug)]
pub struct ContextMenuState {
    pub entry_id: String,
    pub position: Point<Pixels>,
}

#[derive(Clone, Debug)]
pub struct ExportModalState {
    pub entry_ids: Vec<String>,
    pub options: ExportOptions,
    pub running: bool,
    pub progress: Option<ExportProgress>,
    pub summary: Option<ExportBatchSummary>,
    pub error: Option<String>,
    pub cancel: Arc<AtomicBool>,
    pub prototype_acknowledged: bool,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct CatalogManagerState {
    pub new_catalog_name: String,
    pub rename_value: String,
    pub admin_message: Option<String>,
    pub format_report: Option<Value>,
    pub import_action: String,      // "add" | "copy" | "move"
    pub import_duplicates: String,  // "skip" | "keep"
    pub import_conflicts: String,   // "skip" | "rename"
    pub auto_import_status: Option<Value>,
    pub fingerprint_status: Option<Value>,
    pub relink_preview: Option<Value>,
    pub manual_import_open: bool,
    pub manual_import_plan: Option<Value>,
    pub manual_import_status: Option<String>,
    pub auto_import_open: bool,
    pub support_open: bool,
    pub admin_open: bool,
    pub inspect_report: Option<Value>,
    pub backup_result: Option<Value>,
    pub optimize_preview: Option<Value>,
    pub delete_catalog_id: Option<String>,
    pub delete_catalog_name: String,
    pub scheduled_backup_enabled: bool,
}

#[allow(dead_code)]
pub struct DevelopState {
    pub entry_id: String,
    pub doc: DevelopDocumentV3,
    pub undo_stack: Vec<DevelopDocumentV3>,
    pub redo_stack: Vec<DevelopDocumentV3>,
    pub save_status: String,
    pub panel_mode: DevelopPanelMode,
    pub edit_tab: EditTab,
    pub mixer_mode: MixerMode,
    pub curve_channel: CurveChannel,
    pub show_before: bool,
    pub zoom: f32,
    pub pan: (f32, f32),
    pub zoom_anim: Option<ZoomAnimation>,
    pub zoom_gen: u64,
    pub is_panning: bool,
    pub drag_mode: Option<DevelopDragMode>,
    pub hovered_crop_handle: Option<CropDragHandle>,
    pub last_viewport: Option<Bounds<Pixels>>,
    pub last_scale_factor: f32,
    pub filmstrip_scroll: ScrollHandle,
    pub filmstrip_scroll_pending: bool,
    pub canvas_tool: CanvasTool,
    pub mask_overlay_visible: bool,
    pub selected_mask_id: Option<String>,
    pub selected_cleanup_id: Option<String>,
    pub source: Option<RenderSource>,
    pub full_source: Option<RenderSource>,
    pub preview_image: Option<Arc<RenderImage>>,
    pub before_image: Option<Arc<RenderImage>>,
    pub before_geom_key: String,
    pub detail_tiles: HashMap<(u32, u32), Arc<RenderImage>>,
    pub histogram: Option<DisplayAnalysis>,
    pub headroom: Option<HdrHeadroomResult>,
    pub tone_input_rgba32f: Option<Vec<f32>>,
    pub mattes: HashMap<String, MaskRasterMatte>,
    pub render_gen: u64,
    pub last_render_ms: f64,
    pub last_used_gpu: bool,
    pub loading_message: Option<String>,
    pub error_message: Option<String>,
    // Sub-panel data loaded from Rust backend
    pub presets: Vec<Value>,
    pub preset_search: String,
    pub preset_favorites_only: bool,
    pub selected_preset_id: Option<String>,
    pub defaults_rules: Vec<Value>,
    pub camera_profiles: Vec<Value>,
    pub history_revisions: Vec<Value>,
    pub history_refs: Value,
    pub batch_jobs: Vec<Value>,
    pub batch_mode: String, // "previous" | "sync" | "batch"
    pub batch_groups: HashSet<String>,
    pub auto_sync: bool,
    pub clipboard_groups: HashSet<String>,
    pub ai_subject_state: Option<Value>,
    pub ai_sky_state: Option<Value>,
    pub ai_busy: Option<String>,
    pub ai_consent_selector: Option<String>,
    pub clip_details_open: bool,
    pub advanced_open: bool,
    pub info_editing: bool,
    pub selected_curve_point: Option<usize>,
    pub preset_amount: f64,
    pub preset_category_filter: String,
    pub preset_preview_backup: Option<DevelopDocumentV3>,
    pub preset_manage_open: bool,
    pub crop_aspect_preset: String,
    pub crop_custom_w: f64,
    pub crop_custom_h: f64,
    pub ai_cache_drawer_open: bool,
    pub batch_operation: String,
    pub defaults_editor_open: bool,
    pub defaults_edit_id: Option<String>,
    pub defaults_edit_priority: i64,
    pub defaults_edit_camera: String,
    pub defaults_edit_iso_min: String,
    pub defaults_edit_iso_max: String,
    pub defaults_edit_preset_id: String,
}

impl Default for DevelopState {
    fn default() -> Self {
        let mut default_groups = HashSet::new();
        for g in ["basic", "mixer", "effects", "tone-curves", "camera-profile"] {
            default_groups.insert(g.to_owned());
        }
        Self {
            entry_id: String::new(),
            doc: DevelopDocumentV3::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            save_status: "Saved".into(),
            panel_mode: DevelopPanelMode::Edit,
            edit_tab: EditTab::Basic,
            mixer_mode: MixerMode::Hue,
            curve_channel: CurveChannel::Rgb,
            show_before: false,
            zoom: 1.0,
            pan: (0.0, 0.0),
            zoom_anim: None,
            zoom_gen: 0,
            is_panning: false,
            drag_mode: None,
            hovered_crop_handle: None,
            last_viewport: None,
            last_scale_factor: 1.0,
            filmstrip_scroll: ScrollHandle::new(),
            filmstrip_scroll_pending: false,
            canvas_tool: CanvasTool::None,
            mask_overlay_visible: true,
            selected_mask_id: None,
            selected_cleanup_id: None,
            source: None,
            full_source: None,
            preview_image: None,
            before_image: None,
            before_geom_key: String::new(),
            detail_tiles: HashMap::new(),
            histogram: None,
            headroom: None,
            tone_input_rgba32f: None,
            mattes: HashMap::new(),
            render_gen: 0,
            last_render_ms: 0.0,
            last_used_gpu: true,
            loading_message: None,
            error_message: None,
            presets: Vec::new(),
            preset_search: String::new(),
            preset_favorites_only: false,
            selected_preset_id: None,
            defaults_rules: Vec::new(),
            camera_profiles: Vec::new(),
            history_revisions: Vec::new(),
            history_refs: Value::Null,
            batch_jobs: Vec::new(),
            batch_mode: "sync".into(),
            batch_groups: default_groups.clone(),
            auto_sync: false,
            clipboard_groups: default_groups,
            ai_subject_state: None,
            ai_sky_state: None,
            ai_busy: None,
            ai_consent_selector: None,
            clip_details_open: false,
            advanced_open: false,
            info_editing: false,
            selected_curve_point: None,
            preset_amount: 100.0,
            preset_category_filter: "all".into(),
            preset_preview_backup: None,
            preset_manage_open: false,
            crop_aspect_preset: "free".into(),
            crop_custom_w: 4.0,
            crop_custom_h: 3.0,
            ai_cache_drawer_open: false,
            batch_operation: "sync".into(),
            defaults_editor_open: false,
            defaults_edit_id: None,
            defaults_edit_priority: 10,
            defaults_edit_camera: String::new(),
            defaults_edit_iso_min: String::new(),
            defaults_edit_iso_max: String::new(),
            defaults_edit_preset_id: String::new(),
        }
    }
}

#[derive(Default)]
pub struct CompareState {
    pub select_image: Option<Arc<RenderImage>>,
    pub candidate_image: Option<Arc<RenderImage>>,
    pub select_error: Option<String>,
    pub candidate_error: Option<String>,
    pub zoom: f32,
    pub select_zoom: f32,
    pub candidate_zoom: f32,
    pub pan_select: (f32, f32),
    pub pan_candidate: (f32, f32),
    pub select_zoom_anim: Option<ZoomAnimation>,
    pub candidate_zoom_anim: Option<ZoomAnimation>,
    pub select_viewport: Option<Bounds<Pixels>>,
    pub candidate_viewport: Option<Bounds<Pixels>>,
    pub drag_state: Option<CompareDragState>,
    pub is_panning: bool,
    pub return_to_develop_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SmartRuleDraftRow {
    pub field: String,
    pub operator: String,
    pub value: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MetadataFieldMode {
    #[default]
    Unchanged,
    Set,
    Clear,
}

#[derive(Clone, Debug)]
pub struct MetadataBatchState {
    pub title_mode: MetadataFieldMode,
    pub caption_mode_state: MetadataFieldMode,
    pub copyright_mode: MetadataFieldMode,
    pub keywords_mode_state: MetadataFieldMode,
    pub capture_time_mode: MetadataFieldMode,
    pub latitude_mode: MetadataFieldMode,
    pub longitude_mode: MetadataFieldMode,
    pub caption_apply_mode: String,  // "replace" | "append"
    pub keyword_apply_mode: String,  // "replace" | "append"
    pub publish_after_save: bool,
    pub selected_preset_id: String,
    pub status: Option<String>,
    pub error: Option<String>,
}

impl Default for MetadataBatchState {
    fn default() -> Self {
        Self {
            title_mode: MetadataFieldMode::Unchanged,
            caption_mode_state: MetadataFieldMode::Unchanged,
            copyright_mode: MetadataFieldMode::Unchanged,
            keywords_mode_state: MetadataFieldMode::Unchanged,
            capture_time_mode: MetadataFieldMode::Unchanged,
            latitude_mode: MetadataFieldMode::Unchanged,
            longitude_mode: MetadataFieldMode::Unchanged,
            caption_apply_mode: "replace".into(),
            keyword_apply_mode: "append".into(),
            publish_after_save: false,
            selected_preset_id: String::new(),
            status: None,
            error: None,
        }
    }
}

#[allow(dead_code)]
pub struct DarkroomApp {
    pub backend: Arc<Backend>,
    pub pipeline: Arc<ImagePipeline>,
    pub tokio_rt: Arc<tokio::runtime::Runtime>,
    pub thumb_sem: Arc<tokio::sync::Semaphore>,
    pub focus_handle: FocusHandle,

    pub route: AppRoute,
    pub has_bootstrapped: bool,
    pub catalog_id: Option<String>,
    pub session_id: Option<String>,
    pub catalog_revision: u64,
    pub folder_name: Option<String>,
    pub entries: Vec<CatalogEntry>,
    pub entry_index: HashMap<String, usize>,
    pub unresolved_entries: Vec<Value>,
    pub entry_metadata: HashMap<String, EntryMetadata>,
    pub doc_tags: HashMap<String, String>,
    pub archived_ids: HashSet<String>,
    pub workspace: LibraryWorkspaceState,
    pub catalogs: Vec<Value>,
    pub catalog_roots: Vec<Value>,
    pub fingerprint_coverage: Option<Value>,
    pub catalog_view: CatalogView,
    pub view_settings: LibraryViewSettings,
    pub import_state: String,
    pub import_status: Option<String>,
    pub import_error: Option<String>,
    pub status_notice: Option<String>,
    pub metadata_analysis: Option<Value>,

    // Selection & derived query cache
    pub selected_entry_id: Option<String>,
    pub selected_entry_ids: Vec<String>,
    pub selection_anchor_id: Option<String>,
    pub query_result: LibraryQueryResult,
    pub folder_tree: (usize, Vec<FolderNode>),
    pub duplicate_groups: Vec<DuplicateGroup>,
    pub duplicate_keepers: HashMap<String, String>,
    pub expanded_folders: HashSet<String>,
    pub active_entry_count: usize,
    pub smart_album_counts: HashMap<String, usize>,
    pub keyword_counts: HashMap<String, usize>,

    // Virtualized Library Grid Layout Cache
    pub grid_query_gen: u64,
    pub grid_aspect_gen: u64,
    pub grid_layout_key: (u64, u32, u32, bool, u64),
    pub grid_rows: Vec<GridLayoutRow>,
    pub grid_entry_row: HashMap<String, usize>,
    pub grid_list_state: ListState,
    pub entry_aspect_ratios: HashMap<String, f32>,

    // Thumbnail RenderImages (in GPUI GPU atlas, true LRU bounded)
    pub thumb_images: HashMap<String, Arc<RenderImage>>,
    pub thumb_lru: VecDeque<String>,
    pub thumb_in_flight: HashSet<String>,
    pub thumb_errors: HashMap<String, String>,
    pub pending_drop_images: Vec<Arc<RenderImage>>,

    // Interactive TextInputs
    pub search_input: Entity<TextInput>,
    pub modal_name_input: Entity<TextInput>,
    pub meta_title_input: Entity<TextInput>,
    pub meta_caption_input: Entity<TextInput>,
    pub meta_copyright_input: Entity<TextInput>,
    pub meta_keywords_input: Entity<TextInput>,
    pub meta_capture_time_input: Entity<TextInput>,
    pub meta_lat_input: Entity<TextInput>,
    pub meta_lon_input: Entity<TextInput>,
    pub meta_preset_name_input: Entity<TextInput>,
    pub export_suffix_input: Entity<TextInput>,
    pub export_edge_input: Entity<TextInput>,
    pub export_width_input: Entity<TextInput>,
    pub export_height_input: Entity<TextInput>,
    pub catalog_new_name_input: Entity<TextInput>,
    pub catalog_rename_input: Entity<TextInput>,
    pub smart_album_value_input: Entity<TextInput>,
    pub preset_search_input: Entity<TextInput>,
    pub preset_name_input: Entity<TextInput>,
    pub history_ref_input: Entity<TextInput>,
    pub defaults_name_input: Entity<TextInput>,

    // Develop & Compare state
    pub develop: DevelopState,
    pub compare: CompareState,
    pub prototype_jobs: Vec<Value>,

    // Modals, drawers & popovers
    pub preferences_open: bool,
    pub preferences_tab: PreferencesTab,
    pub export_prefs: ExportOptions,
    pub export_prefs_status: Option<String>,
    pub catalog_manager_open: bool,
    pub catalog_manager: CatalogManagerState,
    pub export_modal: Option<ExportModalState>,
    pub batch_drawer_open: bool,
    pub album_picker_open: bool,
    pub delete_album_id: Option<String>,
    pub duplicate_confirm_group_id: Option<String>,
    pub duplicate_action_ledger: Vec<String>,
    pub remove_popup_open: bool,
    pub delete_disk_confirm_open: bool,
    pub metadata_batch_open: bool,
    pub metadata_batch: MetadataBatchState,
    pub smart_album_editor_open: bool,
    pub smart_album_edit_id: Option<String>,
    pub smart_album_match: String,
    pub smart_album_rules: Vec<SmartRuleDraftRow>,
    pub smart_album_active_rule: usize,
    pub smart_album_field: String,
    pub smart_album_op: String,
    pub smart_album_value: String,
    pub context_menu: Option<ContextMenuState>,
    pub sort_popover_open: bool,
    pub filter_popover_open: bool,
    pub collection_plus_menu_open: bool,
    pub collection_menu_id: Option<String>,
    pub collection_rename_id: Option<String>,
    pub collection_new_parent_id: Option<String>,
    pub keyword_menu_id: Option<String>,
    pub keyword_rename_id: Option<String>,
    pub keyword_new_parent_id: Option<String>,
    pub clipboard_popover: Option<ClipboardPopover>,
    pub job_drawer_open: bool,
    pub new_keyword_mode: bool,
    pub new_collection_kind: Option<String>,
    pub last_grid_columns: usize,
    pub printed_first_frame: bool,
    pub printed_catalog_ready: bool,
}

impl Focusable for DarkroomApp {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn ui_prefs_path() -> Option<std::path::PathBuf> {
    user_data_path().ok().map(|p| p.join("ui-preferences.json"))
}

fn load_ui_prefs() -> LibraryViewSettings {
    ui_prefs_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_ui_prefs(settings: &LibraryViewSettings) {
    if let Some(path) = ui_prefs_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(settings) {
            let _ = std::fs::write(path, json);
        }
    }
}

impl DarkroomApp {
    pub fn new(
        backend: Arc<Backend>,
        pipeline: Arc<ImagePipeline>,
        tokio_rt: Arc<tokio::runtime::Runtime>,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input = cx.new(|cx| TextInput::new("Search photos", cx));
        let modal_name_input = cx.new(|cx| TextInput::new("Enter name…", cx));
        let meta_title_input = cx.new(|cx| TextInput::new("Title", cx));
        let meta_caption_input = cx.new(|cx| TextInput::new("Caption", cx));
        let meta_copyright_input = cx.new(|cx| TextInput::new("Copyright", cx));
        let meta_keywords_input = cx.new(|cx| TextInput::new("Keywords (comma separated)", cx));
        let meta_capture_time_input = cx.new(|cx| TextInput::new("YYYY-MM-DDTHH:MM:SS", cx));
        let meta_lat_input = cx.new(|cx| TextInput::new("-90 to 90", cx));
        let meta_lon_input = cx.new(|cx| TextInput::new("-180 to 180", cx));
        let meta_preset_name_input = cx.new(|cx| TextInput::new("Preset name", cx));
        let export_suffix_input = cx.new(|cx| TextInput::new("-darkroom", cx));
        let export_edge_input = cx.new(|cx| {
            let mut ti = TextInput::new("2048", cx);
            ti.set_value("2048", cx);
            ti
        });
        let export_width_input = cx.new(|cx| {
            let mut ti = TextInput::new("2048", cx);
            ti.set_value("2048", cx);
            ti
        });
        let export_height_input = cx.new(|cx| {
            let mut ti = TextInput::new("2048", cx);
            ti.set_value("2048", cx);
            ti
        });
        let catalog_new_name_input = cx.new(|cx| TextInput::new("Catalog name", cx));
        let catalog_rename_input = cx.new(|cx| TextInput::new("Catalog name", cx));
        let smart_album_value_input = cx.new(|cx| TextInput::new("Value…", cx));
        let preset_search_input = cx.new(|cx| TextInput::new("Search presets…", cx));
        let preset_name_input = cx.new(|cx| TextInput::new("Preset name", cx));
        let history_ref_input = cx.new(|cx| TextInput::new("Snapshot or version name…", cx));
        let defaults_name_input = cx.new(|cx| TextInput::new("Rule name", cx));

        cx.subscribe(&search_input, |this, input, event: &TextInputEvent, cx| match event {
            TextInputEvent::Changed(text) => {
                this.view_settings.text_query = text.clone();
                this.recompute_library_query();
                cx.notify();
            }
            TextInputEvent::Cancel => {
                input.update(cx, |i, cx| i.clear(cx));
                this.view_settings.text_query.clear();
                this.recompute_library_query();
                cx.notify();
            }
            TextInputEvent::Submit(_) => {}
        })
        .detach();

        cx.subscribe(&smart_album_value_input, |this, _, event: &TextInputEvent, cx| {
            if let TextInputEvent::Changed(text) = event {
                this.smart_album_value = text.clone();
                if let Some(row) = this.smart_album_rules.get_mut(this.smart_album_active_rule) {
                    row.value = text.clone();
                }
                cx.notify();
            }
        })
        .detach();

        cx.subscribe(&preset_search_input, |this, _, event: &TextInputEvent, cx| {
            if let TextInputEvent::Changed(text) = event {
                this.develop.preset_search = text.clone();
                cx.notify();
            }
        })
        .detach();

        let view_settings = load_ui_prefs();
        let thumb_concurrency = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(2, 6))
            .unwrap_or(4);
        let mut app = Self {
            backend,
            pipeline,
            tokio_rt,
            thumb_sem: Arc::new(tokio::sync::Semaphore::new(thumb_concurrency)),
            focus_handle: cx.focus_handle(),
            route: AppRoute::Library,
            has_bootstrapped: false,
            catalog_id: None,
            session_id: None,
            catalog_revision: 0,
            folder_name: None,
            entries: Vec::new(),
            entry_index: HashMap::new(),
            unresolved_entries: Vec::new(),
            entry_metadata: HashMap::new(),
            doc_tags: HashMap::new(),
            archived_ids: HashSet::new(),
            workspace: LibraryWorkspaceState::default(),
            catalogs: Vec::new(),
            catalog_roots: Vec::new(),
            fingerprint_coverage: None,
            catalog_view: CatalogView::All,
            view_settings,
            import_state: "idle".into(),
            import_status: None,
            import_error: None,
            status_notice: None,
            metadata_analysis: None,
            selected_entry_id: None,
            selected_entry_ids: Vec::new(),
            selection_anchor_id: None,
            query_result: LibraryQueryResult {
                visible_entry_ids: Vec::new(),
                viewer_entry_ids: Vec::new(),
                stack_counts: HashMap::new(),
                photo_count: 0,
            },
            folder_tree: (0, Vec::new()),
            duplicate_groups: Vec::new(),
            duplicate_keepers: HashMap::new(),
            expanded_folders: HashSet::new(),
            active_entry_count: 0,
            smart_album_counts: HashMap::new(),
            keyword_counts: HashMap::new(),
            grid_query_gen: 0,
            grid_aspect_gen: 0,
            grid_layout_key: (u64::MAX, 0, 0, true, 0),
            grid_rows: Vec::new(),
            grid_entry_row: HashMap::new(),
            grid_list_state: ListState::new(0, ListAlignment::Top, px(640.0)),
            entry_aspect_ratios: HashMap::new(),
            thumb_images: HashMap::new(),
            thumb_lru: VecDeque::new(),
            thumb_in_flight: HashSet::new(),
            thumb_errors: HashMap::new(),
            pending_drop_images: Vec::new(),
            search_input,
            modal_name_input,
            meta_title_input,
            meta_caption_input,
            meta_copyright_input,
            meta_keywords_input,
            meta_capture_time_input,
            meta_lat_input,
            meta_lon_input,
            meta_preset_name_input,
            export_suffix_input,
            export_edge_input,
            export_width_input,
            export_height_input,
            catalog_new_name_input,
            catalog_rename_input,
            smart_album_value_input,
            preset_search_input,
            preset_name_input,
            history_ref_input,
            defaults_name_input,
            develop: DevelopState::default(),
            compare: CompareState {
                zoom: 1.0,
                select_zoom: 1.0,
                candidate_zoom: 1.0,
                ..Default::default()
            },
            prototype_jobs: Vec::new(),
            preferences_open: false,
            preferences_tab: PreferencesTab::Library,
            export_prefs: ExportOptions::default(),
            export_prefs_status: None,
            catalog_manager_open: false,
            catalog_manager: CatalogManagerState {
                import_action: "add".into(),
                import_duplicates: "skip".into(),
                import_conflicts: "rename".into(),
                ..Default::default()
            },
            export_modal: None,
            batch_drawer_open: false,
            album_picker_open: false,
            delete_album_id: None,
            duplicate_confirm_group_id: None,
            duplicate_action_ledger: Vec::new(),
            remove_popup_open: false,
            delete_disk_confirm_open: false,
            metadata_batch_open: false,
            metadata_batch: MetadataBatchState::default(),
            smart_album_editor_open: false,
            smart_album_edit_id: None,
            smart_album_match: "all".into(),
            smart_album_rules: vec![SmartRuleDraftRow {
                field: "rating".into(),
                operator: "atLeast".into(),
                value: "3".into(),
            }],
            smart_album_active_rule: 0,
            smart_album_field: "rating".into(),
            smart_album_op: "atLeast".into(),
            smart_album_value: "3".into(),
            context_menu: None,
            sort_popover_open: false,
            filter_popover_open: false,
            collection_plus_menu_open: false,
            collection_menu_id: None,
            collection_rename_id: None,
            collection_new_parent_id: None,
            keyword_menu_id: None,
            keyword_rename_id: None,
            keyword_new_parent_id: None,
            clipboard_popover: None,
            job_drawer_open: false,
            new_keyword_mode: false,
            new_collection_kind: None,
            last_grid_columns: 5,
            printed_first_frame: false,
            printed_catalog_ready: false,
        };
        app.bootstrap_catalog(cx);
        app.start_event_listener(cx);
        app.load_export_prefs(cx);
        app
    }

    pub fn load_export_prefs(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    backend
                        .invoke("darkroom:get-export-options", json!([]))
                        .await
                        .ok()
                })
                .await
                .ok()
                .flatten();
            if let Some(val) = res {
                let _ = this.update(cx, |app, cx| {
                    if let Some(fmt) = val.get("format").and_then(Value::as_str) {
                        app.export_prefs.format = fmt.to_owned();
                    }
                    if let Some(q) = val.get("quality").and_then(Value::as_u64) {
                        app.export_prefs.quality = q.clamp(1, 100) as u8;
                    }
                    if let Some(ll) = val.get("lossless").and_then(Value::as_bool) {
                        app.export_prefs.lossless = ll;
                    }
                    if let Some(meta) = val.get("metadata").and_then(Value::as_str) {
                        app.export_prefs.metadata_mode = meta.to_owned();
                    }
                    if let Some(loc) = val.get("includeLocation").and_then(Value::as_bool) {
                        app.export_prefs.include_location = loc;
                    }
                    if let Some(conf) = val.get("conflict").and_then(Value::as_str) {
                        app.export_prefs.conflict_policy = conf.to_owned();
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn save_export_prefs(&mut self, cx: &mut Context<Self>) {
        let opts = self.export_prefs.clone();
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        self.export_prefs_status = Some("Saving…".into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let payload = json!({
                "format": opts.format,
                "quality": opts.quality,
                "lossless": opts.lossless,
                "metadata": opts.metadata_mode,
                "includeLocation": opts.include_location,
                "conflict": opts.conflict_policy,
            });
            let res = rt
                .spawn(async move {
                    backend
                        .invoke("darkroom:set-export-options", json!([payload]))
                        .await
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                app.export_prefs_status = Some(match res {
                    Ok(_) => "Saved".into(),
                    Err(e) => format!("Save failed: {e}"),
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub fn has_blocking_overlay(&self) -> bool {
        self.preferences_open
            || self.catalog_manager_open
            || self.export_modal.is_some()
            || self.batch_drawer_open
            || self.album_picker_open
            || self.delete_album_id.is_some()
            || self.duplicate_confirm_group_id.is_some()
            || self.collection_rename_id.is_some()
            || self.new_collection_kind.is_some()
            || self.keyword_rename_id.is_some()
            || self.new_keyword_mode
            || self.remove_popup_open
            || self.delete_disk_confirm_open
            || self.metadata_batch_open
            || self.smart_album_editor_open
            || self.context_menu.is_some()
            || self.develop.ai_consent_selector.is_some()
    }

    pub fn close_top_overlay(&mut self, cx: &mut Context<Self>) -> bool {
        if self.context_menu.take().is_some() {
            cx.notify();
            return true;
        }
        if self.sort_popover_open
            || self.filter_popover_open
            || self.collection_plus_menu_open
            || self.collection_menu_id.is_some()
            || self.keyword_menu_id.is_some()
            || self.clipboard_popover.is_some()
        {
            self.sort_popover_open = false;
            self.filter_popover_open = false;
            self.collection_plus_menu_open = false;
            self.collection_menu_id = None;
            self.keyword_menu_id = None;
            self.clipboard_popover = None;
            cx.notify();
            return true;
        }
        if self.collection_rename_id.is_some()
            || self.new_collection_kind.is_some()
            || self.keyword_rename_id.is_some()
            || self.new_keyword_mode
        {
            self.collection_rename_id = None;
            self.new_collection_kind = None;
            self.collection_new_parent_id = None;
            self.keyword_rename_id = None;
            self.new_keyword_mode = false;
            self.keyword_new_parent_id = None;
            cx.notify();
            return true;
        }
        if self.delete_album_id.take().is_some() {
            cx.notify();
            return true;
        }
        if self.duplicate_confirm_group_id.take().is_some() {
            cx.notify();
            return true;
        }
        if self.develop.ai_consent_selector.take().is_some() {
            cx.notify();
            return true;
        }
        if self.delete_disk_confirm_open {
            self.delete_disk_confirm_open = false;
            cx.notify();
            return true;
        }
        if self.remove_popup_open {
            self.remove_popup_open = false;
            cx.notify();
            return true;
        }
        if self.album_picker_open {
            self.album_picker_open = false;
            cx.notify();
            return true;
        }
        if self.metadata_batch_open {
            self.metadata_batch_open = false;
            cx.notify();
            return true;
        }
        if self.smart_album_editor_open {
            self.smart_album_editor_open = false;
            cx.notify();
            return true;
        }
        if self.batch_drawer_open {
            self.batch_drawer_open = false;
            cx.notify();
            return true;
        }
        if let Some(exp) = &mut self.export_modal {
            if exp.running {
                exp.cancel.store(true, Ordering::Relaxed);
            } else {
                self.export_modal = None;
            }
            cx.notify();
            return true;
        }
        if self.catalog_manager_open {
            self.catalog_manager_open = false;
            cx.notify();
            return true;
        }
        if self.preferences_open {
            self.preferences_open = false;
            cx.notify();
            return true;
        }
        false
    }

    pub fn persist_view_settings(&mut self) {
        save_ui_prefs(&self.view_settings);
        self.recompute_library_query();
    }

    pub fn recompute_library_query(&mut self) {
        self.query_result = resolve_library_result(
            &self.entries,
            &self.entry_metadata,
            &self.archived_ids,
            &self.workspace,
            &self.catalog_view,
            &self.view_settings,
        );
        let active_entries: Vec<CatalogEntry> = self
            .entries
            .iter()
            .filter(|e| {
                !self.archived_ids.contains(&e.id)
                    && !self.workspace.excluded_entry_ids.contains(&e.id)
            })
            .cloned()
            .collect();
        self.active_entry_count = active_entries.len();
        self.folder_tree = build_folder_tree(&active_entries);
        self.duplicate_groups = build_exact_duplicate_groups(&self.entries, &self.archived_ids);
        self.smart_album_counts.clear();
        for col in &self.workspace.collections {
            if col.kind == "smart"
                && let Some(rule) = &col.rule
            {
                let count = count_smart_rule_matches(
                    rule,
                    &self.entries,
                    &self.entry_metadata,
                    &self.archived_ids,
                    &self.workspace,
                );
                self.smart_album_counts.insert(col.id.clone(), count);
            }
        }
        self.keyword_counts.clear();
        for kids in self.workspace.entry_keyword_ids.values() {
            for kid in kids {
                *self.keyword_counts.entry(kid.clone()).or_insert(0) += 1;
            }
        }
        if self.catalog_view == CatalogView::Archive && self.archived_ids.is_empty() {
            self.catalog_view = CatalogView::All;
        }
        self.grid_query_gen = self.grid_query_gen.wrapping_add(1);
    }

    pub fn ensure_grid_layout(&mut self, avail_w: f32) {
        let avail_w = avail_w.max(320.0);
        let avail_w_q = avail_w.round() as u32;
        let thumb_size_u = self.view_settings.thumb_size.clamp(120, 320);
        let thumb_size = thumb_size_u as f32;
        let is_dynamic = self.view_settings.view_mode == "dynamic";
        let key = (
            self.grid_query_gen,
            avail_w_q,
            thumb_size_u,
            is_dynamic,
            self.grid_aspect_gen,
        );
        if self.grid_layout_key == key {
            return;
        }
        let reset_scroll = self.grid_layout_key.0 != key.0 || self.grid_layout_key.3 != key.3;
        self.grid_layout_key = key;

        let gap = if is_dynamic { 8.0 } else { 12.0 };
        let cols = ((avail_w + gap) / (thumb_size + gap)).floor().max(1.0) as usize;
        self.last_grid_columns = cols;

        let mut rows: Vec<GridLayoutRow> = Vec::new();
        let mut entry_row: HashMap<String, usize> =
            HashMap::with_capacity(self.query_result.visible_entry_ids.len());

        if is_dynamic {
            let mut section_idx = 0usize;
            let mut current_key = String::new();
            let mut current_header = String::new();
            let mut current_ids: Vec<String> = Vec::new();

            let flush_section = |ids: &[String],
                                 header: String,
                                 is_first_section: bool,
                                 app: &DarkroomApp,
                                 rows: &mut Vec<GridLayoutRow>,
                                 entry_row: &mut HashMap<String, usize>| {
                let frame_count = ids.len();
                let mut packed: Vec<Vec<(String, f32)>> = Vec::new();
                let mut cur: Vec<(String, f32)> = Vec::new();
                let mut sum_aspect = 0.0f32;
                for id in ids {
                    let aspect = app.entry_aspect_ratio(id);
                    let next_sum = sum_aspect + aspect;
                    let next_gaps = (cur.len() as f32) * gap;
                    // Exact Tauri packDynamicRows trigger: break row once target-height width exceeds avail_w
                    if !cur.is_empty() && next_sum * thumb_size + next_gaps > avail_w {
                        packed.push(std::mem::take(&mut cur));
                        sum_aspect = aspect;
                        cur.push((id.clone(), aspect));
                    } else {
                        sum_aspect = next_sum;
                        cur.push((id.clone(), aspect));
                    }
                }
                if !cur.is_empty() {
                    packed.push(cur);
                }

                let packed_len = packed.len();
                for (ri, row_items) in packed.into_iter().enumerate() {
                    let is_last = ri + 1 == packed_len;
                    let aspect_sum: f32 = row_items.iter().map(|(_, a)| *a).sum::<f32>().max(0.25);
                    let gaps_w = (row_items.len().saturating_sub(1) as f32) * gap;
                    let is_last_short =
                        is_last && (aspect_sum * thumb_size + gaps_w) < avail_w * 0.85;
                    let row_h = if is_last_short {
                        thumb_size.min((avail_w - gaps_w) / aspect_sum).round().max(64.0)
                    } else {
                        ((avail_w - gaps_w) / aspect_sum)
                            .clamp(thumb_size * 0.55, thumb_size * 1.85)
                            .round()
                            .max(64.0)
                    };
                    let row_ix = rows.len();
                    let mut items: Vec<(String, f32)> = row_items
                        .into_iter()
                        .map(|(eid, aspect)| {
                            entry_row.insert(eid.clone(), row_ix);
                            (eid, (row_h * aspect).round().max(48.0))
                        })
                        .collect();
                    // Absorb integer rounding remainder into the last tile so justified rows align flush right
                    if !is_last_short && !items.is_empty() {
                        let used_w: f32 = items.iter().map(|(_, w)| *w).sum::<f32>() + gaps_w;
                        let rem = (avail_w.floor() - used_w).round();
                        if rem.abs() <= 48.0
                            && let Some(last) = items.last_mut()
                        {
                            last.1 = (last.1 + rem).max(48.0);
                        }
                    }
                    rows.push(GridLayoutRow {
                        section_header: if ri == 0 {
                            Some((header.clone(), frame_count))
                        } else {
                            None
                        },
                        is_section_gap: ri == 0 && !is_first_section,
                        row_height: row_h,
                        gap,
                        is_square_sheet: false,
                        items,
                    });
                }
            };

            for id in &self.query_result.visible_entry_ids {
                let entry = self.entry_by_id(id);
                let date_str = entry
                    .map(|e| format_grid_date_header(entry_capture_time(e, &self.workspace)))
                    .unwrap_or_else(|| "UNDATED".into());
                let folder_str = entry
                    .map(|e| {
                        let f = e.parent_folder();
                        if f.is_empty() {
                            self.folder_name.as_deref().unwrap_or("Root")
                        } else {
                            f.rsplit('/').next().unwrap_or(f)
                        }
                    })
                    .unwrap_or("Root");
                let sec_key = format!("{date_str}|{folder_str}");
                if sec_key != current_key && !current_ids.is_empty() {
                    flush_section(
                        &current_ids,
                        current_header.clone(),
                        section_idx == 0,
                        self,
                        &mut rows,
                        &mut entry_row,
                    );
                    section_idx += 1;
                    current_ids.clear();
                }
                if current_ids.is_empty() {
                    current_key = sec_key;
                    current_header = format!("{date_str} · {folder_str}");
                }
                current_ids.push(id.clone());
            }
            if !current_ids.is_empty() {
                flush_section(
                    &current_ids,
                    current_header,
                    section_idx == 0,
                    self,
                    &mut rows,
                    &mut entry_row,
                );
            }
        } else {
            let cell_size = ((avail_w - (cols.saturating_sub(1) as f32) * gap) / cols as f32)
                .floor()
                .max(100.0);
            for chunk in self.query_result.visible_entry_ids.chunks(cols) {
                let row_ix = rows.len();
                let items: Vec<(String, f32)> = chunk
                    .iter()
                    .map(|eid| {
                        entry_row.insert(eid.clone(), row_ix);
                        (eid.clone(), cell_size)
                    })
                    .collect();
                rows.push(GridLayoutRow {
                    section_header: None,
                    is_section_gap: false,
                    row_height: cell_size,
                    gap,
                    is_square_sheet: true,
                    items,
                });
            }
        }

        let prev_count = self.grid_list_state.item_count();
        let new_count = rows.len();
        self.grid_rows = rows;
        self.grid_entry_row = entry_row;

        if reset_scroll {
            self.grid_list_state.reset(new_count);
        } else if prev_count == new_count {
            self.grid_list_state.remeasure();
        } else {
            let prev_top = self.grid_list_state.logical_scroll_top();
            self.grid_list_state.reset(new_count);
            if new_count > 0 {
                self.grid_list_state.scroll_to(ListOffset {
                    item_ix: prev_top.item_ix.min(new_count - 1),
                    offset_in_item: prev_top.offset_in_item,
                });
            }
        }
    }

    pub fn entry_aspect_ratio(&self, entry_id: &str) -> f32 {
        // Read strictly from UI-synchronized `entry_aspect_ratios` (populated on oriented thumbnail decode)
        // so `grid_aspect_gen` reliably detects portrait vs landscape changes and triggers reflow.
        self.entry_aspect_ratios
            .get(entry_id)
            .copied()
            .unwrap_or(1.0)
            .clamp(0.35, 3.5)
    }

    pub fn entry_by_id(&self, id: &str) -> Option<&CatalogEntry> {
        self.entry_index
            .get(id)
            .and_then(|&idx| self.entries.get(idx))
    }

    pub fn refresh_doc_tag(&mut self, entry_id: &str) {
        let tag = self
            .entry_metadata
            .get(entry_id)
            .and_then(|m| m.develop.as_ref())
            .and_then(|v| DevelopDocumentV3::from_json(v).ok())
            .filter(|d| d.is_edited())
            .map(|d| d.sha256_key())
            .unwrap_or_else(|| "unedited".into());
        self.doc_tags.insert(entry_id.to_owned(), tag);
    }

    fn start_event_listener(&self, cx: &mut Context<Self>) {
        let mut rx = self.backend.subscribe_events();
        let rt = self.tokio_rt.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let next = rt.spawn(async move { rx.recv().await.map(|ev| (ev, rx)) }).await;
                let Ok(Ok((event, next_rx))) = next else {
                    break;
                };
                rx = next_rx;
                let _ = this.update(cx, |app, cx| {
                    match event.channel.as_str() {
                        "darkroom:catalog-event" => {
                            let kind = event.payload["kind"].as_str().unwrap_or("");
                            match kind {
                                "scan-progress" => {
                                    let accepted = event.payload["payload"]["acceptedCount"]
                                        .as_u64()
                                        .unwrap_or(0);
                                    app.import_status =
                                        Some(format!("Scanning photos… ({accepted} found)"));
                                    cx.notify();
                                }
                                "scan-terminal" | "watcher-change" | "fingerprint-terminal" => {
                                    app.import_status = None;
                                    app.refresh_active_catalog(cx);
                                }
                                _ => {}
                            }
                        }
                        "darkroom:catalog-scan-progress" | "darkroom:catalog-import-progress" => {
                            if let Some(msg) = event.payload.get("message").and_then(Value::as_str)
                            {
                                app.import_status = Some(msg.to_owned());
                                cx.notify();
                            }
                        }
                        "darkroom:catalog-updated" | "darkroom:catalog-watcher-updated" => {
                            app.refresh_active_catalog(cx);
                        }
                        "darkroom:develop-jobs-updated" => {
                            app.refresh_prototype_jobs(cx);
                        }
                        "darkroom:develop-batch-updated" => {
                            app.refresh_develop_batches(cx);
                        }
                        "darkroom:metadata-analysis-progress" => {
                            app.metadata_analysis = Some(event.payload.clone());
                            cx.notify();
                        }
                        _ => {}
                    }
                });
            }
        })
        .detach();
    }

    pub fn bootstrap_catalog(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        self.import_state = "restoring".into();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { backend.invoke("darkroom:catalog-bootstrap", json!([])).await })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                app.has_bootstrapped = true;
                app.import_state = "idle".into();
                match res {
                    Ok(snapshot) => {
                        app.apply_catalog_snapshot(&snapshot);
                        app.import_error = None;
                        if app.catalog_id.is_some() && app.session_id.is_some() {
                            app.refresh_active_catalog(cx);
                        } else if let Ok(auto_dir) = std::env::var("DARKROOM_AUTO_OPEN_DIR")
                            && !auto_dir.is_empty()
                        {
                            app.open_folder_path(auto_dir, "Library".into(), cx);
                        } else if std::env::var_os("DARKROOM_AUTO_DEMO").is_some() {
                            app.open_demo_folder(cx);
                        }
                    }
                    Err(err) => {
                        app.import_error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_active_catalog(&mut self, cx: &mut Context<Self>) {
        let (Some(cid), Some(sid)) = (self.catalog_id.clone(), self.session_id.clone()) else {
            return;
        };
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    backend
                        .invoke(
                            "darkroom:catalog-query",
                            json!([{ "catalogId": cid, "sessionId": sid }]),
                        )
                        .await
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
            if let Ok(snapshot) = res {
                let _ = this.update(cx, |app, cx| {
                    app.apply_catalog_snapshot(&snapshot);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn apply_catalog_snapshot(&mut self, snapshot: &Value) {
        if let Some(catalogs) = snapshot.get("catalogs").and_then(Value::as_array) {
            self.catalogs = catalogs.clone();
        }
        // Handle bootstrap / create / open / switch session wrapper (`{ catalog, session }`)
        if let Some(session) = snapshot.get("session") {
            if session.is_null() {
                self.catalog_id = None;
                self.session_id = None;
                self.entries.clear();
                self.entry_index.clear();
                self.doc_tags.clear();
                self.recompute_library_query();
                return;
            }
            if let Some(cid) = session.get("catalogId").and_then(Value::as_str) {
                self.catalog_id = Some(cid.to_owned());
            }
            if let Some(sid) = session.get("sessionId").and_then(Value::as_str) {
                self.session_id = Some(sid.to_owned());
            }
            if let Some(roots) = session.get("roots").and_then(Value::as_array) {
                self.catalog_roots = roots.clone();
            }
        }

        // Parse catalog-query snapshot (`{ catalog, roots, assets, albums, libraryStateJson, fingerprintCoverage }`)
        let parsed = parse_catalog_query_snapshot(snapshot);
        if let Some(cid) = parsed.catalog_id {
            self.catalog_id = Some(cid);
        }
        if let Some(name) = parsed.display_name {
            self.folder_name = Some(name);
        }
        if let Some(rev) = parsed.revision {
            self.catalog_revision = rev;
        }
        if let Some(roots) = parsed.roots {
            self.catalog_roots = roots;
        }
        if let Some(entries) = parsed.entries {
            let mut index = HashMap::with_capacity(entries.len());
            for (i, e) in entries.iter().enumerate() {
                index.insert(e.id.clone(), i);
            }
            self.entries = entries;
            self.entry_index = index;
        }
        if let Some(meta_map) = parsed.entry_metadata {
            self.doc_tags.clear();
            for (k, m) in &meta_map {
                let tag = m
                    .develop
                    .as_ref()
                    .and_then(|dv| DevelopDocumentV3::from_json(dv).ok())
                    .filter(|d| d.is_edited())
                    .map(|d| d.sha256_key())
                    .unwrap_or_else(|| "unedited".into());
                self.doc_tags.insert(k.clone(), tag);
            }
            self.entry_metadata = meta_map;
        }
        if let Some(archived) = parsed.archived_ids {
            self.archived_ids = archived;
        }
        if let Some(ws) = parsed.workspace {
            self.workspace = ws;
        }
        for alb in parsed.albums {
            if !self.workspace.collections.iter().any(|c| c.id == alb.id) {
                self.workspace.collections.push(alb);
            }
        }
        if let Some(cov) = parsed.fingerprint_coverage {
            self.fingerprint_coverage = Some(cov);
        }
        self.recompute_library_query();
    }

    pub fn create_or_add_folder_dialog(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        let existing_cid = self.catalog_id.clone();
        let existing_sid = self.session_id.clone();
        self.import_state = "importing".into();
        self.import_error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    if let (Some(cid), Some(sid)) = (existing_cid, existing_sid) {
                        backend
                            .invoke_with_dialogs(
                                "darkroom:catalog-add-root",
                                json!([{ "catalogId": cid, "sessionId": sid }]),
                            )
                            .await
                    } else {
                        backend
                            .invoke_with_dialogs(
                                "darkroom:catalog-create",
                                json!([{ "displayName": "My Darkroom Library" }]),
                            )
                            .await
                    }
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);

            let _ = this.update(cx, |app, cx| {
                app.import_state = "idle".into();
                match res {
                    Ok(val) if !val.is_null() => {
                        app.apply_catalog_snapshot(&val);
                        app.start_catalog_scan(cx);
                    }
                    Ok(_) => {}
                    Err(err) => {
                        app.import_error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_folder_path(
        &mut self,
        folder_path: String,
        display_name: String,
        cx: &mut Context<Self>,
    ) {
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        self.import_state = "importing".into();
        self.import_error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    backend
                        .invoke(
                            "darkroom:catalog-create",
                            json!([{ "displayName": display_name }, folder_path]),
                        )
                        .await
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                app.import_state = "idle".into();
                if let Ok(val) = res {
                    app.apply_catalog_snapshot(&val);
                    app.start_catalog_scan(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_demo_folder(&mut self, cx: &mut Context<Self>) {
        let demo_path = std::env::current_dir()
            .unwrap_or_default()
            .join("public/demo");
        if !demo_path.is_dir() {
            return;
        }
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        self.import_state = "importing".into();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    backend
                        .invoke(
                            "darkroom:catalog-create",
                            json!([{ "displayName": "Demo Library" }, demo_path]),
                        )
                        .await
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                app.import_state = "idle".into();
                if let Ok(val) = res {
                    app.apply_catalog_snapshot(&val);
                    app.start_catalog_scan(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn start_catalog_scan(&mut self, cx: &mut Context<Self>) {
        let (Some(cid), Some(sid)) = (self.catalog_id.clone(), self.session_id.clone()) else {
            return;
        };
        let root_ids: Vec<String> = self
            .catalog_roots
            .iter()
            .filter_map(|r| r.get("rootId").and_then(Value::as_str).map(str::to_owned))
            .collect();
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        self.import_status = Some("Scanning photo folders…".into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    for root_id in root_ids {
                        let started = backend
                            .invoke(
                                "darkroom:catalog-start-scan",
                                json!([{ "catalogId": cid, "sessionId": sid, "rootId": root_id }]),
                            )
                            .await?;
                        if let Some(op_id) = started.get("operationId").and_then(Value::as_str) {
                            let _ = backend
                                .invoke(
                                    "darkroom:catalog-wait-operation",
                                    json!([{ "catalogId": cid, "sessionId": sid, "operationId": op_id }]),
                                )
                                .await;
                        }
                    }
                    backend
                        .invoke(
                            "darkroom:catalog-query",
                            json!([{ "catalogId": cid, "sessionId": sid }]),
                        )
                        .await
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);

            let _ = this.update(cx, |app, cx| {
                app.import_status = None;
                match res {
                    Ok(snapshot) => app.apply_catalog_snapshot(&snapshot),
                    Err(err) => app.import_error = Some(err),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn switch_catalog(&mut self, target_id: String, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        self.pipeline.clear_all();
        self.pending_drop_images
            .extend(self.thumb_images.drain().map(|(_, v)| v));
        self.thumb_lru.clear();
        self.thumb_in_flight.clear();
        self.entry_aspect_ratios.clear();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    backend
                        .invoke("darkroom:catalog-switch", json!([{ "catalogId": target_id }]))
                        .await
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                if let Ok(val) = res {
                    app.apply_catalog_snapshot(&val);
                    app.refresh_active_catalog(cx);
                    app.route = AppRoute::Library;
                    app.catalog_manager_open = false;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn close_catalog(&mut self, cx: &mut Context<Self>) {
        let (Some(cid), Some(sid)) = (self.catalog_id.clone(), self.session_id.clone()) else {
            return;
        };
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        self.pipeline.clear_all();
        self.pending_drop_images
            .extend(self.thumb_images.drain().map(|(_, v)| v));
        self.thumb_lru.clear();
        self.thumb_in_flight.clear();
        self.entry_aspect_ratios.clear();
        cx.spawn(async move |this, cx| {
            let _ = rt
                .spawn(async move {
                    backend
                        .invoke(
                            "darkroom:catalog-close",
                            json!([{ "catalogId": cid, "sessionId": sid }]),
                        )
                        .await
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.catalog_id = None;
                app.session_id = None;
                app.entries.clear();
                app.route = AppRoute::Library;
                app.recompute_library_query();
                cx.notify();
            });
        })
        .detach();
    }

    // -----------------------------------------------------------------------
    // Selection & Curation
    // -----------------------------------------------------------------------

    pub fn select_entry(&mut self, id: &str, toggle: bool, range: bool, cx: &mut Context<Self>) {
        if range {
            let anchor = self
                .selection_anchor_id
                .clone()
                .or_else(|| self.selected_entry_id.clone());
            if let Some(anchor) = anchor {
                let order = &self.query_result.visible_entry_ids;
                if let (Some(a), Some(b)) = (
                    order.iter().position(|x| x == &anchor),
                    order.iter().position(|x| x == id),
                ) {
                    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                    self.selected_entry_ids = order[lo..=hi].to_vec();
                    self.selected_entry_id = Some(id.to_owned());
                    cx.notify();
                    return;
                }
            }
        }
        if toggle {
            if let Some(pos) = self.selected_entry_ids.iter().position(|x| x == id) {
                self.selected_entry_ids.remove(pos);
                self.selected_entry_id = self.selected_entry_ids.last().cloned();
            } else {
                self.selected_entry_ids.push(id.to_owned());
                self.selected_entry_id = Some(id.to_owned());
                self.selection_anchor_id = Some(id.to_owned());
            }
        } else {
            self.selected_entry_ids = vec![id.to_owned()];
            self.selected_entry_id = Some(id.to_owned());
            self.selection_anchor_id = Some(id.to_owned());
        }
        cx.notify();
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.selected_entry_id = None;
        self.selected_entry_ids.clear();
        self.selection_anchor_id = None;
        cx.notify();
    }

    pub fn active_curation_targets(&self) -> Vec<String> {
        match &self.route {
            AppRoute::Develop { entry_id, .. } => {
                if self.selected_entry_ids.contains(entry_id) {
                    self.selected_entry_ids.clone()
                } else {
                    vec![entry_id.clone()]
                }
            }
            AppRoute::Compare {
                select_id,
                candidate_id,
                active_pane,
                ..
            } => vec![match active_pane {
                ComparePane::Select => select_id.clone(),
                ComparePane::Candidate => candidate_id.clone(),
            }],
            AppRoute::Library => self.selected_entry_ids.clone(),
        }
    }

    pub fn apply_curation_patch(
        &mut self,
        entry_ids: Vec<String>,
        pick: Option<&str>,
        rating: Option<u8>,
        color_label: Option<Option<&str>>,
        cx: &mut Context<Self>,
    ) {
        if entry_ids.is_empty() || self.catalog_view == CatalogView::Archive {
            return;
        }
        let mut mutations = Vec::new();
        for id in &entry_ids {
            let meta = self.entry_metadata.entry(id.clone()).or_default();
            if let Some(p) = pick {
                meta.pick = p.to_owned();
            }
            if let Some(r) = rating {
                meta.rating = r.min(5);
            }
            if let Some(cl) = color_label {
                meta.color_label = cl.map(str::to_owned);
            }
            mutations.push(json!({
                "kind": "metadata-patch",
                "entryId": id,
                "patch": {
                    "pick": meta.pick,
                    "rating": meta.rating,
                    "colorLabel": meta.color_label,
                }
            }));
        }
        self.recompute_library_query();
        self.persist_catalog_mutations(mutations, cx);
        if self.view_settings.auto_advance {
            self.navigate_relative(1, false, cx);
        }
        cx.notify();
    }

    pub fn toggle_color_label(&mut self, label: &str, cx: &mut Context<Self>) {
        let targets = self.active_curation_targets();
        if targets.is_empty() {
            return;
        }
        let current = targets
            .last()
            .and_then(|id| self.entry_metadata.get(id))
            .and_then(|m| m.color_label.as_deref());
        let next = if targets.len() == 1 && current == Some(label) {
            None
        } else {
            Some(label)
        };
        self.apply_curation_patch(targets, None, None, Some(next), cx);
    }

    pub fn navigate_relative(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        match self.route.clone() {
            AppRoute::Library => {
                let order = self.query_result.visible_entry_ids.clone();
                if order.is_empty() {
                    return;
                }
                let cur = self
                    .selected_entry_id
                    .as_deref()
                    .and_then(|id| order.iter().position(|x| x == id))
                    .map(|i| i as isize)
                    .unwrap_or(-1);
                let next_idx = (cur + delta).clamp(0, order.len() as isize - 1) as usize;
                let target = order[next_idx].clone();
                self.select_entry(&target, false, extend, cx);
                if let Some(&row_ix) = self.grid_entry_row.get(&target) {
                    self.grid_list_state.scroll_to_reveal_item(row_ix);
                }
            }
            AppRoute::Develop {
                entry_id,
                ordered_ids,
            } => {
                if let Some(pos) = ordered_ids.iter().position(|x| x == &entry_id) {
                    let next_idx =
                        (pos as isize + delta).clamp(0, ordered_ids.len() as isize - 1) as usize;
                    if next_idx != pos {
                        let next_id = ordered_ids[next_idx].clone();
                        self.open_in_develop(next_id, Some(ordered_ids), cx);
                    }
                }
            }
            AppRoute::Compare {
                select_id,
                candidate_id,
                ordered_ids,
                active_pane,
            } => {
                let candidates: Vec<&String> = ordered_ids
                    .iter()
                    .filter(|id| *id != &select_id)
                    .collect();
                if let Some(pos) = candidates.iter().position(|x| *x == &candidate_id) {
                    let next_idx =
                        (pos as isize + delta).clamp(0, candidates.len() as isize - 1) as usize;
                    if next_idx != pos {
                        let next_cand = candidates[next_idx].clone();
                        self.open_compare(select_id, next_cand, ordered_ids, active_pane, cx);
                    }
                }
            }
        }
    }

    pub fn persist_catalog_mutations(&self, mutations: Vec<Value>, cx: &mut Context<Self>) {
        if mutations.is_empty() {
            return;
        }
        let (Some(cid), Some(sid)) = (self.catalog_id.clone(), self.session_id.clone()) else {
            return;
        };
        let rev = self.catalog_revision;
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    let first = backend
                        .invoke(
                            "darkroom:catalog-apply",
                            json!([{
                                "catalogId": cid,
                                "sessionId": sid,
                                "expectedRevision": rev,
                                "mutations": mutations,
                            }]),
                        )
                        .await;
                    if first.is_ok() {
                        return first;
                    }
                    // Retry once with fresh revision if revision raced with background scan/watcher
                    if let Ok(snap) = backend
                        .invoke(
                            "darkroom:catalog-query",
                            json!([{ "catalogId": cid, "sessionId": sid }]),
                        )
                        .await
                        && let Some(fresh_rev) = snap["catalog"]["revision"].as_u64()
                    {
                        return backend
                            .invoke(
                                "darkroom:catalog-apply",
                                json!([{
                                    "catalogId": cid,
                                    "sessionId": sid,
                                    "expectedRevision": fresh_rev,
                                    "mutations": mutations,
                                }]),
                            )
                            .await;
                    }
                    first
                })
                .await;
            if let Ok(Ok(val)) = res
                && let Some(new_rev) = val.get("revision").and_then(Value::as_u64)
            {
                let _ = this.update(cx, |app, _| {
                    app.catalog_revision = new_rev;
                });
            }
        })
        .detach();
    }

    pub fn persist_workspace(&self, cx: &mut Context<Self>) {
        if let Ok(state_json) = serde_json::to_string(&self.workspace) {
            self.persist_catalog_mutations(
                vec![json!({ "kind": "library-state-replace", "stateJson": state_json })],
                cx,
            );
        }
    }

    // -----------------------------------------------------------------------
    // Collections, Keywords, Stacks, Archive, Trash
    // -----------------------------------------------------------------------

    pub fn toggle_quick_collection(&mut self, entry_ids: &[String], cx: &mut Context<Self>) {
        let all_in = entry_ids
            .iter()
            .all(|id| self.workspace.quick_entry_ids.contains(id));
        if all_in {
            self.workspace
                .quick_entry_ids
                .retain(|id| !entry_ids.contains(id));
        } else {
            for id in entry_ids {
                if !self.workspace.quick_entry_ids.contains(id) {
                    self.workspace.quick_entry_ids.push(id.clone());
                }
            }
        }
        self.recompute_library_query();
        self.persist_workspace(cx);
        cx.notify();
    }

    pub fn add_entries_to_album(&mut self, album_id: &str, entry_ids: &[String], cx: &mut Context<Self>) {
        if let Some(col) = self
            .workspace
            .collections
            .iter_mut()
            .find(|c| c.id == album_id && c.kind == "album")
        {
            for id in entry_ids {
                if !col.entry_ids.contains(id) {
                    col.entry_ids.push(id.clone());
                }
            }
            self.recompute_library_query();
            self.persist_workspace(cx);
            cx.notify();
        }
    }

    pub fn scope_title(&self) -> String {
        match &self.catalog_view {
            CatalogView::All => "All photos".into(),
            CatalogView::Quick => "Quick Collection".into(),
            CatalogView::Duplicates => "Exact Duplicates".into(),
            CatalogView::Archive => "Archive".into(),
            CatalogView::Folder(path) => {
                if path.is_empty() {
                    "Root".into()
                } else {
                    path.rsplit('/').next().unwrap_or(path).to_owned()
                }
            }
            CatalogView::Album(id) | CatalogView::Smart(id) => self
                .workspace
                .collections
                .iter()
                .find(|c| c.id == *id)
                .map(|c| c.name.clone())
                .unwrap_or_else(|| "Collection".into()),
        }
    }

    pub fn remove_entries_from_album(
        &mut self,
        album_id: &str,
        entry_ids: &[String],
        cx: &mut Context<Self>,
    ) {
        if let Some(col) = self
            .workspace
            .collections
            .iter_mut()
            .find(|c| c.id == album_id && c.kind == "album")
        {
            col.entry_ids.retain(|id| !entry_ids.contains(id));
            self.recompute_library_query();
            self.persist_workspace(cx);
            cx.notify();
        }
    }

    pub fn remove_entries_from_all_albums(
        &mut self,
        entry_ids: &[String],
        cx: &mut Context<Self>,
    ) {
        for col in &mut self.workspace.collections {
            if col.kind == "album" {
                col.entry_ids.retain(|id| !entry_ids.contains(id));
            }
        }
        self.recompute_library_query();
        self.persist_workspace(cx);
        cx.notify();
    }

    pub fn hide_entries_from_catalog(&mut self, entry_ids: &[String], cx: &mut Context<Self>) {
        for id in entry_ids {
            if !self.workspace.excluded_entry_ids.contains(id) {
                self.workspace.excluded_entry_ids.push(id.clone());
            }
        }
        self.recompute_library_query();
        self.persist_workspace(cx);
        cx.notify();
    }

    pub fn delete_virtual_copies(&mut self, entry_ids: &[String], cx: &mut Context<Self>) {
        let mut mutations = Vec::new();
        let mut removed = Vec::new();
        for id in entry_ids {
            if self.entry_by_id(id).is_some_and(|e| e.is_virtual()) {
                mutations.push(json!({ "kind": "virtual-copy-delete", "entryId": id }));
                removed.push(id.clone());
            }
        }
        if removed.is_empty() {
            return;
        }
        self.entries.retain(|e| !removed.contains(&e.id));
        self.entry_index.clear();
        for (i, e) in self.entries.iter().enumerate() {
            self.entry_index.insert(e.id.clone(), i);
        }
        self.selected_entry_ids.retain(|id| !removed.contains(id));
        self.selected_entry_id = self.selected_entry_ids.last().cloned();
        self.persist_catalog_mutations(mutations, cx);
        self.recompute_library_query();
        cx.notify();
    }

    pub fn create_collection_in(
        &mut self,
        kind: &str,
        name: String,
        parent_id: Option<String>,
        rule: Option<Value>,
        cx: &mut Context<Self>,
    ) -> String {
        let id = format!("col-{}", uuid::Uuid::new_v4());
        self.workspace.collections.push(CollectionNode {
            id: id.clone(),
            kind: kind.to_owned(),
            name,
            parent_id: parent_id.clone(),
            order: self.workspace.collections.len() as i64,
            entry_ids: Vec::new(),
            rule,
        });
        if let Some(pid) = parent_id
            && !self.view_settings.expanded_collection_ids.contains(&pid)
        {
            self.view_settings.expanded_collection_ids.push(pid);
            self.persist_view_settings();
        }
        self.recompute_library_query();
        self.persist_workspace(cx);
        cx.notify();
        id
    }

    pub fn create_collection(
        &mut self,
        kind: &str,
        name: String,
        rule: Option<Value>,
        cx: &mut Context<Self>,
    ) -> String {
        self.create_collection_in(kind, name, None, rule, cx)
    }

    pub fn rename_collection(&mut self, id: &str, name: String, cx: &mut Context<Self>) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(col) = self.workspace.collections.iter_mut().find(|c| c.id == id) {
            col.name = trimmed.to_owned();
            self.persist_workspace(cx);
            cx.notify();
        }
    }

    pub fn move_collection(&mut self, id: &str, delta: isize, cx: &mut Context<Self>) {
        let Some(parent_id) = self
            .workspace
            .collections
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.parent_id.clone())
        else {
            return;
        };
        let mut sibling_indices: Vec<usize> = self
            .workspace
            .collections
            .iter()
            .enumerate()
            .filter(|(_, c)| c.parent_id == parent_id)
            .map(|(i, _)| i)
            .collect();
        sibling_indices.sort_by_key(|&i| self.workspace.collections[i].order);
        let Some(pos) = sibling_indices
            .iter()
            .position(|&i| self.workspace.collections[i].id == id)
        else {
            return;
        };
        let target = pos as isize + delta;
        if target < 0 || target as usize >= sibling_indices.len() {
            return;
        }
        sibling_indices.swap(pos, target as usize);
        for (order, &idx) in sibling_indices.iter().enumerate() {
            self.workspace.collections[idx].order = order as i64;
        }
        self.persist_workspace(cx);
        cx.notify();
    }

    pub fn duplicate_collection(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(src) = self
            .workspace
            .collections
            .iter()
            .find(|c| c.id == id)
            .cloned()
        else {
            return;
        };
        let new_id = format!("col-{}", uuid::Uuid::new_v4());
        self.workspace.collections.push(CollectionNode {
            id: new_id.clone(),
            kind: src.kind.clone(),
            name: format!("{} copy", src.name),
            parent_id: src.parent_id.clone(),
            order: self.workspace.collections.len() as i64,
            entry_ids: src.entry_ids.clone(),
            rule: src.rule.clone(),
        });
        if src.kind == "smart" {
            self.catalog_view = CatalogView::Smart(new_id);
        } else if src.kind == "album" {
            self.catalog_view = CatalogView::Album(new_id);
        }
        self.recompute_library_query();
        self.persist_workspace(cx);
        cx.notify();
    }

    pub fn toggle_collection_expanded(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(pos) = self
            .view_settings
            .expanded_collection_ids
            .iter()
            .position(|x| x == id)
        {
            self.view_settings.expanded_collection_ids.remove(pos);
        } else {
            self.view_settings.expanded_collection_ids.push(id.to_owned());
        }
        self.persist_view_settings();
        cx.notify();
    }

    pub fn delete_collection(&mut self, id: &str, cx: &mut Context<Self>) {
        // Also remove descendants if deleting a set
        let mut to_remove = HashSet::new();
        to_remove.insert(id.to_owned());
        loop {
            let before = to_remove.len();
            for c in &self.workspace.collections {
                if let Some(pid) = &c.parent_id
                    && to_remove.contains(pid)
                {
                    to_remove.insert(c.id.clone());
                }
            }
            if to_remove.len() == before {
                break;
            }
        }
        self.workspace.collections.retain(|c| !to_remove.contains(&c.id));
        if self
            .workspace
            .target_album_id
            .as_ref()
            .is_some_and(|tid| to_remove.contains(tid))
        {
            self.workspace.target_album_id = None;
        }
        if matches!(&self.catalog_view, CatalogView::Album(a) | CatalogView::Smart(a) if to_remove.contains(a)) {
            self.catalog_view = CatalogView::All;
        }
        self.recompute_library_query();
        self.persist_workspace(cx);
        cx.notify();
    }

    pub fn add_keyword_with_parent(
        &mut self,
        name: String,
        parent_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let id = format!("kw-{}", uuid::Uuid::new_v4());
        self.workspace.keywords.push(KeywordNode {
            id,
            name: trimmed.to_owned(),
            parent_id,
            synonyms: Vec::new(),
            export: true,
        });
        self.persist_workspace(cx);
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn add_keyword(&mut self, name: String, cx: &mut Context<Self>) {
        self.add_keyword_with_parent(name, None, cx);
    }

    pub fn rename_keyword(&mut self, id: &str, name: String, cx: &mut Context<Self>) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(kw) = self.workspace.keywords.iter_mut().find(|k| k.id == id) {
            kw.name = trimmed.to_owned();
            self.persist_workspace(cx);
            cx.notify();
        }
    }

    pub fn delete_keyword(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut to_remove = HashSet::new();
        to_remove.insert(id.to_owned());
        loop {
            let before = to_remove.len();
            for k in &self.workspace.keywords {
                if let Some(pid) = &k.parent_id
                    && to_remove.contains(pid)
                {
                    to_remove.insert(k.id.clone());
                }
            }
            if to_remove.len() == before {
                break;
            }
        }
        self.workspace.keywords.retain(|k| !to_remove.contains(&k.id));
        for list in self.workspace.entry_keyword_ids.values_mut() {
            list.retain(|kid| !to_remove.contains(kid));
        }
        self.recompute_library_query();
        self.persist_workspace(cx);
        cx.notify();
    }

    pub fn open_smart_album_editor(
        &mut self,
        edit_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.smart_album_edit_id = edit_id.clone();
        self.smart_album_active_rule = 0;
        if let Some(id) = edit_id
            && let Some(col) = self.workspace.collections.iter().find(|c| c.id == id).cloned()
        {
            self.modal_name_input
                .update(cx, |i, cx| i.set_value(col.name.clone(), cx));
            let mut parsed_rules = Vec::new();
            if let Some(rule) = col.rule {
                self.smart_album_match = rule
                    .get("match")
                    .and_then(Value::as_str)
                    .unwrap_or("all")
                    .to_owned();
                let arr = rule
                    .get("children")
                    .and_then(Value::as_array)
                    .or_else(|| rule.get("rules").and_then(Value::as_array));
                if let Some(items) = arr {
                    for item in items {
                        if let Some(field) = item.get("field").and_then(Value::as_str) {
                            let op = item
                                .get("operator")
                                .and_then(Value::as_str)
                                .unwrap_or("contains")
                                .to_owned();
                            let val_str = match item.get("value") {
                                Some(Value::String(s)) => s.clone(),
                                Some(Value::Bool(b)) => {
                                    if *b { "true" } else { "false" }.into()
                                }
                                Some(Value::Number(n)) => n.to_string(),
                                _ => String::new(),
                            };
                            parsed_rules.push(SmartRuleDraftRow {
                                field: field.to_owned(),
                                operator: op,
                                value: val_str,
                            });
                        }
                    }
                }
            }
            if parsed_rules.is_empty() {
                parsed_rules.push(SmartRuleDraftRow {
                    field: "filename".into(),
                    operator: "contains".into(),
                    value: String::new(),
                });
            }
            self.smart_album_rules = parsed_rules;
        } else {
            self.modal_name_input
                .update(cx, |i, cx| i.set_value("Smart Album", cx));
            self.smart_album_match = "all".into();
            self.smart_album_rules = vec![SmartRuleDraftRow {
                field: "rating".into(),
                operator: "atLeast".into(),
                value: "3".into(),
            }];
        }
        if let Some(first) = self.smart_album_rules.first().cloned() {
            self.smart_album_field = first.field;
            self.smart_album_op = first.operator;
            self.smart_album_value = first.value.clone();
            self.smart_album_value_input
                .update(cx, |i, cx| i.set_value(first.value, cx));
        }
        self.smart_album_editor_open = true;
        cx.notify();
    }

    pub fn current_smart_rule_json(&self) -> Value {
        let children: Vec<Value> = self
            .smart_album_rules
            .iter()
            .map(|r| {
                let kind = match r.field.as_str() {
                    "rating" | "captureTime" | "iso" | "focalLength" => "number",
                    "pick" | "label" | "edited" => "choice",
                    _ => "text",
                };
                let value = if r.operator == "missing" {
                    Value::Null
                } else if kind == "number" {
                    r.value
                        .trim()
                        .parse::<f64>()
                        .map(|n| json!(n))
                        .unwrap_or(json!(0))
                } else if r.field == "edited" {
                    json!(r.value != "false" && r.value != "unedited")
                } else {
                    json!(r.value)
                };
                json!({
                    "kind": kind,
                    "field": r.field,
                    "operator": r.operator,
                    "value": value,
                })
            })
            .collect();
        json!({
            "version": 1,
            "match": self.smart_album_match,
            "children": children,
        })
    }

    pub fn toggle_keyword_on_selection(&mut self, kw_id: &str, cx: &mut Context<Self>) {
        let targets = self.selected_entry_ids.clone();
        if targets.is_empty() {
            return;
        }
        let assigned_all = targets.iter().all(|eid| {
            self.workspace
                .entry_keyword_ids
                .get(eid)
                .is_some_and(|list| list.iter().any(|k| k == kw_id))
        });
        for eid in targets {
            let list = self.workspace.entry_keyword_ids.entry(eid).or_default();
            if assigned_all {
                list.retain(|k| k != kw_id);
            } else if !list.iter().any(|k| k == kw_id) {
                list.push(kw_id.to_owned());
            }
        }
        self.recompute_library_query();
        self.persist_workspace(cx);
        cx.notify();
    }

    pub fn stack_selected(&mut self, cx: &mut Context<Self>) {
        if self.selected_entry_ids.len() < 2 {
            return;
        }
        let members = self.selected_entry_ids.clone();
        // Remove any prior stack memberships for these entries
        for st in &mut self.workspace.stacks {
            st.member_entry_ids.retain(|m| !members.contains(m));
        }
        self.workspace
            .stacks
            .retain(|st| st.member_entry_ids.len() >= 2);
        let cover = members[0].clone();
        self.workspace.stacks.push(PhotoStack {
            id: format!("stack-{}", uuid::Uuid::new_v4()),
            cover_entry_id: cover,
            member_entry_ids: members,
        });
        self.recompute_library_query();
        self.persist_workspace(cx);
        cx.notify();
    }

    pub fn toggle_stack_expanded(&mut self, cover_id: &str, cx: &mut Context<Self>) {
        if let Some(st) = self
            .workspace
            .stacks
            .iter()
            .find(|s| s.cover_entry_id == cover_id || s.member_entry_ids.contains(&cover_id.to_owned()))
        {
            let sid = st.id.clone();
            if let Some(pos) = self
                .view_settings
                .expanded_stack_ids
                .iter()
                .position(|x| x == &sid)
            {
                self.view_settings.expanded_stack_ids.remove(pos);
            } else {
                self.view_settings.expanded_stack_ids.push(sid);
            }
            self.persist_view_settings();
            cx.notify();
        }
    }

    pub fn archive_entries(&mut self, entry_ids: Vec<String>, cx: &mut Context<Self>) {
        for id in &entry_ids {
            self.archived_ids.insert(id.clone());
        }
        self.selected_entry_ids
            .retain(|id| !entry_ids.contains(id));
        self.selected_entry_id = self.selected_entry_ids.last().cloned();
        self.recompute_library_query();
        self.persist_catalog_mutations(
            entry_ids
                .iter()
                .map(|id| json!({ "kind": "archive-set", "entryId": id, "archived": true }))
                .collect(),
            cx,
        );
        cx.notify();
    }

    pub fn restore_archived_entries(&mut self, entry_ids: Vec<String>, cx: &mut Context<Self>) {
        for id in &entry_ids {
            self.archived_ids.remove(id);
        }
        self.recompute_library_query();
        self.persist_catalog_mutations(
            entry_ids
                .iter()
                .map(|id| json!({ "kind": "archive-set", "entryId": id, "archived": false }))
                .collect(),
            cx,
        );
        cx.notify();
    }

    pub fn trash_entries_from_disk(&mut self, entry_ids: Vec<String>, cx: &mut Context<Self>) {
        let (Some(cid), Some(sid)) = (self.catalog_id.clone(), self.session_id.clone()) else {
            return;
        };
        let asset_ids: Vec<String> = entry_ids
            .iter()
            .filter_map(|id| self.entry_by_id(id).map(|e| e.asset_id.clone()))
            .collect();
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        self.delete_disk_confirm_open = false;
        self.remove_popup_open = false;
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    for aid in asset_ids {
                        backend
                            .invoke(
                                "darkroom:catalog-trash-asset",
                                json!([{ "catalogId": cid, "sessionId": sid, "assetId": aid }]),
                            )
                            .await?;
                    }
                    Ok::<(), String>(())
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(()) => {
                        app.selected_entry_ids.clear();
                        app.selected_entry_id = None;
                        app.refresh_active_catalog(cx);
                    }
                    Err(err) => app.import_error = Some(err),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // -----------------------------------------------------------------------
    // Thumbnail Async Loader (Direct BGRA8 -> GPUI RenderImage!)
    // -----------------------------------------------------------------------

    pub fn ensure_thumbnail(&mut self, entry_id: &str, max_edge: u32, cx: &mut Context<Self>) {
        let Some(entry) = self.entry_by_id(entry_id).cloned() else {
            return;
        };
        let doc_tag = self
            .doc_tags
            .get(entry_id)
            .cloned()
            .unwrap_or_else(|| "unedited".into());
        let key = format!("{entry_id}:{max_edge}:{doc_tag}");
        if self.thumb_images.contains_key(&key) {
            if let Some(pos) = self.thumb_lru.iter().position(|k| k == &key) {
                self.thumb_lru.remove(pos);
            }
            self.thumb_lru.push_back(key);
            return;
        }
        if self.thumb_in_flight.contains(&key) {
            return;
        }
        let doc = if doc_tag == "unedited" {
            None
        } else {
            self.entry_metadata
                .get(entry_id)
                .and_then(|m| m.develop.as_ref())
                .and_then(|v| DevelopDocumentV3::from_json(v).ok())
        };
        let (Some(cid), Some(sid)) = (self.catalog_id.clone(), self.session_id.clone()) else {
            return;
        };
        self.thumb_in_flight.insert(key.clone());

        let backend = self.backend.clone();
        let pipeline = self.pipeline.clone();
        let rt = self.tokio_rt.clone();
        let sem = self.thumb_sem.clone();
        let eid = entry.id.clone();
        let aid = entry.asset_id.clone();
        let is_raw = entry.is_raw();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    let _permit = sem
                        .acquire_owned()
                        .await
                        .map_err(|e| e.to_string())?;
                    tokio::task::spawn_blocking(move || {
                        pipeline.load_thumbnail(
                            &backend,
                            &cid,
                            &sid,
                            &eid,
                            &aid,
                            is_raw,
                            max_edge,
                            doc.as_ref(),
                        )
                    })
                    .await
                    .map_err(|e| e.to_string())?
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);

            let _ = this.update(cx, |app, cx| {
                app.thumb_in_flight.remove(&key);
                match res {
                    Ok(frame) => {
                        if frame.width > 0 && frame.height > 0 {
                            let new_ar = (frame.width as f32 / frame.height as f32).clamp(0.35, 3.5);
                            let prev_ar = app.entry_aspect_ratio(&entry.id);
                            app.entry_aspect_ratios.insert(entry.id.clone(), new_ar);
                            if (new_ar - prev_ar).abs() > 0.01 {
                                app.grid_aspect_gen = app.grid_aspect_gen.wrapping_add(1);
                            }
                        }
                        if let Some(ri) = bgra_frame_to_render_image(&frame) {
                            // Bound GPUI atlas cache via true LRU (evicts oldest off-screen thumb, never visible ones)
                            while app.thumb_images.len() >= 600 {
                                let Some(evict_key) = app.thumb_lru.pop_front() else {
                                    break;
                                };
                                if let Some(old) = app.thumb_images.remove(&evict_key) {
                                    app.pending_drop_images.push(old);
                                }
                            }
                            if let Some(pos) = app.thumb_lru.iter().position(|k| k == &key) {
                                app.thumb_lru.remove(pos);
                            }
                            app.thumb_lru.push_back(key.clone());
                            if let Some(old) = app.thumb_images.insert(key, ri) {
                                app.pending_drop_images.push(old);
                            }
                            app.thumb_errors.remove(&entry.id);
                        }
                    }
                    Err(err) => {
                        app.thumb_errors.insert(entry.id, err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn thumbnail_for(&self, entry_id: &str, max_edge: u32) -> Option<Arc<RenderImage>> {
        let doc_tag = self
            .doc_tags
            .get(entry_id)
            .map(String::as_str)
            .unwrap_or("unedited");
        let key = format!("{entry_id}:{max_edge}:{doc_tag}");
        if let Some(hit) = self.thumb_images.get(&key) {
            return Some(hit.clone());
        }
        // Fallback to alternate quantized bucket while target bucket decodes (zero flicker on resize)
        let alt_edge = if max_edge <= 384 { 640 } else { 384 };
        let alt_key = format!("{entry_id}:{alt_edge}:{doc_tag}");
        self.thumb_images.get(&alt_key).cloned()
    }

    // -----------------------------------------------------------------------
    // Develop Module: Open, Edit, GPU Preview, 1:1 Detail Tiles, Auto Tone, Save
    // -----------------------------------------------------------------------

    pub fn open_in_develop(
        &mut self,
        entry_id: String,
        ordered_override: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        let ordered = ordered_override.unwrap_or_else(|| {
            if self.query_result.viewer_entry_ids.is_empty() {
                self.entries.iter().map(|e| e.id.clone()).collect()
            } else {
                self.query_result.viewer_entry_ids.clone()
            }
        });
        let Some(entry) = self.entry_by_id(&entry_id).cloned() else {
            return;
        };

        // Release prior develop GPU session cleanly
        if !self.develop.entry_id.is_empty() && self.develop.entry_id != entry_id {
            self.pipeline
                .renderer
                .release_session(&format!("develop-{}", self.develop.entry_id));
        }

        let doc = self
            .entry_metadata
            .get(&entry_id)
            .and_then(|m| m.develop.as_ref())
            .and_then(|v| DevelopDocumentV3::from_json(v).ok())
            .unwrap_or_default();

        self.route = AppRoute::Develop {
            entry_id: entry_id.clone(),
            ordered_ids: ordered,
        };
        self.selected_entry_id = Some(entry_id.clone());
        if !self.selected_entry_ids.contains(&entry_id) {
            self.selected_entry_ids = vec![entry_id.clone()];
        }

        self.develop.entry_id = entry_id.clone();
        self.develop.doc = doc;
        self.develop.undo_stack.clear();
        self.develop.redo_stack.clear();
        self.develop.save_status = "Saved".into();
        self.develop.show_before = false;
        self.develop.zoom = 1.0;
        self.develop.pan = (0.0, 0.0);
        self.develop.zoom_anim = None;
        self.develop.zoom_gen = self.develop.zoom_gen.wrapping_add(1);
        self.develop.is_panning = false;
        self.develop.drag_mode = None;
        self.develop.hovered_crop_handle = None;
        self.develop.filmstrip_scroll_pending = true;
        self.develop.canvas_tool = CanvasTool::None;
        self.develop.source = None;
        self.develop.full_source = None;
        if let Some(old) = self.develop.preview_image.take() {
            self.pending_drop_images.push(old);
        }
        if let Some(old) = self.develop.before_image.take() {
            self.pending_drop_images.push(old);
        }
        self.develop.before_geom_key.clear();
        self.pending_drop_images
            .extend(self.develop.detail_tiles.drain().map(|(_, v)| v));
        self.develop.histogram = None;
        self.develop.headroom = None;
        self.develop.tone_input_rgba32f = None;
        self.develop.loading_message = Some(format!("Decoding {}…", entry.name));
        self.develop.error_message = None;
        cx.notify();

        self.load_develop_source_and_render(entry, cx);
        self.refresh_develop_side_data(cx);
    }

    fn load_develop_source_and_render(&mut self, entry: CatalogEntry, cx: &mut Context<Self>) {
        let (Some(cid), Some(sid)) = (self.catalog_id.clone(), self.session_id.clone()) else {
            return;
        };
        let backend = self.backend.clone();
        let pipeline = self.pipeline.clone();
        let rt = self.tokio_rt.clone();
        let eid = entry.id.clone();
        let aid = entry.asset_id.clone();
        let is_raw = entry.is_raw();

        cx.spawn(async move |this, cx| {
            let preview_res = rt
                .spawn_blocking(move || {
                    pipeline.load_develop_source_sync(&backend, &cid, &sid, &aid, is_raw, Some(2560))
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);

            let _ = this.update(cx, |app, cx| {
                if app.develop.entry_id != eid {
                    return;
                }
                app.develop.loading_message = None;
                match preview_res {
                    Ok(source) => {
                        app.develop.source = Some(source);
                        app.schedule_develop_render(false, cx);
                        app.preload_full_develop_source(entry, cx);
                    }
                    Err(err) => {
                        app.develop.error_message = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn preload_full_develop_source(&self, entry: CatalogEntry, cx: &mut Context<Self>) {
        let (Some(cid), Some(sid)) = (self.catalog_id.clone(), self.session_id.clone()) else {
            return;
        };
        let backend = self.backend.clone();
        let pipeline = self.pipeline.clone();
        let rt = self.tokio_rt.clone();
        let eid = entry.id.clone();
        let aid = entry.asset_id.clone();
        let is_raw = entry.is_raw();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn_blocking(move || {
                    pipeline.load_develop_source_sync(&backend, &cid, &sid, &aid, is_raw, None)
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
            if let Ok(full_src) = res {
                let _ = this.update(cx, |app, cx| {
                    if app.develop.entry_id == eid {
                        app.develop.full_source = Some(full_src);
                        if app.develop.zoom > 1.05 {
                            app.schedule_detail_tiles(cx);
                        }
                    }
                });
            }
        })
        .detach();
    }

    pub fn update_develop_doc(
        &mut self,
        commit: bool,
        mutate: impl FnOnce(&mut DevelopDocumentV3),
        cx: &mut Context<Self>,
    ) {
        if commit {
            let prev = self.develop.doc.clone();
            if self.develop.undo_stack.last() != Some(&prev) {
                self.develop.undo_stack.push(prev);
                if self.develop.undo_stack.len() > 100 {
                    self.develop.undo_stack.remove(0);
                }
            }
            self.develop.redo_stack.clear();
        }
        mutate(&mut self.develop.doc);
        self.pending_drop_images
            .extend(self.develop.detail_tiles.drain().map(|(_, v)| v));
        self.develop.save_status = if commit {
            "Saving…".into()
        } else {
            "Previewing".into()
        };
        self.schedule_develop_render(!commit, cx);
        if commit {
            self.persist_develop_document(cx);
        }
        cx.notify();
    }

    pub fn undo_develop(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.develop.undo_stack.pop() {
            let cur = std::mem::replace(&mut self.develop.doc, prev);
            self.develop.redo_stack.push(cur);
            self.pending_drop_images
                .extend(self.develop.detail_tiles.drain().map(|(_, v)| v));
            self.schedule_develop_render(false, cx);
            self.persist_develop_document(cx);
            cx.notify();
        }
    }

    pub fn redo_develop(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.develop.redo_stack.pop() {
            let cur = std::mem::replace(&mut self.develop.doc, next);
            self.develop.undo_stack.push(cur);
            self.pending_drop_images
                .extend(self.develop.detail_tiles.drain().map(|(_, v)| v));
            self.schedule_develop_render(false, cx);
            self.persist_develop_document(cx);
            cx.notify();
        }
    }

    pub fn apply_auto_tone(&mut self, cx: &mut Context<Self>) {
        let Some(tone_in) = &self.develop.tone_input_rgba32f else {
            return;
        };
        if let AutoToneProposal::Proposal(vals) = analyze_tone_input_and_propose_auto_tone(tone_in)
        {
            self.update_develop_doc(
                true,
                |doc| {
                    doc.tone.basic.exposure = vals.exposure;
                    doc.tone.basic.contrast = vals.contrast;
                    doc.tone.basic.highlights = vals.highlights;
                    doc.tone.basic.shadows = vals.shadows;
                    doc.tone.basic.whites = vals.whites;
                    doc.tone.basic.blacks = vals.blacks;
                    doc.color.global.vibrance = vals.vibrance;
                    doc.color.global.saturation = vals.saturation;
                },
                cx,
            );
        }
    }

    pub fn apply_auto_white_balance(&mut self, cx: &mut Context<Self>) {
        let Some(tone_in) = &self.develop.tone_input_rgba32f else {
            return;
        };
        let step = (tone_in.len() / (4 * 2048)).max(1);
        let samples: Vec<[f64; 3]> = tone_in
            .chunks_exact(4)
            .step_by(step)
            .filter(|px| px[3] > 0.5)
            .map(|px| [px[0] as f64, px[1] as f64, px[2] as f64])
            .collect();
        if let Some(vals) = propose_neutral_white_balance(&samples) {
            self.update_develop_doc(
                true,
                |doc| {
                    doc.color.white_balance.mode = "auto".into();
                    doc.color.white_balance.adjustment.temperature =
                        (vals.temperature_kelvin - 5500.0).clamp(-3000.0, 3000.0);
                    doc.color.white_balance.adjustment.tint = vals.tint;
                    doc.color.white_balance.resolved = vals;
                },
                cx,
            );
        }
    }

    pub fn set_wb_sliders(&mut self, temp: f64, tint: f64, commit: bool, cx: &mut Context<Self>) {
        let resolved = resolve_manual_white_balance(temp, tint);
        self.update_develop_doc(
            commit,
            |doc| {
                doc.color.white_balance.mode = "custom".into();
                doc.color.white_balance.adjustment.temperature = temp;
                doc.color.white_balance.adjustment.tint = tint;
                doc.color.white_balance.resolved = resolved;
            },
            cx,
        );
    }

    pub fn schedule_develop_render(&mut self, interactive: bool, cx: &mut Context<Self>) {
        let Some(source) = self.develop.source.clone() else {
            return;
        };
        self.develop.render_gen = self.develop.render_gen.wrapping_add(1);
        let render_gen = self.develop.render_gen;
        let eid = self.develop.entry_id.clone();
        let mut doc = if self.develop.show_before {
            self.develop.doc.neutral_before_doc()
        } else {
            self.develop.doc.clone()
        };
        if self.develop.panel_mode == DevelopPanelMode::Crop {
            doc.geometry.crop.enabled = false;
        }
        let geom = CanonicalGeometry::from_doc(
            source.width,
            source.height,
            source.exif_orientation,
            doc.optics.manual_distortion,
            &doc.geometry,
        );
        let (cw, ch) = cropped_output_dimensions(&geom);
        // Interactive drag: ~1MP ceiling (1280px long edge) for 60+ fps zero-IPC GPU responsiveness!
        // Settled frame: sharp up to 2048px fit resolution + full analysis taps.
        let max_edge = if interactive { 1280 } else { 2048 };
        let (out_w, out_h) = fit_dimensions(cw, ch, max_edge);

        let pipeline = self.pipeline.clone();
        let rt = self.tokio_rt.clone();
        let mattes = self.develop.mattes.clone();
        let session_key = format!("develop-{eid}");

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn_blocking(move || {
                    pipeline.renderer.render(
                        &session_key,
                        &source,
                        &doc,
                        &darkroom_engine::v3::renderer::RenderRequest {
                            output_width: out_w,
                            output_height: out_h,
                            region: None,
                            quality: RenderQuality::Preview,
                            pixel_format: OutputPixelFormat::Bgra8,
                            compute_histogram: true,
                            sampled_histogram: interactive,
                            want_tone_input: !interactive,
                            want_scene_headroom: !interactive,
                        },
                        &mattes,
                    )
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);

            let _ = this.update(cx, |app, cx| {
                if app.develop.entry_id != eid || app.develop.render_gen != render_gen {
                    return;
                }
                match res {
                    Ok(rendered) => {
                        app.develop.last_render_ms = rendered.duration_ms;
                        app.develop.last_used_gpu = rendered.used_gpu;
                        if let Some(hist) = rendered.analysis {
                            app.develop.histogram = Some(hist);
                        }
                        if rendered.tone_input_rgba32f.is_some() {
                            app.develop.tone_input_rgba32f = rendered.tone_input_rgba32f;
                        }
                        if rendered.headroom.is_some() {
                            app.develop.headroom = rendered.headroom;
                        }
                        if let Some(ri) =
                            bgra_vec_to_render_image(rendered.width, rendered.height, rendered.pixels)
                        {
                            if let Some(old) = app.develop.preview_image.replace(ri) {
                                app.pending_drop_images.push(old);
                            }
                        }
                        if !interactive {
                            if app.develop.zoom > 1.05 && !app.develop.show_before {
                                app.schedule_detail_tiles(cx);
                            }
                            app.schedule_before_preview_render(cx);
                        }
                    }
                    Err(err) => {
                        app.develop.error_message = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn develop_preview_dims(&self) -> (f32, f32) {
        self.develop
            .preview_image
            .as_ref()
            .map(|ri| {
                let sz = ri.size(0);
                (sz.width.0 as f32, sz.height.0 as f32)
            })
            .unwrap_or((1600.0, 1067.0))
    }

    pub fn develop_full_dims(&self) -> Option<(u32, u32)> {
        self.develop.full_source.as_ref().map(|s| {
            let g = CanonicalGeometry::from_doc(
                s.width,
                s.height,
                s.exif_orientation,
                self.develop.doc.optics.manual_distortion,
                &self.develop.doc.geometry,
            );
            cropped_output_dimensions(&g)
        })
    }

    pub fn develop_fit_size(&self) -> (f32, f32) {
        let img_dims = self.develop_preview_dims();
        if let Some(vp) = self.develop.last_viewport {
            fit_image_in_viewport(vp, img_dims.0, img_dims.1, 24.0)
        } else {
            (img_dims.0.min(960.0), img_dims.1.min(640.0))
        }
    }

    /// True 1:1 display scale (`1 source pixel = 1 physical display pixel`), matching Tauri `DevelopCanvas.tsx`.
    pub fn develop_actual_scale(&self) -> f32 {
        let (Some(vp), Some((fw, _))) = (self.develop.last_viewport, self.develop_full_dims())
        else {
            return 2.5;
        };
        let img_dims = self.develop_preview_dims();
        let (fit_w, _) = fit_image_in_viewport(vp, img_dims.0, img_dims.1, 24.0);
        let dpr = self.develop.last_scale_factor.max(1.0);
        let css_full_w = fw as f32 / dpr;
        (css_full_w / fit_w.max(1.0)).clamp(1.0, 12.0)
    }

    pub fn develop_max_scale(&self) -> f32 {
        4.0f32.max(self.develop_actual_scale() * 4.0)
    }

    pub fn develop_current_transform(&self) -> (f32, (f32, f32)) {
        if let Some(anim) = self.develop.zoom_anim {
            let (s, p, _) = anim.sample();
            (s, p)
        } else {
            (self.develop.zoom, self.develop.pan)
        }
    }

    pub fn clamp_develop_pan(&self, pan: (f32, f32), scale: f32) -> (f32, f32) {
        let Some(vp) = self.develop.last_viewport else {
            return if scale <= 1.001 { (0.0, 0.0) } else { pan };
        };
        let img_dims = self.develop_preview_dims();
        let (fit_w, fit_h) = fit_image_in_viewport(vp, img_dims.0, img_dims.1, 24.0);
        let vw: f32 = vp.size.width.into();
        let vh: f32 = vp.size.height.into();
        clamp_pan_px(pan, scale, fit_w, fit_h, vw, vh)
    }

    pub fn start_develop_zoom_anim(
        &mut self,
        to_scale: f32,
        to_pan: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        let max_s = self.develop_max_scale();
        let to_scale = to_scale.clamp(1.0, max_s);
        let to_pan = if to_scale <= 1.005 {
            (0.0, 0.0)
        } else {
            self.clamp_develop_pan(to_pan, to_scale)
        };
        let to_scale = if to_scale <= 1.005 { 1.0 } else { to_scale };
        let (from_scale, from_pan) = self.develop_current_transform();
        self.develop.zoom = to_scale;
        self.develop.pan = to_pan;
        self.develop.zoom_anim = Some(ZoomAnimation::new(from_scale, from_pan, to_scale, to_pan));
        if to_scale > 1.05 {
            self.schedule_detail_tiles_debounced(195, cx);
        } else {
            self.develop.zoom_gen = self.develop.zoom_gen.wrapping_add(1);
        }
        cx.notify();
    }

    pub fn fit_develop_zoom(&mut self, cx: &mut Context<Self>) {
        self.start_develop_zoom_anim(1.0, (0.0, 0.0), cx);
    }

    pub fn actual_develop_zoom(&mut self, cx: &mut Context<Self>) {
        let target = self.develop_actual_scale();
        let (cur_scale, cur_pan) = self.develop_current_transform();
        let ratio = target / cur_scale.max(1.0);
        let next_pan = (cur_pan.0 * ratio, cur_pan.1 * ratio);
        self.start_develop_zoom_anim(target, next_pan, cx);
    }

    pub fn step_develop_zoom(&mut self, direction: f32, cx: &mut Context<Self>) {
        let (cur_scale, cur_pan) = self.develop_current_transform();
        let max_s = self.develop_max_scale();
        let next_scale = (cur_scale * 1.25f32.powf(direction)).clamp(1.0, max_s);
        let ratio = next_scale / cur_scale.max(1.0);
        let next_pan = if next_scale <= 1.01 {
            (0.0, 0.0)
        } else {
            (cur_pan.0 * ratio, cur_pan.1 * ratio)
        };
        self.start_develop_zoom_anim(next_scale, next_pan, cx);
    }

    pub fn schedule_detail_tiles_debounced(&mut self, delay_ms: u64, cx: &mut Context<Self>) {
        self.develop.zoom_gen = self.develop.zoom_gen.wrapping_add(1);
        let zoom_gen = self.develop.zoom_gen;
        let eid = self.develop.entry_id.clone();
        let rt = self.tokio_rt.clone();
        cx.spawn(async move |this, cx| {
            rt.spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            })
            .await
            .ok();
            let _ = this.update(cx, |app, cx| {
                if app.develop.entry_id == eid
                    && app.develop.zoom_gen == zoom_gen
                    && app.develop.zoom > 1.05
                    && !app.develop.show_before
                {
                    app.schedule_detail_tiles(cx);
                }
            });
        })
        .detach();
    }

    /// Pre-renders the neutral "Before" frame asynchronously once per entry+geometry so
    /// holding `Before · \` swaps instantaneously with 0ms delay.
    pub fn schedule_before_preview_render(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.develop.source.clone() else {
            return;
        };
        let mut before_doc = self.develop.doc.neutral_before_doc();
        if self.develop.panel_mode == DevelopPanelMode::Crop {
            before_doc.geometry.crop.enabled = false;
        }
        let geom_key = format!(
            "{}:{}:{:.4}:{:.4}:{:.4}:{:.4}:{}:{:.3}:{}:{}",
            self.develop.entry_id,
            before_doc.geometry.crop.enabled,
            before_doc.geometry.crop.x,
            before_doc.geometry.crop.y,
            before_doc.geometry.crop.width,
            before_doc.geometry.crop.height,
            before_doc.geometry.orientation.quarter_turns,
            before_doc.geometry.orientation.fine_angle_degrees,
            before_doc.geometry.orientation.flip_horizontal,
            before_doc.geometry.orientation.flip_vertical,
        );
        if self.develop.before_geom_key == geom_key && self.develop.before_image.is_some() {
            return;
        }
        self.develop.before_geom_key = geom_key.clone();

        let geom = CanonicalGeometry::from_doc(
            source.width,
            source.height,
            source.exif_orientation,
            before_doc.optics.manual_distortion,
            &before_doc.geometry,
        );
        let (cw, ch) = cropped_output_dimensions(&geom);
        let (out_w, out_h) = fit_dimensions(cw, ch, 2048);
        let pipeline = self.pipeline.clone();
        let rt = self.tokio_rt.clone();
        let eid = self.develop.entry_id.clone();
        let session_key = format!("before-{eid}");

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn_blocking(move || {
                    let out = pipeline.renderer.render(
                        &session_key,
                        &source,
                        &before_doc,
                        &darkroom_engine::v3::renderer::RenderRequest {
                            output_width: out_w,
                            output_height: out_h,
                            region: None,
                            quality: RenderQuality::Preview,
                            pixel_format: OutputPixelFormat::Bgra8,
                            compute_histogram: false,
                            sampled_histogram: true,
                            want_tone_input: false,
                            want_scene_headroom: false,
                        },
                        &HashMap::new(),
                    );
                    pipeline.renderer.release_session(&session_key);
                    out
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);

            let _ = this.update(cx, |app, cx| {
                if app.develop.entry_id != eid || app.develop.before_geom_key != geom_key {
                    return;
                }
                if let Ok(rendered) = res
                    && let Some(ri) =
                        bgra_vec_to_render_image(rendered.width, rendered.height, rendered.pixels)
                {
                    if let Some(old) = app.develop.before_image.replace(ri) {
                        app.pending_drop_images.push(old);
                    }
                    if app.develop.show_before {
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn schedule_detail_tiles(&mut self, cx: &mut Context<Self>) {
        if self.develop.show_before {
            return;
        }
        let Some(full_src) = self.develop.full_source.clone() else {
            return;
        };
        let mut doc = self.develop.doc.clone();
        if self.develop.panel_mode == DevelopPanelMode::Crop {
            doc.geometry.crop.enabled = false;
        }
        let geom = CanonicalGeometry::from_doc(
            full_src.width,
            full_src.height,
            full_src.exif_orientation,
            doc.optics.manual_distortion,
            &doc.geometry,
        );
        let (full_w, full_h) = cropped_output_dimensions(&geom);
        let (fit_w, fit_h) = self.develop_fit_size();
        let draw_w = (fit_w * self.develop.zoom.max(1.0)).max(1.0);
        let draw_h = (fit_h * self.develop.zoom.max(1.0)).max(1.0);
        let center_x = ((0.5 - self.develop.pan.0 as f64 / draw_w as f64).clamp(0.0, 1.0)
            * full_w as f64) as u32;
        let center_y = ((0.5 - self.develop.pan.1 as f64 / draw_h as f64).clamp(0.0, 1.0)
            * full_h as f64) as u32;

        // Render a 3x3 grid of 384px detail tiles centered on viewport focus!
        let cx_tile = center_x / DETAIL_TILE_EDGE;
        let cy_tile = center_y / DETAIL_TILE_EDGE;
        let max_tx = full_w.div_ceil(DETAIL_TILE_EDGE);
        let max_ty = full_h.div_ceil(DETAIL_TILE_EDGE);

        let mut needed = Vec::new();
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let tx = (cx_tile as i32 + dx).clamp(0, max_tx.saturating_sub(1) as i32) as u32;
                let ty = (cy_tile as i32 + dy).clamp(0, max_ty.saturating_sub(1) as i32) as u32;
                if !self.develop.detail_tiles.contains_key(&(tx, ty)) && !needed.contains(&(tx, ty))
                {
                    needed.push((tx, ty));
                }
            }
        }
        if needed.is_empty() {
            return;
        }
        let eid = self.develop.entry_id.clone();
        let render_gen = self.develop.render_gen;
        let pipeline = self.pipeline.clone();
        let rt = self.tokio_rt.clone();
        let mattes = self.develop.mattes.clone();
        let sess = format!("detail-{eid}");

        cx.spawn(async move |this, cx| {
            for (tx, ty) in needed {
                let rx = tx * DETAIL_TILE_EDGE;
                let ry = ty * DETAIL_TILE_EDGE;
                let rw = (full_w - rx).min(DETAIL_TILE_EDGE);
                let rh = (full_h - ry).min(DETAIL_TILE_EDGE);
                if rw == 0 || rh == 0 {
                    continue;
                }
                let p = pipeline.clone();
                let s = full_src.clone();
                let d = doc.clone();
                let m = mattes.clone();
                let sk = sess.clone();
                let tile_res = rt
                    .spawn_blocking(move || {
                        p.render_detail_tile(
                            &sk,
                            &s,
                            &d,
                            full_w,
                            full_h,
                            RenderRegion {
                                x: rx,
                                y: ry,
                                width: rw,
                                height: rh,
                            },
                            &m,
                        )
                    })
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r);

                let keep_going = this
                    .update(cx, |app, cx| {
                        if app.develop.entry_id != eid || app.develop.render_gen != render_gen {
                            return false;
                        }
                        if let Ok(frame) = tile_res
                            && let Some(ri) = bgra_frame_to_render_image(&frame)
                        {
                            if let Some(old) = app.develop.detail_tiles.insert((tx, ty), ri) {
                                app.pending_drop_images.push(old);
                            }
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn persist_develop_document(&mut self, cx: &mut Context<Self>) {
        let eid = self.develop.entry_id.clone();
        let doc_json = self.develop.doc.to_json();
        let meta = self.entry_metadata.entry(eid.clone()).or_default();
        meta.develop = Some(doc_json.clone());
        let rating = if meta.rating > 0 { Some(meta.rating) } else { None };
        let label = meta.color_label.clone();
        self.refresh_doc_tag(&eid);

        let (Some(cid), Some(sid)) = (self.catalog_id.clone(), self.session_id.clone()) else {
            self.develop.save_status = "Saved".into();
            return;
        };
        let asset_id = self
            .entry_by_id(&eid)
            .map(|e| e.asset_id.clone())
            .unwrap_or_default();
        let doc_clone = self.develop.doc.clone();
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        let rev = self.catalog_revision;

        cx.spawn(async move |this, cx| {
            let eid_bg = eid.clone();
            let res = rt
                .spawn(async move {
                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);
                    let dev_str = doc_json.to_string();
                    let mutation = json!({
                        "kind": "metadata-patch",
                        "entryId": eid_bg,
                        "patch": {
                            "developJson": dev_str,
                            "developUpdatedAt": now_ms,
                        }
                    });
                    let mut applied = backend
                        .invoke(
                            "darkroom:catalog-apply",
                            json!([{
                                "catalogId": cid,
                                "sessionId": sid,
                                "expectedRevision": rev,
                                "mutations": [mutation],
                            }]),
                        )
                        .await;
                    if applied.is_err()
                        && let Ok(snap) = backend
                            .invoke(
                                "darkroom:catalog-query",
                                json!([{ "catalogId": cid, "sessionId": sid }]),
                            )
                            .await
                        && let Some(fresh_rev) = snap["catalog"]["revision"].as_u64()
                    {
                        applied = backend
                            .invoke(
                                "darkroom:catalog-apply",
                                json!([{
                                    "catalogId": cid,
                                    "sessionId": sid,
                                    "expectedRevision": fresh_rev,
                                    "mutations": [mutation],
                                }]),
                            )
                            .await;
                    }
                    let applied = applied?;
                    // Best-effort XMP sidecar write
                    if !asset_id.is_empty() {
                        let xmp = darkroom_engine::v3::xmp::serialize_develop_xmp(
                            &doc_clone,
                            rating,
                            label.as_deref(),
                            None,
                            None,
                            None,
                            &[],
                        );
                        let _ = backend
                            .invoke(
                                "darkroom:catalog-write-sidecar",
                                json!([{
                                    "catalogId": cid,
                                    "sessionId": sid,
                                    "assetId": asset_id,
                                    "content": xmp,
                                }]),
                            )
                            .await;
                    }
                    Ok::<Value, String>(applied)
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);

            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(val) => {
                        if let Some(new_rev) = val.get("revision").and_then(Value::as_u64) {
                            app.catalog_revision = new_rev;
                        }
                        if app.develop.entry_id == eid {
                            app.develop.save_status = "Saved".into();
                        }
                    }
                    Err(err) => {
                        if app.develop.entry_id == eid {
                            app.develop.save_status = format!("Save failed: {err}");
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_develop_side_data(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        let cid = self.catalog_id.clone();
        let sid = self.session_id.clone();
        let eid = self.develop.entry_id.clone();

        cx.spawn(async move |this, cx| {
            let data = rt
                .spawn(async move {
                    let presets = backend
                        .invoke("darkroom:develop-presets-list", json!([{}]))
                        .await
                        .ok();
                    let defaults = backend
                        .invoke("darkroom:develop-defaults-list", json!([]))
                        .await
                        .ok();
                    let profiles = backend
                        .invoke("darkroom:camera-profiles-list", json!([]))
                        .await
                        .ok();
                    let ai_subj = backend
                        .invoke("darkroom:get-ai-model-state", json!(["subject"]))
                        .await
                        .ok();
                    let ai_sky = backend
                        .invoke("darkroom:get-ai-model-state", json!(["sky"]))
                        .await
                        .ok();
                    let history = if let (Some(c), Some(s)) = (&cid, &sid) {
                        backend
                            .invoke(
                                "darkroom:develop-history-list",
                                json!([{ "catalogId": c, "sessionId": s, "entryId": eid }]),
                            )
                            .await
                            .ok()
                    } else {
                        None
                    };
                    let refs = if let (Some(c), Some(s)) = (&cid, &sid) {
                        backend
                            .invoke(
                                "darkroom:develop-history-refs",
                                json!([{ "catalogId": c, "sessionId": s, "entryId": eid }]),
                            )
                            .await
                            .ok()
                    } else {
                        None
                    };
                    (presets, defaults, profiles, ai_subj, ai_sky, history, refs)
                })
                .await;

            if let Ok((presets, defaults, profiles, ai_subj, ai_sky, history, refs)) = data {
                let _ = this.update(cx, |app, cx| {
                    if let Some(p) = presets.and_then(|v| v.get("presets").and_then(Value::as_array).cloned()) {
                        app.develop.presets = p;
                    }
                    if let Some(d) = defaults.and_then(|v| v.get("rules").and_then(Value::as_array).cloned()) {
                        app.develop.defaults_rules = d;
                    }
                    if let Some(pr) = profiles.and_then(|v| v.get("profiles").and_then(Value::as_array).cloned()) {
                        app.develop.camera_profiles = pr;
                    }
                    app.develop.ai_subject_state = ai_subj;
                    app.develop.ai_sky_state = ai_sky;
                    if let Some(h) = history.and_then(|v| v.get("revisions").and_then(Value::as_array).cloned()) {
                        app.develop.history_revisions = h;
                    }
                    if let Some(r) = refs {
                        app.develop.history_refs = r;
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn refresh_prototype_jobs(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(val)) = rt
                .spawn(async move { backend.invoke("darkroom:develop-jobs-list", json!([])).await })
                .await
            {
                let _ = this.update(cx, |app, cx| {
                    if let Some(jobs) = val.get("jobs").and_then(Value::as_array) {
                        app.prototype_jobs = jobs.clone();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn refresh_develop_batches(&mut self, cx: &mut Context<Self>) {
        let (Some(cid), Some(sid)) = (self.catalog_id.clone(), self.session_id.clone()) else {
            return;
        };
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(val)) = rt
                .spawn(async move {
                    backend
                        .invoke(
                            "darkroom:develop-batch-list",
                            json!([{ "catalogId": cid, "sessionId": sid }]),
                        )
                        .await
                })
                .await
            {
                let _ = this.update(cx, |app, cx| {
                    if let Some(jobs) = val.get("batches").and_then(Value::as_array) {
                        app.develop.batch_jobs = jobs.clone();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    // -----------------------------------------------------------------------
    // Compare View
    // -----------------------------------------------------------------------

    pub fn open_compare(
        &mut self,
        select_id: String,
        candidate_id: String,
        ordered_ids: Vec<String>,
        active_pane: ComparePane,
        cx: &mut Context<Self>,
    ) {
        self.route = AppRoute::Compare {
            select_id: select_id.clone(),
            candidate_id: candidate_id.clone(),
            ordered_ids,
            active_pane,
        };
        self.compare.zoom = 1.0;
        self.compare.select_zoom = 1.0;
        self.compare.candidate_zoom = 1.0;
        self.compare.pan_select = (0.0, 0.0);
        self.compare.pan_candidate = (0.0, 0.0);
        self.compare.select_zoom_anim = None;
        self.compare.candidate_zoom_anim = None;
        self.compare.drag_state = None;
        self.compare.is_panning = false;
        self.compare.select_image = None;
        self.compare.candidate_image = None;
        self.compare.select_error = None;
        self.compare.candidate_error = None;
        cx.notify();

        for (is_select, id) in [(true, select_id), (false, candidate_id)] {
            let Some(entry) = self.entry_by_id(&id).cloned() else {
                continue;
            };
            let (Some(cid), Some(sid)) = (self.catalog_id.clone(), self.session_id.clone()) else {
                continue;
            };
            let doc = self
                .entry_metadata
                .get(&id)
                .and_then(|m| m.develop.as_ref())
                .and_then(|v| DevelopDocumentV3::from_json(v).ok());
            let backend = self.backend.clone();
            let pipeline = self.pipeline.clone();
            let rt = self.tokio_rt.clone();
            cx.spawn(async move |this, cx| {
                let res = rt
                    .spawn_blocking(move || {
                        pipeline.load_thumbnail(
                            &backend,
                            &cid,
                            &sid,
                            &entry.id,
                            &entry.asset_id,
                            entry.is_raw(),
                            2400,
                            doc.as_ref(),
                        )
                    })
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r);
                let _ = this.update(cx, |app, cx| {
                    match res {
                        Ok(frame) => {
                            if let Some(ri) = bgra_frame_to_render_image(&frame) {
                                if is_select {
                                    app.compare.select_image = Some(ri);
                                } else {
                                    app.compare.candidate_image = Some(ri);
                                }
                            }
                        }
                        Err(err) => {
                            if is_select {
                                app.compare.select_error = Some(err);
                            } else {
                                app.compare.candidate_error = Some(err);
                            }
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    // -----------------------------------------------------------------------
    // Export Modal Trigger & Runner
    // -----------------------------------------------------------------------

    pub fn open_export_dialog(&mut self, entry_ids: Vec<String>, cx: &mut Context<Self>) {
        if entry_ids.is_empty() {
            return;
        }
        let opts = self.export_prefs.clone();
        self.export_suffix_input
            .update(cx, |i, cx| i.set_value(opts.filename_suffix.clone(), cx));
        self.export_edge_input
            .update(cx, |i, cx| i.set_value(opts.max_edge.to_string(), cx));
        self.export_width_input
            .update(cx, |i, cx| i.set_value(opts.max_width.to_string(), cx));
        self.export_height_input
            .update(cx, |i, cx| i.set_value(opts.max_height.to_string(), cx));
        self.export_modal = Some(ExportModalState {
            entry_ids,
            options: opts,
            running: false,
            progress: None,
            summary: None,
            error: None,
            cancel: Arc::new(AtomicBool::new(false)),
            prototype_acknowledged: false,
        });
        cx.notify();
    }

    pub fn start_export(&mut self, cx: &mut Context<Self>) {
        let (Some(cid), Some(sid)) = (self.catalog_id.clone(), self.session_id.clone()) else {
            return;
        };
        let suffix = self.export_suffix_input.read(cx).value().trim().to_owned();
        let max_edge = self
            .export_edge_input
            .read(cx)
            .value()
            .trim()
            .parse::<u32>()
            .unwrap_or(2048)
            .clamp(64, 24000);
        let max_width = self
            .export_width_input
            .read(cx)
            .value()
            .trim()
            .parse::<u32>()
            .unwrap_or(2048)
            .clamp(64, 24000);
        let max_height = self
            .export_height_input
            .read(cx)
            .value()
            .trim()
            .parse::<u32>()
            .unwrap_or(2048)
            .clamp(64, 24000);

        let (entry_ids, options, cancel) = {
            let Some(modal) = &mut self.export_modal else {
                return;
            };
            if modal.running {
                return;
            }
            modal.options.filename_suffix = suffix;
            modal.options.max_edge = max_edge;
            modal.options.max_width = max_width;
            modal.options.max_height = max_height;
            self.export_prefs = modal.options.clone();
            modal.running = true;
            modal.error = None;
            modal.summary = None;
            modal.cancel.store(false, Ordering::Relaxed);
            (
                modal.entry_ids.clone(),
                modal.options.clone(),
                modal.cancel.clone(),
            )
        };
        self.save_export_prefs(cx);

        let entries: Vec<CatalogEntry> = entry_ids
            .iter()
            .filter_map(|id| self.entry_by_id(id).cloned())
            .collect();
        let meta = self.entry_metadata.clone();
        let backend = self.backend.clone();
        let pipeline = self.pipeline.clone();
        let rt = self.tokio_rt.clone();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel::<ExportProgress>();
            let job = rt.spawn(async move {
                darkroom_engine::export_runner::run_export_batch(
                    backend,
                    pipeline,
                    cid,
                    sid,
                    entries,
                    meta,
                    options,
                    cancel,
                    Arc::new(move |p| {
                        let _ = prog_tx.send(p);
                    }),
                )
                .await
            });

            // Forward progress ticks while export runs
            while let Some(p) = prog_rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    if let Some(m) = &mut app.export_modal {
                        m.progress = Some(p);
                        cx.notify();
                    }
                });
            }
            let outcome = job
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);

            let _ = this.update(cx, |app, cx| {
                if let Some(m) = &mut app.export_modal {
                    m.running = false;
                    match outcome {
                        Ok(summary) => m.summary = Some(summary),
                        Err(err) => m.error = Some(err),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn open_catalog_manager(&mut self, cx: &mut Context<Self>) {
        self.catalog_manager_open = true;
        let backend = self.backend.clone();
        let rt = self.tokio_rt.clone();
        cx.spawn(async move |this, cx| {
            let report = rt
                .spawn(async move {
                    backend
                        .invoke("darkroom:get-format-capability-report", json!([]))
                        .await
                        .ok()
                })
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |app, cx| {
                app.catalog_manager.format_report = report;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.route == AppRoute::Library {
            self.search_input
                .read(cx)
                .focus_handle(cx)
                .focus(window, cx);
        }
    }
}

#[cfg(test)]
mod zoom_and_grid_tests {
    use super::*;

    #[test]
    fn cubic_bezier_ease_out_is_monotonic_and_fast_out() {
        assert_eq!(cubic_bezier_ease_out(0.0), 0.0);
        assert_eq!(cubic_bezier_ease_out(1.0), 1.0);
        let q1 = cubic_bezier_ease_out(0.25);
        let half = cubic_bezier_ease_out(0.5);
        let q3 = cubic_bezier_ease_out(0.75);
        assert!(q1 > 0.5 && q1 < half && half < q3 && q3 < 1.0);
    }

    #[test]
    fn clamp_pan_keeps_edges_inside_viewport() {
        assert_eq!(clamp_pan_px((50.0, -40.0), 1.0, 900.0, 600.0, 1000.0, 700.0), (0.0, 0.0));
        // At 2x zoom: draw=(1800, 1200) in viewport (1000, 700) -> max pan = (400, 250)
        assert_eq!(
            clamp_pan_px((600.0, -400.0), 2.0, 900.0, 600.0, 1000.0, 700.0),
            (400.0, -250.0)
        );
        assert_eq!(
            clamp_pan_px((-120.0, 80.0), 2.0, 900.0, 600.0, 1000.0, 700.0),
            (-120.0, 80.0)
        );
    }

    #[test]
    fn quantized_thumb_edge_uses_stable_two_tier_buckets() {
        assert_eq!(quantized_thumb_edge(120.0), 384);
        assert_eq!(quantized_thumb_edge(192.0), 384);
        assert_eq!(quantized_thumb_edge(220.0), 640);
        assert_eq!(quantized_thumb_edge(320.0), 640);
    }
}
