#![no_main]
use bleshy_core::ResourceBudgets;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let budgets = ResourceBudgets::conservative();
    let _ = bleshy_io::load_native_scene_from_bytes(data, &budgets);
});
