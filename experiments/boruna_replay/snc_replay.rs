// SNC experiment. Run as a boruna-vm integration test in the pinned workspace.
#[path = "fixture/replay.rs"]
mod replay;

use replay::{EventLog, ReplayEngine, ReplayResult};

#[test]
fn same_call_different_guard() {
    let call = r#"{"version":2,"events":[{"CapCall":{"capability":"purchase","args":[]}}]}"#;
    let mut original = EventLog::from_json(call).unwrap();
    let mut changed = original.clone();
    original.log_output_check("within_limit", true);
    changed.log_output_check("within_limit", false);
    assert!(matches!(ReplayEngine::verify(&original, &changed), ReplayResult::Identical));
    assert!(matches!(ReplayEngine::verify_full(&original, &changed), ReplayResult::Diverged { .. }));
    let copy = EventLog::from_json(&original.to_json().unwrap()).unwrap();
    assert!(matches!(ReplayEngine::verify_full(&original, &copy), ReplayResult::Identical));
}
