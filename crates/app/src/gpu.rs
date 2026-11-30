//! Which GPU backend the window draws with: Rune's native Metal backend, except on the
//! paravirtualized GPU of a macOS virtual machine (GitHub's macOS runners have one), where it
//! draws with wgpu's.
//!
//! On that GPU the native backend loses glyphs. It writes rows of an idle texture in place
//! (`replaceRegion`), and stages a GPU copy when the texture is busy. There, a write in place puts
//! back what the CPU last wrote in the texture's other rows too, so what a copy wrote since
//! vanishes: the glyph atlas's masks uploaded through a copy go blank at the next in-place write
//! (`docs/research/rune.md` §7). wgpu's Metal backend stages every write and draws them all. A
//! real Mac's GPU shares the texture's memory and keeps both, so it keeps the native backend.
//! `RUNE_GPU_BACKEND` still picks either.

use std::sync::OnceLock;

use rune::GpuBackend;

/// The backend to ask Rune for, or `None` for Rune's default. Asks the system for its GPUs once.
pub fn backend() -> Option<GpuBackend> {
    static BACKEND: OnceLock<Option<GpuBackend>> = OnceLock::new();
    *BACKEND.get_or_init(|| gpus().iter().find_map(|name| for_gpu(name)))
}

/// The backend for the GPU named `name`: wgpu's on a paravirtualized one ("Apple Paravirtual
/// device").
fn for_gpu(name: &str) -> Option<GpuBackend> {
    name.contains("Paravirtual").then_some(GpuBackend::Wgpu)
}

/// The Mac's GPUs' names (Apple silicon has one), listed as Rune's Metal backend lists them: not
/// through `MTLCreateSystemDefaultDevice`, which connects to the window server to find the main
/// display's GPU and costs a headless run several milliseconds more.
#[cfg(target_os = "macos")]
fn gpus() -> Vec<String> {
    use objc2_metal::{MTLCopyAllDevices, MTLDevice};
    MTLCopyAllDevices()
        .to_vec()
        .iter()
        .map(|device| device.name().to_string())
        .collect()
}

/// Elsewhere wgpu picks the backend, and Rune has no other.
#[cfg(not(target_os = "macos"))]
fn gpus() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paravirtualized_gpu_draws_with_wgpu_and_a_real_one_with_rune_s_default() {
        assert_eq!(for_gpu("Apple Paravirtual device"), Some(GpuBackend::Wgpu));
        assert_eq!(for_gpu("Apple M3 Max"), None);
        assert_eq!(for_gpu("Apple M1"), None);
    }
}
