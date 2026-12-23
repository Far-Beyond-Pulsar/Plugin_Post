//! A volume's lens overrides as its row's block.

use super::*;

use helio_lens_api::{
    GpuLensVolumeOverrides, OVERRIDE_CHROMATIC_ABERRATION, OVERRIDE_FOCUS_DISTANCE,
    OVERRIDE_VIGNETTE_STRENGTH,
};

impl LensOverridesProps {
    /// The volume row's lens block.
    pub fn to_block(&self) -> GpuLensVolumeOverrides {
        let mut mask = 0;
        for (on, bit) in [
            (self.override_lens_focus_distance, OVERRIDE_FOCUS_DISTANCE),
            (
                self.override_lens_vignette_strength,
                OVERRIDE_VIGNETTE_STRENGTH,
            ),
            (
                self.override_lens_chromatic_aberration,
                OVERRIDE_CHROMATIC_ABERRATION,
            ),
        ] {
            if on {
                mask |= bit;
            }
        }
        GpuLensVolumeOverrides {
            mask,
            focus_distance_m: self.lens_focus_distance_m,
            vignette_strength: self.lens_vignette_strength,
            chromatic_aberration: self.lens_chromatic_aberration,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_overridden_by_default() {
        assert_eq!(LensOverridesProps::default().to_block().mask, 0);
    }

    #[test]
    fn each_switch_sets_its_own_bit() {
        let props = LensOverridesProps {
            override_lens_vignette_strength: true,
            override_lens_chromatic_aberration: true,
            lens_vignette_strength: 0.6,
            ..Default::default()
        };
        let block = props.to_block();
        assert_eq!(
            block.mask,
            OVERRIDE_VIGNETTE_STRENGTH | OVERRIDE_CHROMATIC_ABERRATION
        );
        assert_eq!(block.vignette_strength, 0.6);
    }
}
