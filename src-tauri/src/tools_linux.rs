//! Linux: which kind of screen this is, and how the small programs of the system are run.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};

/// None of these programs has a reason to take longer: one that does is stuck.
const PATIENCE: Duration = Duration::from_secs(2);

pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty())
}

pub struct Output {
    pub ok: bool,
    pub stdout: Vec<u8>,
}

/// Runs a program with `input`, or reads what it says when there is none. What it is given never
/// goes in its arguments, where the other programs could see it.
pub fn run(program: &str, args: &[&str], input: Option<&[u8]>) -> Result<Output> {
    let piped_if = |yes: bool| if yes { Stdio::piped() } else { Stdio::null() };
    let mut child = Command::new(program)
        .args(args)
        .env_remove("LD_LIBRARY_PATH") // of an AppImage: not for the programs of the system
        .stdin(piped_if(input.is_some()))
        // wl-copy and xclip stay behind to give the text: waiting for their output would last
        // until somebody copies something else.
        .stdout(piped_if(input.is_none()))
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| anyhow!("{program}: {error}"))?;
    if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
        let input = input.to_vec();
        thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    let reader = child.stdout.take().map(|mut stdout| {
        thread::spawn(move || {
            let mut read = Vec::new();
            let _ = stdout.read_to_end(&mut read);
            read
        })
    });
    let deadline = Instant::now() + PATIENCE;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{program}: no answer");
        }
        thread::sleep(Duration::from_millis(5));
    };
    let stdout = reader.and_then(|reader| reader.join().ok());
    Ok(Output {
        ok: status.success(),
        stdout: stdout.unwrap_or_default(),
    })
}
