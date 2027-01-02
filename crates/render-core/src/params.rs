//! Effect contract extracted from the legacy sources (Issue #4 acceptance):
//! registration (PiPL), parameter order/types/disk IDs/defaults/ranges,
//! depths, and render paths. `tests/contract.rs` pins this against
//! `crates/render-core/tests/contract.json`, which is the human-reviewable extraction
//! record; the values must not change — old AEP projects depend on them.

/// Registration (LiteGlowPiPL.r + PluginDataEntryFunction2).
pub struct Registration {
    pub name: &'static str,
    pub match_name: &'static str,
    pub category: &'static str,
    pub entry_point: &'static str,
    pub support_url: &'static str,
    pub pipl_resource_id: u32,
    /// `AE_Effect_Version` literal (PF_VERSION(1,0,0,PF_Stage_DEVELOP,1)).
    pub version_value: u32,
    /// PiPL `AE_Effect_Global_OutFlags` literal.
    pub global_out_flags: u32,
    /// PiPL `AE_Effect_Global_OutFlags_2` literal.
    pub global_out_flags2: u32,
}

pub const REGISTRATION: Registration = Registration {
    name: "LiteGlow",
    match_name: "361do LiteGlow",
    category: "361do_plugins",
    entry_point: "EffectMain",
    support_url: "https://github.com/rebuildup/Ae_LiteGlow",
    pipl_resource_id: 16000,
    version_value: 557057,
    global_out_flags: 0x0200_0400,
    global_out_flags2: 0x0A00_1400,
};

/// Parameter kinds (PF_Add* family actually used).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamKind {
    Layer,
    FloatSlider,
    Popup,
    Color,
}

/// One parameter (order matters: it is the param index used by checkout and
/// by saved AEP data).
#[derive(Clone, Debug)]
pub struct ParamSpec {
    /// 0-based index in the param array (param 0 is the input layer).
    pub index: i32,
    /// Internal enum name (LiteGlow.h).
    pub internal: &'static str,
    /// UI name (LiteGlow_Strings.cpp).
    pub name: &'static str,
    pub kind: ParamKind,
    /// Popup choices (Popup only), pipe-separated as in the string table.
    pub choices: Option<&'static str>,
    /// Numeric min/max/default in the raw slider domain.
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub default: f64,
    /// Color default in the PF_ADD_COLOR 0..255 domain (Color only).
    pub color_default: Option<[u32; 3]>,
    /// PF_Precision for float sliders (all are INTEGER here).
    pub precision: Option<&'static str>,
    /// Disk ID (AEP stream key; must never change).
    pub disk_id: u32,
}

/// Parameter array, verbatim order from ParamsSetup()/LiteGlow.h.
pub const PARAMS: &[ParamSpec] = &[
    ParamSpec {
        index: 0,
        internal: "LITEGLOW_INPUT",
        name: "Input",
        kind: ParamKind::Layer,
        choices: None,
        min: None,
        max: None,
        default: 0.0,
        color_default: None,
        precision: None,
        disk_id: 0,
    },
    ParamSpec {
        index: 1,
        internal: "LITEGLOW_STRENGTH",
        name: "Strength",
        kind: ParamKind::FloatSlider,
        choices: None,
        min: Some(0.0),
        max: Some(2000.0),
        default: 800.0,
        color_default: None,
        precision: Some("INTEGER"),
        disk_id: 1,
    },
    ParamSpec {
        index: 2,
        internal: "LITEGLOW_RADIUS",
        name: "Radius",
        kind: ParamKind::FloatSlider,
        choices: None,
        min: Some(1.0),
        max: Some(50.0),
        default: 10.0,
        color_default: None,
        precision: Some("INTEGER"),
        disk_id: 2,
    },
    ParamSpec {
        index: 3,
        internal: "LITEGLOW_THRESHOLD",
        name: "Threshold",
        kind: ParamKind::FloatSlider,
        choices: None,
        min: Some(0.0),
        max: Some(255.0),
        default: 80.0,
        color_default: None,
        precision: Some("INTEGER"),
        disk_id: 3,
    },
    ParamSpec {
        index: 4,
        internal: "LITEGLOW_QUALITY",
        name: "Quality",
        kind: ParamKind::Popup,
        choices: Some("Low|Medium|High"),
        min: None,
        max: None,
        default: 2.0, // QUALITY_MEDIUM
        color_default: None,
        precision: None,
        disk_id: 4,
    },
    ParamSpec {
        index: 5,
        internal: "LITEGLOW_BLOOM_INTENSITY",
        name: "Bloom Intensity",
        kind: ParamKind::FloatSlider,
        choices: None,
        min: Some(0.0),
        max: Some(400.0),
        default: 150.0,
        color_default: None,
        precision: Some("INTEGER"),
        disk_id: 5,
    },
    ParamSpec {
        index: 6,
        internal: "LITEGLOW_KNEE",
        name: "Threshold Softness",
        kind: ParamKind::FloatSlider,
        choices: None,
        min: Some(0.0),
        max: Some(100.0),
        default: 10.0,
        color_default: None,
        precision: Some("INTEGER"),
        disk_id: 6,
    },
    ParamSpec {
        index: 7,
        internal: "LITEGLOW_BLEND_MODE",
        name: "Blend Mode",
        kind: ParamKind::Popup,
        choices: Some("Screen|Add|Normal"),
        min: None,
        max: None,
        default: 1.0, // BLEND_MODE_SCREEN
        color_default: None,
        precision: None,
        disk_id: 7,
    },
    ParamSpec {
        index: 8,
        internal: "LITEGLOW_TINT_COLOR",
        name: "Tint Color",
        kind: ParamKind::Color,
        choices: None,
        min: None,
        max: None,
        default: 0.0,
        color_default: Some([255, 255, 255]),
        precision: None,
        disk_id: 8,
    },
];

pub const NUM_PARAMS: i32 = 9;

/// CPU depths (PF_GetPixelFormat cases in the legacy ProcessWorlds).
pub const DEPTHS: &[u8] = &[8, 16, 32];

/// GPU path (unchanged by Issue #4; kept out of the Rust core).
pub const GPU_PIXEL_FORMAT: &str = "PF_PixelFormat_GPU_BGRA128";
