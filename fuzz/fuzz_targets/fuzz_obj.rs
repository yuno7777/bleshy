#![no_main]
use bleshy_core::ResourceBudgets;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let budgets = ResourceBudgets::conservative();
        let _ = bleshy_io::parse_obj_str(text, &budgets);
    }
});
