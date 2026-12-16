use crate::{keyboard_chord::KeyboardChord, output_image::OutputImage};
use anyhow::{Context, Result, bail, ensure};
use clap::Subcommand;
use serde_json::json;
use std::{
    io::{self, Read},
    path::PathBuf,
};
use x11rb::{
    connection::Connection, image::Image, protocol::xproto::*, rust_connection::RustConnection,
};

#[derive(Subcommand)]
pub enum WindowAction {
    #[command(about = "List X11 application windows and their IDs as JSON")]
    List,
    #[command(
        about = "Capture a mapped TrueColor window as PNG; coverage depends on the compositor"
    )]
    Capture {
        #[arg(value_parser = window_id)]
        window: u32,
        output: PathBuf,
    },
    #[command(about = "Send a shortcut to a window that accepts synthetic X11 key events")]
    Key {
        #[arg(value_parser = window_id)]
        window: u32,
        chord: String,
    },
    #[command(about = "Send text from stdin using the target display's primary keymap")]
    Type {
        #[arg(value_parser = window_id)]
        window: u32,
    },
}

fn window_id(text: &str) -> Result<u32, String> {
    let parsed = match text.strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => text.parse(),
    };
    parsed.map_err(|_| "expected a decimal or hexadecimal window ID".into())
}

struct WindowDisplay {
    connection: RustConnection,
    screen_index: usize,
}

impl WindowDisplay {
    fn root(&self) -> Window {
        self.connection.setup().roots[self.screen_index].root
    }

    fn list(&self) -> Result<()> {
        let connection = &self.connection;
        let mut pending = vec![self.root()];
        let mut windows = Vec::new();

        while let Some(window) = pending.pop() {
            let property = connection
                .get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)?
                .reply();
            if let Ok(property) = property {
                let class = String::from_utf8_lossy(&property.value)
                    .trim_matches('\0')
                    .replace('\0', " ");
                if !class.is_empty() {
                    windows.push(json!({"id": format!("0x{window:x}"), "class": class}));
                    continue;
                }
            }

            if let Ok(tree) = connection.query_tree(window)?.reply() {
                pending.extend(tree.children);
            }
        }
        println!("{}", serde_json::to_string_pretty(&windows)?);
        Ok(())
    }

    fn capture(&self, window: Window, output: PathBuf) -> Result<()> {
        let geometry = self.connection.get_geometry(window)?.reply()?;
        let (width, height) = (geometry.width, geometry.height);
        let pixel_count = usize::from(width) * usize::from(height);
        ensure!(
            pixel_count <= 64 * 1024 * 1024,
            "window exceeds capture size limit"
        );
        let (image, visual_id) = Image::get(&self.connection, window, 0, 0, width, height)?;
        let visual = self
            .connection
            .setup()
            .roots
            .iter()
            .flat_map(|screen| &screen.allowed_depths)
            .flat_map(|depth| &depth.visuals)
            .find(|visual| visual.visual_id == visual_id)
            .context("unknown X11 visual")?;
        ensure!(
            visual.class == VisualClass::TRUE_COLOR,
            "capture requires a TrueColor visual"
        );

        let masks = [visual.red_mask, visual.green_mask, visual.blue_mask];
        ensure!(
            masks.iter().all(|mask| *mask != 0),
            "invalid TrueColor channel masks"
        );
        let mut pixels = Vec::with_capacity(pixel_count * 3);
        for y in 0..height {
            for x in 0..width {
                let pixel = image.get_pixel(x, y);
                for mask in masks {
                    let shift = mask.trailing_zeros();
                    let value = (pixel & mask) >> shift;
                    pixels.push((u64::from(value) * 255 / u64::from(mask >> shift)) as u8);
                }
            }
        }

        OutputImage::write(&output, |file| {
            let mut encoder = png::Encoder::new(file, width.into(), height.into());
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header()?;
            writer.write_image_data(&pixels)?;
            writer.finish()?;
            Ok(())
        })
    }

    fn keyboard(&self) -> Result<WindowKeyboard<'_>> {
        let setup = self.connection.setup();
        let count = setup.max_keycode - setup.min_keycode + 1;
        let map = self
            .connection
            .get_keyboard_mapping(setup.min_keycode, count)?
            .reply()?;
        ensure!(map.keysyms_per_keycode > 0, "empty keyboard map");
        Ok(WindowKeyboard { display: self, map })
    }
}

struct WindowKeyboard<'a> {
    display: &'a WindowDisplay,
    map: GetKeyboardMappingReply,
}

impl WindowKeyboard<'_> {
    fn keycode(&self, symbol: u32) -> Result<(u8, u16)> {
        let first = self.display.connection.setup().min_keycode;
        let width = usize::from(self.map.keysyms_per_keycode);

        for (index, levels) in self.map.keysyms.chunks(width).enumerate() {
            if let Some(level) = levels.iter().take(2).position(|value| *value == symbol) {
                return Ok((first + index as u8, level as u16));
            }
        }
        bail!("keysym U+{symbol:04X} is unavailable in the primary X11 keyboard group")
    }

    fn event(&self, window: Window, code: u8, state: u16, is_press: bool) -> Result<()> {
        let (response_type, mask) = if is_press {
            (KEY_PRESS_EVENT, EventMask::KEY_PRESS)
        } else {
            (KEY_RELEASE_EVENT, EventMask::KEY_RELEASE)
        };
        let event = KeyPressEvent {
            response_type,
            detail: code,
            sequence: 0,
            time: x11rb::CURRENT_TIME,
            root: self.display.root(),
            event: window,
            child: 0,
            root_x: 0,
            root_y: 0,
            event_x: 0,
            event_y: 0,
            state: state.into(),
            same_screen: true,
        };
        self.display
            .connection
            .send_event(true, window, mask, event)?
            .check()?;
        Ok(())
    }

    fn stroke(&self, window: Window, key: (u8, u16), modifiers: &[(u8, u16)]) -> Result<()> {
        let mut state = key.1;
        for &(code, mask) in modifiers {
            self.event(window, code, state, true)?;
            state |= mask;
        }
        self.event(window, key.0, state, true)?;
        self.event(window, key.0, state, false)?;
        for &(code, mask) in modifiers.iter().rev() {
            self.event(window, code, state, false)?;
            state &= !mask;
        }
        Ok(())
    }

    fn shortcut(&self, window: Window, chord: KeyboardChord) -> Result<()> {
        let key = self.keycode(chord.key.keysym)?;
        let modifiers = chord
            .modifiers
            .into_iter()
            .map(|(key, mask)| self.keycode(key.keysym).map(|(code, _)| (code, mask)))
            .collect::<Result<Vec<_>>>()?;
        self.stroke(window, key, &modifiers)
    }

    fn type_text(&self, window: Window) -> Result<()> {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text)?;
        let strokes = text.chars().map(|ch| {
            let symbol = match ch {
                '\n' => 0xff0d, '\t' => 0xff09, ' '..='~' => u32::from(ch),
                _ => bail!("window typing supports printable ASCII, tabs and newlines; use browser type for Unicode"),
            };
            self.keycode(symbol)
        }).collect::<Result<Vec<_>>>()?;

        for key in strokes {
            self.stroke(window, key, &[])?;
        }
        Ok(())
    }
}

impl WindowAction {
    pub fn run(self) -> Result<()> {
        let (connection, screen_index) =
            x11rb::connect(None).context("could not connect to the X11 display")?;
        let display = WindowDisplay {
            connection,
            screen_index,
        };
        match self {
            Self::List => display.list(),
            Self::Capture { window, output } => display.capture(window, output),
            Self::Key { window, chord } => display.keyboard()?.shortcut(window, chord.parse()?),
            Self::Type { window } => display.keyboard()?.type_text(window),
        }
    }
}
