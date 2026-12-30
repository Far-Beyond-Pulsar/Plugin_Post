//! Reflected camera/volume post-process authoring. A volume reaches the
//! post-process resolve as its derived row ([`crate::PostProcessVolumeSourceRow`]),
//! placed by the plugin's row join with the owner's transform; camera
//! settings reuse PostProcessSettingsProps.

#[cfg(feature = "gpu")]
mod settings;

use crate::lens_overrides::LensOverridesProps;
use crate::{BoundColorLut, ColorLutPath};
use engine_class_derive::{engine_class, world_component};
use pulsar_reflection::Reflectable;
use serde::{Deserialize, Serialize};

pub const POST_PROCESS_VOLUME_CLASS_NAME: &str = "PostProcessVolumeComponent";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Reflectable, Default)]
pub enum ExposureMode {
    #[default]
    Manual,
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Reflectable, Default)]
pub enum TonemapOperator {
    /// Skip tonemapping entirely.
    #[default]
    None,
    Aces,
    Filmic,
    Reinhard,
    Uncharted2,
    Lottes,
    /// Hue-preserving filmic curve: bright saturated colours roll to white.
    Agx,
    /// AgX with its punchy look: more contrast and saturation.
    AgxPunchy,
    /// A film curve whose steepness, dark end and bright end are set by the
    /// Film settings below. Middle grey stays middle grey.
    FilmAdjustable,
    /// The Film Adjustable curve applied in a wide colour gamut, after white
    /// balance and colour grading: shade and saturated colours keep their hue
    /// instead of turning purer as they darken.
    FilmWideGamut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Reflectable, Default)]
pub enum HdrOutputMode {
    /// Tonemap → sRGB (standard display).
    #[default]
    Ldr,
    /// Tonemap → PQ ST 2084 → BT.2020 → 10-bit.
    Hdr10,
    /// Linear float output (scRGB, Windows HDR).
    ScRgb,
    /// Raw HDR float, no tonemap (external grading/recording).
    Passthrough,
}

/// How bloom puts its light into the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Reflectable, Default)]
pub enum BloomMode {
    /// Light above the threshold is blurred and added on top.
    #[default]
    Add,
    /// No threshold: intensity is the share of all light moved into the blur,
    /// so none is added.
    Scatter,
}

/// The vignette's shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Reflectable, Default)]
pub enum VignetteModel {
    /// A ramp from the middle of the finished picture.
    #[default]
    Radial,
    /// A lens's cosine-fourth falloff, on scene light before the tone curve.
    Natural,
}

/// What local exposure measures regions against.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Reflectable, Default)]
pub enum LocalExposurePivot {
    /// What the whole exposure brings to middle grey.
    #[default]
    Exposure,
    /// Automatic exposure's metered average, without compensation.
    MeteredAverage,
}

/// A post-process settings volume, centered on the owning object.
#[engine_class(category = "Rendering", clone, debug, serialize, deserialize)]
#[category("Volume", category_color = "#8F8F8F")]
#[category("Exposure", category_color = "#D1A73F")]
#[category("Bloom", category_color = "#D1A73F")]
#[category("Color Grading", category_color = "#2FA88A")]
#[category("White Balance", category_color = "#2FA88A")]
#[category("Tonemap", category_color = "#2FA88A")]
#[category("Local Exposure", category_color = "#D1A73F")]
#[category("Vignette", category_color = "#7C6FD1")]
#[category("Film Grain", category_color = "#7C6FD1")]
#[category("Motion Blur", category_color = "#3AA0FF")]
#[category("Blend Weights", category_color = "#8F8F8F")]
#[category("HDR Output", category_color = "#D18F6F")]
#[category("Advanced Color Grading", category_color = "#2FA88A")]
#[category("Lens", category_color = "#E0B040")]
#[category("Overrides", category_color = "#8F8F8F")]
pub struct PostProcessVolumeComponent {
    #[property]
    pub enabled: bool,

    // ── Volume ──────────────────────────────────────────────────────────
    /// Full AABB extent (not half-extent) in each axis, centered on the
    /// owning object's position. Ignored when `unbound` is set.
    #[property(category = "Volume")]
    pub size: [f32; 3],
    /// Blend priority — higher-priority overlapping volumes win.
    #[property(category = "Volume")]
    pub priority: f32,
    /// Distance over which this volume's influence fades at its bounds.
    #[property(min = 0.0, max = 10000.0, step = 1.0, category = "Volume")]
    pub blend_radius: f32,
    /// Overall blend weight for this volume (0 = no effect, 1 = full).
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Volume")]
    pub blend_weight: f32,
    /// Infinite volume — always active regardless of camera position (a
    /// global/default volume, typically one per level).
    #[property(category = "Volume")]
    pub unbound: bool,

    /// Which setting groups this volume overrides; the rest pass through
    /// from the camera baseline and lower-priority volumes untouched.
    #[sub_props]
    #[serde(flatten)]
    pub overrides: PostProcessOverrides,

    /// The lens parameters this volume may override: only the lens's
    /// artistic, blendable ones (focus distance, vignette strength, chromatic
    /// aberration amount). The camera's lens prescription never blends.
    #[sub_props]
    #[serde(flatten)]
    pub lens: LensOverridesProps,

    #[sub_props]
    #[serde(flatten)]
    pub settings: PostProcessSettingsProps,
}

impl Default for PostProcessVolumeComponent {
    /// Mirrors `PostProcessSettings::default()`'s values, plus this
    /// component's own `size`/`priority`/`blend_radius`/`blend_weight`/
    /// `unbound` (mirroring `PostProcessVolumeDescriptor::default()`).
    fn default() -> Self {
        Self {
            enabled: true,
            size: [2000.0, 2000.0, 2000.0],
            priority: 0.0,
            blend_radius: 200.0,
            blend_weight: 1.0,
            unbound: false,
            overrides: PostProcessOverrides::default(),
            lens: LensOverridesProps::default(),
            settings: PostProcessSettingsProps::default(),
        }
    }
}

/// Per-group override switches, packed into `PostProcessProperty` bits.
///
/// Groups that predate override masks default on, so existing volumes keep
/// replacing them exactly as before. Local exposure defaults off: a volume
/// placed for grading or fog must not silently replace the camera's local
/// exposure. The lens's overrides are `LensOverridesProps`, all off by default.
#[engine_class(no_register, clone, debug, serialize, deserialize)]
#[serde(default)]
#[category("Overrides", category_color = "#8F8F8F")]
pub struct PostProcessOverrides {
    #[property(category = "Overrides")]
    pub override_exposure: bool,
    #[property(category = "Overrides")]
    pub override_bloom: bool,
    /// Color grading, white balance and advanced grading.
    #[property(category = "Overrides")]
    pub override_color_grading: bool,
    #[property(category = "Overrides")]
    pub override_tonemap: bool,
    #[property(category = "Overrides")]
    pub override_local_exposure: bool,
    #[property(category = "Overrides")]
    pub override_vignette: bool,
    #[property(category = "Overrides")]
    pub override_film_grain: bool,
    #[property(category = "Overrides")]
    pub override_motion_blur: bool,
    #[property(category = "Overrides")]
    pub override_hdr_output: bool,
}

impl Default for PostProcessOverrides {
    fn default() -> Self {
        Self {
            override_exposure: true,
            override_bloom: true,
            override_color_grading: true,
            override_tonemap: true,
            override_local_exposure: false,
            override_vignette: true,
            override_film_grain: true,
            override_motion_blur: true,
            override_hdr_output: true,
        }
    }
}

/// Reflected controls shared by camera baselines and spatial PP volumes.
/// Flattened serialization preserves the existing volume scene format.
#[engine_class(no_register, clone, debug, serialize, deserialize)]
#[serde(default)]
#[category("Exposure", category_color = "#D1A73F")]
#[category("Bloom", category_color = "#D1A73F")]
#[category("Color Grading", category_color = "#2FA88A")]
#[category("White Balance", category_color = "#2FA88A")]
#[category("Tonemap", category_color = "#2FA88A")]
#[category("Local Exposure", category_color = "#D1A73F")]
#[category("Vignette", category_color = "#7C6FD1")]
#[category("Film Grain", category_color = "#7C6FD1")]
#[category("Motion Blur", category_color = "#3AA0FF")]
#[category("Blend Weights", category_color = "#8F8F8F")]
#[category("HDR Output", category_color = "#D18F6F")]
#[category("Advanced Color Grading", category_color = "#2FA88A")]
pub struct PostProcessSettingsProps {
    // ── Exposure ────────────────────────────────────────────────────────
    #[property(category = "Exposure")]
    pub exposure_mode: ExposureMode,
    #[property(min = -8.0, max = 8.0, step = 0.05, category = "Exposure")]
    pub exposure_compensation: f32,
    #[property(min = -16.0, max = 16.0, step = 0.05, category = "Exposure")]
    pub exposure_min: f32,
    #[property(min = -16.0, max = 16.0, step = 0.05, category = "Exposure")]
    pub exposure_max: f32,
    /// Seconds to adapt from dark to bright.
    #[property(min = 0.0, max = 10.0, step = 0.05, category = "Exposure")]
    pub exposure_speed_up: f32,
    /// Seconds to adapt from bright to dark.
    #[property(min = 0.0, max = 10.0, step = 0.05, category = "Exposure")]
    pub exposure_speed_down: f32,
    /// How much automatic exposure counts the sky: 0 not at all (what stands
    /// before it is exposed for itself, and a bright sky may burn out), 1 as
    /// much as anything else in the picture, as a camera does. Black space
    /// never counts.
    #[property(min = 0.0, max = 1.0, step = 0.05, category = "Exposure")]
    pub exposure_sky_weight: f32,

    // ── Bloom ───────────────────────────────────────────────────────────
    #[property(category = "Bloom")]
    pub bloom_enabled: bool,
    /// Add puts light above the threshold on top; Scatter moves a share of all
    /// light into the glow (intensity up to 1) and ignores threshold and knee.
    #[property(category = "Bloom")]
    pub bloom_mode: BloomMode,
    #[property(min = 0.0, max = 10.0, step = 0.01, category = "Bloom")]
    pub bloom_intensity: f32,
    #[property(min = 0.0, max = 10.0, step = 0.01, category = "Bloom")]
    pub bloom_threshold: f32,
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Bloom")]
    pub bloom_knee: f32,
    #[property(min = 0.0, max = 10.0, step = 0.05, category = "Bloom")]
    pub bloom_radius: f32,
    #[property(category = "Bloom")]
    pub bloom_tint: [f32; 3],

    // ── Color Grading ───────────────────────────────────────────────────
    #[property(category = "Color Grading")]
    pub color_saturation: [f32; 3],
    #[property(category = "Color Grading")]
    pub color_contrast: [f32; 3],
    #[property(category = "Color Grading")]
    pub color_gamma: [f32; 3],
    #[property(category = "Color Grading")]
    pub color_gain: [f32; 3],
    #[property(category = "Color Grading")]
    pub color_offset: [f32; 3],
    /// Gain on light darker than "Shadows Max", on top of Color Gain.
    #[property(category = "Color Grading")]
    pub shadows_gain: [f32; 3],
    /// Gain on light between the shadows and the highlights.
    #[property(category = "Color Grading")]
    pub midtones_gain: [f32; 3],
    /// Gain on light brighter than "Highlights Min".
    #[property(category = "Color Grading")]
    pub highlights_gain: [f32; 3],

    // ── White Balance ───────────────────────────────────────────────────
    #[property(category = "White Balance")]
    pub white_balance_enabled: bool,
    /// Color temperature, kelvin.
    #[property(min = 1000.0, max = 40000.0, step = 10.0, category = "White Balance")]
    pub white_temp: f32,
    #[property(min = -1.0, max = 1.0, step = 0.01, category = "White Balance")]
    pub white_tint: f32,

    // ── Tonemap ─────────────────────────────────────────────────────────
    #[property(category = "Tonemap")]
    pub tonemap_operator: TonemapOperator,
    #[property(min = 0.0, max = 10.0, step = 0.01, category = "Tonemap")]
    pub tonemap_exposure: f32,
    #[property(min = 0.0, max = 20.0, step = 0.05, category = "Tonemap")]
    pub tonemap_white_point: f32,
    /// Film Adjustable and Film Wide Gamut only: how steep the middle of the curve is. Higher
    /// means more contrast.
    #[property(min = 0.4, max = 1.5, step = 0.01, category = "Tonemap")]
    pub film_slope: f32,
    /// Film Adjustable and Film Wide Gamut only: how much of the range the dark end takes. Higher
    /// means deeper shadows.
    #[property(min = 0.0, max = 0.8, step = 0.01, category = "Tonemap")]
    pub film_toe: f32,
    /// Film Adjustable and Film Wide Gamut only: how much of the range the bright end takes to
    /// roll off. Higher means softer highlights.
    #[property(min = 0.0, max = 0.9, step = 0.01, category = "Tonemap")]
    pub film_shoulder: f32,
    /// Film Adjustable and Film Wide Gamut only: how early the brightest parts reach full white.
    /// Higher means sooner.
    #[property(min = 0.0, max = 0.2, step = 0.01, category = "Tonemap")]
    pub film_white_clip: f32,

    // ── Local Exposure ──────────────────────────────────────────────────
    // Edge-aware local tone mapping: each region's mean brightness moves
    // toward middle grey (shade reads without fill lights, bright areas keep
    // their exposure), without halos at silhouettes. 1 leaves a side as it is.
    /// Contrast kept by regions brighter than middle grey (1 = unchanged).
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Local Exposure")]
    pub local_exposure_highlight_contrast: f32,
    /// Contrast kept by regions darker than middle grey (1 = unchanged,
    /// lower lifts shade further).
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Local Exposure")]
    pub local_exposure_shadow_contrast: f32,
    /// Contrast within a region (1 = kept, above 1 sharpened).
    #[property(min = 0.0, max = 2.0, step = 0.01, category = "Local Exposure")]
    pub local_exposure_detail_strength: f32,
    /// What regions are measured against. Metered Average needs automatic
    /// exposure and ignores its compensation.
    #[property(category = "Local Exposure")]
    pub local_exposure_pivot: LocalExposurePivot,

    // ── Vignette ────────────────────────────────────────────────────────
    #[property(category = "Vignette")]
    pub vignette_enabled: bool,
    /// Radial darkens the finished picture by the settings below; Natural
    /// follows the lens angle and takes only the natural strength.
    #[property(category = "Vignette")]
    pub vignette_model: VignetteModel,
    /// Natural only: 1 is the cosine-fourth law of the camera's lens angle,
    /// 0 none, more a stronger falloff.
    #[property(min = 0.0, max = 4.0, step = 0.01, category = "Vignette")]
    pub vignette_natural_strength: f32,
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Vignette")]
    pub vignette_intensity: f32,
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Vignette")]
    pub vignette_smoothness: f32,
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Vignette")]
    pub vignette_roundness: f32,
    #[property(category = "Vignette")]
    pub vignette_color: [f32; 3],

    // ── Film Grain ──────────────────────────────────────────────────────
    #[property(category = "Film Grain")]
    pub grain_enabled: bool,
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Film Grain")]
    pub grain_intensity: f32,
    #[property(min = 0.0, max = 2.0, step = 0.01, category = "Film Grain")]
    pub grain_response: f32,
    #[property(min = 0.1, max = 10.0, step = 0.05, category = "Film Grain")]
    pub grain_size: f32,
    /// Grain Size counts pixels of a picture 1080 high and grows with the
    /// output, so grain looks the same at every resolution.
    #[property(category = "Film Grain")]
    pub grain_scales_with_height: bool,

    // ── Motion Blur ─────────────────────────────────────────────────────
    #[property(category = "Motion Blur")]
    pub motion_blur_enabled: bool,
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Motion Blur")]
    pub motion_blur_amount: f32,
    #[property(min = 0.0, max = 256.0, step = 1.0, category = "Motion Blur")]
    pub motion_blur_max: f32,

    // ── Blend Weights ───────────────────────────────────────────────────
    // Per-effect blend weights, independent of the volume's own overall
    // `blend_weight` -- lets one effect fade in/out on its own transition
    // curve without touching the others.
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Blend Weights")]
    pub blend_weight_bloom: f32,
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Blend Weights")]
    pub blend_weight_motion_blur: f32,
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Blend Weights")]
    pub blend_weight_vignette: f32,
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Blend Weights")]
    pub blend_weight_grain: f32,
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Blend Weights")]
    pub blend_weight_exposure: f32,

    // ── HDR Output ──────────────────────────────────────────────────────
    #[property(category = "HDR Output")]
    pub hdr_output_mode: HdrOutputMode,
    #[property(min = 100.0, max = 10000.0, step = 10.0, category = "HDR Output")]
    pub hdr_max_nits: f32,
    #[property(min = 0.0, max = 1000.0, step = 1.0, category = "HDR Output")]
    pub hdr_ui_brightness: f32,

    // ── Advanced Color Grading ──────────────────────────────────────────
    #[property(category = "Advanced Color Grading")]
    pub lift_color: [f32; 3],
    #[property(category = "Advanced Color Grading")]
    pub gamma_color: [f32; 3],
    #[property(category = "Advanced Color Grading")]
    pub gain_color: [f32; 3],
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Advanced Color Grading")]
    pub shadows_max: f32,
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Advanced Color Grading")]
    pub highlights_min: f32,
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Advanced Color Grading")]
    pub shadow_highlight_balance: f32,
    #[property(min = -180.0, max = 180.0, step = 1.0, category = "Advanced Color Grading")]
    pub hue_shift: f32,
    /// A colour-grading table the finished picture is looked up in: a `.cube`
    /// or `.3dl` file, or a strip image (256x16). Empty: none.
    #[property(category = "Advanced Color Grading")]
    pub color_lut: ColorLutPath,
    /// How much of the display grade (the lift/gamma/gain and hue shift, and
    /// the colour table) shows: 0 none, 1 all.
    #[property(min = 0.0, max = 1.0, step = 0.01, category = "Advanced Color Grading")]
    pub lut_intensity: f32,
    /// The loaded `color_lut`. Never authored.
    #[serde(skip)]
    pub color_lut_table: BoundColorLut,
}

impl Default for PostProcessSettingsProps {
    /// The engine's own defaults, which `default_props_are_the_engines_defaults`
    /// holds them to: a server has the settings without the renderer.
    fn default() -> Self {
        Self {
            exposure_mode: ExposureMode::Manual,
            exposure_compensation: 0.0,
            exposure_min: -4.0,
            exposure_max: 4.0,
            exposure_speed_up: 0.5,
            exposure_speed_down: 1.0,
            exposure_sky_weight: 0.0,
            bloom_enabled: false,
            bloom_mode: BloomMode::Add,
            bloom_intensity: 0.3,
            bloom_threshold: 1.0,
            bloom_knee: 0.1,
            bloom_radius: 1.0,
            bloom_tint: [1.0, 1.0, 1.0],
            color_saturation: [1.0, 1.0, 1.0],
            color_contrast: [1.0, 1.0, 1.0],
            color_gamma: [1.0, 1.0, 1.0],
            color_gain: [1.0, 1.0, 1.0],
            color_offset: [0.0, 0.0, 0.0],
            shadows_gain: [1.0; 3],
            midtones_gain: [1.0; 3],
            highlights_gain: [1.0; 3],
            white_balance_enabled: false,
            white_temp: 6500.0,
            white_tint: 0.0,
            tonemap_operator: TonemapOperator::AgxPunchy,
            tonemap_exposure: 1.0,
            tonemap_white_point: 1.0,
            film_slope: 0.88,
            film_toe: 0.55,
            film_shoulder: 0.26,
            film_white_clip: 0.04,
            local_exposure_highlight_contrast: 1.0,
            local_exposure_shadow_contrast: 0.7,
            local_exposure_detail_strength: 1.0,
            local_exposure_pivot: LocalExposurePivot::Exposure,
            vignette_enabled: false,
            vignette_model: VignetteModel::Radial,
            vignette_natural_strength: 1.0,
            vignette_intensity: 0.0,
            vignette_smoothness: 0.5,
            vignette_roundness: 0.5,
            vignette_color: [0.0, 0.0, 0.0],
            grain_enabled: false,
            grain_intensity: 0.0,
            grain_response: 1.0,
            grain_size: 1.0,
            grain_scales_with_height: false,
            motion_blur_enabled: false,
            motion_blur_amount: 0.0,
            motion_blur_max: 64.0,
            blend_weight_bloom: 1.0,
            blend_weight_motion_blur: 1.0,
            blend_weight_vignette: 1.0,
            blend_weight_grain: 1.0,
            blend_weight_exposure: 1.0,
            hdr_output_mode: HdrOutputMode::Ldr,
            hdr_max_nits: 1000.0,
            hdr_ui_brightness: 200.0,
            lift_color: [0.0; 3],
            gamma_color: [0.0; 3],
            gain_color: [1.0; 3],
            shadows_max: 0.3,
            highlights_min: 0.7,
            shadow_highlight_balance: 0.5,
            hue_shift: 0.0,
            color_lut: ColorLutPath::default(),
            lut_intensity: 1.0,
            color_lut_table: BoundColorLut::default(),
        }
    }
}

// The plugin's root crate registers the class.
#[world_component]
impl PostProcessVolumeComponent {}

/// The world counts the table `color_lut` names as a reference of the
/// component, whatever wrote the value, and binds it when it loads.
macro_rules! color_lut_asset {
    ($component:ty, $collect:ident, $bind:ident) => {
        fn $collect(value: *const (), out: &mut Vec<pulsar_scenedb::handle_ledger::HandleId>) {
            // SAFETY: SceneDB reaches this only through the component's own
            // `ComponentId`, with a pointer to a live value.
            let component = unsafe { &*(value as *const $component) };
            crate::collect_color_lut(&component.settings.color_lut, out);
        }

        fn $bind(component: &mut $component, view: &pulsar_scenedb::AssetView) {
            let settings = &mut component.settings;
            settings.color_lut_table.bind(&settings.color_lut, view);
        }

        pulsar_scenedb::pulsar_reflection::inventory::submit! {
            pulsar_scenedb::handle_ledger::HandleLedgerRegistration {
                component_id: pulsar_scenedb::component_id::<$component>,
                collect_from_value: $collect,
            }
        }
    };
}

color_lut_asset!(
    PostProcessVolumeComponent,
    collect_volume_lut,
    bind_volume_lut
);
color_lut_asset!(
    crate::CameraPostProcessComponent,
    collect_camera_lut,
    bind_camera_lut
);

/// Registers how the components take in a loaded colour table.
pub fn register_color_lut_bindings() {
    pulsar_scenedb::register_binding::<PostProcessVolumeComponent>(
        crate::COLOR_LUT_ASSET_KIND,
        bind_volume_lut,
    );
    pulsar_scenedb::register_binding::<crate::CameraPostProcessComponent>(
        crate::COLOR_LUT_ASSET_KIND,
        bind_camera_lut,
    );
}
