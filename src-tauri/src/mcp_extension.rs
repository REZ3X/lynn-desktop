use crate::mcp_client::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Command;

const MAX_TOOLS: usize = 64;
const MAX_PAGES: usize = 8;
const MAX_SCHEMA: usize = 8 * 1024;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Configuration {
    pub label: String,
    pub executable: PathBuf,
    pub arguments: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capability {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

impl Configuration {
    pub fn validated(mut self) -> Result<Self, String> {
        self.label = self.label.trim().to_string();
        if self.label.is_empty()
            || self.label.chars().count() > 64
            || self.label.chars().any(char::is_control)
            || self.arguments.len() > 32
            || self
                .arguments
                .iter()
                .any(|argument| argument.len() > 1024 || argument.contains('\0'))
            || !self.executable.is_absolute()
        {
            return Err(
                "Enter a connector name, an absolute executable path and up to 32 arguments."
                    .into(),
            );
        }
        self.executable = self
            .executable
            .canonicalize()
            .map_err(|_| "Lynn could not find the selected connector executable.")?;
        if !self.executable.is_file()
            || cfg!(windows)
                && !self
                    .executable
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return Err("Choose a local executable file.".into());
        }
        Ok(self)
    }

    pub fn open(&self, allowed: &dyn Fn() -> bool) -> Result<Client, String> {
        if self.clone().validated()?.executable != self.executable {
            return Err(
                "The connector executable path changed. Remove it and add it again.".into(),
            );
        }
        let mut command = Command::new(&self.executable);
        command.args(&self.arguments).env_clear();
        if let Some(directory) = self.executable.parent() {
            command.current_dir(directory);
        }
        #[cfg(windows)]
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
        Client::start_while(&mut command, &self.label, "lynn-extension", None, allowed)
    }
}

pub fn discover(
    client: &mut Client,
    allowed: &dyn Fn() -> bool,
) -> Result<Vec<Capability>, String> {
    let mut cursor = None::<String>;
    let mut cursors = HashSet::new();
    let mut names = HashSet::new();
    let mut capabilities = Vec::new();
    for _ in 0..MAX_PAGES {
        let params = cursor
            .as_ref()
            .map_or_else(|| json!({}), |cursor| json!({"cursor":cursor}));
        let page = client.request_while("tools/list", params, allowed)?;
        let tools = page["tools"]
            .as_array()
            .ok_or("The connector sent an invalid tool list.")?;
        if capabilities.len() + tools.len() > MAX_TOOLS {
            return Err("The connector listed too many tools.".into());
        }
        for tool in tools {
            let capability = parse_capability(tool)?;
            if !names.insert(capability.name.clone()) {
                return Err("The connector listed the same tool twice.".into());
            }
            capabilities.push(capability);
        }
        match page.get("nextCursor") {
            None | Some(Value::Null) => return Ok(capabilities),
            Some(Value::String(next))
                if !next.is_empty() && next.len() <= 512 && cursors.insert(next.clone()) =>
            {
                cursor = Some(next.clone());
            }
            _ => return Err("The connector sent an invalid tool-list cursor.".into()),
        }
    }
    Err("The connector tool list exceeded the page limit.".into())
}

fn parse_capability(tool: &Value) -> Result<Capability, String> {
    let name = tool["name"]
        .as_str()
        .filter(|name| {
            !name.is_empty()
                && name.len() <= 128
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        })
        .ok_or("The connector sent an invalid tool name.")?;
    let schema = &tool["inputSchema"];
    if !schema.is_object()
        || schema["type"] != "object"
        || schema.to_string().len() > MAX_SCHEMA
        || !bounded_schema(schema, 0)
    {
        return Err(format!(
            "Connector tool {name} has an unsupported input schema."
        ));
    }
    jsonschema::validator_for(schema)
        .map_err(|_| format!("Connector tool {name} has an invalid input schema."))?;
    let description = match tool.get("description") {
        None => String::new(),
        Some(Value::String(text)) => text.chars().take(600).collect(),
        _ => return Err(format!("Connector tool {name} has an invalid description.")),
    };
    Ok(Capability {
        name: name.into(),
        description,
        input_schema: schema.clone(),
    })
}

fn bounded_schema(value: &Value, depth: usize) -> bool {
    if depth > 12 {
        return false;
    }
    match value {
        Value::Object(fields) => fields.iter().all(|(key, child)| {
            !matches!(key.as_str(), "$ref" | "$dynamicRef" | "$recursiveRef")
                && bounded_schema(child, depth + 1)
        }),
        Value::Array(items) => items.iter().all(|item| bounded_schema(item, depth + 1)),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_an_object_input_schema_and_rejects_external_references_and_invalid_names() {
        let tool = json!({"name":"format_text","inputSchema":{
            "type":"object","properties":{"text":{"type":"string"}},"required":["text"]
        }});
        assert_eq!(parse_capability(&tool).unwrap().name, "format_text");
        let mut invalid = tool.clone();
        invalid["inputSchema"]["properties"]["text"] = json!({"$ref":"https://example.org/schema"});
        assert!(parse_capability(&invalid).is_err());
        invalid = tool;
        invalid["name"] = json!("path/to/tool");
        assert!(parse_capability(&invalid).is_err());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn discovers_paginated_tools_and_cancels_an_in_flight_request() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};

        let fixture = r#"
import json, sys, time
for line in sys.stdin:
    request = json.loads(line)
    if "id" not in request:
        continue
    method = request["method"]
    params = request["params"]
    if method == "initialize":
        result = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}}
    elif method == "tools/list":
        cursor = params.get("cursor")
        tool = {"name": "second" if cursor == "more" else "first",
                "inputSchema": {"type": "object"}}
        result = {"tools": [tool]}
        if not cursor:
            result["nextCursor"] = "more"
    elif params["name"] == "first":
        result = {"content": [{"type": "text", "text": "observed"}]}
    else:
        time.sleep(15)
        result = {"content": []}
    print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}), flush=True)
"#;
        let config = Configuration {
            label: "Fixture".into(),
            executable: "/usr/bin/python3".into(),
            arguments: vec!["-u".into(), "-c".into(), fixture.into()],
        }
        .validated()
        .unwrap();
        let mut client = config.open(&|| true).unwrap();
        let tools = discover(&mut client, &|| true).unwrap();
        assert_eq!(
            tools
                .iter()
                .map(|tool| tool.name.as_str())
                .collect::<Vec<_>>(),
            ["first", "second"]
        );
        let result = client
            .request_while(
                "tools/call",
                json!({"name":"first","arguments":{}}),
                &|| true,
            )
            .unwrap();
        assert_eq!(result["content"][0]["text"], "observed");

        let started = Instant::now();
        let cancelled = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                cancelled.store(true, Ordering::Release);
            });
            let result = client.request_while(
                "tools/call",
                json!({"name":"second","arguments":{}}),
                &|| !cancelled.load(Ordering::Acquire),
            );
            assert_eq!(result.unwrap_err(), "The MCP request was cancelled.");
        });
        assert!(started.elapsed() < Duration::from_secs(3));
    }
}
