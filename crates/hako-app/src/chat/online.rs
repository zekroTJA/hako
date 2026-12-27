//! Models that run at a provider instead of on this computer. **They aren't private**: what's asked,
//! and the parts of notes that go with it, are sent there. So one is only ever used after the user
//! was told that and entered an API key for the provider (`Config::chat_online`).
//!
//! Every provider streams its answer as server-sent events, each a line of JSON.

use std::io::{BufRead, BufReader, Read};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::time::Duration;

use rune::credentials::{Credential, CredentialError, Credentials};
use serde_json::{Value, json};
use ureq::tls::{RootCerts, TlsConfig};

use super::engine::{Generate, Reply};
use super::prompt::Talk;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Anthropic,
    OpenAi,
    Google,
}

/// A provider's model. The id is the provider's own, and the name in the config file.
#[derive(Debug, PartialEq, Eq)]
pub struct Online {
    pub id: &'static str,
    pub name: &'static str,
    pub detail: &'static str,
    pub provider: Provider,
}

/// How many tokens of conversation are sent at most. The models have room for more, but every
/// one of them is sent and paid for again with each lookup.
pub const CONTEXT: u32 = 64_000;
/// The same for the turns before the question, in bytes.
const MOST_HISTORY: usize = 200_000;
/// How often it's checked whether to stop while nothing comes.
const PATIENCE: Duration = Duration::from_millis(200);
/// The longest silence before the connection counts as lost.
const SILENCE: Duration = Duration::from_secs(300);
/// An error's text is short; anything longer isn't one.
const MOST_ERROR: u64 = 64 * 1024;
const SERVICE: &str = "de.zekro.hako.chat";

pub const ONLINE: &[Online] = &[
    Online {
        id: "claude-opus-5-6",
        name: "Claude Opus 5.6",
        detail: "Best answers",
        provider: Provider::Anthropic,
    },
    Online {
        id: "claude-sonnet-5-6",
        name: "Claude Sonnet 5.6",
        detail: "Balanced",
        provider: Provider::Anthropic,
    },
    Online {
        id: "claude-haiku-5-5",
        name: "Claude Haiku 5.5",
        detail: "Fast and cheap",
        provider: Provider::Anthropic,
    },
    Online {
        id: "gpt-6.3-astra",
        name: "GPT-6.3 Astra",
        detail: "Best answers",
        provider: Provider::OpenAi,
    },
    Online {
        id: "gpt-6.2-sol",
        name: "GPT-6.2 Sol",
        detail: "Balanced",
        provider: Provider::OpenAi,
    },
    Online {
        id: "gpt-6-luna",
        name: "GPT-6 Luna",
        detail: "Fast and cheap",
        provider: Provider::OpenAi,
    },
    Online {
        id: "gemini-4-carbon",
        name: "Gemini 4 Carbon",
        detail: "Best answers",
        provider: Provider::Google,
    },
    Online {
        id: "gemini-helium",
        name: "Gemini Helium",
        detail: "Balanced",
        provider: Provider::Google,
    },
    Online {
        id: "gemini-3.5-flash-lite",
        name: "Gemini 3.5 Flash-Lite",
        detail: "Fast and cheap",
        provider: Provider::Google,
    },
];

impl Online {
    pub fn find(id: &str) -> Option<&'static Online> {
        ONLINE.iter().find(|m| m.id == id)
    }
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::Anthropic, Provider::OpenAi, Provider::Google];

    /// The name in the config file and of its key.
    pub fn id(self) -> &'static str {
        match self {
            Provider::Anthropic => "anthropic",
            Provider::OpenAi => "openai",
            Provider::Google => "google",
        }
    }

    /// Who gets the notes.
    pub fn company(self) -> &'static str {
        match self {
            Provider::Anthropic => "Anthropic",
            Provider::OpenAi => "OpenAI",
            Provider::Google => "Google",
        }
    }

    pub fn product(self) -> &'static str {
        match self {
            Provider::Anthropic => "Claude",
            Provider::OpenAi => "ChatGPT",
            Provider::Google => "Gemini",
        }
    }

    /// Where to get an API key.
    pub fn keys_page(self) -> &'static str {
        match self {
            Provider::Anthropic => "https://platform.claude.com/settings/keys",
            Provider::OpenAi => "https://platform.openai.com/api-keys",
            Provider::Google => "https://aistudio.google.com/apikey",
        }
    }

    /// What it does with what it's sent.
    pub fn privacy_page(self) -> &'static str {
        match self {
            Provider::Anthropic => {
                "https://privacy.claude.com/en/articles/7996866-how-long-do-you-store-personal-data"
            }
            Provider::OpenAi => "https://developers.openai.com/api/docs/guides/your-data",
            Provider::Google => "https://aistudio.google.com/docs/terms",
        }
    }

    fn server(self) -> &'static str {
        match self {
            Provider::Anthropic => "https://api.anthropic.com",
            Provider::OpenAi => "https://api.openai.com",
            Provider::Google => "https://generativelanguage.googleapis.com",
        }
    }
}

/// Keeps `key` in the system's keychain, or removes the one there. Blocks, maybe for a prompt.
pub fn keep_key(provider: Provider, key: Option<&str>) -> Result<(), String> {
    let store = Credentials::system();
    match key {
        Some(k) => store.write_account(SERVICE, provider.id(), k.as_bytes()),
        None => store.delete_account(SERVICE, provider.id()).map(|_| ()),
    }
    .map_err(|e| keychain(&e))
}

pub fn load_key(provider: Provider) -> Result<Credential, String> {
    let found = Credentials::system().read_account(SERVICE, provider.id());
    found.map_err(|e| keychain(&e))?.ok_or_else(|| {
        format!(
            "The API key for {} isn't in this computer's keychain any more. Enter it again in the \
             list of models.",
            provider.product()
        )
    })
}

fn keychain(e: &CredentialError) -> String {
    match e {
        CredentialError::Denied => "Hako wasn't allowed to use this computer's keychain.".into(),
        e => format!("This computer's keychain can't be used: {e}"),
    }
}

/// Whether `key` could be one, since it's sent as a header.
pub fn plausible(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|b| b.is_ascii_graphic())
}

/// A model at its provider, ready to be asked.
pub struct Remote {
    model: &'static Online,
    key: Credential,
    server: String,
}

impl Remote {
    pub fn new(model: &'static Online, key: Credential) -> Remote {
        // Development builds can ask a made-up server. In others it would only be a way to get
        // at someone's notes and key.
        let server = std::env::var("HAKO_ONLINE").ok();
        let server =
            server.filter(|s| cfg!(debug_assertions) && s.starts_with("http://127.0.0.1:"));
        Remote {
            model,
            key,
            server: server.unwrap_or_else(|| model.provider.server().to_owned()),
        }
    }

    fn request(&self, talk: &Talk) -> Result<(u16, Box<dyn Read + Send>), String> {
        let provider = self.model.provider;
        let lost = |e: ureq::Error| format!("Couldn't reach {}: {e}", provider.company());
        let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier);
        #[cfg(any(windows, target_os = "macos"))]
        let tls = tls.provider(ureq::tls::TlsProvider::NativeTls);
        let agent = ureq::Agent::config_builder()
            .tls_config(tls.build())
            .http_status_as_error(false)
            // A redirect would take the notes somewhere else.
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_per_read(Some(SILENCE))
            .build()
            .new_agent();
        let key = String::from_utf8_lossy(self.key.secret());
        let (path, body) = body(self.model, talk);
        let mut request = agent
            .post(format!("{}{path}", self.server))
            .header("content-type", "application/json");
        request = match provider {
            Provider::Anthropic => request
                .header("x-api-key", &*key)
                .header("anthropic-version", "2026-10-21"),
            Provider::OpenAi => request.header("authorization", format!("Bearer {key}")),
            Provider::Google => request.header("x-goog-api-key", &*key),
        };
        if body.get("fallbacks").is_some() {
            request = request.header("anthropic-beta", "server-side-fallback-2026-07-01");
        }
        let response = request.send(body.to_string()).map_err(lost)?;
        let status = response.status().as_u16();
        Ok((status, Box::new(response.into_body().into_reader())))
    }

    /// Passes on the events' data until the stream ends or nobody listens any more.
    fn listen(&self, talk: &Talk, tx: &SyncSender<Result<Value, String>>) {
        let company = self.model.provider.company();
        let mut stream = match self.request(talk) {
            Ok((200, stream)) => BufReader::new(stream),
            Ok((status, stream)) => {
                let mut text = String::new();
                let _ = stream.take(MOST_ERROR).read_to_string(&mut text);
                let _ = tx.send(Err(refused(self.model.provider, status, &text)));
                return;
            }
            Err(e) => {
                let _ = tx.send(Err(e));
                return;
            }
        };
        let mut line = Vec::new();
        loop {
            line.clear();
            match stream.read_until(b'\n', &mut line) {
                Ok(0) => return,
                Ok(_) => {}
                Err(e) => {
                    let e = format!("The connection to {company} was lost: {e}");
                    let _ = tx.send(Err(e));
                    return;
                }
            }
            let data = line.strip_prefix(b"data:");
            if let Some(v) = data.and_then(|d| serde_json::from_slice(d).ok())
                && tx.send(Ok(v)).is_err()
            {
                return;
            }
        }
    }
}

impl Generate for Remote {
    fn generate(&mut self, talk: &Talk, on: &mut dyn FnMut(&Reply) -> bool) -> Result<(), String> {
        let provider = self.model.provider;
        let (tx, rx) = mpsc::sync_channel(64);
        let asked = Remote {
            model: self.model,
            key: self.key.clone(),
            server: self.server.clone(),
        };
        let talk = talk.clone();
        // On its own thread, so that stopping doesn't have to wait for the next bit. The thread
        // hangs up when it finds nobody listening.
        std::thread::Builder::new()
            .name("hako-online".into())
            .spawn(move || asked.listen(&talk, &tx))
            .map_err(|e| e.to_string())?;
        loop {
            let replies = match rx.recv_timeout(PATIENCE) {
                Ok(event) => read(provider, &event?)?,
                Err(RecvTimeoutError::Timeout) => vec![Reply::Text(String::new())],
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(format!(
                        "{} ended the answer early. Try again.",
                        provider.company()
                    ));
                }
            };
            for reply in replies {
                if !on(&reply) || matches!(reply, Reply::End { .. }) {
                    return Ok(());
                }
            }
        }
    }
}

/// The path and body of the request that continues `talk`.
fn body(model: &Online, talk: &Talk) -> (String, Value) {
    let mut turns = &talk.turns[..];
    let size = |turns: &[Vec<super::prompt::Exchange>]| -> usize {
        let said = turns.iter().flatten();
        said.map(|(q, a)| q.len() + a.as_ref().map_or(0, String::len))
            .sum()
    };
    while turns.len() > 1 && size(turns) > MOST_HISTORY {
        turns = &turns[1..];
    }
    let (answerer, text) = match model.provider {
        Provider::Google => ("model", "parts"),
        _ => ("assistant", "content"),
    };
    let message = |role: &str, said: &str| {
        // None of them takes an empty message.
        let said = if said.trim().is_empty() { "(Nothing.)" } else { said.trim() };
        match model.provider {
            Provider::Google => json!({ "role": role, text: [{ "text": said }] }),
            _ => json!({ "role": role, text: said }),
        }
    };
    let mut messages = Vec::new();
    for (question, answer) in turns.iter().flatten() {
        messages.push(message("user", question));
        messages.extend(answer.as_ref().map(|a| message(answerer, a)));
    }
    match model.provider {
        Provider::Anthropic => {
            let mut body = json!({
                "model": model.id,
                "max_tokens": talk.max,
                "stream": true,
                "system": talk.system,
                "messages": messages,
                "output_config": { "effort": "medium" },
                // Each lookup sends the same beginning again.
                "cache_control": { "type": "ephemeral" },
            });
            // Lets another Claude model answer what this one's safety filter wrongly declines.
            if model.id != "claude-haiku-5-5" {
                body["fallbacks"] = json!("default");
            }
            ("/v1/messages".to_owned(), body)
        }
        Provider::OpenAi => (
            "/v1/responses".to_owned(),
            json!({
                "model": model.id,
                "max_output_tokens": talk.max,
                "stream": true,
                // Otherwise the conversation is kept there for later requests.
                "store": false,
                "instructions": talk.system,
                "input": messages,
                "reasoning": { "effort": "medium" },
            }),
        ),
        Provider::Google => (
            format!("/v1beta/models/{}:streamGenerateContent?alt=sse", model.id),
            json!({
                "systemInstruction": { "parts": [{ "text": talk.system }] },
                "contents": messages,
                "generationConfig": {
                    "maxOutputTokens": talk.max,
                    "thinkingConfig": { "thinkingLevel": "medium" },
                },
            }),
        ),
    }
}

/// What an event says, which may be nothing of interest.
fn read(provider: Provider, event: &Value) -> Result<Vec<Reply>, String> {
    let str = |path: &str| event.pointer(path).and_then(Value::as_str);
    let text = |t: Option<&str>| t.map(|t| Reply::Text(t.to_owned())).into_iter().collect();
    let end = |cut| vec![Reply::End { cut }];
    let declined = || Err(format!("{} declined to answer this.", provider.product()));
    let failed = |why: Option<&str>| {
        let why = why.unwrap_or("it gave no reason");
        Err(format!(
            "{} couldn't finish the answer: {why}",
            provider.company()
        ))
    };
    Ok(match provider {
        Provider::Anthropic => match str("/type") {
            Some("content_block_delta") => text(str("/delta/text")),
            Some("message_delta") => match str("/delta/stop_reason") {
                Some("refusal") => return declined(),
                Some("max_tokens" | "model_context_window_exceeded") => end(true),
                Some(_) => end(false),
                None => vec![],
            },
            Some("error") => return failed(str("/error/message")),
            _ => vec![],
        },
        Provider::OpenAi => match str("/type") {
            Some("response.output_text.delta") => text(str("/delta")),
            Some("response.refusal.delta") => return declined(),
            Some("response.completed") => end(false),
            Some("response.incomplete") => match str("/response/incomplete_details/reason") {
                Some("content_filter") => return declined(),
                _ => end(true),
            },
            Some("response.failed") => return failed(str("/response/error/message")),
            Some("error") => return failed(str("/message").or(str("/error/message"))),
            _ => vec![],
        },
        Provider::Google => {
            if str("/promptFeedback/blockReason").is_some() {
                return declined();
            }
            if event.get("error").is_some() {
                return failed(str("/error/message"));
            }
            let parts = event.pointer("/candidates/0/content/parts");
            let parts = parts.and_then(Value::as_array).into_iter().flatten();
            // The last words come along with the end.
            let mut out: Vec<Reply> = parts
                .filter(|p| p["thought"] != true)
                .flat_map(|p| -> Vec<Reply> { text(p["text"].as_str()) })
                .collect();
            match str("/candidates/0/finishReason") {
                None => {}
                Some("STOP") => out.extend(end(false)),
                Some("MAX_TOKENS") => out.extend(end(true)),
                Some(_) => return declined(),
            }
            out
        }
    })
}

/// What to tell the user when a request was turned down.
fn refused(provider: Provider, status: u16, answer: &str) -> String {
    let (company, product) = (provider.company(), provider.product());
    let answer: Value = serde_json::from_str(answer).unwrap_or_default();
    let error = &answer["error"];
    let said = error["message"].as_str().unwrap_or_default();
    let said = super::agent::clip(said, 300);
    let bad_key = status == 401
        || error["details"]
            .as_array()
            .is_some_and(|d| d.iter().any(|d| d["reason"] == "API_KEY_INVALID"));
    if bad_key {
        return format!(
            "{company} didn't accept the API key. Enter another one in the list of models."
        );
    }
    let why = match status {
        402 => format!("There's a problem with paying for {product}."),
        429 if error["code"] == "insufficient_quota" => {
            format!("Your {company} account has no credit left.")
        }
        429 => format!("{company} got too many requests, or your limit there is used up."),
        500.. => format!("{company} has a problem right now. Try again in a while."),
        _ => format!("{company} turned the question down (status {status})."),
    };
    // What a broken server says helps nobody.
    if said.is_empty() || status >= 500 {
        why
    } else {
        format!("{why} It says: {said}")
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::net::TcpListener;
    use std::time::Instant;

    use super::*;

    fn talk() -> Talk {
        Talk {
            system: "Be kind".into(),
            turns: vec![
                vec![("Hi".into(), Some("Hello".into()))],
                vec![
                    ("Beds?".into(), Some("SEARCH: beds".into())),
                    ("Three.".into(), None),
                ],
            ],
            max: 99,
        }
    }

    /// A server that answers one request with `status` and `parts`, and tells what it was asked.
    fn server(status: u16, parts: Vec<String>, hang: bool) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            let mut heard = Vec::new();
            let mut buf = [0; 4096];
            loop {
                let n = c.read(&mut buf).unwrap();
                heard.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&heard).to_lowercase();
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let len = head.split("content-length: ").nth(1).unwrap();
                if body.len() >= len.lines().next().unwrap().parse().unwrap() {
                    break;
                }
            }
            let _ = tx.send(String::from_utf8(heard).unwrap());
            write!(c, "HTTP/1.1 {status} X\r\nconnection: close\r\n\r\n").unwrap();
            for p in parts {
                let _ = c.write_all(p.as_bytes());
                let _ = c.flush();
                std::thread::sleep(Duration::from_millis(20));
            }
            if hang {
                std::thread::sleep(Duration::from_secs(20));
            }
        });
        (at, rx)
    }

    fn remote(id: &str, server: String) -> Remote {
        let store = Credentials::memory();
        store.write_account("s", "a", b"k3y").unwrap();
        Remote {
            model: Online::find(id).unwrap(),
            key: store.read_account("s", "a").unwrap().unwrap(),
            server,
        }
    }

    /// The answer, whether it was cut off, and the request.
    fn ask(id: &str, status: u16, events: &[Value]) -> (Result<(String, bool), String>, String) {
        let mut parts = Vec::new();
        for e in events {
            // Split anywhere, also inside of a letter's bytes on the way.
            let line = format!("event: x\ndata: {e}\n\n");
            let (a, b) = line.split_at(line.len() / 3);
            parts.extend([a.to_owned(), b.to_owned()]);
        }
        let (at, heard) = server(status, parts, false);
        let (mut said, mut end) = (String::new(), None);
        let result = remote(id, at).generate(&talk(), &mut |r| {
            match r {
                Reply::Text(t) => said += t,
                Reply::End { cut } => end = Some(*cut),
                _ => {}
            }
            true
        });
        let result = result.map(|()| (said, end.expect("an end")));
        (result, heard.recv().unwrap())
    }

    fn sent(request: &str) -> Value {
        serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
    }

    #[test]
    fn the_catalogue_is_consistent() {
        for (i, m) in ONLINE.iter().enumerate() {
            assert!(ONLINE[..i].iter().all(|o| o.id != m.id));
            assert!(super::super::models::Model::find(m.id).is_none());
        }
        for p in Provider::ALL {
            assert!(ONLINE.iter().any(|m| m.provider == p));
            assert!(p.server().starts_with("https://"));
        }
    }

    #[test]
    fn claude_is_asked_and_heard() {
        let (answer, request) = ask(
            "claude-opus-5-6",
            200,
            &[
                json!({"type": "message_start", "message": {}}),
                json!({"type": "content_block_delta", "delta": {"type": "thinking_delta", "thinking": "hm"}}),
                json!({"type": "ping"}),
                json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "Drei "}}),
                json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "Bäume"}}),
                json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}}),
            ],
        );
        assert_eq!(answer.unwrap(), ("Drei Bäume".into(), false));
        assert!(request.starts_with("POST /v1/messages HTTP/1.1\r\n"));
        let head = request.to_lowercase();
        assert!(head.contains("x-api-key: k3y\r\n"));
        assert!(head.contains("anthropic-version: 2026-10-21\r\n"));
        assert!(head.contains("anthropic-beta: server-side-fallback-2026-07-01\r\n"));
        let body = sent(&request);
        assert_eq!(body["model"], "claude-opus-5-6");
        assert_eq!(body["system"], "Be kind");
        assert_eq!(body["max_tokens"], 99);
        assert_eq!(
            body["messages"],
            json!([
                {"role": "user", "content": "Hi"},
                {"role": "assistant", "content": "Hello"},
                {"role": "user", "content": "Beds?"},
                {"role": "assistant", "content": "SEARCH: beds"},
                {"role": "user", "content": "Three."},
            ])
        );
        // This API version takes none of these.
        for no in ["temperature", "top_p", "top_k", "thinking"] {
            assert!(body.get(no).is_none());
        }
    }

    #[test]
    fn openai_is_asked_and_heard() {
        let (answer, request) = ask(
            "gpt-6.3-astra",
            200,
            &[
                json!({"type": "response.created"}),
                json!({"type": "response.output_text.delta", "delta": "Three"}),
                json!({"type": "response.incomplete",
                       "response": {"incomplete_details": {"reason": "max_output_tokens"}}}),
            ],
        );
        assert_eq!(answer.unwrap(), ("Three".into(), true));
        assert!(request.starts_with("POST /v1/responses HTTP/1.1\r\n"));
        assert!(
            request
                .to_lowercase()
                .contains("authorization: bearer k3y\r\n")
        );
        let body = sent(&request);
        assert_eq!(body["store"], false);
        assert_eq!(body["instructions"], "Be kind");
        assert_eq!(
            body["input"][1],
            json!({"role": "assistant", "content": "Hello"})
        );
    }

    #[test]
    fn gemini_is_asked_and_heard() {
        let (answer, request) = ask(
            "gemini-helium",
            200,
            &[
                json!({"candidates": [{"content": {"parts": [{"text": "hm", "thought": true}, {"text": "Three "}]}}]}),
                json!({"candidates": [{"content": {"parts": [{"text": "beds"}]}, "finishReason": "STOP"}]}),
            ],
        );
        assert_eq!(answer.unwrap(), ("Three beds".into(), false));
        assert!(request.starts_with(
            "POST /v1beta/models/gemini-helium:streamGenerateContent?alt=sse HTTP/1.1\r\n"
        ));
        assert!(request.to_lowercase().contains("x-goog-api-key: k3y\r\n"));
        let body = sent(&request);
        assert_eq!(body["systemInstruction"]["parts"][0]["text"], "Be kind");
        assert_eq!(
            body["contents"][1],
            json!({"role": "model", "parts": [{"text": "Hello"}]})
        );
    }

    #[test]
    fn what_goes_wrong_is_told() {
        let error = |id, status, e: Value| {
            // As plain JSON, not as an event.
            let (at, _) = server(status, vec![e.to_string()], false);
            remote(id, at).generate(&talk(), &mut |_| true).unwrap_err()
        };
        let e = json!({"error": {"type": "authentication_error", "message": "invalid x-api-key"}});
        assert!(error("claude-opus-5-6", 401, e).contains("Anthropic didn't accept the API key"));
        let e = json!({"error": {"details": [{"reason": "API_KEY_INVALID"}], "message": "No"}});
        assert!(error("gemini-helium", 400, e).contains("Google didn't accept the API key"));
        let e = json!({"error": {"code": "insufficient_quota", "message": "Quota"}});
        assert!(error("gpt-6-luna", 429, e).contains("no credit left"));
        let e = error("claude-opus-5-6", 529, json!({}));
        assert_eq!(
            e,
            "Anthropic has a problem right now. Try again in a while."
        );
        // A redirect isn't followed.
        assert!(error("gpt-6-luna", 307, json!({})).contains("status 307"));

        let refusal = json!({"type": "message_delta", "delta": {"stop_reason": "refusal"}});
        let (answer, _) = ask("claude-opus-5-6", 200, &[refusal]);
        assert_eq!(answer.unwrap_err(), "Claude declined to answer this.");
        let half = json!({"type": "response.output_text.delta", "delta": "Thr"});
        let (answer, _) = ask("gpt-6-luna", 200, &[half]);
        assert!(answer.unwrap_err().contains("ended the answer early"));
    }

    #[test]
    fn stopping_does_not_wait_for_the_server() {
        let (at, _) = server(200, vec![], true);
        let start = Instant::now();
        let mut calls = 0;
        let stopped = remote("claude-opus-5-6", at).generate(&talk(), &mut |_| {
            calls += 1;
            calls < 3
        });
        assert_eq!(stopped, Ok(()));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn long_chats_lose_their_oldest_turns() {
        let mut t = talk();
        t.turns[0][0].1 = Some("x".repeat(MOST_HISTORY));
        let (_, body) = body(Online::find("gpt-6-luna").unwrap(), &t);
        assert_eq!(body["input"].as_array().unwrap().len(), 3);
    }

    /// Adds an entry to the real keychain and removes it again.
    #[test]
    #[ignore = "uses the system's keychain"]
    fn real_keychain() {
        let (store, service) = (Credentials::system(), "de.zekro.hako.test");
        store.write_account(service, "a", b"one").unwrap();
        store.write_account(service, "a", b"two").unwrap();
        let found = store.read_account(service, "a").unwrap();
        assert!(store.delete_account(service, "a").unwrap());
        assert_eq!(found.unwrap().secret(), b"two");
        assert!(store.read_account(service, "a").unwrap().is_none());
    }

    #[test]
    fn keys_are_sent_as_they_are() {
        assert!(plausible("sk-ant-api03_x"));
        for bad in ["", "two words", "a\nb", "schlüssel"] {
            assert!(!plausible(bad), "{bad}");
        }
    }
}
