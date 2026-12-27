//! A service with an OpenAI-compatible address (Groq, OpenAI, a server of yours), used with the
//! key of the person. Two calls exist: speech to text, and one answer of a text model.

use std::time::{Duration, Instant};

use reqwest::blocking::{multipart, Client, ClientBuilder, RequestBuilder};
use reqwest::Url;
use serde_json::{json, Value};

use crate::audio::convert::wav;
use crate::failure::Failure;
use crate::keys::Keys;

/// For one recording, retry included.
pub const PATIENCE: Duration = Duration::from_secs(60);

/// Neither follows a redirection: a key only goes to the address it was given for.
pub struct Clients {
    /// Uses the proxy of the system, if there is one.
    away: Client,
    /// For plain http, which is only accepted for this Mac: a proxy would take the key and the
    /// voice out of it.
    here: Client,
}

pub struct Service<'a> {
    client: &'a Client,
    url: String,
    key: Option<String>,
}

impl Default for Clients {
    fn default() -> Self {
        let client = || {
            Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(PATIENCE)
                .redirect(reqwest::redirect::Policy::none())
        };
        let build = |client: ClientBuilder| client.build().expect("fixed settings");
        Self {
            away: build(client()),
            here: build(client().no_proxy()),
        }
    }
}

/// The address without its last slash, or why it is refused. Plain http is only for this Mac.
pub fn check_url(url: &str) -> Result<String, Failure> {
    let refuse = |why: &str| Failure::new(why, "address of the service refused");
    let parsed = Url::parse(url.trim())
        .map_err(|_| refuse("This is not an address. It looks like https://api.example.com/v1."))?;
    let on_this_mac = matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if parsed.scheme() != "https" && !(parsed.scheme() == "http" && on_this_mac) {
        return Err(refuse("The address must start with https://."));
    }
    let has_more = !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some();
    if has_more {
        return Err(refuse("The address must have no password, ? or #."));
    }
    Ok(parsed.as_str().trim_end_matches('/').to_owned())
}

/// Only for an address that `check_url` gave.
fn needs_a_key(url: &str) -> bool {
    url.starts_with("https:")
}

/// The address is good, and its key is there if it needs one.
pub fn is_ready(url: &str, keys: &dyn Keys) -> bool {
    check_url(url).is_ok_and(|url| !needs_a_key(&url) || keys.has(&url))
}

impl<'a> Service<'a> {
    pub fn open(clients: &'a Clients, url: &str, keys: &dyn Keys) -> Result<Self, Failure> {
        let url = check_url(url)?;
        let key = keys.get(&url).map_err(|error| {
            Failure::new(
                "macOS did not let GHZ Voice read your key in the keychain.",
                format!("keychain: {error}"),
            )
        })?;
        if key.is_none() && needs_a_key(&url) {
            return Err(Failure::new(
                "There is no key for this service. Add it in Settings.",
                "no key",
            ));
        }
        let client = if needs_a_key(&url) {
            &clients.away
        } else {
            &clients.here
        };
        Ok(Self { client, url, key })
    }

    /// `language`: a code of two letters, or `None` to let the service find it.
    pub fn transcribe(
        &self,
        model: &str,
        samples: &[f32],
        language: Option<&str>,
        patience: Duration,
    ) -> Result<String, Failure> {
        let wav = wav(samples)
            .map_err(|e| Failure::new("Could not prepare the sound.", e.to_string()))?;
        let answer = self.send(patience, || {
            let file = multipart::Part::bytes(wav.clone())
                .file_name("dictation.wav")
                .mime_str("audio/wav")
                .expect("a fixed type");
            let mut form = multipart::Form::new()
                .part("file", file)
                .text("model", model.to_owned());
            if let Some(language) = language {
                form = form.text("language", language.to_owned());
            }
            self.client
                .post(format!("{}/audio/transcriptions", self.url))
                .multipart(form)
        })?;
        text_at(&answer, "/text")
    }

    /// Only the fields that every compatible service knows: some refuse a temperature.
    pub fn ask(
        &self,
        model: &str,
        system: &str,
        text: &str,
        patience: Duration,
    ) -> Result<String, Failure> {
        let body = json!({
            "model": model,
            "messages": [
                {"role": "system", "content": system},
                {"role": "user", "content": text},
            ],
        });
        let answer = self.send(patience, || {
            self.client
                .post(format!("{}/chat/completions", self.url))
                .json(&body)
        })?;
        if answer.pointer("/choices/0/finish_reason") == Some(&json!("length")) {
            return Err(Failure::new("The answer was cut.", "answer cut"));
        }
        text_at(&answer, "/choices/0/message/content")
    }

    /// Tries a second time after a network error, a limit or a problem of the service.
    fn send(
        &self,
        patience: Duration,
        request: impl Fn() -> RequestBuilder,
    ) -> Result<Value, Failure> {
        let deadline = Instant::now() + patience;
        let mut first = true;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let mut request = request().timeout(left);
            if let Some(key) = &self.key {
                request = request.bearer_auth(key);
            }
            let failure = match request.send() {
                Ok(answer) if answer.status().is_success() => {
                    return answer.json().map_err(|_| {
                        Failure::new("The service sent an answer that is not JSON.", "not JSON")
                    });
                }
                Ok(answer) => {
                    let status = answer.status().as_u16();
                    let mut failure = refusal(status, &answer.text().unwrap_or_default());
                    if let Some(key) = &self.key {
                        failure.shown = failure.shown.replace(key, "(your key)");
                    }
                    if status != 429 && status < 500 {
                        return Err(failure);
                    }
                    failure
                }
                Err(error) if error.is_timeout() => {
                    return Err(Failure::new("The service took too long.", "timeout"));
                }
                Err(_) => Failure::new(
                    "Could not reach the service. Check your connection.",
                    "network error",
                ),
            };
            if !std::mem::take(&mut first) || Instant::now() >= deadline {
                return Err(failure);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

fn text_at(answer: &Value, path: &str) -> Result<String, Failure> {
    let text = answer.pointer(path).and_then(Value::as_str);
    text.map(|text| text.trim().to_owned()).ok_or_else(|| {
        Failure::new(
            "The service sent an answer without a text.",
            "answer without a text",
        )
    })
}

/// Only the number goes in the log: what a service answers can repeat a part of the key.
fn refusal(status: u16, body: &str) -> Failure {
    let shown = match status {
        401 | 403 => "The service refused the key. Check it in Settings.".to_owned(),
        413 => "The recording is too long for this service.".to_owned(),
        429 => "The service says that you reached a limit. Try again later.".to_owned(),
        500.. => format!("The service has a problem (HTTP {status}). Try again later."),
        _ => {
            let body: Value = serde_json::from_str(body).unwrap_or_default();
            let said = body.pointer("/error/message").and_then(Value::as_str);
            let said: String = said.unwrap_or_default().chars().take(200).collect();
            format!("The service refused (HTTP {status}). {said}")
                .trim()
                .to_owned()
        }
    };
    Failure::new(shown, format!("HTTP {status}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::InMemory;
    use crate::testing::{Answer, Server};

    fn service<'a>(clients: &'a Clients, server: &Server) -> Service<'a> {
        let keys = InMemory::default();
        keys.set(&server.url, "test-key").unwrap();
        Service::open(clients, &server.url, &keys).unwrap()
    }

    #[test]
    fn only_a_safe_address_is_accepted() {
        assert_eq!(
            check_url(" https://api.example.com/v1/ ").unwrap(),
            "https://api.example.com/v1"
        );
        assert!(check_url("http://localhost:8080/v1").is_ok());
        assert!(check_url("http://[::1]:8080").is_ok());
        for bad in [
            "",
            "api.example.com",
            "http://api.example.com/v1",
            "http://localhost.example.com",
            "https://me:pass@example.com",
            "https://example.com/v1?key=1",
            "file:///etc/passwd",
        ] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_key_never_goes_to_another_address() {
        let clients = Clients::default();
        let keys = InMemory::default();
        keys.set("https://api.example.com/v1", "test-key").unwrap();
        for (url, is_good) in [
            ("https://api.example.com/v1/", true),
            ("https://api.example.org/v1", false),
            ("http://localhost:8080/v1", true), // a server on this Mac can go without a key
        ] {
            assert_eq!(
                Service::open(&clients, url, &keys).is_ok(),
                is_good,
                "{url}"
            );
            assert_eq!(is_ready(url, &keys), is_good, "{url}");
        }
    }

    #[test]
    fn a_dictation_is_one_request_with_the_model_and_the_language() {
        let server = Server::start([Answer::json(200, r#"{"text": " Bonjour. "}"#)]);
        let client = Clients::default();
        let text = service(&client, &server)
            .transcribe("some-model", &[0.1; 1600], Some("fr"), PATIENCE)
            .unwrap();
        assert_eq!(text, "Bonjour.");
        let [request] = server.requests().try_into().unwrap();
        assert!(request.starts_with("POST /audio/transcriptions "));
        assert!(request
            .to_lowercase()
            .contains("authorization: bearer test-key"));
        for part in ["some-model", "name=\"language\"\r\n\r\nfr", "RIFF"] {
            assert!(request.contains(part), "{part}");
        }
    }

    #[test]
    fn a_problem_of_the_service_is_tried_twice_and_a_refusal_once() {
        let server = Server::start([
            Answer::json(503, "{}"),
            Answer::json(200, r#"{"choices": [{"message": {"content": "ok"}}]}"#),
        ]);
        let client = Clients::default();
        assert_eq!(
            service(&client, &server)
                .ask("m", "s", "t", PATIENCE)
                .unwrap(),
            "ok"
        );
        assert_eq!(server.requests().len(), 2);

        let server = Server::start([Answer::json(
            401,
            r#"{"error": {"message": "bad test-key"}}"#,
        )]);
        let failure = service(&client, &server)
            .ask("m", "s", "t", PATIENCE)
            .unwrap_err();
        assert_eq!(server.requests().len(), 1);
        assert_eq!(failure.logged, "HTTP 401");
        assert!(!failure.shown.contains("test-key"));

        let said = r#"{"error": {"message": "bad test-key"}}"#;
        let server = Server::start([Answer::json(400, said)]);
        let failure = service(&client, &server)
            .ask("m", "s", "t", PATIENCE)
            .unwrap_err();
        assert_eq!(failure.logged, "HTTP 400");
        assert!(
            failure.shown.ends_with("bad (your key)"),
            "{}",
            failure.shown
        );
    }

    #[test]
    fn a_redirection_is_not_followed() {
        let other = Server::start([Answer::json(200, "{}")]);
        let server = Server::start([Answer::redirect(&other.url)]);
        let client = Clients::default();
        assert!(service(&client, &server)
            .ask("m", "s", "t", PATIENCE)
            .is_err());
        assert!(other.requests().is_empty());
    }

    #[test]
    fn a_cut_answer_is_refused() {
        let cut = r#"{"choices": [{"finish_reason": "length", "message": {"content": "half"}}]}"#;
        let server = Server::start([Answer::json(200, cut)]);
        assert!(service(&Clients::default(), &server)
            .ask("m", "s", "t", PATIENCE)
            .is_err());
    }

    #[test]
    fn a_service_that_never_answers_is_not_waited_for() {
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", silent.local_addr().unwrap());
        let (clients, keys) = (Clients::default(), InMemory::default());
        let service = Service::open(&clients, &url, &keys).unwrap();
        let started = Instant::now();
        let failure = service.ask("m", "s", "t", Duration::from_millis(300));
        assert_eq!(failure.unwrap_err().logged, "timeout");
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
