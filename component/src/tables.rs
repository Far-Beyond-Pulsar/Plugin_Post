//! Which number each loaded grading table has in the post settings, and the
//! renderer part that publishes the tables under those numbers
//! (`helio_pass_postprocess::GRADING_TABLES`).
//!
//! A table takes a number when the first row that names it is derived, and the
//! number is free again once nothing holds the table. Each scene renderer
//! uploads the tables again when a number changes hands, which is when a
//! table was loaded, not every frame.

use std::any::Any;
use std::sync::{Arc, Mutex, Weak};

use engine_backend::scene::SharedScene;
use engine_backend::subsystems::render::helio_renderer::RenderHostPart;
use helio_pass_postprocess::{GRADING_TABLES, GradingTables};

use crate::{ColorLut, TABLE_SIZE};

/// The most tables loaded at once: 9 MiB of video memory.
pub const MAX_TABLES: usize = 32;

#[derive(Default)]
struct Slots {
    /// Table number `n` is at `n - 1`.
    tables: Vec<Weak<ColorLut>>,
    /// Counts the changes of `tables`.
    generation: u64,
}

impl Slots {
    fn number_of(&mut self, table: &Arc<ColorLut>) -> Option<u32> {
        let wanted = Arc::downgrade(table);
        if let Some(at) = self.tables.iter().position(|t| t.ptr_eq(&wanted)) {
            return Some(at as u32 + 1);
        }
        let at = match self.tables.iter().position(|t| t.strong_count() == 0) {
            Some(free) => {
                self.tables[free] = wanted;
                free
            }
            None if self.tables.len() < MAX_TABLES => {
                self.tables.push(wanted);
                self.tables.len() - 1
            }
            None => return None,
        };
        self.generation += 1;
        Some(at as u32 + 1)
    }
}

static SLOTS: Mutex<Slots> = Mutex::new(Slots {
    tables: Vec::new(),
    generation: 0,
});

fn slots() -> std::sync::MutexGuard<'static, Slots> {
    SLOTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The number the post settings name `table` by; 0 (none) when
/// [`MAX_TABLES`] others are loaded.
pub fn table_number(table: &Arc<ColorLut>) -> u32 {
    slots().number_of(table).unwrap_or_else(|| {
        tracing::warn!("more than {MAX_TABLES} colour tables are loaded; one is not applied");
        0
    })
}

/// The tables as the texels of one 3D texture, table after table in depth; the
/// block of a free number is black.
fn texels(tables: &[Option<Arc<ColorLut>>]) -> Vec<[u16; 4]> {
    let one = TABLE_SIZE.pow(3);
    let mut out = vec![[0u16; 4]; one * tables.len()];
    for (block, table) in out.chunks_exact_mut(one).zip(tables) {
        let Some(table) = table else { continue };
        for (texel, [r, g, b]) in block.iter_mut().zip(&table.texels) {
            *texel = [*r, *g, *b, 1.0].map(|v| half::f16::from_f32(v).to_bits());
        }
    }
    out
}

fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tables: &[Option<Arc<ColorLut>>],
) -> wgpu::TextureView {
    use wgpu::util::DeviceExt;
    let side = TABLE_SIZE as u32;
    let texture = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("Colour Grading Tables"),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: side * tables.len() as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        bytemuck::cast_slice(&texels(tables)),
    );
    texture.create_view(&Default::default())
}

/// A scene renderer's copy of the tables.
#[derive(Default)]
pub struct GradingTablesHostPart {
    uploaded: u64,
}

impl RenderHostPart for GradingTablesHostPart {
    fn publish_frame(
        &mut self,
        _scene: &SharedScene,
        renderer: &mut helio::Renderer,
        _camera: Option<&helio::Camera>,
    ) {
        let (tables, generation) = {
            let slots = slots();
            if slots.generation == self.uploaded {
                return;
            }
            let tables: Vec<_> = slots.tables.iter().map(Weak::upgrade).collect();
            (tables, slots.generation)
        };
        let view = upload(renderer.device(), renderer.queue(), &tables);
        renderer.set_scene_payload(&GRADING_TABLES, Arc::new(GradingTables(view)));
        self.uploaded = generation;
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(v: f32) -> Arc<ColorLut> {
        Arc::new(ColorLut {
            texels: vec![[v; 3]; TABLE_SIZE.pow(3)],
        })
    }

    #[test]
    fn a_table_keeps_its_number_and_a_dropped_one_frees_it() {
        let mut slots = Slots::default();
        let (a, b) = (table(0.0), table(1.0));
        assert_eq!(slots.number_of(&a), Some(1));
        assert_eq!(slots.number_of(&b), Some(2));
        let generation = slots.generation;
        assert_eq!(slots.number_of(&a), Some(1));
        assert_eq!(slots.generation, generation);
        drop(a);
        assert_eq!(slots.number_of(&table(0.5)), Some(1));
        assert!(slots.generation > generation);
    }

    #[test]
    fn a_number_past_the_last_is_refused() {
        let mut slots = Slots::default();
        let held: Vec<_> = (0..MAX_TABLES).map(|i| table(i as f32)).collect();
        for table in &held {
            assert!(slots.number_of(table).is_some());
        }
        assert_eq!(slots.number_of(&table(2.0)), None);
    }

    #[test]
    fn tables_lie_one_after_another() {
        let texels = texels(&[None, Some(table(1.0))]);
        let one = TABLE_SIZE.pow(3);
        assert_eq!(texels.len(), 2 * one);
        assert_eq!(texels[one - 1], [0; 4]);
        assert_eq!(texels[one], [half::f16::ONE.to_bits(); 4]);
    }
}
