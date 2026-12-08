use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::Duration;

use reqwest::blocking::{Client, Response};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use zeroize::Zeroize;

use crate::credential_store::CredentialStore;
use crate::expression::{Expression, ReplyPrefix};
use crate::harness::{Action, Scope};

pub const MODEL: &str = "gemini-3.1-flash-lite";
const API: &str = "https://generativelanguage.googleapis.com/v1beta/models";

#[derive(Serialize, Deserialize)]
pub struct Profile {
    pub key: String,
    pub active: bool,
    pub account: String,
}

impl Drop for Profile {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

pub fn store(path: &Path) -> Result<CredentialStore, String> {
    CredentialStore::open_named(path, "gemini-connection")
}

fn client() -> Result<Client, String> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|_| "Could not start the Gemini connection.".into())
}

fn check(response: Response) -> Result<Response, String> {
    match response.status().as_u16() {
        200..=299 => Ok(response),
        401 | 403 => {
            Err("Gemini rejected the API key. Check its access in Google AI Studio.".into())
        }
        429 => Err(
            "The Gemini API quota was reached. Try again later or review your API limits.".into(),
        ),
        400 => {
            Err("Gemini rejected the request. Check the key, model access, or attachment.".into())
        }
        _ => Err("Gemini could not complete the request. Try again later.".into()),
    }
}

pub fn validate_key(key: &str) -> Result<(), String> {
    if !(20..=240).contains(&key.len())
        || !key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err("Paste a valid Gemini API key from Google AI Studio.".into());
    }
    let response = client()?
        .get(format!("{API}/{MODEL}"))
        .header("x-goog-api-key", key)
        .send()
        .map_err(|_| "Could not reach Gemini. Check your connection.")?;
    check(response)?;
    Ok(())
}

fn inline_data(url: &str) -> Result<Value, String> {
    let (kind, data) = url
        .strip_prefix("data:")
        .and_then(|body| body.split_once(";base64,"))
        .ok_or("Lynn could not read the attachment for Gemini.")?;
    Ok(json!({"inlineData": {"mimeType": kind, "data": data}}))
}

fn contents(input: &[Value]) -> Result<Vec<Value>, String> {
    input
        .iter()
        .map(|item| {
            let role = if item["role"] == "assistant" {
                "model"
            } else {
                "user"
            };
            let content = &item["content"];
            let parts = if let Some(text) = content.as_str() {
                vec![json!({"text": text})]
            } else {
                content
                    .as_array()
                    .ok_or("Lynn could not format this message for Gemini.")?
                    .iter()
                    .map(|part| match part["type"].as_str() {
                        Some("input_text") => Ok(json!({"text": part["text"]})),
                        Some("input_image") => {
                            inline_data(part["image_url"].as_str().unwrap_or_default())
                        }
                        Some("input_file") => {
                            inline_data(part["file_data"].as_str().unwrap_or_default())
                        }
                        _ => Err("Gemini does not support this attachment.".into()),
                    })
                    .collect::<Result<Vec<_>, String>>()?
            };
            Ok(json!({"role": role, "parts": parts}))
        })
        .collect()
}

fn request(
    key: &str,
    instructions: &str,
    contents: &[Value],
    tool: Option<(Scope, bool)>,
    allowed: &impl Fn() -> bool,
) -> Result<Response, String> {
    let mut body = json!({
        "systemInstruction": {"parts": [{"text": instructions}]},
        "contents": contents,
        "generationConfig": {"maxOutputTokens": 4096}
    });
    if let Some((scope, execute)) = tool {
        let tools = scope.tools();
        let tool = &tools[0]["tools"][0];
        body["tools"] = json!([{"functionDeclarations": [{
            "name": tool["name"],
            "description": tool["description"],
            "parametersJsonSchema": tool["parameters"]
        }]}]);
        body["toolConfig"] = if execute && scope == Scope::AskForView {
            json!({"functionCallingConfig": {"mode": "AUTO"}})
        } else if execute {
            json!({"functionCallingConfig": {"mode": "ANY", "allowedFunctionNames": [tool["name"]]}})
        } else {
            json!({"functionCallingConfig": {"mode": "NONE"}})
        };
    }
    let request = client()?
        .post(format!("{API}/{MODEL}:streamGenerateContent?alt=sse"))
        .header("x-goog-api-key", key)
        .header("Accept", "text/event-stream")
        .json(&body);
    if !allowed() {
        return Err(
            "The AI connection or shared view changed. Send a new message to try again.".into(),
        );
    }
    check(
        request
            .send()
            .map_err(|_| "Could not reach Gemini. Check your connection.")?,
    )
}

fn parse_stream(
    reader: impl BufRead,
    allowed: &impl Fn() -> bool,
    mut text: impl FnMut(&str) -> Result<(), String>,
) -> Result<Vec<Value>, String> {
    let mut call_parts = Vec::new();
    for line in reader.lines() {
        if !allowed() {
            return Err(
                "The AI connection or shared view changed. Send a new message to try again.".into(),
            );
        }
        let line = line.map_err(|_| "The connection to Gemini ended during the reply.")?;
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let event: Value =
            serde_json::from_str(data.trim()).map_err(|_| "Gemini sent an unreadable reply.")?;
        if event.get("error").is_some() || event["promptFeedback"]["blockReason"].is_string() {
            return Err("Gemini could not answer this message.".into());
        }
        let candidate = &event["candidates"][0];
        if let Some(parts) = candidate["content"]["parts"].as_array() {
            for part in parts {
                if part["thought"] == true {
                    continue;
                }
                if let Some(value) = part["text"].as_str() {
                    text(value)?;
                } else if part["functionCall"].is_object() {
                    call_parts.push(part.clone());
                }
            }
        }
        match candidate["finishReason"].as_str() {
            Some("STOP") => return Ok(call_parts),
            Some("MAX_TOKENS") if call_parts.is_empty() => return Ok(call_parts),
            Some(_) => return Err("Gemini ended the reply before it could finish.".into()),
            None => {}
        }
    }
    Err("Gemini ended the stream before the reply completed.".into())
}

pub fn reply(
    key: &str,
    instructions: &str,
    input: &[Value],
    scope: Option<Scope>,
    prompt: &str,
    allowed: impl Fn() -> bool,
    mut delta: impl FnMut(String) -> Result<(), String>,
    execute: impl FnOnce(Action) -> Result<(String, Option<Expression>), String>,
) -> Result<(String, Expression), String> {
    let mut messages = contents(input)?;
    let mut answer = String::new();
    let mut prefix = ReplyPrefix::default();
    let response = request(
        key,
        instructions,
        &messages,
        scope.map(|scope| (scope, true)),
        &allowed,
    )?;
    let calls = parse_stream(BufReader::new(response), &allowed, |text| {
        let text = prefix.read(text);
        if !text.is_empty() {
            answer.push_str(&text);
            if scope.is_none() {
                delta(text)?;
            }
        }
        Ok(())
    })?;

    if let (Some(scope), [part]) = (scope, calls.as_slice()) {
        if !allowed() {
            return Err("The AI connection changed. Send a new message to try again.".into());
        }
        let call = &part["functionCall"];
        let args = call.get("args").cloned().unwrap_or_else(|| json!({}));
        let name = call["name"]
            .as_str()
            .ok_or("Gemini sent an incomplete action request.")?;
        let request = json!({"namespace": "lynn", "name": name, "arguments": args.to_string()});
        let (result, expression) = match scope.resolve(&request, prompt) {
            Some(action) => execute(action)?,
            None => (
                "That action wasn’t available for this message.".into(),
                None,
            ),
        };
        if scope == Scope::AskForView {
            let _ = delta(result.clone());
            return Ok((result, Expression::Neutral));
        }
        messages.push(json!({"role": "model", "parts": [part]}));
        let mut function_result = json!({"name": name, "response": {"result": result}});
        if let Some(id) = call["id"].as_str() {
            function_result["id"] = json!(id);
        }
        messages.push(json!({"role": "user", "parts": [{"functionResponse": function_result}]}));
        let mut follow_up = String::new();
        let mut mood = ReplyPrefix::default();
        let generated = self::request(key, instructions, &messages, Some((scope, false)), &allowed)
            .and_then(|response| {
                parse_stream(BufReader::new(response), &allowed, |text| {
                    follow_up.push_str(&mood.read(text));
                    Ok(())
                })
            });
        if generated.is_err() || follow_up.trim().is_empty() {
            follow_up = result;
        }
        let _ = delta(follow_up.clone());
        return Ok((follow_up, expression.unwrap_or(mood.expression)));
    }
    if !calls.is_empty() {
        return Err("Lynn can take one entertainment action per message.".into());
    }
    let tail = prefix.finish();
    answer.push_str(&tail);
    if answer.trim().is_empty() {
        return Err("Gemini returned an empty reply.".into());
    }
    if scope.is_some() {
        delta(answer.clone())?;
    } else if !tail.is_empty() {
        delta(tail)?;
    }
    Ok((answer, prefix.expression))
}

pub fn comment(
    key: &str,
    instructions: &str,
    input: &[Value],
    allowed: &impl Fn() -> bool,
) -> Result<String, String> {
    let messages = contents(input)?;
    let response = request(key, instructions, &messages, None, allowed)?;
    let mut line = String::new();
    parse_stream(BufReader::new(response), allowed, |text| {
        if line.len() + text.len() > 1024 {
            return Err("The window comment was too long.".into());
        }
        line.push_str(text);
        Ok(())
    })?;
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_multimodal_input_and_history_for_gemini() {
        let input = [
            json!({"role": "assistant", "content": "Welcome back."}),
            json!({"role": "user", "content": [
                {"type": "input_text", "text": "Read these"},
                {"type": "input_image", "image_url": "data:image/png;base64,YQ=="},
                {"type": "input_file", "file_data": "data:application/pdf;base64,Yg=="}
            ]}),
        ];
        let output = contents(&input).unwrap();
        assert_eq!(output[0]["role"], "model");
        assert_eq!(output[1]["parts"][0]["text"], "Read these");
        assert_eq!(output[1]["parts"][1]["inlineData"]["mimeType"], "image/png");
        assert_eq!(
            output[1]["parts"][2]["inlineData"]["mimeType"],
            "application/pdf"
        );
    }

    #[test]
    fn only_a_completed_stream_returns_calls_and_preserves_the_signature() {
        let part =
            json!({"functionCall":{"name":"pick_video","args":{}},"thoughtSignature":"opaque"});
        let chunk = json!({"candidates":[{"content":{"parts":[part]}}]});
        let incomplete = format!("data: {chunk}\n\n");
        assert!(parse_stream(incomplete.as_bytes(), &|| true, |_| Ok(())).is_err());
        let completed =
            format!("{incomplete}data: {{\"candidates\":[{{\"finishReason\":\"STOP\"}}]}}\n\n");
        assert_eq!(
            parse_stream(completed.as_bytes(), &|| true, |_| Ok(())).unwrap(),
            vec![part]
        );
        assert!(parse_stream(completed.as_bytes(), &|| false, |_| Ok(())).is_err());
    }
}
