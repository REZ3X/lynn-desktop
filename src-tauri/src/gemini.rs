use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::Duration;

use reqwest::blocking::{Client, Response};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use zeroize::Zeroize;

use crate::agent_runtime::{
    Call as AgentCall, Exchange as AgentExchange, ModelStep as AgentStep, Registry as AgentRegistry,
};
use crate::credential_store::CredentialStore;
use crate::expression::{Expression, ReplyPrefix};
use crate::harness::{Action, Scope, UNVERIFIED_ACTION};
use crate::response_stream::{usage_notice, GEMINI_USAGE_LIMIT};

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
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body: Value = response.json().unwrap_or_default();
    Err(api_error(status.as_u16(), &body["error"]).into())
}

fn api_error(status: u16, error: &Value) -> &'static str {
    let reasons = error["details"].as_array().into_iter().flatten();
    if status == 429 || error["code"] == 429 || error["status"] == "RESOURCE_EXHAUSTED" {
        return GEMINI_USAGE_LIMIT;
    }
    if status == 401
        || reasons.clone().any(|detail| {
            matches!(
                detail["reason"].as_str(),
                Some("API_KEY_INVALID" | "API_KEY_EXPIRED")
            )
        })
    {
        return "Gemini couldn’t accept this key. Create an authorization key in Google AI Studio and try again.";
    }
    match status {
        403 => "This key or project lacks Gemini API access. Check the project and key permissions in Google AI Studio.",
        404 => "The Gemini model Lynn uses is unavailable to this project. Check model access in Google AI Studio.",
        400 => "Gemini rejected this request. Check the project’s eligibility or try a different attachment.",
        _ => "Gemini could not complete the request. Try again later.",
    }
}

pub fn validate_key(key: &str) -> Result<(), String> {
    validate_key_at(key, API)
}

fn validate_key_at(key: &str, endpoint: &str) -> Result<(), String> {
    // Key formats are owned by Google, including the dot in authorization keys.
    if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err("Paste the Gemini API key from Google AI Studio without spaces.".into());
    }
    let response = client()?
        .get(format!("{endpoint}/{MODEL}"))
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
        configure_tools(&mut body, scope, execute);
    }
    send_request(key, body, allowed)
}

fn send_request(key: &str, body: Value, allowed: &impl Fn() -> bool) -> Result<Response, String> {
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

pub fn agent_context(input: &[Value]) -> Result<Vec<Value>, String> {
    contents(input)
}

pub fn agent_step(
    key: &str,
    child: bool,
    messages: &mut Vec<Value>,
    registry: &AgentRegistry,
    state: &crate::agent_runtime::Run,
    previous: Option<AgentExchange>,
    visual: Option<Value>,
    allowed: &impl Fn() -> bool,
) -> Result<AgentStep, String> {
    if serde_json::to_string(messages).map_or(0, |text| text.len()) > 96_000 {
        *messages = vec![
            json!({"role":"user","parts":[{"text":format!("Continue the original task using the authoritative local journal: {}",state.context())}]}),
        ];
    }
    if let Some(exchange) = previous {
        append_agent_exchange(messages, exchange)?;
    }
    let declarations = registry.definitions().into_iter().map(|tool| json!({
        "name":tool["name"],"description":tool["description"],"parametersJsonSchema":tool["parameters"]
    })).collect::<Vec<_>>();
    let mut request_messages = messages.clone();
    if let Some(image) = visual {
        request_messages.extend(contents(&[image])?);
    }
    let instructions = if child {
        crate::chibi::INSTRUCTIONS
    } else {
        crate::connection::AGENT_INSTRUCTIONS
    };
    let body = json!({"systemInstruction":{"parts":[{"text":instructions}]},"contents":request_messages,
        "generationConfig":{"maxOutputTokens":4096},"tools":[{"functionDeclarations":declarations}],
        "toolConfig":{"functionCallingConfig":{"mode":"AUTO"}}});
    let response: Box<dyn BufRead> = if child {
        let key = zeroize::Zeroizing::new(key.to_owned());
        let (status, bytes) = crate::chibi::request(
            move |client| {
                client
                    .post(format!("{API}/{MODEL}:streamGenerateContent?alt=sse"))
                    .header("x-goog-api-key", key.as_str())
                    .header("Accept", "text/event-stream")
                    .json(&body)
            },
            allowed,
        )?;
        if !status.is_success() {
            let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
            return Err(api_error(status.as_u16(), &body["error"]).into());
        }
        Box::new(std::io::Cursor::new(bytes))
    } else {
        Box::new(BufReader::new(send_request(key, body, allowed)?))
    };
    let mut text = String::new();
    let mut parts = Vec::new();
    let calls = parse_stream_with_parts(
        response,
        allowed,
        |part| {
            if text.len().saturating_add(part.len()) > 64 * 1024 {
                return Err("Gemini returned a reply that was too large.".into());
            }
            text.push_str(part);
            Ok(())
        },
        Some(&mut parts),
    )?;
    decode_agent_step(text, calls, parts, state.model_calls)
}

fn append_agent_exchange(messages: &mut Vec<Value>, exchange: AgentExchange) -> Result<(), String> {
    let parts = exchange
        .call
        .wire
        .as_array()
        .ok_or("Missing Gemini tool context.")?;
    let call = parts
        .iter()
        .find(|part| part["functionCall"].is_object())
        .ok_or("Missing Gemini call metadata.")?;
    let mut response = json!({"name":exchange.call.name,"response":{"observation":exchange.result,"evidence_id":exchange.record_id}});
    if let Some(id) = call["functionCall"]["id"].as_str() {
        response["id"] = json!(id);
    }
    messages.push(json!({"role":"model","parts":parts}));
    messages.push(json!({"role":"user","parts":[{"functionResponse":response}]}));
    Ok(())
}

fn decode_agent_step(
    text: String,
    calls: Vec<Value>,
    parts: Vec<Value>,
    call_number: usize,
) -> Result<AgentStep, String> {
    match calls.as_slice() {
        [] if !text.trim().is_empty() => Ok(AgentStep::Final(text)),
        [part] => {
            let call = &part["functionCall"];
            let name = call["name"]
                .as_str()
                .ok_or("Gemini sent an incomplete task call.")?
                .to_owned();
            let id = call["id"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("gemini-{call_number}"));
            let arguments = call
                .get("args")
                .cloned()
                .ok_or("Gemini sent incomplete task arguments.")?;
            Ok(AgentStep::Call(AgentCall {
                id,
                name,
                arguments,
                wire: json!(parts),
            }))
        }
        _ => Err("Gemini returned an ambiguous or incomplete task response.".into()),
    }
}

fn configure_tools(body: &mut Value, scope: Scope, execute: bool) {
    let tools = scope.tools();
    let functions = tools[0]["tools"].as_array().expect("Lynn tool definitions");
    let declarations = functions
        .iter()
        .map(|tool| {
            json!({
                "name": tool["name"],
                "description": tool["description"],
                "parametersJsonSchema": tool["parameters"]
            })
        })
        .collect::<Vec<_>>();
    body["tools"] = json!([{"functionDeclarations": declarations}]);
    body["toolConfig"] = if execute && scope.optional() {
        json!({"functionCallingConfig": {"mode": "AUTO"}})
    } else if execute {
        json!({"functionCallingConfig": {"mode": "ANY", "allowedFunctionNames": [functions[0]["name"]]}})
    } else {
        json!({"functionCallingConfig": {"mode": "NONE"}})
    };
}

fn parse_stream(
    reader: impl BufRead,
    allowed: &impl Fn() -> bool,
    text: impl FnMut(&str) -> Result<(), String>,
) -> Result<Vec<Value>, String> {
    parse_stream_with_parts(reader, allowed, text, None)
}

fn parse_stream_with_parts(
    reader: impl BufRead,
    allowed: &impl Fn() -> bool,
    mut text: impl FnMut(&str) -> Result<(), String>,
    mut complete_parts: Option<&mut Vec<Value>>,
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
        if let Some(error) = event.get("error") {
            return Err(api_error(error["code"].as_u64().unwrap_or_default() as u16, error).into());
        }
        if event["promptFeedback"]["blockReason"].is_string() {
            return Err("Gemini could not answer this message.".into());
        }
        let candidate = &event["candidates"][0];
        if let Some(parts) = candidate["content"]["parts"].as_array() {
            for part in parts {
                if let Some(recorded) = complete_parts.as_mut() {
                    recorded.push(part.clone());
                }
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
        let name = call["name"]
            .as_str()
            .ok_or("Gemini sent an incomplete action request.")?;
        let (result, expression) = match resolve_call(scope, name, call, prompt) {
            Some(action) => execute(action)?,
            None if matches!(scope, Scope::Propose | Scope::ProposeOrView) => {
                (UNVERIFIED_ACTION.into(), None)
            }
            None => (
                "That action wasn’t available for this message.".into(),
                None,
            ),
        };
        if scope.optional() {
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
        if let Err(error) = generated {
            follow_up = match usage_notice(&error) {
                Some(notice) => format!("{result}\n\n{notice}"),
                None => result,
            };
        } else if follow_up.trim().is_empty() {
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

fn resolve_call(scope: Scope, name: &str, call: &Value, prompt: &str) -> Option<Action> {
    let args = call.get("args").cloned().unwrap_or_else(|| json!({}));
    let request = json!({"namespace": "lynn", "name": name, "arguments": args.to_string()});
    scope.resolve(&request, prompt)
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
    fn task_calls_retain_full_model_parts_and_thought_signatures() {
        let mut messages = Vec::new();
        for (number, name, args) in [
            (1, "search_youtube", json!({"query":"Blender"})),
            (2, "play_youtube", json!({"video_id":"abcdefghijk"})),
        ] {
            let part = json!({"functionCall":{"name":name,"args":args,"id":format!("call-{number}")},"thoughtSignature":"opaque-signature"});
            let event = json!({"candidates":[{"content":{"parts":[{"thought":true,"text":"private","thoughtSignature":"thought-token"},part.clone()]},"finishReason":"STOP"}]});
            let stream = format!("data: {event}\n\n");
            let mut parts = Vec::new();
            let calls =
                parse_stream_with_parts(stream.as_bytes(), &|| true, |_| Ok(()), Some(&mut parts))
                    .unwrap();
            let AgentStep::Call(call) =
                decode_agent_step(String::new(), calls, parts.clone(), number).unwrap()
            else {
                panic!("missing Gemini call")
            };
            append_agent_exchange(
                &mut messages,
                AgentExchange {
                    call,
                    result: crate::agent_runtime::Observation::verified("observed"),
                    record_id: Some(number as u32),
                },
            )
            .unwrap();
            assert_eq!(messages[messages.len() - 2]["parts"], json!(parts));
            assert_eq!(
                messages.last().unwrap()["parts"][0]["functionResponse"]["id"],
                format!("call-{number}")
            );
        }
        assert_eq!(messages.len(), 4);
    }

    #[test]
    fn gemini_can_return_plain_chat_or_propose_a_grounded_action() {
        let scope = Scope::ProposeOrView;
        let mut body = json!({});
        configure_tools(&mut body, scope, true);
        assert_eq!(body["toolConfig"]["functionCallingConfig"]["mode"], "AUTO");
        let declarations = &body["tools"][0]["functionDeclarations"];
        let name = declarations[0]["name"].as_str().unwrap();
        assert_eq!(name, "propose_entertainment_action");
        assert_eq!(declarations[1]["name"], "request_shared_view");

        let mut plain = String::new();
        let chat =
            json!({"candidates":[{"content":{"parts":[{"text":"Hey!"}]},"finishReason":"STOP"}]});
        let stream = format!("data: {chat}\n\n");
        assert!(parse_stream(stream.as_bytes(), &|| true, |text| {
            plain.push_str(text);
            Ok(())
        })
        .unwrap()
        .is_empty());
        assert_eq!(plain, "Hey!");

        let call =
            json!({"name":name,"args":{"operation":"focus_tab","target":"YouTube","query":""}});
        let proposal = json!({"candidates":[{"content":{"parts":[{"functionCall":call}]},"finishReason":"STOP"}]});
        let stream = format!("data: {proposal}\n\n");
        let parts = parse_stream(stream.as_bytes(), &|| true, |_| Ok(())).unwrap();
        let call = &parts[0]["functionCall"];
        assert!(matches!(
            resolve_call(scope, name, call, "Could you put the YouTube one back on?"),
            Some(Action::Proposed {
                confirmation: true,
                ..
            })
        ));
        assert!(resolve_call(scope, name, call, "Don’t switch to YouTube.").is_none());
        assert!(parse_stream(stream.as_bytes(), &|| false, |_| Ok(())).is_err());
    }

    #[test]
    fn pairing_sends_both_key_formats_as_gemini_api_headers() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", server.server_addr());
        let keys = ["AIzaMock_standard-key", "AQ.mock_authorization-key.ab-123="];
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for key in keys {
                    let request = server
                        .recv_timeout(Duration::from_secs(3))
                        .unwrap()
                        .unwrap();
                    assert_eq!(request.method(), &tiny_http::Method::Get);
                    assert_eq!(request.url(), format!("/{MODEL}"));
                    let header = request
                        .headers()
                        .iter()
                        .find(|header| header.field.equiv("x-goog-api-key"))
                        .unwrap();
                    assert_eq!(header.value.as_str(), key);
                    request
                        .respond(tiny_http::Response::from_string("{}"))
                        .unwrap();
                }
            });
            for key in keys {
                validate_key_at(key, &endpoint).unwrap();
            }
        });
        assert!(validate_key_at("fake\r\nkey", &endpoint).is_err());
    }

    #[test]
    fn separates_quota_from_invalid_keys_permissions_and_model_errors() {
        let invalid_key =
            json!({"status":"INVALID_ARGUMENT","details":[{"reason":"API_KEY_INVALID"}]});
        assert!(api_error(400, &invalid_key).contains("couldn’t accept this key"));
        assert!(api_error(403, &Value::Null).contains("lacks Gemini API access"));
        assert!(api_error(404, &Value::Null).contains("model Lynn uses"));
        assert!(usage_notice(api_error(429, &Value::Null)).is_some());
        assert!(usage_notice(api_error(503, &Value::Null)).is_none());
        let stream = b"data: {\"error\":{\"status\":\"RESOURCE_EXHAUSTED\"}}\n\n";
        let error = parse_stream(&stream[..], &|| true, |_| Ok(())).unwrap_err();
        assert_eq!(error, GEMINI_USAGE_LIMIT);
        assert!(usage_notice(&error).unwrap().contains("Google AI Studio"));
    }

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
