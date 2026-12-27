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
            let label = format!("Send arguments to {name} on {}", tool.configuration.label);
            let detail = serde_json::to_string_pretty(&arguments)
                .map_err(|_| "Lynn could not display the connector arguments.")?;
            if !controller.approve_detail(run, label, detail, &authorized, save)? || !authorized() {
                return Ok(Observation::denied("The connector call was not approved."));
            }
            let mut client = tool.configuration.open(&authorized)?;
            let fresh = discover(&mut client, &authorized)?;
            let matches = fresh.iter().any(|item| item == &tool.capability);
            access.update_tools(&tool, fresh)?;
            if !matches {
                return Err(
                    "The connector changed this tool. Review its new schema before asking again."
                        .into(),
                );
            }
            mark_dispatched(run, save)?;
            let response = client.request_while(
                "tools/call",
                json!({"name":name,"arguments":arguments}),
                &authorized,
            )?;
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
