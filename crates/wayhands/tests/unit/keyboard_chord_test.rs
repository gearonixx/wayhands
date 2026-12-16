use super::*;

#[test]
fn shortcuts_keep_both_modifier_order_and_physical_codes() {
    let chord: KeyboardChord = "Ctrl+Shift+K".parse().unwrap();
    let codes: Vec<_> = chord
        .modifiers
        .iter()
        .map(|(key, _)| key.evdev_code)
        .collect();
    assert_eq!(codes, [29, 42]);
    assert_eq!(chord.key.evdev_code, 37);
    assert_eq!(chord.key.keysym, u32::from('k'));
}

#[test]
fn invalid_shortcuts_fail_before_input() {
    for invalid in ["", "alt+", "alt+alt+a", "ctrl+ctrl", "hello", "f13"] {
        assert!(invalid.parse::<KeyboardChord>().is_err(), "{invalid}");
    }
}
