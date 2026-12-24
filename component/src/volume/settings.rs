//! A volume's settings as the renderer's.

use super::*;

use helio_pass_post_volumes::PostProcessVolumeDescriptor;
use helio_pass_postprocess::PostProcessSettings;
use helio_pass_postprocess::{
    BloomMode as HelioBloomMode, ExposureMode as HelioExposureMode,
    HdrOutputMode as HelioHdrOutputMode, LocalExposurePivot as HelioLocalExposurePivot,
    TonemapOperator as HelioTonemapOperator, VignetteModel as HelioVignetteModel,
};

impl PostProcessOverrides {
    pub fn mask(&self) -> [u32; 4] {
        use helio_pass_postprocess::PostProcessProperty as P;
        let groups: [(bool, &[usize]); 9] = [
            (
                self.override_exposure,
                &[
                    P::EXPOSURE_MODE,
                    P::EXPOSURE_COMPENSATION,
                    P::EXPOSURE_MIN,
                    P::EXPOSURE_MAX,
                    P::EXPOSURE_SPEED_UP,
                    P::EXPOSURE_SPEED_DOWN,
                    P::EXPOSURE_SKY_WEIGHT,
                    P::BLEND_WEIGHT_EXPOSURE,
                ],
            ),
            (
                self.override_bloom,
                &[
                    P::BLOOM_INTENSITY,
                    P::BLOOM_THRESHOLD,
                    P::BLOOM_KNEE,
                    P::BLOOM_RADIUS,
                    P::BLOOM_TINT,
                    P::BLOOM_ENABLED,
                    P::BLOOM_MODE,
                    P::BLEND_WEIGHT_BLOOM,
                ],
            ),
            (
                self.override_color_grading,
                &[
                    P::COLOR_SATURATION,
                    P::COLOR_CONTRAST,
                    P::COLOR_GAMMA,
                    P::COLOR_GAIN,
                    P::COLOR_OFFSET,
                    P::WHITE_TEMP,
                    P::WHITE_TINT,
                    P::WHITE_BALANCE_ENABLED,
                    P::LIFT_COLOR,
                    P::GAMMA_COLOR,
                    P::GAIN_COLOR,
                    P::SHADOWS_MAX,
                    P::HIGHLIGHTS_MIN,
                    P::SHADOW_HIGHLIGHT_BALANCE,
                    P::HUE_SHIFT,
                    P::LUT_GENERATION,
                    P::LUT_INTENSITY,
                    P::LUT_PLATFORM,
                    P::SHADOWS_GAIN,
                    P::MIDTONES_GAIN,
                    P::HIGHLIGHTS_GAIN,
                ],
            ),
            (
                self.override_tonemap,
                &[
                    P::TONEMAP_OPERATOR,
                    P::TONEMAP_EXPOSURE,
                    P::TONEMAP_WHITE_POINT,
                    P::FILM_SLOPE,
                    P::FILM_TOE,
                    P::FILM_SHOULDER,
                    P::FILM_WHITE_CLIP,
                ],
            ),
            (
                self.override_local_exposure,
                &[
                    P::LOCAL_EXPOSURE_HIGHLIGHT_CONTRAST,
                    P::LOCAL_EXPOSURE_SHADOW_CONTRAST,
                    P::LOCAL_EXPOSURE_DETAIL_STRENGTH,
                    P::LOCAL_EXPOSURE_PIVOT,
                ],
            ),
            (
                self.override_vignette,
                &[
                    P::VIGNETTE_INTENSITY,
                    P::VIGNETTE_SMOOTHNESS,
                    P::VIGNETTE_ROUNDNESS,
                    P::VIGNETTE_COLOR,
                    P::VIGNETTE_ENABLED,
                    P::VIGNETTE_MODEL,
                    P::VIGNETTE_NATURAL_STRENGTH,
                    P::BLEND_WEIGHT_VIGNETTE,
                ],
            ),
            (
                self.override_film_grain,
                &[
                    P::GRAIN_INTENSITY,
                    P::GRAIN_RESPONSE,
                    P::GRAIN_SIZE,
                    P::GRAIN_ENABLED,
                    P::GRAIN_SCALES_WITH_HEIGHT,
                    P::BLEND_WEIGHT_GRAIN,
                ],
            ),
            (
                self.override_motion_blur,
                &[
                    P::MOTION_BLUR_AMOUNT,
                    P::MOTION_BLUR_MAX,
                    P::MOTION_BLUR_ENABLED,
                    P::BLEND_WEIGHT_MOTION_BLUR,
                ],
            ),
            (
                self.override_hdr_output,
                &[P::HDR_OUTPUT_MODE, P::HDR_MAX_NITS, P::HDR_UI_BRIGHTNESS],
            ),
        ];
        let mut mask = P::NONE;
        for (enabled, properties) in groups {
            for &property in properties {
                P::set(&mut mask, property, enabled);
            }
        }
        mask
    }
}

impl PostProcessSettingsProps {
    pub fn to_settings(&self) -> PostProcessSettings {
        PostProcessSettings {
            exposure_mode: match self.exposure_mode {
                ExposureMode::Manual => HelioExposureMode::Manual,
                ExposureMode::Auto => HelioExposureMode::Auto,
            },
            exposure_compensation: self.exposure_compensation,
            exposure_min: self.exposure_min,
            exposure_max: self.exposure_max,
            exposure_speed_up: self.exposure_speed_up,
            exposure_speed_down: self.exposure_speed_down,
            exposure_sky_weight: self.exposure_sky_weight,
            bloom_intensity: self.bloom_intensity,
            bloom_threshold: self.bloom_threshold,
            bloom_knee: self.bloom_knee,
            bloom_radius: self.bloom_radius,
            bloom_tint: self.bloom_tint,
            bloom_enabled: self.bloom_enabled,
            bloom_mode: match self.bloom_mode {
                BloomMode::Add => HelioBloomMode::Add,
                BloomMode::Scatter => HelioBloomMode::Scatter,
            },
            color_saturation: self.color_saturation,
            color_contrast: self.color_contrast,
            color_gamma: self.color_gamma,
            color_gain: self.color_gain,
            color_offset: self.color_offset,
            shadows_gain: self.shadows_gain,
            midtones_gain: self.midtones_gain,
            highlights_gain: self.highlights_gain,
            white_temp: self.white_temp,
            white_tint: self.white_tint,
            white_balance_enabled: self.white_balance_enabled,
            tonemap_operator: match self.tonemap_operator {
                TonemapOperator::None => HelioTonemapOperator::None,
                TonemapOperator::Aces => HelioTonemapOperator::Aces,
                TonemapOperator::Filmic => HelioTonemapOperator::Filmic,
                TonemapOperator::Reinhard => HelioTonemapOperator::Reinhard,
                TonemapOperator::Uncharted2 => HelioTonemapOperator::Uncharted2,
                TonemapOperator::Lottes => HelioTonemapOperator::Lottes,
                TonemapOperator::Agx => HelioTonemapOperator::Agx,
                TonemapOperator::AgxPunchy => HelioTonemapOperator::AgxPunchy,
                TonemapOperator::FilmAdjustable => HelioTonemapOperator::FilmAdjustable,
                TonemapOperator::FilmWideGamut => HelioTonemapOperator::FilmWideGamut,
            },
            tonemap_exposure: self.tonemap_exposure,
            tonemap_white_point: self.tonemap_white_point,
            film_slope: self.film_slope,
            film_toe: self.film_toe,
            film_shoulder: self.film_shoulder,
            film_white_clip: self.film_white_clip,
            local_exposure_highlight_contrast: self.local_exposure_highlight_contrast,
            local_exposure_shadow_contrast: self.local_exposure_shadow_contrast,
            local_exposure_detail_strength: self.local_exposure_detail_strength,
            local_exposure_pivot: match self.local_exposure_pivot {
                LocalExposurePivot::Exposure => HelioLocalExposurePivot::Exposure,
                LocalExposurePivot::MeteredAverage => HelioLocalExposurePivot::MeteredAverage,
            },
            vignette_model: match self.vignette_model {
                VignetteModel::Radial => HelioVignetteModel::Radial,
                VignetteModel::Natural => HelioVignetteModel::Natural,
            },
            vignette_natural_strength: self.vignette_natural_strength,
            vignette_intensity: self.vignette_intensity,
            vignette_smoothness: self.vignette_smoothness,
            vignette_roundness: self.vignette_roundness,
            vignette_color: self.vignette_color,
            vignette_enabled: self.vignette_enabled,
            grain_intensity: self.grain_intensity,
            grain_response: self.grain_response,
            grain_size: self.grain_size,
            grain_enabled: self.grain_enabled,
            grain_scales_with_height: self.grain_scales_with_height,
            motion_blur_amount: self.motion_blur_amount,
            motion_blur_max: self.motion_blur_max,
            motion_blur_enabled: self.motion_blur_enabled,
            blend_weight_bloom: self.blend_weight_bloom,
            blend_weight_motion_blur: self.blend_weight_motion_blur,
            blend_weight_vignette: self.blend_weight_vignette,
            blend_weight_grain: self.blend_weight_grain,
            blend_weight_exposure: self.blend_weight_exposure,
            hdr_output_mode: match self.hdr_output_mode {
                HdrOutputMode::Ldr => HelioHdrOutputMode::Ldr,
                HdrOutputMode::Hdr10 => HelioHdrOutputMode::Hdr10,
                HdrOutputMode::ScRgb => HelioHdrOutputMode::ScRgb,
                HdrOutputMode::Passthrough => HelioHdrOutputMode::Passthrough,
            },
            hdr_max_nits: self.hdr_max_nits,
            hdr_ui_brightness: self.hdr_ui_brightness,
            lift_color: self.lift_color,
            gamma_color: self.gamma_color,
            gain_color: self.gain_color,
            shadows_max: self.shadows_max,
            highlights_min: self.highlights_min,
            shadow_highlight_balance: self.shadow_highlight_balance,
            hue_shift: self.hue_shift,
            // Internal bookkeeping, not author-facing -- see this module's
            // top doc.
            lut_generation: 0,
            lut_intensity: self.lut_intensity,
            lut_platform: 0,
        }
    }
}

impl PostProcessVolumeComponent {
    /// The volume as a pass descriptor centred on the origin, unscaled: the
    /// environment join places it with the owner's transform.
    pub fn local_descriptor(&self) -> PostProcessVolumeDescriptor {
        let [sx, sy, sz] = self.size;
        PostProcessVolumeDescriptor {
            bounds_min: [-sx * 0.5, -sy * 0.5, -sz * 0.5],
            bounds_max: [sx * 0.5, sy * 0.5, sz * 0.5],
            priority: self.priority,
            blend_radius: self.blend_radius,
            blend_weight: self.blend_weight,
            unbound: self.unbound,
            override_mask: self.overrides.mask(),
            settings: self.settings.to_settings(),
            lens: self.lens.to_block(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An authored component left at its defaults renders the engine's
    /// defaults: the editor and every host start from the same look Helio's
    /// own renderer does.
    #[test]
    fn default_props_are_the_engines_defaults() {
        assert_eq!(
            format!("{:?}", PostProcessSettingsProps::default().to_settings()),
            format!("{:?}", PostProcessSettings::default()),
        );
    }
}
