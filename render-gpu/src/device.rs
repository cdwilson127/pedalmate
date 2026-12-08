//! What to ask the graphics card for.
//!
//! The app opens one wgpu device, through eframe, and both egui and this
//! renderer use it. eframe takes a function from adapter to
//! [`wgpu::DeviceDescriptor`] (`egui_wgpu::WgpuSetupCreateNew::device_descriptor`);
//! [`device_descriptor`] is that function. It asks for what the renderer
//! uses where the card has it, ray queries included, and never for more
//! than the card has, so the device always opens and [`Caps::of`] says what
//! came of it.

use crate::settings::Caps;

/// Features the renderer uses where the card has them. None is required:
/// without one, the effect that needs it stays off.
pub fn wanted_features() -> wgpu::Features {
    wgpu::Features::TIMESTAMP_QUERY
        | wgpu::Features::FLOAT32_FILTERABLE
        | wgpu::Features::DEPTH_CLIP_CONTROL
        | wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
        | wgpu::Features::EXPERIMENTAL_RAY_QUERY
}

impl Caps {
    /// What a device opened with these features can do.
    pub fn from_features(f: wgpu::Features) -> Caps {
        Caps {
            ray_queries: f.contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY),
            timestamps: f.contains(wgpu::Features::TIMESTAMP_QUERY),
        }
    }

    /// What a device from [`device_descriptor`] on this adapter can do.
    pub fn of(adapter: &wgpu::Adapter) -> Caps {
        Caps::from_features(adapter.features() & wanted_features())
    }
}

/// Limits for the renderer on this adapter: wgpu's defaults, raised to what
/// the card has where the renderer needs more (big storage buffers for the
/// scattered trees and grass, the ray-tracing structures), and at least the
/// 8192-texel textures egui asks for.
pub fn limits(adapter: &wgpu::Adapter) -> wgpu::Limits {
    let al = adapter.limits();
    let mut l = wgpu::Limits::default().using_resolution(al.clone());
    l.max_texture_dimension_2d = l
        .max_texture_dimension_2d
        .max(8192.min(al.max_texture_dimension_2d));
    l.max_storage_buffer_binding_size = al.max_storage_buffer_binding_size;
    l.max_buffer_size = al.max_buffer_size;
    l.max_storage_buffers_per_shader_stage = al.max_storage_buffers_per_shader_stage.min(16);
    l.max_storage_textures_per_shader_stage = al.max_storage_textures_per_shader_stage.min(8);
    l.max_sampled_textures_per_shader_stage = al.max_sampled_textures_per_shader_stage.min(32);
    l.max_texture_array_layers = al.max_texture_array_layers;
    l.max_compute_invocations_per_workgroup = al.max_compute_invocations_per_workgroup.min(256);
    if adapter
        .features()
        .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
    {
        l.max_blas_primitive_count = al.max_blas_primitive_count;
        l.max_blas_geometry_count = al.max_blas_geometry_count;
        l.max_tlas_instance_count = al.max_tlas_instance_count;
        l.max_acceleration_structures_per_shader_stage =
            al.max_acceleration_structures_per_shader_stage;
    }
    l
}

/// The device to open on this adapter, for egui and the renderer alike.
/// The app passes it to eframe as
/// `WgpuSetupCreateNew { device_descriptor: Arc::new(render_gpu::device::device_descriptor), .. }`.
pub fn device_descriptor(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
    wgpu::DeviceDescriptor {
        label: Some("PedalMate Ultra"),
        required_features: adapter.features() & wanted_features(),
        required_limits: limits(adapter),
        // Ray queries are still marked experimental in wgpu 30. Only that
        // feature uses this, and only where the card has it.
        experimental_features: unsafe { wgpu::ExperimentalFeatures::enabled() },
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_follow_features() {
        assert_eq!(
            Caps::from_features(wgpu::Features::empty()),
            Caps::default()
        );
        let all = Caps::from_features(wanted_features());
        assert!(all.ray_queries && all.timestamps);
    }

    /// Opens a real device the way eframe will. Skipped where there is no
    /// graphics card (CI runners): it prints why and passes.
    #[test]
    fn opens_on_this_machine() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle_from_env()
        });
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            }))
        else {
            eprintln!("no graphics adapter here: skipped");
            return;
        };
        let caps = Caps::of(&adapter);
        let (device, _queue) =
            pollster::block_on(adapter.request_device(&device_descriptor(&adapter)))
                .expect("the device the renderer asks for opens");
        assert_eq!(Caps::from_features(device.features()), caps);
        assert!(
            device.limits().max_texture_dimension_2d
                >= 8192.min(adapter.limits().max_texture_dimension_2d)
        );
        eprintln!("{}: {caps:?}", adapter.get_info().name);
    }
}
