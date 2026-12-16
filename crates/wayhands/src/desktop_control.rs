use crate::{keyboard_chord::KeyboardChord, output_image::OutputImage};
use anyhow::{Context, Result, ensure};
use ashpd::desktop::screenshot::Screenshot;
use clap::{Subcommand, ValueEnum};
use std::{fs::File, io, path::PathBuf, process::Command, time::Duration};

#[derive(Subcommand)]
pub enum DesktopAction {
    #[command(about = "Save a portal screenshot to a new PNG file")]
    Capture {
        output: PathBuf,
        #[arg(long, help = "Show the portal selection dialog")]
        interactive: bool,
    },
    #[command(about = "Move the pointer in device coordinates (relative by default)")]
    Move {
        #[arg(allow_negative_numbers = true)]
        x: i32,
        #[arg(allow_negative_numbers = true)]
        y: i32,
        #[arg(long)]
        absolute: bool,
    },
    #[command(about = "Click at the current pointer position")]
    Click {
        #[arg(value_enum, default_value = "left")]
        button: MouseButton,
    },
    #[command(about = "Press a shortcut such as ctrl+shift+k using Linux input codes")]
    Key { chord: String },
    #[command(about = "Replace the Wayland clipboard with UTF-8 text from stdin and press Ctrl+V")]
    Paste,
}

#[derive(Clone, ValueEnum)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

impl DesktopAction {
    fn input(arguments: &[String]) -> Result<()> {
        let status = Command::new("ydotool")
            .args(arguments)
            .status()
            .context("could not launch ydotool")?;
        ensure!(
            status.success(),
            "ydotool failed; check the input daemon and its socket"
        );
        Ok(())
    }

    fn press(chord: KeyboardChord) -> Result<()> {
        let codes: Vec<_> = chord
            .modifiers
            .iter()
            .map(|(key, _)| key.evdev_code)
            .chain([chord.key.evdev_code])
            .collect();
        let mut arguments = vec!["key".to_owned()];
        arguments.extend(codes.iter().map(|code| format!("{code}:1")));
        arguments.extend(codes.iter().rev().map(|code| format!("{code}:0")));
        Self::input(&arguments)
    }

    pub fn run(self) -> Result<()> {
        match self {
            Self::Capture {
                output,
                interactive: is_interactive,
            } => {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?;
                let response = runtime.block_on(async {
                    let request = tokio::time::timeout(
                        Duration::from_secs(120),
                        Screenshot::request().interactive(is_interactive).send(),
                    )
                    .await
                    .context("screenshot portal timed out")??;
                    Ok::<_, anyhow::Error>(request.response()?)
                })?;
                let path = response
                    .uri()
                    .to_file_path()
                    .map_err(|_| anyhow::anyhow!("portal returned a non-file URI"))?;
                let mut source = File::open(path)?;
                OutputImage::write(&output, |destination| {
                    io::copy(&mut source, destination)?;
                    Ok(())
                })
            }
            Self::Move {
                x,
                y,
                absolute: is_absolute,
            } => {
                let mut arguments = vec!["mousemove".into()];
                if is_absolute {
                    arguments.push("--absolute".into());
                }
                arguments.extend(["-x".into(), x.to_string(), "-y".into(), y.to_string()]);
                Self::input(&arguments)
            }
            Self::Click { button } => {
                let code = match button {
                    MouseButton::Left => "0xC0",
                    MouseButton::Right => "0xC1",
                    MouseButton::Middle => "0xC2",
                };
                Self::input(&["click".into(), code.into()])
            }
            Self::Key { chord } => Self::press(chord.parse()?),
            Self::Paste => {
                let status = Command::new("wl-copy")
                    .args(["--type", "text/plain;charset=utf-8"])
                    .status()
                    .context("could not launch wl-copy")?;
                ensure!(status.success(), "could not set clipboard text");
                Self::press("ctrl+v".parse()?)
            }
        }
    }
}
