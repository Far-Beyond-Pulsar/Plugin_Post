//! Volumes and cameras saved before the motion blur amount was read keep the
//! look they had: motion smeared whole.

// The plugin as a game links it: its root, with every registration.
use post_plugin as _;

use pulsar_class::records::migrate_component_records;
use serde_json::json;

#[test]
fn a_level_saved_before_the_motion_blur_amount_was_read_keeps_its_blur() {
    for class in ["PostProcessVolumeComponent", "CameraPostProcessComponent"] {
        let mut level = json!({
            "objects": [{ "id": "look", "props": {} }],
            "components": { "look": [{
                "class_name": class,
                "enabled": true,
                "data": { "motion_blur_enabled": true, "motion_blur_amount": 0.0, "__version": 2 }
            }] }
        });
        assert!(migrate_component_records(&mut level).changed());
        assert_eq!(
            level["components"]["look"][0]["data"],
            json!({ "motion_blur_enabled": true, "motion_blur_amount": 1.0, "__version": 3 })
        );
        // An amount chosen since is kept.
        level["components"]["look"][0]["data"]["motion_blur_amount"] = json!(0.25);
        assert!(!migrate_component_records(&mut level).changed());
    }
}
