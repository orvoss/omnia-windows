//! The translator's engines over HTTP (`omnia::translation::Engines`), as omnia-android's `OmniaTranslator` calls them:
//! Telegram's free translation through omnia's server (`<homeserver>/_omnia/telegram-reactions/translate`,
//! `{"texts": [...], "target": "en"}` → `{"translations": [text or null, ...]}`, 429 with `retry_after` while Telegram
//! wants a pause) and Gemini (`gemini-3.5-flash-lite`, Google AI Studio's free tier, the key set in omnia).

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};

use super::ServerApi;
use crate::omnia::translation::{
    EngineError, Engines, GEMINI_LIMIT_PAUSE, GeminiKeyCheck, GeminiKeyProblem, TELEGRAM_RETRY, gemini_key_problem,
};

/// Google AI Studio's free tier; the newest stable Flash-Lite as of 2026-10 (the phone's).
pub const GEMINI_MODEL: &str = "gemini-3.5-flash-lite";
const TELEGRAM_TIMEOUT: Duration = Duration::from_secs(60);
const GEMINI_TIMEOUT: Duration = Duration::from_secs(60);

pub struct HttpEngines {
    pub api: ServerApi,
}

#[async_trait]
impl Engines for HttpEngines {
    async fn telegram(&self, texts: &[String], target: &str) -> Result<Vec<Option<String>>, EngineError> {
        let response = self
            .api
            .request(reqwest::Method::POST, &self.api.url("telegram-reactions/translate"))
            .timeout(TELEGRAM_TIMEOUT)
            .json(&json!({"texts": texts, "target": target}))
            .send()
            .await
            .map_err(|e| EngineError::Failed(format!("couldn't reach omnia's server ({e})")))?;
        let status = response.status().as_u16();
        let body: Value = response.json().await.unwrap_or(Value::Null);
        telegram_answer(status, &body, texts.len())
    }

    async fn gemini(&self, key: &str, texts: &[String], target: &str, language_name: &str) -> Result<Vec<Option<String>>, EngineError> {
        let url = format!("https://generativelanguage.googleapis.com/v1beta/models/{GEMINI_MODEL}:generateContent");
        let response = self
            .api
            .plain_client()
            .post(url)
            .timeout(GEMINI_TIMEOUT)
            .header("x-goog-api-key", key)
            .json(&gemini_request(texts, target, language_name))
            .send()
            .await
            .map_err(|e| EngineError::Failed(format!("couldn't reach Gemini ({e})")))?;
        match response.status().as_u16() {
            200 => {
                let body: Value = response.json().await.map_err(|e| EngineError::Failed(format!("Gemini's answer couldn't be read ({e})")))?;
                // An answer of the wrong length can't be matched to the texts (the translator checks the length).
                Ok(parse_gemini(&body))
            }
            429 => Err(EngineError::Paused(GEMINI_LIMIT_PAUSE)),
            400 | 403 => Err(EngineError::Failed("Gemini refused the key".to_owned())),
            code => Err(EngineError::Failed(format!("Gemini answered {code}"))),
        }
    }
}

impl HttpEngines {
    /// Tries `key` with one short translation (omnia-android's `checkGeminiKey`): Google's answer, or what's wrong.
    pub async fn check_gemini_key(&self, key: &str) -> GeminiKeyCheck {
        let url = format!("https://generativelanguage.googleapis.com/v1beta/models/{GEMINI_MODEL}:generateContent");
        let body = json!({"contents": [{"role": "user", "parts": [{"text": "Translate into English, answering with the translation only: Bonjour, comment ça va ?"}]}]});
        let response = match self
            .api
            .plain_client()
            .post(url)
            .timeout(Duration::from_secs(30))
            .header("x-goog-api-key", key)
            .json(&body)
            .send()
            .await
        {
            Ok(response) => response,
            Err(e) => return GeminiKeyCheck::Failed { problem: GeminiKeyProblem::NoConnection, detail: Some(e.without_url().to_string()) },
        };
        let code = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        if code == 200 {
            let answer: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            let translation: String = answer
                .pointer("/candidates/0/content/parts")
                .and_then(Value::as_array)
                .map(|parts| parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect())
                .unwrap_or_default();
            GeminiKeyCheck::Works { translation: translation.trim().to_owned() }
        } else {
            tracing::warn!("Gemini key test failed: {code}");
            gemini_key_problem(code, Some(&text))
        }
    }
}

/// What omnia's server's answer means.
fn telegram_answer(status: u16, body: &Value, count: usize) -> Result<Vec<Option<String>>, EngineError> {
    match status {
        200 => {
            let translations = body.get("translations").and_then(Value::as_array).ok_or_else(|| EngineError::Failed("the server's answer had no translations".to_owned()))?;
            Ok((0..count).map(|i| translations.get(i).and_then(Value::as_str).map(str::to_owned)).collect())
        }
        429 => {
            let seconds = body.get("retry_after").and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()));
            Err(EngineError::Paused(seconds.map_or(TELEGRAM_RETRY, Duration::from_secs)))
        }
        503 => Err(EngineError::Failed("omnia's server isn't signed in to Telegram".to_owned())),
        404 => Err(EngineError::Failed("omnia's server has no Telegram translation".to_owned())),
        code => Err(EngineError::Failed(format!("the server answered {code}"))),
    }
}

/// The phone's request: the messages as a JSON array, answered as a JSON array of their translations.
fn gemini_request(texts: &[String], target: &str, language: &str) -> Value {
    let instruction = format!(
        "You translate chat messages into {language} ({target}). You get a JSON array of messages and answer with a JSON \
         array of their translations: the same length, in the same order. Translate slang and abbreviations naturally; \
         keep emoji, links, @mentions, names and line breaks. A message already in {language} is returned unchanged."
    );
    let messages = Value::from(texts.to_vec()).to_string();
    // Chats aren't filtered: a blocked answer would leave messages untranslated.
    let safety: Vec<Value> = ["HARASSMENT", "HATE_SPEECH", "SEXUALLY_EXPLICIT", "DANGEROUS_CONTENT"]
        .iter()
        .map(|c| json!({"category": format!("HARM_CATEGORY_{c}"), "threshold": "BLOCK_NONE"}))
        .collect();
    json!({
        "systemInstruction": {"parts": [{"text": instruction}]},
        "contents": [{"role": "user", "parts": [{"text": messages}]}],
        "generationConfig": {
            "responseMimeType": "application/json",
            "responseSchema": {"type": "ARRAY", "items": {"type": "STRING"}},
        },
        "safetySettings": safety,
    })
}

/// The translations in Gemini's answer (its text is the JSON array asked for); empty if there are none.
fn parse_gemini(body: &Value) -> Vec<Option<String>> {
    let text: String = body
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .map(|parts| parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect())
        .unwrap_or_default();
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&text) else { return Vec::new() };
    items.iter().map(|v| v.as_str().filter(|t| !t.trim().is_empty()).map(str::to_owned)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_servers_answers() {
        let ok = telegram_answer(200, &json!({"translations": ["Hello", null]}), 2).unwrap();
        assert_eq!(ok, vec![Some("Hello".to_owned()), None]);
        assert!(matches!(telegram_answer(429, &json!({"retry_after": 30}), 1), Err(EngineError::Paused(d)) if d == Duration::from_secs(30)));
        assert!(matches!(telegram_answer(429, &Value::Null, 1), Err(EngineError::Paused(d)) if d == TELEGRAM_RETRY));
        assert!(matches!(telegram_answer(503, &Value::Null, 1), Err(EngineError::Failed(_))));
        assert!(matches!(telegram_answer(200, &json!({}), 1), Err(EngineError::Failed(_))));
    }

    #[test]
    fn asks_gemini_like_the_phone_and_reads_its_array() {
        let request = gemini_request(&["Hola".to_owned(), "¿Qué tal?".to_owned()], "en", "English");
        assert_eq!(request.pointer("/contents/0/parts/0/text").unwrap(), r#"["Hola","¿Qué tal?"]"#);
        assert!(request.pointer("/systemInstruction/parts/0/text").unwrap().as_str().unwrap().contains("into English (en)"));
        assert_eq!(request.pointer("/generationConfig/responseSchema/items/type").unwrap(), "STRING");
        let answer = json!({"candidates": [{"content": {"parts": [{"text": "[\"Hello\", "}, {"text": "\"\"]"}]}}]});
        assert_eq!(parse_gemini(&answer), vec![Some("Hello".to_owned()), None]);
        assert!(parse_gemini(&json!({"candidates": []})).is_empty());
        assert!(parse_gemini(&json!({"candidates": [{"content": {"parts": [{"text": "not json"}]}}]})).is_empty());
    }
}
