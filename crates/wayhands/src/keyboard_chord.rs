use anyhow::{Result, bail, ensure};

#[derive(Clone, Copy)]
pub struct KeyboardKey {
    pub keysym: u32,
    pub evdev_code: u8,
}

pub struct KeyboardChord {
    pub modifiers: Vec<(KeyboardKey, u16)>,
    pub key: KeyboardKey,
}

impl KeyboardKey {
    fn named(name: &str) -> Result<Self> {
        let (keysym, evdev_code) = match name {
            "enter" => (0xff0d, 28),
            "escape" | "esc" => (0xff1b, 1),
            "tab" => (0xff09, 15),
            "space" => (32, 57),
            "backspace" => (0xff08, 14),
            "delete" => (0xffff, 111),
            "left" => (0xff51, 105),
            "right" => (0xff53, 106),
            "up" => (0xff52, 103),
            "down" => (0xff54, 108),
            "home" => (0xff50, 102),
            "end" => (0xff57, 107),
            "pageup" => (0xff55, 104),
            "pagedown" => (0xff56, 109),
            "ctrl" => (0xffe3, 29),
            "shift" => (0xffe1, 42),
            "alt" => (0xffe9, 56),
            "super" => (0xffeb, 125),
            _ => {
                if let Some(number) = name
                    .strip_prefix('f')
                    .and_then(|n| n.parse::<u8>().ok())
                    .filter(|n| (1..=12).contains(n))
                {
                    let code = if number <= 10 {
                        58 + number
                    } else {
                        76 + number
                    };
                    return Ok(Self {
                        keysym: 0xffbd + u32::from(number),
                        evdev_code: code,
                    });
                }

                for (row, first_code) in [
                    ("1234567890-=", 2),
                    ("qwertyuiop[]", 16),
                    ("asdfghjkl;'", 30),
                    ("zxcvbnm,./", 44),
                    ("\\", 43),
                    ("`", 41),
                ] {
                    if let Some(column) = row.find(name).filter(|_| name.len() == 1) {
                        return Ok(Self {
                            keysym: u32::from(name.as_bytes()[0]),
                            evdev_code: first_code + column as u8,
                        });
                    }
                }
                bail!("unsupported key: {name}")
            }
        };
        Ok(Self { keysym, evdev_code })
    }
}

impl std::str::FromStr for KeyboardChord {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let lower = text.to_ascii_lowercase();
        let mut names = lower.split('+');
        let key = KeyboardKey::named(names.next_back().unwrap_or_default())?;
        let mut modifiers = Vec::new();
        let mut used = 0;
        for name in names {
            let mask = match name {
                "shift" => 1,
                "ctrl" => 4,
                "alt" => 8,
                "super" => 64,
                _ => bail!("unsupported modifier: {name}"),
            };
            ensure!(used & mask == 0, "duplicate modifier: {name}");
            let modifier = KeyboardKey::named(name)?;
            ensure!(modifier.keysym != key.keysym, "duplicate key: {name}");
            used |= mask;
            modifiers.push((modifier, mask));
        }
        Ok(Self { modifiers, key })
    }
}

#[cfg(test)]
#[path = "../tests/unit/keyboard_chord_test.rs"]
mod tests;
