use serde_json::Value;
use std::io::BufRead;

pub fn read_response(
    response: impl BufRead,
    allowed: &impl Fn() -> bool,
    mut on_text: impl FnMut(&str) -> Result<(), String>,
) -> Result<Vec<Value>, String> {
    for line in response.lines() {
        if !allowed() {
            return Err("Window sharing ended.".into());
        }
        let line = line.map_err(|_| "The connection ended during the reply.")?;
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let Ok(event) = serde_json::from_str::<Value>(data.trim_start()) else {
            continue;
        };
        match event["type"].as_str() {
            Some("response.output_text.delta") => {
                if let Some(text) = event["delta"].as_str().filter(|text| !text.is_empty()) {
                    on_text(text)?;
                }
            }
            Some("response.completed") => {
                return Ok(event["response"]["output"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default());
            }
            Some("response.failed" | "response.incomplete" | "error") => {
                let code = event["response"]["error"]["code"]
                    .as_str()
                    .or_else(|| event["code"].as_str());
                if code == Some("subscription_sharing_usage_limit_exceeded") {
                    return Err("The ChatGPT plan usage limit was reached.".into());
                }
                break;
            }
            _ => {}
        }
    }
    Err("OpenAI ended the stream before the reply completed.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_completed_responses_supply_executable_calls() {
        let call = json!({"type":"function_call","namespace":"lynn","name":"pick_video","arguments":"{}","call_id":"call_01"});
        let added = json!({"type":"response.output_item.added","item":call});
        let completed = json!({"type":"response.completed","response":{"output":[call]}});
        let partial = format!("data: {added}\n\n");
        assert!(read_response(partial.as_bytes(), &|| true, |_| Ok(())).is_err());
        let full = format!("{partial}data: {completed}\n\n");
        let output = read_response(full.as_bytes(), &|| true, |_| Ok(())).unwrap();
        assert_eq!(output, vec![call]);
        assert!(crate::harness::Scope::Surprise
            .resolve(&output[0], "play any video")
            .is_some());
    }
}
