//! A camera that draws into a texture (Pulsar-Native#2465): what widgets and
//! materials show as `live:<texture name>`.
//!
//! The component stands on a camera object. The object's camera component, if
//! it has one, gives the lens and the rig; without one the object's own pose
//! is used with a default perspective. [`crate::capture_host`] renders it.

use engine_class_derive::{engine_class, world_component};
use pulsar_reflection::Reflectable;
use serde::{Deserialize, Serialize};

pub const CAMERA_CAPTURE_CLASS_NAME: &str = "CameraCaptureComponent";

/// The smallest and largest side of a capture, in pixels.
pub const MIN_CAPTURE_SIDE: u32 = 16;
pub const MAX_CAPTURE_SIDE: u32 = 2048;

/// When a capture is drawn again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflectable)]
pub enum CaptureUpdate {
    #[default]
    EveryFrame,
    /// Once every `interval_frames` frames.
    EveryNFrames,
    /// Once when first shown, then only when a script calls `capture`.
    OnDemand,
}

#[engine_class(category = "Rendering", clone, debug, serialize, deserialize)]
#[category("Capture", category_color = "#3AA0FF")]
#[serde(default)]
pub struct CameraCaptureComponent {
    #[property(category = "Capture")]
    pub enabled: bool,
    /// Widget images and material textures name the picture `live:` followed
    /// by this.
    #[property(category = "Capture")]
    pub texture_name: String,
    #[property(min = 16, max = 2048, category = "Capture")]
    pub width: u32,
    #[property(min = 16, max = 2048, category = "Capture")]
    pub height: u32,
    #[property(category = "Capture")]
    pub update: CaptureUpdate,
    /// Frames between pictures with `EveryNFrames`.
    #[property(min = 1, max = 600, category = "Capture")]
    pub interval_frames: u32,
    /// Exposure of the picture, in stops.
    #[property(min = -16.0, max = 16.0, step = 0.1, category = "Capture")]
    pub exposure_stops: f32,
    /// How many pictures scripts have asked for.
    #[serde(skip)]
    pub requests: u64,
}

impl Default for CameraCaptureComponent {
    fn default() -> Self {
        Self {
            enabled: true,
            texture_name: "capture".to_string(),
            width: 256,
            height: 256,
            update: CaptureUpdate::EveryFrame,
            interval_frames: 4,
            exposure_stops: 0.0,
            requests: 0,
        }
    }
}

impl CameraCaptureComponent {
    /// The picture's size, limited to what a capture may be.
    pub fn size(&self) -> [u32; 2] {
        [self.width, self.height].map(|side| side.clamp(MIN_CAPTURE_SIDE, MAX_CAPTURE_SIDE))
    }

    /// The multiplier `exposure_stops` stands for.
    pub fn exposure(&self) -> f32 {
        let stops = if self.exposure_stops.is_finite() {
            self.exposure_stops.clamp(-16.0, 16.0)
        } else {
            0.0
        };
        stops.exp2()
    }

    /// Whether a new picture is owed in frame `frame`: the last one was drawn
    /// in `drawn_at` and answered `answered` requests.
    pub fn due(&self, frame: u64, drawn_at: Option<u64>, answered: u64) -> bool {
        let Some(drawn_at) = drawn_at else {
            return true;
        };
        match self.update {
            CaptureUpdate::EveryFrame => true,
            CaptureUpdate::EveryNFrames => {
                frame.saturating_sub(drawn_at) >= u64::from(self.interval_frames.max(1))
            }
            CaptureUpdate::OnDemand => self.requests != answered,
        }
    }
}

/// The capture's script surface.
#[pulsar_scenedb::component_methods]
impl CameraCaptureComponent {
    /// Draw a new picture (what an `OnDemand` capture waits for).
    #[reflect_method(category = "Camera")]
    fn capture(&mut self) {
        self.requests = self.requests.wrapping_add(1);
    }
}

// The plugin's root crate registers the class.
#[world_component]
impl CameraCaptureComponent {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_owed_as_the_update_mode_says() {
        let mut capture = CameraCaptureComponent::default();
        assert!(capture.due(10, None, 0), "the first picture");
        assert!(capture.due(10, Some(9), 0));
        capture.update = CaptureUpdate::EveryNFrames;
        assert!(!capture.due(12, Some(9), 0));
        assert!(capture.due(13, Some(9), 0));
        capture.update = CaptureUpdate::OnDemand;
        assert!(capture.due(10, None, 0));
        assert!(!capture.due(1000, Some(9), 0));
        capture.requests = 1;
        assert!(capture.due(10, Some(9), 0));
        assert!(!capture.due(11, Some(10), 1));
    }

    #[test]
    fn a_size_stays_within_limits() {
        let capture = CameraCaptureComponent {
            width: 0,
            height: 100_000,
            ..Default::default()
        };
        assert_eq!(capture.size(), [MIN_CAPTURE_SIDE, MAX_CAPTURE_SIDE]);
    }
}
