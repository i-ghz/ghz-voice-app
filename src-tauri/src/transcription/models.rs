//! The Whisper models, and how they come to this Mac.
//!
//! They come from the repository of whisper.cpp on Hugging Face, at one fixed revision. The size
//! and the SHA-256 of each file are written here: a file that differs is deleted.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::blocking::Client;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::failure::Failure;

const SOURCE: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1";

pub struct Model {
    pub file: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

pub const RECOMMENDED: &str = "ggml-large-v3-turbo-q5_0.bin";

pub const ALL: &[Model] = &[
    Model {
        file: "ggml-base.bin",
        name: "Base",
        about: "Small and fast. Makes mistakes, mostly outside English.",
        bytes: 147_951_465,
        sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
    },
    Model {
        file: RECOMMENDED,
        name: "Large v3 Turbo, compressed",
        about: "The best choice for most people, in any language.",
        bytes: 574_041_195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    },
    Model {
        file: "ggml-large-v3-turbo.bin",
        name: "Large v3 Turbo",
        about: "The same model, not compressed. Three times the memory.",
        bytes: 1_624_555_275,
        sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69",
    },
];

/// The name of a file in the `models` folder, and nothing that could lead out of it.
pub fn is_model_name(file: &str) -> bool {
    let safe = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    file.starts_with("ggml-") && file.ends_with(".bin") && file.chars().all(safe)
}

/// The smallest Whisper there is, compressed, takes 30 MB.
const LEAST_BYTES: u64 = 10_000_000;

/// False for a file that is only a part of a model: a copy or a disk that stopped in the middle.
pub fn is_whole(path: &Path) -> bool {
    let Ok(bytes) = path.metadata().map(|file| file.len()) else {
        return false;
    };
    let file = path.file_name().unwrap_or_default();
    match ALL.iter().find(|model| model.file == file) {
        Some(model) => bytes == model.bytes,
        None => bytes >= LEAST_BYTES,
    }
}

/// A line of the list in the window.
#[derive(Serialize, Debug, PartialEq)]
pub struct Listed {
    pub file: String,
    pub name: String,
    pub about: String,
    pub bytes: u64,
    pub installed: bool,
    pub recommended: bool,
}

/// The models above, then the ones that the person put in the folder.
pub fn list(folder: &Path) -> Vec<Listed> {
    let known = ALL.iter().map(|model| Listed {
        file: model.file.into(),
        name: model.name.into(),
        about: model.about.into(),
        bytes: model.bytes,
        installed: folder.join(model.file).exists(),
        recommended: model.file == RECOMMENDED,
    });
    let mut others: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            Some((
                entry.file_name().into_string().ok()?,
                entry.metadata().ok()?,
            ))
        })
        .filter(|(file, _)| is_model_name(file) && ALL.iter().all(|m| m.file != file))
        .map(|(file, meta)| Listed {
            name: file
                .trim_start_matches("ggml-")
                .trim_end_matches(".bin")
                .into(),
            about: "A file you put in the folder.".into(),
            bytes: meta.len(),
            installed: true,
            recommended: false,
            file,
        })
        .collect();
    others.sort_by(|a, b| a.file.cmp(&b.file));
    known.chain(others).collect()
}

/// For the downloads: https only, and a limit for each step but none for the whole file.
pub fn client() -> Client {
    Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(60))
        .build()
        .expect("an HTTP client with fixed settings")
}

/// Downloads a model. `progress` receives the bytes that arrived.
pub fn download(
    client: &Client,
    model: &Model,
    folder: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(u64),
) -> Result<(), Failure> {
    fetch(client, SOURCE, model, folder, cancel, progress)
}

fn fetch(
    client: &Client,
    source: &str,
    model: &Model,
    folder: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Result<(), Failure> {
    let disk = |error: std::io::Error| {
        Failure::new(
            format!("Could not write the model on the disk: {error}."),
            format!("model: {error}"),
        )
    };
    let network = |_| {
        Failure::new(
            "The download stopped. Check your connection, then try again.",
            "model: network error",
        )
    };
    fs::create_dir_all(folder).map_err(disk)?;
    let part = Part(folder.join(format!("{}.part", model.file)));
    let mut file = File::create(&part.0).map_err(disk)?;

    let mut answer = client
        .get(format!("{source}/{}", model.file))
        .send()
        .map_err(|_| network(()))?;
    if !answer.status().is_success() {
        let status = answer.status().as_u16();
        return Err(Failure::new(
            format!("Hugging Face refused the download (HTTP {status}). Try again later."),
            format!("model: HTTP {status}"),
        ));
    }

    let mut hash = Sha256::new();
    let mut arrived = 0;
    let mut block = vec![0; 256 * 1024];
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(Failure::new("Download cancelled.", "model: cancelled"));
        }
        let read = answer.read(&mut block).map_err(|_| network(()))?;
        if read == 0 {
            break;
        }
        arrived += read as u64;
        if arrived > model.bytes {
            break; // not the file we know: the check below refuses it
        }
        hash.update(&block[..read]);
        file.write_all(&block[..read]).map_err(disk)?;
        progress(arrived);
    }
    let hash: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if arrived != model.bytes || hash != model.sha256 {
        return Err(Failure::new(
            "The file is not the one that was expected, so it was deleted. Try again.",
            format!("model: {arrived} bytes, wrong size or SHA-256"),
        ));
    }
    file.sync_all().map_err(disk)?;
    fs::rename(&part.0, folder.join(model.file)).map_err(disk)
}

/// Deletes what a download left when the app was stopped in the middle: up to 1.6 GB.
pub fn delete_parts(folder: &Path) {
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = file.file_name();
        let model = name.to_str().and_then(|name| name.strip_suffix(".part"));
        if model.is_some_and(is_model_name) {
            let _ = fs::remove_file(file.path());
        }
    }
}

/// The file of a download that is not finished. It is deleted however the download ends.
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Answer, Server};

    const SMALL: Model = Model {
        file: "ggml-test.bin",
        name: "Test",
        about: "",
        bytes: 5,
        // printf hello | shasum -a 256
        sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
    };

    fn try_with(answer: Answer, cancelled: bool) -> (Result<(), Failure>, Vec<String>, u64) {
        let folder = tempfile::tempdir().unwrap();
        let server = Server::start([answer]);
        let mut arrived = 0;
        let result = fetch(
            &Client::builder().no_proxy().build().unwrap(),
            &server.url,
            &SMALL,
            folder.path(),
            &AtomicBool::new(cancelled),
            |bytes| arrived = bytes,
        );
        let files = fs::read_dir(folder.path()).unwrap().flatten();
        let files = files
            .map(|f| f.file_name().into_string().unwrap())
            .collect();
        (result, files, arrived)
    }

    #[test]
    fn the_right_file_takes_its_place() {
        let (result, files, arrived) = try_with(Answer::bytes(200, b"hello", 5), false);
        assert_eq!(result, Ok(()));
        assert_eq!(files, ["ggml-test.bin"]);
        assert_eq!(arrived, 5);
    }

    #[test]
    fn nothing_is_left_of_a_wrong_or_cut_download() {
        for (answer, told) in [
            (Answer::bytes(200, b"hellO", 5), "not the one"),
            (Answer::bytes(200, b"hello, but longer", 17), "not the one"),
            (Answer::bytes(200, b"hel", 5), "stopped"),
            (Answer::json(404, "{}"), "HTTP 404"),
        ] {
            let (result, files, _) = try_with(answer, false);
            let shown = result.unwrap_err().shown;
            assert!(shown.contains(told), "{shown}");
            assert!(files.is_empty(), "{files:?}");
        }
        let (result, files, _) = try_with(Answer::bytes(200, b"hello", 5), true);
        assert!(result.unwrap_err().shown.contains("cancelled"));
        assert!(files.is_empty());
    }

    #[test]
    fn only_a_plain_file_name_is_accepted() {
        assert!(ALL
            .iter()
            .all(|m| is_model_name(m.file) && m.sha256.len() == 64));
        assert!(is_model_name("ggml-small.en-q5_1.bin"));
        for bad in [
            "../ggml-base.bin",
            "ggml-/../../x.bin",
            "ggml-base.bin.part",
            "base.bin",
            "",
        ] {
            assert!(!is_model_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_model_of_the_person_is_listed_after_ours() {
        let folder = tempfile::tempdir().unwrap();
        for file in [
            "ggml-mine.bin",
            "ggml-base.bin",
            "notes.txt",
            "ggml-base.bin.part",
        ] {
            fs::write(folder.path().join(file), "x").unwrap();
        }
        let list = list(folder.path());
        assert_eq!(list.len(), ALL.len() + 1);
        assert!(list[0].installed && !list[1].installed);
        assert_eq!((list[3].name.as_str(), list[3].bytes), ("mine", 1));

        delete_parts(folder.path());
        assert!(!folder.path().join("ggml-base.bin.part").exists());
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 3);
    }

    /// Asks Hugging Face for the head of each file. Not in the check: it needs the network.
    #[test]
    #[ignore = "needs the network"]
    fn the_models_are_where_we_say() {
        for model in ALL {
            let answer = client()
                .head(format!("{SOURCE}/{}", model.file))
                .send()
                .unwrap();
            assert!(answer.status().is_success(), "{}", model.file);
        }
    }
}
