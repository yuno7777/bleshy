#![no_main]
use bleshy_commands::{Command, CommandEngine};
use bleshy_core::ResourceBudgets;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(cmd) = serde_json::from_slice::<Command>(data) {
        let mut engine = CommandEngine::new("fuzz", ResourceBudgets::conservative());
        let _ = engine.execute(cmd);
    }
});
