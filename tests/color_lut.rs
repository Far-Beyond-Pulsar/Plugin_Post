//! A volume's `color_lut` is a table asset: a volume decoded from a level
//! names it, the world loads it and binds it, and the volume's row then names
//! it by number and overrides the table. No GPU.

// The plugin as a game links it: its root, with every registration.
use post_plugin as _;

use std::time::Duration;

use post_component::{PostProcessVolumeComponent, PostProcessVolumeSourceRow};
use pulsar_scenedb::World;

/// The row's `lut_from` and `lut_to` words and its table override bit.
fn table_of(volume: &PostProcessVolumeComponent) -> (u32, u32, bool) {
    let row = PostProcessVolumeSourceRow::of(volume);
    // Words 88 and 90 of the settings; property 60 of the mask.
    (
        row.settings_11[0],
        row.settings_11[2],
        row.mask[1] & (1 << 28) != 0,
    )
}

#[test]
fn a_volume_decoded_from_a_level_binds_its_table_and_names_it() {
    let project = tempfile::tempdir().unwrap();
    let looks = project.path().join("looks");
    engine_fs::virtual_fs::create_dir_all(&looks).unwrap();
    let mut cube = "LUT_3D_SIZE 2\n".to_owned();
    for index in 0..8 {
        let inverted = |bit: u32| 1 - ((index >> bit) & 1);
        cube.push_str(&format!(
            "{} {} {}\n",
            inverted(0),
            inverted(1),
            inverted(2)
        ));
    }
    engine_fs::virtual_fs::write_file(&looks.join("negative.cube"), cube.as_bytes()).unwrap();
    engine_state::EngineContext::new().set_global();
    engine_state::set_project_path(project.path().display().to_string());

    let mut world = World::new();
    // A record saved before `color_lut` existed lacks it and still decodes.
    let mut record = serde_json::to_value(PostProcessVolumeComponent::default()).unwrap();
    record.as_object_mut().unwrap().remove("color_lut");
    let old =
        pulsar_world_registry::decode_world_component_value("PostProcessVolumeComponent", &record)
            .expect("registered");
    assert!(old.is_ok(), "an older level: {:?}", old.err());
    record["color_lut"] = "looks/negative.cube".into();
    let decoded =
        pulsar_world_registry::decode_world_component_value("PostProcessVolumeComponent", &record)
            .expect("registered")
            .expect("decodes");
    let entity = world.spawn();
    world.insert(
        entity,
        *decoded.downcast::<PostProcessVolumeComponent>().unwrap(),
    );
    // Named but not loaded: the volume leaves the table beneath it.
    let volume = world.get::<PostProcessVolumeComponent>(entity).unwrap();
    assert_eq!(table_of(volume), (0, 0, false));

    assert!(
        world.resolve_assets_blocking(Duration::from_secs(30)),
        "the table did not load"
    );
    let volume = world.get::<PostProcessVolumeComponent>(entity).unwrap();
    let (from, to, overrides) = table_of(volume);
    assert!(
        from > 0 && from == to && overrides,
        "{from} {to} {overrides}"
    );
    // Saving writes the path, never the table.
    let saved = serde_json::to_value(volume).unwrap();
    assert_eq!(saved["color_lut"], "looks/negative.cube");
    assert!(saved.get("color_lut_table").is_none());
}
