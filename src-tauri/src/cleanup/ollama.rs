//! A text model on this Mac, in Ollama. The app does not install or start Ollama.

use std::time::{Duration, Instant};

use reqwest::blocking::Client;
use serde_json::{json, Value};

use crate::failure::Failure;

pub const URL: &str = "http://127.0.0.1:11434";

/// Loading a model takes a while: it is done while the person talks, not when the text waits.
const LOADING: Duration = Duration::from_secs(60);

/// Without the proxy of the system and without redirections: Ollama is on this Mac.
pub fn client() -> Client {
    Client::builder()
        .connect_timeout(Duration::from_secs(1))
        .timeout(Duration::from_secs(60))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("an HTTP client with fixed settings")
}

/// The models that are already on this Mac. Ollama also lists the ones that run on its own servers,
/// with the address of the server: a text sent to them would leave the Mac.
pub fn models(client: &Client, url: &str) -> Result<Vec<String>, Failure> {
    list(client.get(format!("{url}/api/tags")))
}

fn list(request: reqwest::blocking::RequestBuilder) -> Result<Vec<String>, Failure> {
    let answer = json_of(request)?;
    let models = answer.get("models").and_then(Value::as_array);
    let is_here = |model: &&Value| {
        let server = model.get("remote_host").and_then(Value::as_str);
        server.unwrap_or_default().is_empty()
    };
    let name = |model: &Value| Some(model.get("name")?.as_str()?.to_owned());
    let here = models.into_iter().flatten().filter(is_here);
    Ok(here.filter_map(name).collect())
}

/// `model`: empty for the first one that Ollama has.
pub fn ask(
    client: &Client,
    url: &str,
    model: &str,
    system: &str,
    text: &str,
    patience: Duration,
) -> Result<String, Failure> {
    let deadline = Instant::now() + patience;
    let model = pick(client, url, model, patience)?;
    let left = deadline.saturating_duration_since(Instant::now());
    let request = client.post(format!("{url}/api/generate")).timeout(left);
    let answer = json_of(request.json(&json!({
        "model": model,
        "system": system,
        "prompt": text,
        "stream": false,
        "think": false,
        "options": options(),
    })))?;
    let text = answer.get("response").and_then(Value::as_str);
    match text {
        Some(text) if answer.get("done_reason") != Some(&json!("length")) => Ok(text.to_owned()),
        _ => Err(Failure::new(
            "Ollama did not finish its answer.",
            "ollama: answer cut",
        )),
    }
}

/// The same for the two requests: with others, Ollama loads the model again.
fn options() -> Value {
    // Five minutes of speech, twice, with the rules around them.
    json!({ "temperature": 0.2, "num_ctx": 8192, "num_predict": 4096 })
}

/// Asks Ollama to load the model, and nothing else: there is no text in this request.
pub fn warm_up(client: &Client, url: &str, model: &str) -> Result<(), Failure> {
    let model = pick(client, url, model, LOADING)?;
    let request = client.post(format!("{url}/api/generate")).timeout(LOADING);
    json_of(request.json(&json!({ "model": model, "stream": false, "options": options() })))
        .map(|_| ())
}

/// The name of a model that is on this Mac, or why there is none.
fn pick(client: &Client, url: &str, model: &str, patience: Duration) -> Result<String, Failure> {
    let here = list(client.get(format!("{url}/api/tags")).timeout(patience))?;
    let first = here.first().ok_or_else(|| {
        Failure::new(
            "Ollama has no model on this Mac yet. Install one, for example with: ollama pull mistral",
            "ollama has no model",
        )
    })?;
    let model = if model.is_empty() { first } else { model };
    // Ollama lists "mistral:latest" and also accepts "mistral".
    let is_it =
        |name: &String| name.strip_suffix(":latest").unwrap_or(name) == model || name == model;
    if !here.iter().any(is_it) {
        return Err(no_such_model());
    }
    Ok(model.to_owned())
}

fn no_such_model() -> Failure {
    Failure::new(
        "Ollama does not have this model on this Mac. Choose another one in Settings.",
        "ollama: no such model",
    )
}

fn json_of(request: reqwest::blocking::RequestBuilder) -> Result<Value, Failure> {
    let answer = request.send().map_err(|error| {
        if error.is_timeout() && !error.is_connect() {
            Failure::new("Ollama took too long.", "ollama: timeout")
        } else {
            Failure::new(
                "Ollama does not answer. Start it, then try again.",
                "ollama: no answer",
            )
        }
    })?;
    let status = answer.status().as_u16();
    match status {
        200 => answer.json().map_err(|_| {
            Failure::new(
                "Ollama sent an answer that is not JSON.",
                "ollama: not JSON",
            )
        }),
        404 => Err(no_such_model()),
        _ => Err(Failure::new(
            format!("Ollama has a problem (HTTP {status})."),
            format!("ollama: HTTP {status}"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Answer, Server};

    const LONG: Duration = Duration::from_secs(10);

    #[test]
    fn an_answer_that_is_late_is_not_waited_for() {
        // Accepts the connection and never answers.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", silent.local_addr().unwrap());
        let started = Instant::now();
        let failure = ask(
            &client(),
            &url,
            "",
            "rules",
            "hello",
            Duration::from_millis(300),
        )
        .unwrap_err();
        assert_eq!(failure.shown, "Ollama took too long.");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_model_is_loaded_without_any_text() {
        let server = Server::start([
            Answer::json(200, r#"{"models": [{"name": "one:7b"}]}"#),
            Answer::json(200, r#"{"done_reason": "load"}"#),
        ]);
        assert_eq!(warm_up(&client(), &server.url, ""), Ok(()));
        let request = &server.requests()[1];
        assert!(request.contains(r#""model":"one:7b""#));
        assert!(!request.contains("prompt"));
    }

    #[test]
    fn without_a_chosen_model_the_first_one_answers() {
        let server = Server::start([
            Answer::json(
                200,
                r#"{"models": [{"name": "one:7b"}, {"name": "two:3b"}]}"#,
            ),
            Answer::json(200, r#"{"response": "Hello.", "done_reason": "stop"}"#),
        ]);
        assert_eq!(
            ask(&client(), &server.url, "", "rules", "hello", LONG).unwrap(),
            "Hello."
        );
        assert!(server.requests()[1].contains(r#""model":"one:7b""#));
    }

    #[test]
    fn a_cut_answer_a_missing_model_and_no_ollama_are_failures() {
        let server = Server::start([
            Answer::json(200, r#"{"models": [{"name": "one:latest"}]}"#),
            Answer::json(200, r#"{"response": "Hel", "done_reason": "length"}"#),
            Answer::json(200, r#"{"models": [{"name": "two"}]}"#),
        ]);
        let ask = |url: &str| {
            ask(&client(), url, "one", "rules", "hello", LONG)
                .unwrap_err()
                .shown
        };
        assert_eq!(ask(&server.url), "Ollama did not finish its answer.");
        assert!(ask(&server.url).contains("does not have this model"));
        assert!(ask("http://127.0.0.1:1").contains("does not answer"));
    }

    #[test]
    fn a_model_that_runs_on_the_servers_of_ollama_receives_nothing() {
        let list = r#"{"models": [
            {"name": "big:120b-cloud", "remote_host": "https://ollama.example.com:443"},
            {"name": "small:3b"}
        ]}"#;
        let server = Server::start([Answer::json(200, list), Answer::json(200, list)]);
        assert_eq!(models(&client(), &server.url).unwrap(), ["small:3b"]);
        assert!(ask(
            &client(),
            &server.url,
            "big:120b-cloud",
            "rules",
            "hello",
            LONG
        )
        .is_err());
        assert!(server.requests().iter().all(|r| r.starts_with("GET ")));
    }
}
