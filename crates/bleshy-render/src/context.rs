//! Headless `wgpu` GPU adapter discovery, device & queue initialization, capability
//! inspection, and structured GPU error reporting.

use bleshy_core::{BleshyError, BleshyResult, ErrorCode};
use serde::{Deserialize, Serialize};
use std::time::Instant;

/// Summary of the selected GPU adapter and active graphics backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterSummary {
    pub name: String,
    pub vendor: u32,
    pub device_id: u32,
    pub device_type: String,
    pub backend: String,
    pub driver: String,
    pub driver_info: String,
    pub max_texture_dimension_2d: u32,
    pub max_buffer_size: u64,
    pub cold_start_ms: u64,
}

/// Owned `wgpu` headless device, queue, and adapter diagnostics.
pub struct GpuContext {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter_info: AdapterSummary,
}

impl std::fmt::Debug for GpuContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuContext")
            .field("adapter_info", &self.adapter_info)
            .finish()
    }
}

impl GpuContext {
    /// Initialize a headless `wgpu` context preferring a discrete high-performance GPU
    /// across Vulkan, DirectX 12, and Metal backends.
    pub fn new_headless() -> BleshyResult<Self> {
        let t0 = Instant::now();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| {
            BleshyError::new(
                ErrorCode::GpuUnavailable,
                format!("no compatible GPU adapter found: {e}"),
            )
            .with_remediation("ensure Vulkan, DirectX 12, or Metal GPU drivers are installed")
        })?;

        let info = adapter.get_info();
        let limits = adapter.limits();

        let (device, queue) = pollster::block_on(
            adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("bleshy_headless_device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults()
                    .using_resolution(limits.clone())
                    .using_alignment(limits.clone()),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                default_queue: wgpu::QueueDescriptor {
                    label: Some("bleshy_queue"),
                },
            }),
        )
        .map_err(|e| {
            BleshyError::new(
                ErrorCode::GpuUnavailable,
                format!("failed to create wgpu device on '{}': {e}", info.name),
            )
        })?;

        let summary = AdapterSummary {
            name: info.name,
            vendor: info.vendor,
            device_id: info.device,
            device_type: format!("{:?}", info.device_type),
            backend: format!("{:?}", info.backend),
            driver: info.driver,
            driver_info: info.driver_info,
            max_texture_dimension_2d: device.limits().max_texture_dimension_2d,
            max_buffer_size: device.limits().max_buffer_size,
            cold_start_ms: t0.elapsed().as_millis() as u64,
        };

        Ok(Self {
            device,
            queue,
            adapter_info: summary,
        })
    }

    /// Probe available adapters without allocating a device (for `bleshy info` diagnostics).
    #[must_use]
    pub fn probe_adapters() -> Vec<String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()))
            .into_iter()
            .map(|a| {
                let info = a.get_info();
                format!("{} ({:?}, {:?})", info.name, info.device_type, info.backend)
            })
            .collect()
    }
}
