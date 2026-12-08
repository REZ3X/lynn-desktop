use std::io::{BufRead, Read, Write};

use serde_json::{json, Value};

use crate::chrome_research::ChromeResearch;
use crate::entertainment::{self, Operation, Outcome, PendingChoice, Request};

const PROTOCOL: &str = "2025-11-25";
const MAX_MESSAGE: usize = 64 * 1024;

pub fn serve(research: Option<ChromeResearch>) -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    serve_stdio(stdin.lock(), stdout.lock(), research.as_ref())
}

fn serve_stdio(
    mut input: impl BufRead,
    mut output: impl Write,
    research: Option<&ChromeResearch>,
) -> std::io::Result<()> {
    let pending = PendingChoice::default();
    let mut frame = Vec::new();
    loop {
        frame.clear();
        let count = (&mut input)
            .take((MAX_MESSAGE + 1) as u64)
            .read_until(b'\n', &mut frame)?;
        if count == 0 {
            return Ok(());
        }
        let response = if count > MAX_MESSAGE {
            if frame.last() != Some(&b'\n') {
                input.skip_until(b'\n')?;
            }
            Some(error(Value::Null, -32600, "The MCP message exceeds 64 KB."))
        } else {
            match serde_json::from_slice::<Value>(&frame) {
                Ok(message) => dispatch(&message, &pending, research),
                Err(_) => Some(error(Value::Null, -32700, "Invalid JSON.")),
            }
        };
        if let Some(response) = response {
            serde_json::to_writer(&mut output, &response)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
}

fn error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn dispatch(
    message: &Value,
    pending: &PendingChoice,
    research: Option<&ChromeResearch>,
) -> Option<Value> {
    let id = message.get("id").cloned().unwrap_or(Value::Null);
    if message["jsonrpc"] != "2.0" || !message["method"].is_string() {
        return Some(error(id, -32600, "Invalid JSON-RPC request."));
    }
    if message.get("id").is_none() {
        return None;
    }
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => {
            let asked = message["params"]["protocolVersion"].as_str();
            let version = match asked {
                Some(v @ ("2025-03-26" | "2025-06-18" | PROTOCOL)) => v,
                _ => PROTOCOL,
            };
            json!({"protocolVersion":version,"capabilities":{"tools":{"listChanged":false}},
                "serverInfo":{"name":"lynn-entertainment","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": [
            {"name":"media","description":"Identify or control Windows playback sessions. When several match, use select_candidate after the user chooses.",
             "inputSchema":{"type":"object","properties":{"action":{"type":"string","enum":["identify","pause","resume","toggle","next","previous"]},"target":{"type":"string"}},"required":["action"],"additionalProperties":false}},
            {"name":"browser_tab","description":"Find tabs in already open browsers through Windows accessibility, or select a tab by its title.",
             "inputSchema":{"type":"object","properties":{"action":{"type":"string","enum":["find","focus"]},"target":{"type":"string"}},"required":["action"],"additionalProperties":false}},
            {"name":"select_candidate","description":"Confirm a candidate from a previous ambiguous result using the number the user chose.",
             "inputSchema":{"type":"object","properties":{"number":{"type":"integer","minimum":1,"maximum":8}},"required":["number"],"additionalProperties":false}}
        ]}),
        "tools/call" => call(&message["params"], pending, research),
        _ => return Some(error(id, -32601, "Unknown MCP method.")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn call(params: &Value, pending: &PendingChoice, research: Option<&ChromeResearch>) -> Value {
    let name = params["name"].as_str().unwrap_or_default();
    let args = &params["arguments"];
    let Some(fields) = args.as_object() else {
        return reply("Supply the tool arguments as an object.", true);
    };
    let valid_args = match name {
        "select_candidate" => {
            fields.len() == 1
                && args["number"]
                    .as_u64()
                    .is_some_and(|number| (1..=8).contains(&number))
        }
        "media" | "browser_tab" => {
            args["action"].is_string()
                && fields
                    .iter()
                    .all(|(key, value)| key == "action" || (key == "target" && value.is_string()))
        }
        _ => false,
    };
    if !valid_args {
        return reply("The tool arguments are invalid.", true);
    }

    let target = args["target"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    if target.chars().count() > 120 || target.chars().any(char::is_control) {
        return reply("Use a shorter target name.", true);
    }
    let outcome = if name == "select_candidate" {
        let Some(choice) = pending.get("stdio") else {
            return reply(
                "There’s no current choice. List the matching targets again.",
                true,
            );
        };
        let candidate = args["number"]
            .as_u64()
            .and_then(|number| number.checked_sub(1))
            .and_then(|index| choice.candidates.get(index as usize));
        let Some(candidate) = candidate else {
            return reply("Choose one of the numbered targets.", true);
        };
        pending.set("stdio", None);
        match research.filter(|_| choice.request.operation.uses_tabs()) {
            Some(chrome) => chrome.perform(&choice.request, candidate),
            None => entertainment::perform(&choice.request, candidate),
        }
    } else {
        let operation =
            match (name, args["action"].as_str().unwrap_or_default()) {
                ("media", "identify") => Operation::NowPlaying,
                ("media", "pause") => Operation::Pause,
                ("media", "resume") => Operation::Resume,
                ("media", "toggle") => Operation::Toggle,
                ("media", "next") => Operation::Next,
                ("media", "previous") => Operation::Previous,
                ("browser_tab", "find") => Operation::ListTabs,
                ("browser_tab", "focus") if !target.is_empty() => Operation::FocusTab,
                _ => return reply(
                    "Choose a supported media or tab action. A tab focus also requires a target.",
                    true,
                ),
            };
        pending.set("stdio", None);
        let request = Request { operation, target };
        match research.filter(|_| operation.uses_tabs()) {
            Some(chrome) => chrome.run(request),
            None => entertainment::run(request),
        }
    };
    let text = outcome.text();
    if let Outcome::Clarify(choice) = outcome {
        pending.set("stdio", Some(choice));
        let mut result = reply(&text, false);
        result["structuredContent"] = json!({"needsClarification":true});
        return result;
    }
    reply(&text, false)
}

fn reply(text: &str, is_error: bool) -> Value {
    json!({"content":[{"type":"text","text":text}],"isError":is_error})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advertises_local_tools_and_rejects_unknown_arguments() {
        let mut result = Vec::new();
        let requests = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\"}}\n",
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"browser_tab\",\"arguments\":{\"action\":\"focus\"}}}\n"
        );
        serve_stdio(requests.as_bytes(), &mut result, None).unwrap();
        let values: Vec<Value> = String::from_utf8(result)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(values.len(), 3);
        assert_eq!(values[0]["result"]["protocolVersion"], PROTOCOL);
        assert_eq!(values[1]["result"]["tools"][2]["name"], "select_candidate");
        assert_eq!(values[2]["result"]["isError"], true);
    }
}
