mod browser_session;
mod desktop_control;
mod keyboard_chord;
mod output_image;
mod window_control;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    version,
    about,
    after_help = "Desktop input requires ydotoold and ydotool. Desktop paste also requires wl-copy. Window commands use DISPLAY. For browser automation, run 'wayhands browser serve' with geckodriver on PATH, then run 'export WAYHANDS_SESSION=$(wayhands browser start)' in a second terminal."
)]
struct CommandLine {
    #[command(subcommand)]
    command: ControlTarget,
}

#[derive(Subcommand)]
enum ControlTarget {
    #[command(about = "Capture the Wayland desktop or send input to the focused application")]
    Desktop {
        #[command(subcommand)]
        action: desktop_control::DesktopAction,
    },
    #[command(about = "Read or drive a specific X11 or XWayland window without activating it")]
    Window {
        #[command(subcommand)]
        action: window_control::WindowAction,
    },
    #[command(about = "Control Firefox through a local WebDriver session")]
    Browser(browser_session::BrowserControl),
}

fn main() -> Result<()> {
    match CommandLine::parse().command {
        ControlTarget::Desktop { action } => action.run(),
        ControlTarget::Window { action } => action.run(),
        ControlTarget::Browser(control) => control.run(),
    }
}
