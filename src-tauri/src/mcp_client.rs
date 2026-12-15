use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const MAX_LINE: u64 = 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(35);

pub struct Client {
    name: &'static str,
    child: Child,
    input: Option<ChildStdin>,
    output: Receiver<Value>,
    next_id: u64,
}

impl Client {
    pub fn start(
        command: &mut Command,
        name: &'static str,
        client_name: &str,
        expected_server: Option<(&str, &str)>,
    ) -> Result<Self, String> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| format!("I couldn’t start {name}."))?;
        let input = child.stdin.take();
        let mut reader = BufReader::new(child.stdout.take().expect("piped MCP stdout"));
        let (sender, output) = mpsc::sync_channel(16);
        std::thread::spawn(move || {
            let mut line = Vec::new();
            loop {
                line.clear();
                match (&mut reader)
                    .take(MAX_LINE + 1)
                    .read_until(b'\n', &mut line)
                {
                    Ok(n) if n > 0 && n as u64 <= MAX_LINE => {}
                    _ => break,
                }
                let Ok(frame) = serde_json::from_slice(&line) else {
                    break;
                };
                if sender.send(frame).is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            name,
            child,
            input,
            output,
            next_id: 1,
        };
        let capabilities = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name":client_name,"version":env!("CARGO_PKG_VERSION")}
            }),
        )?;
        if !matches!(
            capabilities["protocolVersion"].as_str(),
            Some("2025-06-18" | "2025-03-26" | "2025-11-25")
        ) || !capabilities["capabilities"]["tools"].is_object()
        {
            return Err(format!("{name} returned an unsupported connection."));
        }
        if let Some((server, version)) = expected_server {
            if capabilities["serverInfo"]["name"] != server
                || capabilities["serverInfo"]["version"] != version
            {
                return Err(format!("Lynn’s native app pilot uses {name} {version}."));
            }
        }
        client.write(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        Ok(client)
    }

    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.write(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))?;
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .ok_or_else(|| format!("{} timed out.", self.name))?;
            let frame = self
                .output
                .recv_timeout(remaining)
                .map_err(|error| match error {
                    mpsc::RecvTimeoutError::Timeout => format!("{} timed out.", self.name),
                    mpsc::RecvTimeoutError::Disconnected => {
                        format!("The {} connection closed.", self.name)
                    }
                })?;
            if frame["id"] != id {
                continue;
            }
            return frame
                .get("result")
                .cloned()
                .ok_or_else(|| format!("{} couldn’t complete the request.", self.name));
        }
    }

    fn write(&mut self, value: &Value) -> Result<(), String> {
        let input = self.input.as_mut().expect("open MCP stdin");
        writeln!(input, "{value}")
            .and_then(|_| input.flush())
            .map_err(|_| format!("The {} connection closed.", self.name))
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // Give the server a chance to release its session on EOF.
        drop(self.input.take());
        let deadline = Instant::now() + Duration::from_secs(2);
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
