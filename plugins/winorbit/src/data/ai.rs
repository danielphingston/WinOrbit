//! Optional natural-language commands through an OpenAI-compatible endpoint.
use std::time::Duration;

use orbit_core::Command;
use serde_json::{json, Value};

pub struct Plan {
    pub commands: Vec<Command>,
    pub explanation: String,
}

fn endpoint() -> Option<String> {
    std::env::var("ORBITAL_AI_ENDPOINT").ok().filter(|s| !s.trim().is_empty())
}

pub fn enabled() -> bool {
    endpoint().is_some()
}

const SYSTEM: &str = r##"You configure WinOrbit, a zoomable Windows shell. Reply with JSON only:
{"explanation":"one short sentence","commands":[...]}
Commands:
{"op":"theme","id":"helios"|"liquid_glass"|"minimal_nord"}
{"op":"accent","hex":"#RRGGBB"}
{"op":"view","view":"stellar"|"matrix"|"spectra"}
{"op":"pin","pin":{"title":"Projects","target":{"type":"folder","path":"H:\\Projects"},"group":null}}
{"op":"pin","pin":{"title":"GitHub","target":{"type":"open","command":"https://github.com"}}}
{"op":"group","name":"Dev"}
{"op":"power_plan","plan":"power_saver"|"balanced"|"high_performance"}
{"op":"dark_mode","on":true}
{"op":"game_mode","on":true}
{"op":"alt_tab","on":true}
{"op":"alt_tab_style","style":"fade"|"fly"|"instant"}
{"op":"hold_to_stay","on":true}
{"op":"motion","preset":"calm"|"smooth"|"snappy"|"off"}
{"op":"visualiser","effect":"off"|"ring"|"wallpaper"|"both"}
{"op":"undo"} {"op":"redo"} {"op":"rescan"} {"op":"power_toys"}"##;

/// Blocking; run it off the UI thread.
pub fn ask(prompt: &str) -> Result<Plan, String> {
    let url = endpoint().ok_or("ORBITAL_AI_ENDPOINT is not set")?;
    let model = std::env::var("ORBITAL_AI_MODEL").unwrap_or_else(|_| "llama3.1".into());
    let mut req = ureq::post(&url).timeout(Duration::from_secs(30));
    if let Ok(key) = std::env::var("ORBITAL_AI_API_KEY") {
        req = req.set("Authorization", &format!("Bearer {key}"));
    }
    let reply: Value = req
        .send_json(json!({
            "model": model,
            "temperature": 0.1,
            "messages": [{"role": "system", "content": SYSTEM}, {"role": "user", "content": prompt}],
        }))
        .map_err(|e| format!("AI request failed: {e}"))?
        .into_json()
        .map_err(|e| format!("AI reply was not JSON: {e}"))?;
    parse(reply["choices"][0]["message"]["content"].as_str().ok_or("AI reply was empty")?)
}

fn parse(content: &str) -> Result<Plan, String> {
    // Models like to wrap JSON in prose or code fences.
    let (a, b) = (content.find('{'), content.rfind('}'));
    let body = a.zip(b).filter(|(a, b)| a < b).map(|(a, b)| &content[a..=b]).ok_or("AI reply had no JSON")?;
    let v: Value = serde_json::from_str(body).map_err(|e| format!("AI reply was not valid JSON: {e}"))?;
    Ok(Plan {
        commands: serde_json::from_value(v["commands"].clone()).map_err(|e| format!("AI sent an unknown command: {e}"))?,
        explanation: v["explanation"].as_str().unwrap_or("Done").to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_fenced_replies_and_rejects_unknown_commands() {
        let ok = "Sure!\n```json\n{\"explanation\":\"x\",\"commands\":[{\"op\":\"dark_mode\",\"on\":true}]}\n```";
        assert_eq!(parse(ok).unwrap().commands, [Command::DarkMode { on: true }]);
        assert!(parse(r#"{"commands":[{"op":"shut_down"}]}"#).is_err());
        assert!(parse("no").is_err());
    }
}
