//! `npm run bench`, or `cargo run --release --example bench -- <files.wav>`. An example, and not a
//! second program of the app: it is never put in `GHZ Voice.app`.

fn main() {
    if let Err(problem) = ghz_voice_lib::bench::run(std::env::args().skip(1)) {
        eprintln!("{problem}");
        std::process::exit(1);
    }
}
