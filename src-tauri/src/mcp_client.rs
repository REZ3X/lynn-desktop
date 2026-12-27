use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

const MAX_LINE: u64 = 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(35);

type WriteRequest = (String, SyncSender<std::io::Result<()>>);

pub struct Client {
    name: String,
    child: Child,
    input: Option<SyncSender<WriteRequest>>,
    output: Receiver<Value>,
    next_id: u64,
    cancellation: Option<Arc<AtomicBool>>,
}

impl Client {
    pub fn start(
        command: &mut Command,
        name: &'static str,
        client_name: &str,
        expected_server: Option<(&str, &str)>,
    ) -> Result<Self, String> {
        Self::start_while(command, name, client_name, expected_server, &|| true)
    }

    pub fn start_while(
        command: &mut Command,
        name: &str,
        client_name: &str,
        expected_server: Option<(&str, &str)>,
        allowed: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        if !allowed() {
            return Err("The connection was cancelled.".into());
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| format!("I couldn’t start {name}."))?;
        let mut stdin = child.stdin.take().expect("piped MCP stdin");
        let (input, writes) = mpsc::sync_channel::<WriteRequest>(1);
        std::thread::spawn(move || {
            while let Ok((line, written)) = writes.recv() {
                let result = writeln!(stdin, "{line}").and_then(|_| stdin.flush());
                let failed = result.is_err();
                let _ = written.send(result);
                if failed {
                    break;
                }
            }
        });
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
            name: name.into(),
            child,
            input: Some(input),
            output,
            next_id: 1,
            cancellation: None,
        };
        let capabilities = client.request_while(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name":client_name,"version":env!("CARGO_PKG_VERSION")}
            }),
            allowed,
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
        client.write(
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            Instant::now() + TIMEOUT,
            allowed,
        )?;
        Ok(client)
    }

    pub fn set_cancellation(&mut self, token: Option<Arc<AtomicBool>>) {
        self.cancellation = token;
    }

    fn cancelled(&self) -> bool {
        self.cancellation
            .as_ref()
            .is_some_and(|token| token.load(Ordering::Acquire))
    }

    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.request_while(method, params, &|| true)
    }

    pub fn request_while(
        &mut self,
        method: &str,
        params: Value,
        allowed: &dyn Fn() -> bool,
    ) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let deadline = Instant::now() + TIMEOUT;
        self.write(
            &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
            deadline,
            allowed,
        )?;
        loop {
            let frame = self.receive(&self.output, deadline, allowed)?;
            if frame["id"] != id {
                continue;
            }
            return frame
                .get("result")
                .cloned()
                .ok_or_else(|| format!("{} couldn’t complete the request.", self.name));
        }
    }

    fn receive<T>(
        &self,
        receiver: &Receiver<T>,
        deadline: Instant,
        allowed: &dyn Fn() -> bool,
    ) -> Result<T, String> {
        loop {
            if self.cancelled() || !allowed() {
                return Err("The MCP request was cancelled.".into());
            }
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .ok_or_else(|| format!("{} timed out.", self.name))?;
            match receiver.recv_timeout(remaining.min(Duration::from_millis(50))) {
                Ok(value) if !self.cancelled() && allowed() => return Ok(value),
                Ok(_) => return Err("The MCP request was cancelled.".into()),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(format!("The {} connection closed.", self.name));
                }
            }
        }
    }

    fn write(
        &self,
        value: &Value,
        deadline: Instant,
        allowed: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        if self.cancelled() || !allowed() {
            return Err("The MCP request was cancelled.".into());
        }
        let (written, result) = mpsc::sync_channel(1);
        let closed = || format!("The {} connection closed.", self.name);
        self.input
            .as_ref()
            .ok_or_else(closed)?
            .try_send((value.to_string(), written))
            .map_err(|_| closed())?;
        self.receive(&result, deadline, allowed)?
            .map_err(|_| closed())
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
