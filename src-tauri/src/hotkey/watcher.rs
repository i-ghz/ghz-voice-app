//! A thread that looks at a key or at a button for as long as the app wants it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};

use core_foundation::runloop::CFRunLoop;
use tauri::AppHandle;

use super::held::Held;
use crate::log::note;

/// Runs until the flag says to stop. Tells its run loop once everything is in place, and gives
/// `None` when macOS refuses.
type Run = fn(AppHandle, &mpsc::Sender<CFRunLoop>, &Arc<AtomicBool>, &Arc<Held>) -> Option<()>;

pub struct Watcher {
    run_loop: CFRunLoop,
    stopping: Arc<AtomicBool>,
    held: Arc<Held>,
    thread: JoinHandle<()>,
}

impl Watcher {
    /// `refused`: what the log says when macOS refuses.
    pub fn start(app: AppHandle, run: Run, refused: &'static str) -> Option<Self> {
        let (tell, told) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let held = Arc::new(Held::default());
        let (stopping_inside, held_inside) = (stopping.clone(), held.clone());
        let thread = thread::spawn(move || {
            if run(app, &tell, &stopping_inside, &held_inside).is_none() {
                note(refused);
            }
        });
        let run_loop = told.recv().ok()?;
        Some(Self {
            run_loop,
            stopping,
            held,
            thread,
        })
    }

    pub fn is_held(&self) -> bool {
        self.held.is_down()
    }

    /// False when macOS closed the door, for example after the permission was taken away.
    pub fn is_watching(&self) -> bool {
        !self.thread.is_finished()
    }

    pub fn stop(self) {
        // `run_loop.stop` is lost between two checks: the flag is not.
        self.stopping.store(true, Ordering::Release);
        self.run_loop.stop();
        let _ = self.thread.join();
    }
}
