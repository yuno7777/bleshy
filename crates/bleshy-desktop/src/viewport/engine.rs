//! Persistent GPU (`wgpu`) / CPU (`rayon`) viewport rendering engine owned by Studio.
//!
//! Lives across scene loads, undo/redo, and edits so compiled WGSL pipelines and GPU device
//! state are initialized once per Studio session.

use crate::worker;
use bleshy_core::ResourceBudgets;
use bleshy_render::{BackgroundMode, RenderBackend, RenderConfig, RenderMetadata, UnifiedRenderer};
use bleshy_scene::Scene;
use eframe::egui;

/// Result of one interactive viewport frame render.
#[derive(Debug)]
pub struct ViewportFrame {
    pub image: egui::ColorImage,
    pub meta: RenderMetadata,
    pub is_cpu: bool,
}

/// Persistent rendering backend shared across `viewport::View` instances.
#[derive(Default)]
pub struct ViewportEngine {
    renderer: Option<UnifiedRenderer>,
    requested_cpu: bool,
    last_error: Option<String>,
    pixel_scratch: Vec<u8>,
}

impl std::fmt::Debug for ViewportEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewportEngine")
            .field("initialized", &self.renderer.is_some())
            .field("requested_cpu", &self.requested_cpu)
            .field("last_error", &self.last_error)
            .finish()
    }
}

impl ViewportEngine {
    fn effective_cpu(force_cpu: bool) -> bool {
        force_cpu || std::env::var_os("BLESHY_VIEWPORT_CPU").is_some()
    }

    /// Ensure the underlying GPU or CPU renderer is initialized for `force_cpu`.
    pub fn ensure_ready(&mut self, force_cpu: bool) -> Result<&mut UnifiedRenderer, String> {
        let want_cpu = Self::effective_cpu(force_cpu);
        if self.renderer.is_none() || self.requested_cpu != want_cpu {
            self.renderer = None;
            self.last_error = None;
            let backend = if want_cpu {
                RenderBackend::CpuOnly
            } else {
                RenderBackend::Auto
            };
            match UnifiedRenderer::new(backend, Self::budgets()) {
                Ok(r) => {
                    self.requested_cpu = want_cpu;
                    self.renderer = Some(r);
                }
                Err(e) => {
                    let msg = e.to_string();
                    self.last_error = Some(msg.clone());
                    return Err(msg);
                }
            }
        }
        Ok(self.renderer.as_mut().expect("renderer initialized"))
    }

    #[must_use]
    pub fn is_cpu(&self) -> bool {
        self.renderer
            .as_ref()
            .map_or(Self::effective_cpu(self.requested_cpu), |r| r.is_cpu())
    }

    #[must_use]
    pub fn max_texture_dimension(&self) -> u32 {
        self.renderer
            .as_ref()
            .map_or(4096, |r| r.max_texture_dimension())
    }

    #[must_use]
    pub fn adapter_name(&self) -> &str {
        self.renderer
            .as_ref()
            .map_or("Initializing...", |r| r.adapter_name())
    }

    #[must_use]
    pub fn backend_label(&self) -> &'static str {
        self.renderer.as_ref().map_or("auto", |r| r.backend_label())
    }

    /// Clear cached GPU mesh/texture allocations (e.g. on New Project).
    pub fn clear_caches(&mut self) {
        if let Some(r) = &mut self.renderer {
            r.clear_caches();
        }
    }

    fn budgets() -> ResourceBudgets {
        let mut b = worker::limits();
        b.max_texture_dimension = 4096;
        b
    }

    /// Render `scene` with `config` and convert the output pixels into an `egui::ColorImage`,
    /// reusing an internal pixel scratch buffer to avoid multi-megabyte heap churn per frame.
    pub fn render(
        &mut self,
        scene: &mut Scene,
        config: &RenderConfig,
        force_cpu: bool,
    ) -> Result<ViewportFrame, String> {
        let budgets = Self::budgets();
        let _ = self.ensure_ready(force_cpu)?;
        let renderer = self.renderer.as_mut().expect("renderer initialized");
        let is_cpu = renderer.is_cpu();
        let meta = renderer
            .render_scene_rgba_into(scene, config, &budgets, &mut self.pixel_scratch)
            .map_err(|e| e.to_string())?;
        let dims = [meta.width as usize, meta.height as usize];
        let image = if matches!(config.background, BackgroundMode::Transparent) {
            egui::ColorImage::from_rgba_unmultiplied(dims, &self.pixel_scratch)
        } else {
            // Opaque frames have alpha == 255 everywhere, avoiding per-pixel premultiply overhead.
            egui::ColorImage::from_rgba_premultiplied(dims, &self.pixel_scratch)
        };
        Ok(ViewportFrame {
            image,
            meta,
            is_cpu,
        })
    }
}
