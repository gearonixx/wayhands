use crate::output_image::OutputImage;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    os::unix::process::CommandExt,
    path::PathBuf,
    process::Command,
    time::Duration,
};

const ELEMENT_REFERENCE: &str = "element-6066-11e4-a52e-4f735466cecf";
const DEFAULT_ELEMENTS: &str = "a[href],button,input:not([type=hidden]),select,textarea,[role],[contenteditable=true],h1,h2,h3";

#[derive(Args)]
pub struct BrowserControl {
    #[arg(
        long,
        default_value_t = 4444,
        env = "WAYHANDS_PORT",
        help = "Port of geckodriver on IPv4 loopback"
    )]
    port: u16,
    #[arg(
        long,
        env = "WAYHANDS_SESSION",
        help = "Firefox session ID printed by browser start"
    )]
    session: Option<String>,
    #[command(subcommand)]
    action: BrowserAction,
}

#[derive(Subcommand)]
enum BrowserAction {
    #[command(about = "Run a loopback-only geckodriver in the foreground")]
    Serve {
        #[arg(
            long,
            help = "Attach to an explicitly Marionette-enabled Firefox on this local port"
        )]
        attach: Option<u16>,
    },
    #[command(about = "Create a WebDriver session and print its ID")]
    Start {
        #[arg(long, help = "Show the browser when launching a new Firefox instance")]
        headed: bool,
    },
    #[command(about = "End the WebDriver session; geckodriver may close its browser")]
    End,
    #[command(about = "Navigate the controlled tab to an HTTP(S) URL or about:blank")]
    Open { url: String },
    #[command(about = "List tab handles")]
    Tabs,
    #[command(about = "Open a tab and make it the controlled tab")]
    NewTab,
    #[command(about = "Select the controlled tab by handle")]
    SwitchTab { handle: String },
    #[command(
        about = "List visible elements, their accessible names and stable WebDriver references"
    )]
    Inspect {
        #[arg(long, default_value = DEFAULT_ELEMENTS)]
        selector: String,
        #[arg(long, default_value_t = 80, value_parser = clap::value_parser!(u16).range(1..=1000))]
        limit: u16,
    },
    #[command(about = "Read the visible text of an element from browser inspect")]
    Read { element: String },
    #[command(about = "Click the same element returned by browser inspect")]
    Click { element: String },
    #[command(about = "Send UTF-8 text from stdin to the inspected element")]
    Type { element: String },
    #[command(about = "Save a screenshot of the controlled tab to a new PNG file")]
    Capture { output: PathBuf },
}

struct LocalDriver {
    agent: ureq::Agent,
    origin: String,
}

impl LocalDriver {
    fn new(port: u16) -> Self {
        let agent = ureq::AgentBuilder::new()
            .try_proxy_from_env(false)
            .redirects(0)
            .timeout(Duration::from_secs(90))
            .build();
        Self {
            agent,
            origin: format!("http://127.0.0.1:{port}"),
        }
    }

    fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        let request = self
            .agent
            .request(method, &format!("{}{path}", self.origin));
        let result = match body {
            Some(data) => request.send_json(data),
            None => request.call(),
        };
        let response = match result {
            Ok(response) => response,
            Err(ureq::Error::Status(status, response)) => {
                let error: Value = response.into_json().unwrap_or_default();
                let kind = error
                    .pointer("/value/error")
                    .and_then(Value::as_str)
                    .unwrap_or("request failed");
                bail!("WebDriver {status}: {kind}")
            }
            Err(ureq::Error::Transport(error)) => {
                bail!("local WebDriver connection failed: {}", error.kind())
            }
        };
        ensure!(
            (200..300).contains(&response.status()),
            "unexpected WebDriver response"
        );
        let mut envelope: Value = response.into_json().context("invalid WebDriver response")?;
        envelope
            .get_mut("value")
            .map(Value::take)
            .context("missing WebDriver value")
    }

    fn inspect(&self, session_path: &str, selector: &str, limit: u16) -> Result<Value> {
        let matches = self.request(
            "POST",
            &format!("{session_path}/elements"),
            Some(json!({"using":"css selector","value":selector})),
        )?;
        let mut elements = Vec::new();

        for item in matches.as_array().context("invalid element list")? {
            let id = item[ELEMENT_REFERENCE]
                .as_str()
                .context("missing WebDriver reference")?;
            let element_path = format!("{session_path}/element/{}", Self::identifier(id)?);
            if self.request("GET", &format!("{element_path}/displayed"), None)? != true {
                continue;
            }
            let role = self.request("GET", &format!("{element_path}/computedrole"), None)?;
            let name = self.request("GET", &format!("{element_path}/computedlabel"), None)?;
            elements.push(json!({"id": id, "role": role, "name": name}));
            if elements.len() == usize::from(limit) {
                break;
            }
        }
        Ok(Value::Array(elements))
    }

    fn identifier(id: &str) -> Result<&str> {
        let has_valid_length = (1..=256).contains(&id.len());
        let has_valid_characters = id
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_'));
        ensure!(
            has_valid_length && has_valid_characters,
            "invalid WebDriver identifier"
        );
        Ok(id)
    }

    fn destination(input: &str) -> Result<url::Url> {
        let url = url::Url::parse(input)?;
        let is_web_url = matches!(url.scheme(), "http" | "https");
        let is_blank = url.as_str() == "about:blank";
        ensure!(is_web_url || is_blank, "expected HTTP(S) or about:blank");
        Ok(url)
    }
}

impl BrowserControl {
    pub fn run(self) -> Result<()> {
        let driver = LocalDriver::new(self.port);
        match self.action {
            BrowserAction::Serve { attach } => {
                let mut driver = Command::new("geckodriver");
                driver.args(["--host", "127.0.0.1", "--port", &self.port.to_string()]);
                if let Some(port) = attach {
                    driver.args(["--connect-existing", "--marionette-port", &port.to_string()]);
                }
                Err(driver.exec()).context("could not launch geckodriver")
            }
            BrowserAction::Start { headed: is_headed } => {
                let arguments: &[&str] = if is_headed { &[] } else { &["-headless"] };
                let capabilities = json!({"capabilities":{"alwaysMatch":{"browserName":"firefox","moz:firefoxOptions":{"args":arguments}}}});
                let response = driver.request("POST", "/session", Some(capabilities))?;
                let id = response["sessionId"]
                    .as_str()
                    .context("session ID missing")?;
                println!("{}", LocalDriver::identifier(id)?);
                Ok(())
            }
            action => {
                let session_id = self
                    .session
                    .as_deref()
                    .context("set WAYHANDS_SESSION or pass --session before the action")?;
                let path = format!("/session/{}", LocalDriver::identifier(session_id)?);
                Self::session_action(driver, &path, action)
            }
        }
    }

    fn session_action(driver: LocalDriver, path: &str, action: BrowserAction) -> Result<()> {
        let element_path = |id: &str, command: &str| -> Result<String> {
            Ok(format!(
                "{path}/element/{}/{command}",
                LocalDriver::identifier(id)?
            ))
        };

        let value = match action {
            BrowserAction::Open { url } => {
                let target = LocalDriver::destination(&url)?;
                driver.request(
                    "POST",
                    &format!("{path}/url"),
                    Some(json!({"url":target.as_str()})),
                )?
            }
            BrowserAction::Tabs => {
                driver.request("GET", &format!("{path}/window/handles"), None)?
            }
            BrowserAction::NewTab => {
                let created = driver.request(
                    "POST",
                    &format!("{path}/window/new"),
                    Some(json!({"type":"tab"})),
                )?;
                let handle = created["handle"].as_str().context("tab handle missing")?;
                driver.request(
                    "POST",
                    &format!("{path}/window"),
                    Some(json!({"handle":handle})),
                )?;
                created
            }
            BrowserAction::SwitchTab { handle } => driver.request(
                "POST",
                &format!("{path}/window"),
                Some(json!({"handle":handle})),
            )?,
            BrowserAction::Inspect { selector, limit } => driver.inspect(path, &selector, limit)?,
            BrowserAction::Read { element } => {
                driver.request("GET", &element_path(&element, "text")?, None)?
            }
            BrowserAction::Click { element } => {
                driver.request("POST", &element_path(&element, "click")?, Some(json!({})))?
            }
            BrowserAction::Type { element } => {
                let mut text = String::new();
                io::stdin().read_to_string(&mut text)?;
                driver.request(
                    "POST",
                    &element_path(&element, "value")?,
                    Some(json!({"text":text})),
                )?
            }
            BrowserAction::Capture { output } => {
                let encoded = driver.request("GET", &format!("{path}/screenshot"), None)?;
                let bytes = STANDARD.decode(encoded.as_str().context("invalid screenshot")?)?;
                return OutputImage::write(&output, |file| Ok(file.write_all(&bytes)?));
            }
            BrowserAction::End => driver.request("DELETE", path, None)?,
            BrowserAction::Start { .. } | BrowserAction::Serve { .. } => {
                bail!("expected a session action")
            }
        };
        if !value.is_null() {
            println!("{}", serde_json::to_string_pretty(&value)?);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/browser_session_test.rs"]
mod tests;
