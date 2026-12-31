//! A render view's post-process baseline. It reaches the post-process
//! resolve as its derived row ([`crate::CameraPostProcessSourceRow`]) through
//! the plugin's row join.
use crate::PostProcessSettingsProps;
use engine_class_derive::{engine_class, world_component};

pub const CAMERA_POST_PROCESS_CLASS_NAME: &str = "CameraPostProcessComponent";

#[engine_class(
    category = "Rendering",
    clone,
    debug,
    serialize,
    deserialize,
    version = 3
)]
#[upgrade(from = 2, with = crate::volume::whole_motion_blur)]
#[category("Camera", category_color = "#3AA0FF")]
#[serde(default)]
pub struct CameraPostProcessComponent {
    #[property(category = "Camera")]
    pub enabled: bool,
    /// Render view this baseline belongs to when the view's camera brings
    /// none: one on the object of the camera a view looks through is that
    /// view's, whatever this says.
    #[property(category = "Camera")]
    pub view_id: u32,
    #[sub_props]
    #[serde(flatten)]
    pub settings: PostProcessSettingsProps,
}

impl Default for CameraPostProcessComponent {
    fn default() -> Self {
        Self {
            enabled: true,
            view_id: 0,
            settings: PostProcessSettingsProps::default(),
        }
    }
}

// The plugin's root crate registers the class.
#[world_component]
impl CameraPostProcessComponent {}
