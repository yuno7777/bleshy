# Bleshy Build, Platform & Troubleshooting Guide

## Platform Setup

### Windows 11 (Verified on Hardware)
1. Install Rust via `rustup` (`rust-toolchain.toml` pins `1.98.1` with `rustfmt` and `clippy`).
2. Ensure Visual Studio Build Tools (MSVC linker) and up-to-date NVIDIA/AMD/Intel DirectX 12 or Vulkan drivers are installed.
3. Verify: `cargo test --workspace` and `cargo run --release -p bleshy-cli -- info`.

### Linux (CI-Configured, Not Locally Hardware-Verified)
1. Install Rust (`rustup`) and standard build linker (`build-essential` / `gcc`).
2. For GPU headless rendering, install Vulkan ICD drivers (`vulkan-loader` + vendor driver; e.g., `mesa-vulkan-drivers` or NVIDIA Vulkan driver).
3. CPU-only CI runs cleanly with `cargo test --workspace --exclude bleshy-render` plus `cargo test -p bleshy-render --lib` (`naga` WGSL validation without GPU drivers).

### macOS (CI-Configured, Not Locally Hardware-Verified)
1. Install Xcode Command Line Tools (`xcode-select --install`) and Rust (`rustup`).
2. `wgpu` targets Apple Metal natively on Apple Silicon (ARM64) and Intel Macs.

## Common Errors & Fixes
- **`GPU_UNAVAILABLE`:** No Vulkan/DX12/Metal adapter detected. Update GPU drivers or run CPU-only geometry/material/IO workflows.
- **`BUDGET_EXCEEDED`:** Hit a protective limit in `ResourceBudgets` (subdivision faces, SDF cells, texture dimensions, file size, or graph nodes). Reduce parameters or raise limits explicitly in trusted environments.
- **`SECURITY_VIOLATION`:** Rejects `..` parent traversal or NUL bytes in untrusted file paths. Pass clean relative or canonicalized paths inside the target output directory.
- **`NON_MANIFOLD_TOPOLOGY` (CSG):** Run `repair_mesh` before CSG booleans or enable `allow_sdf_fallback: true`.
