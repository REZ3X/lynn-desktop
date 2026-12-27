use crate::agent_controller::Controller;
use crate::agent_runtime::{Action, Effect, Observation, Run};
use crate::mcp_extension::discover;
use crate::task_access::{Access, ConnectedTool, FolderGrant};
use serde_json::{json, Value};

pub fn perform(
    access: &Access,
    controller: &Controller,
    action: &Action,
    run: &mut Run,
    allowed: &impl Fn() -> bool,
    save: &mut dyn FnMut(&Run) -> Result<(), String>,
) -> Observation {
    let result = dispatch(access, controller, action, run, allowed, save);
    result.unwrap_or_else(|error| {
        if action.changes_state() && run.records.last().is_some_and(|record| record.dispatched) {
            Observation::unverified(error)
        } else {
            Observation::failed(error)
        }
    })
}

fn dispatch(
    access: &Access,
    controller: &Controller,
    action: &Action,
    run: &mut Run,
    allowed: &impl Fn() -> bool,
    save: &mut dyn FnMut(&Run) -> Result<(), String>,
) -> Result<Observation, String> {
    match action {
        Action::TaskAccess => {
            let connectors = access
                .connected()?
                .into_iter()
                .map(|entry| json!({"id":entry.id,"label":entry.configuration.label}))
                .collect::<Vec<_>>();
            let folders = access.folders()?.into_iter().map(|grant| {
                json!({"id":grant.info.id,"label":grant.info.label,"writable":grant.info.writable})
            }).collect::<Vec<_>>();
            Ok(observed(
                "Listed available task access.",
                json!({"connectors":connectors,"folders":folders}),
            ))
        }
        Action::ConnectorTools { connector, offset } => {
            let tools = access
                .tools()?
                .into_iter()
                .filter(|tool| tool.id == *connector)
                .collect::<Vec<_>>();
            let page_len = 8;
            let page = tools.iter().skip(*offset).take(page_len).map(|tool| {
                json!({"name":tool.capability.name,"description":tool.capability.description})
            }).collect::<Vec<_>>();
            let next = (*offset + page_len < tools.len()).then_some(*offset + page_len);
            Ok(observed(
                "Listed the connector’s tools.",
                json!({"tools":page,"nextOffset":next}),
            ))
        }
        Action::ConnectorSchema { connector, name } => {
            let tool = find_tool(access, connector, name)?;
            Ok(observed(
                "Read the connector tool schema.",
                tool.capability.input_schema,
            ))
        }
        Action::CallConnector {
            connector,
            name,
            arguments_json,
        } => {
            let tool = find_tool(access, connector, name)?;
            let arguments = serde_json::from_str::<Value>(arguments_json)
                .map_err(|_| "Supply a JSON object for the connector arguments.")?;
            let schema = jsonschema::validator_for(&tool.capability.input_schema)
                .map_err(|_| "This connector tool has an invalid schema.")?;
            if !arguments.is_object() || !schema.is_valid(&arguments) {
                return Err("The connector arguments do not match its input schema.".into());
            }
            let authorized = || allowed() && tool.active();
            let label = format!(
                "Send arguments to {name} on {} and share its result with the selected AI",
                tool.configuration.label
            );
            let detail = serde_json::to_string_pretty(&arguments)
                .map_err(|_| "Lynn could not display the connector arguments.")?;
            if !controller.approve_detail(run, label, detail, &authorized, save)? || !authorized() {
                return Ok(Observation::denied("The connector call was not approved."));
            }
            let transport_failed = |error: String| {
                if authorized() {
                    access.invalidate_tool(&tool);
                    format!("{error} Reconnect the server in Task access.")
                } else {
                    error
                }
            };
            let mut client = tool
                .configuration
                .open(&authorized)
                .map_err(&transport_failed)?;
            let fresh = discover(&mut client, &authorized).map_err(&transport_failed)?;
            let matches = fresh.iter().any(|item| item == &tool.capability);
            access.update_tools(&tool, fresh)?;
            if !matches {
                return Err(
                    "The connector changed this tool. Review its new schema before asking again."
                        .into(),
                );
            }
            mark_dispatched(run, save)?;
            let response = client
                .request_while(
                    "tools/call",
                    json!({"name":name,"arguments":arguments}),
                    &authorized,
                )
                .map_err(&transport_failed)?;
            if response["isError"] == true {
                return Ok(Observation::unverified(
                    "The connector reported an error after the tool was called.",
                ));
            }
            let content = response["content"]
                .as_array()
                .ok_or("The connector returned an invalid tool result.")?;
            let text = content
                .iter()
                .filter(|item| item["type"] == "text")
                .filter_map(|item| item.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>();
            Ok(observed(
                "Received a result from the connector.",
                json!({
                    "text":text, "structuredContent":response.get("structuredContent")
                }),
            ))
        }
        Action::ListFiles { folder, path } => {
            let grant = find_folder(access, folder)?;
            let authorized = || allowed() && grant.active();
            let label = format!(
                "List {} and send the entry names to the selected AI",
                target(&grant, path)
            );
            if !controller.approve(run, label, &authorized, save)? || !authorized() {
                return Ok(Observation::denied("Listing the folder was not approved."));
            }
            let listing = grant.folder.list(path).map_err(file_error)?;
            if !authorized() {
                return Ok(Observation::denied("Folder access ended."));
            }
            let data = serde_json::to_value(listing)
                .map_err(|_| "Lynn could not read the folder listing.")?;
            Ok(observed("Listed entries in the approved folder.", data))
        }
        Action::ReadFile { folder, path } => {
            let grant = find_folder(access, folder)?;
            let authorized = || allowed() && grant.active();
            let label = format!(
                "Read {} and send its contents to the selected AI",
                target(&grant, path)
            );
            if !controller.approve(run, label, &authorized, save)? || !authorized() {
                return Ok(Observation::denied("Reading the file was not approved."));
            }
            let text = grant.folder.read(path).map_err(file_error)?;
            if !authorized() {
                return Ok(Observation::denied("Folder access ended."));
            }
            Ok(observed(
                "Read the approved document.",
                json!({"text":text}),
            ))
        }
        Action::WriteFile {
            folder,
            path,
            text,
            replace,
        } => {
            let grant = find_folder(access, folder)?;
            if !grant.info.writable {
                return Ok(Observation::denied("This folder has read-only access."));
            }
            let authorized = || allowed() && grant.active();
            let before = if *replace {
                Some(grant.folder.read(path).map_err(file_error)?)
            } else {
                None
            };
            let effect = if *replace {
                "Replace the existing text in"
            } else {
                "Create a text document at"
            };
            let label = format!("{effect} {}", target(&grant, path));
            if !controller.approve_detail(run, label, text.clone(), &authorized, save)?
                || !authorized()
            {
                return Ok(Observation::denied("Writing the file was not approved."));
            }
            if let Some(before) = before {
                if grant.folder.read(path).map_err(file_error)? != before {
                    return Err("The existing document changed while Lynn waited. Review it before replacing it.".into());
                }
            }
            mark_dispatched(run, save)?;
            if grant
                .folder
                .write(path, text, *replace, &authorized)
                .map_err(file_error)?
            {
                Ok(Observation::verified(format!("Wrote and verified {path}.")))
            } else {
                Ok(Observation::unverified(format!(
                    "Wrote {path}, but could not verify its contents."
                )))
            }
        }
        _ => Err("Invalid task access action.".into()),
    }
}

fn mark_dispatched(
    run: &mut Run,
    save: &mut dyn FnMut(&Run) -> Result<(), String>,
) -> Result<(), String> {
    run.records
        .last_mut()
        .ok_or("Task action is missing its journal claim.")?
        .dispatched = true;
    save(run)
}

fn find_tool(access: &Access, connector: &str, name: &str) -> Result<ConnectedTool, String> {
    access
        .tools()?
        .into_iter()
        .find(|tool| tool.id == connector && tool.capability.name == name)
        .ok_or_else(|| {
            "The connector tool is unavailable. Check its connection and tool list.".into()
        })
}

fn find_folder(access: &Access, id: &str) -> Result<FolderGrant, String> {
    access
        .folders()?
        .into_iter()
        .find(|grant| grant.info.id == id)
        .ok_or_else(|| "This folder is no longer approved.".into())
}

fn target(grant: &FolderGrant, relative: &str) -> String {
    if relative.is_empty() {
        return format!("“{}”", grant.info.path.display());
    }
    format!("“{}” inside “{}”", relative, grant.info.path.display())
}

fn file_error(error: std::io::Error) -> String {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::NotFound => "Lynn could not find that file or folder.".into(),
        ErrorKind::AlreadyExists => "A document already exists at that path.".into(),
        ErrorKind::InvalidInput if error.raw_os_error().is_none() => error.to_string(),
        ErrorKind::Interrupted => "Folder access ended before the write.".into(),
        _ => "The filesystem refused this operation within the approved folder.".into(),
    }
}

fn observed(summary: &str, data: Value) -> Observation {
    Observation {
        effect: Effect::Verified,
        summary: summary.into(),
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_runtime::{self, Call, ModelStep, Registry, Status, Tool};
    use crate::mcp_extension::Configuration;

    #[cfg(target_os = "linux")]
    #[test]
    fn refuses_to_call_a_tool_after_its_schema_has_changed() {
        let root = tempfile::tempdir().unwrap();
        let revision = root.path().join("revision");
        let touched = root.path().join("called");
        let script = root.path().join("fixture.py");
        std::fs::write(&revision, "string").unwrap();
        std::fs::write(
            &script,
            r#"
import json, pathlib, sys
revision, touched = map(pathlib.Path, sys.argv[1:])
for line in sys.stdin:
    request = json.loads(line)
    if "id" not in request:
        continue
    method = request["method"]
    if method == "initialize":
        result = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}}
    elif method == "tools/list":
        result = {"tools": [{"name": "fixture", "inputSchema": {
            "type": "object", "properties": {"value": {"type": revision.read_text()}},
            "required": ["value"]
        }}]}
    else:
        touched.write_text("called")
        result = {"content": []}
    print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}), flush=True)
"#,
        )
        .unwrap();
        let access = Access::load(root.path().join("settings.json")).unwrap();
        let id = access
            .add(Configuration {
                label: "Changing fixture".into(),
                executable: "/usr/bin/python3".into(),
                arguments: [script, revision.clone(), touched.clone()]
                    .into_iter()
                    .map(|path| path.to_str().unwrap().into())
                    .collect(),
            })
            .unwrap();
        access.connect(&id).unwrap();
        let controller = Controller::default();
        let mut run = Run::new(1, "Use the fixture".into());
        let _lease = controller.begin("extension-fixture", &run).unwrap();
        let action = Action::CallConnector {
            connector: id,
            name: "fixture".into(),
            arguments_json: json!({"value":"original"}).to_string(),
        };
        let run_id = run.id.clone();
        let result = dispatch(
            &access,
            &controller,
            &action,
            &mut run,
            &|| controller.allowed(&run_id),
            &mut |state| {
                controller.publish(state)?;
                if let Some(approval) = &state.approval {
                    std::fs::write(&revision, "integer").unwrap();
                    controller.decide("extension-fixture", &state.id, &approval.id, true)?;
                }
                Ok(())
            },
        );
        assert!(result.unwrap_err().contains("changed this tool"));
        assert!(!touched.exists());
        assert_eq!(
            access.tools().unwrap()[0].capability.input_schema["properties"]["value"]["type"],
            "integer"
        );
    }

    #[test]
    #[ignore = "requires the independently installed MCP reference server"]
    fn real_task_uses_an_independent_connector_and_verifies_a_document() {
        const NOTE: &str = "Lynn confirmed the independent connector.";
        let root = tempfile::tempdir().unwrap();
        let documents = root.path().join("documents");
        std::fs::create_dir(&documents).unwrap();
        let access = Access::load(root.path().join("connectors.json")).unwrap();
        let cli = std::env::var("LYNN_TEST_EXTENSION_CLI").unwrap();
        let executable =
            std::path::PathBuf::from(std::env::var_os("LYNN_TEST_EXTENSION_NODE").unwrap());
        let fixture_script = root.path().join("formatter.cjs");
        std::fs::write(&fixture_script, r#"
const readline = require('node:readline');
readline.createInterface({ input: process.stdin }).on('line', line => {
    const request = JSON.parse(line);
    if (!Object.hasOwn(request, 'id')) return;
    let result;
    if (request.method === 'initialize') {
      result = { protocolVersion: '2025-06-18', capabilities: { tools: {} } };
    } else if (request.method === 'tools/list') {
      result = { tools: [{ name: 'format_note', inputSchema: {
        type: 'object', properties: { note: { type: 'string' } }, required: ['note']
      } }] };
    } else {
      result = { content: [{ type: 'text', text: '# Task note\n\n' + request.params.arguments.note }] };
    }
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: request.id, result }) + '\n');
});
"#).unwrap();
        let connector = access
            .add(Configuration {
                label: "MCP reference server".into(),
                executable: executable.clone(),
                arguments: vec![cli],
            })
            .unwrap();
        access.connect(&connector).unwrap();
        let formatter = access
            .add(Configuration {
                label: "Formatting fixture".into(),
                executable,
                arguments: vec![fixture_script.to_str().unwrap().into()],
            })
            .unwrap();
        access.connect(&formatter).unwrap();
        let expected = format!("# Task note\n\nEcho: {NOTE}");
        access.grant_folder(&documents, true).unwrap();
        let folder = access.folders().unwrap()[0].info.id.clone();
        let registry = Registry::new([
            Tool::TaskAccess,
            Tool::ConnectorTools,
            Tool::ConnectorSchema,
            Tool::CallConnector,
            Tool::ListFiles,
            Tool::ReadFile,
            Tool::WriteFile,
        ]);
        let controller = Controller::default();
        let mut run = Run::new(
            1,
            "Ask the connector to echo my note and save it as a document".into(),
        );
        let _lease = controller.begin("extension-fixture", &run).unwrap();
        let id = run.id.clone();
        let mut calls = 0;
        let mut approvals = Vec::new();
        agent_runtime::execute(
            &mut run,
            &registry,
            || controller.allowed(&id),
            |state, previous| {
                calls += 1;
                let (name, arguments) = match calls {
                    1 => ("plan", json!({"steps":[
                        {"description":"Obtain the note", "expected_result":"The connector returns the note", "after":[]},
                        {"description":"Save the note", "expected_result":"The saved document contains the note", "after":["Obtain the note"]}
                    ],"reason":"Get the requested note and verify the saved copy"})),
                    2 => ("task_access", json!({})),
                    3 => {
                        let data = &previous.unwrap().result.data;
                        assert_eq!(data["connectors"][0]["id"], connector);
                        assert_eq!(data["connectors"][1]["id"], formatter);
                        assert_eq!(data["folders"][0]["id"], folder);
                        ("connector_tools", json!({"connector":connector,"offset":0}))
                    }
                    4 => {
                        let data = &previous.unwrap().result.data;
                        assert!(data["tools"].as_array().unwrap().iter().any(|tool| tool["name"] == "echo"));
                        ("connector_schema", json!({"connector":connector,"name":"echo"}))
                    }
                    5 => {
                        assert_eq!(previous.unwrap().result.data["properties"]["message"]["type"], "string");
                        ("call_connector", json!({"connector":connector,"name":"echo","arguments_json":json!({"message":NOTE}).to_string()}))
                    }
                    6 => {
                        let previous = previous.unwrap();
                        assert_eq!(previous.result.effect, Effect::Verified, "{}", previous.result.summary);
                        assert!(previous.result.data["text"][0].as_str().unwrap().ends_with(NOTE));
                        ("connector_tools", json!({"connector":formatter,"offset":0}))
                    }
                    7 => {
                        assert_eq!(previous.unwrap().result.data["tools"][0]["name"], "format_note");
                        ("connector_schema", json!({"connector":formatter,"name":"format_note"}))
                    }
                    8 => {
                        assert_eq!(previous.unwrap().result.data["properties"]["note"]["type"], "string");
                        let echoed = &state.records.iter().find(|record| record.tool == "call_connector")
                            .unwrap().observation.as_ref().unwrap().data["text"][0];
                        ("call_connector", json!({"connector":formatter,"name":"format_note",
                            "arguments_json":json!({"note":echoed}).to_string()}))
                    }
                    9 => {
                        let previous = previous.unwrap();
                        assert_eq!(previous.result.data["text"][0], expected);
                        ("complete_step", json!({"step":1,"evidence":previous.record_id}))
                    }
                    10 => {
                        let formatted = &state.records.iter().rev().find(|record| record.tool == "call_connector")
                            .unwrap().observation.as_ref().unwrap().data["text"][0];
                        ("write_file", json!({"folder":folder,"path":"connector-note.md","text":formatted,"replace":false}))
                    }
                    11 => {
                        let previous = previous.unwrap();
                        assert_eq!(previous.result.effect, Effect::Verified, "{}", previous.result.summary);
                        ("read_file", json!({"folder":folder,"path":"connector-note.md"}))
                    }
                    12 => {
                        let previous = previous.unwrap();
                        assert_eq!(previous.result.data["text"], expected);
                        ("complete_step", json!({"step":2,"evidence":previous.record_id}))
                    }
                    _ => ("finish", json!({"summary":"The requested note was saved and verified.", "status":"completed"})),
                };
                Ok(ModelStep::Call(Call { id: calls.to_string(), name: name.into(), arguments, wire: Value::Null }))
            },
            |action, run, save| perform(&access, &controller, action, run, &|| controller.allowed(&id), save),
            |state| {
                controller.publish(state)?;
                if let Some(approval) = &state.approval {
                    if !approvals.contains(&approval.id) {
                        if approvals.len() < 3 {
                            assert!(approval.detail.as_deref().is_some_and(|detail| detail.contains(NOTE)));
                        }
                        approvals.push(approval.id.clone());
                        controller.decide("extension-fixture", &state.id, &approval.id, true)?;
                    }
                }
                Ok(())
            },
        ).unwrap();
        assert_eq!(run.status, Status::Succeeded, "{}", run.report());
        assert_eq!(approvals.len(), 4);
        assert_eq!(
            std::fs::read_to_string(documents.join("connector-note.md")).unwrap(),
            expected
        );
        let prior = access.tools().unwrap();
        access.disconnect(&connector, false).unwrap();
        access.disconnect(&formatter, false).unwrap();
        assert!(prior.iter().all(|tool| !tool.active()));
        assert!(access.tools().unwrap().is_empty());
    }
}
