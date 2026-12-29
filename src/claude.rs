//! Asks Claude a question through Claude Code, if that is installed. It runs without
//! tools or settings: boards can come from strangers, so all it can do is answer.

use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};

const ROLE: &str = "You help someone make sense of a pinboard they use for planning. Answer the \
    question at the top of the message, using the board below it. Write plain text that reads \
    well without rendering: short paragraphs, simple dashes for lists, no tables, no bold. Start \
    each point of a list with a short title and a colon, then say the rest in a sentence or two. \
    Call cards by their exact titles rather than their numbers.";

pub const MISSING: &str = "Claude Code isn't installed on this computer. Get it from \
    https://claude.com/claude-code, then run \"claude auth login\" in a terminal once.\n\n\
    Until then you can copy the text and paste it into Claude yourself.";
const SIGNED_OUT: &str = "Claude Code isn't signed in. Run \"claude auth login\" in a terminal \
    once, then ask again.";

/// Claude Code, on the search path or where its installer puts it. Apps started from a
/// menu often don't get the search path that a terminal has.
pub fn find() -> Option<PathBuf> {
    let names: &[&str] = match cfg!(windows) {
        true => &["claude.exe", "claude.cmd"],
        false => &["claude"],
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut folders: Vec<PathBuf> = std::env::split_paths(&path).collect();
    folders.extend(std::env::home_dir().map(|home| home.join(".local/bin")));
    // A relative folder would depend on where the app was started.
    let folders = folders.iter().filter(|f| f.is_absolute());
    folders
        .flat_map(|f| names.iter().map(|n| f.join(n)))
        .find(|file| file.is_file())
}

/// A question on its way. Dropping it stops Claude.
pub struct Asking {
    child: Arc<Mutex<Child>>,
    answer: Receiver<Result<String, String>>,
}

impl Asking {
    /// `done` is called from another thread when there is an answer.
    pub fn start(
        program: &Path,
        text: String,
        done: impl FnOnce() + Send + 'static,
    ) -> Result<Self, String> {
        let failed = |e: std::io::Error| format!("Couldn't start Claude Code: {e}");
        // Somewhere without project files, which it would otherwise look at.
        let folder = std::env::temp_dir().join("whiteboard-planner-ask");
        std::fs::create_dir_all(&folder).map_err(failed)?;
        let mut command = Command::new(program);
        command
            .args(["--print", "--output-format", "text", "--tools", ""])
            .args(["--safe-mode", "--strict-mcp-config"])
            .args(["--disable-slash-commands", "--no-session-persistence"])
            .args(["--system-prompt", ROLE])
            .current_dir(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().map_err(failed)?;
        let (stdin, stdout, stderr) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let child = Arc::new(Mutex::new(child));
        let (tx, answer) = channel();
        // Each pipe has its own thread, so none can fill up and block the others.
        std::thread::spawn(move || {
            // Fails if Claude quits early, and then its output says why.
            let _ = stdin.map(|mut pipe| pipe.write_all(text.as_bytes()));
        });
        let errors = std::thread::spawn(move || read(stderr));
        let running = child.clone();
        std::thread::spawn(move || {
            let output = read(stdout);
            let errors = errors.join().unwrap_or_default();
            let status = running
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .wait();
            let fine = status.is_ok_and(|s| s.success());
            let _ = tx.send(result(fine, &output, &errors));
            done();
        });
        Ok(Self { child, answer })
    }

    /// The answer, or what went wrong, once it is there.
    pub fn poll(&self) -> Option<Result<String, String>> {
        match self.answer.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("Claude Code stopped".into())),
        }
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        // Locked only while waiting for a process that has already closed its output.
        if let Ok(mut child) = self.child.try_lock() {
            let _ = child.kill();
        }
    }
}

fn read(pipe: Option<impl Read>) -> String {
    let mut bytes = vec![];
    let _ = pipe.map(|mut p| p.read_to_end(&mut bytes));
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

fn result(fine: bool, output: &str, errors: &str) -> Result<String, String> {
    if fine && !output.is_empty() {
        return Ok(output.to_owned());
    }
    let said = if output.is_empty() { errors } else { output };
    if said.contains("Not logged in") || said.contains("/login") {
        return Err(SIGNED_OUT.into());
    }
    Err(match said {
        "" => "Claude Code gave no answer".into(),
        _ => format!("Claude Code couldn't answer: {said}"),
    })
}

#[cfg(all(test, unix))]
pub mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    pub const FAKE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake-claude.sh");

    fn ask(text: &str) -> Result<String, String> {
        let asking = Asking::start(Path::new(FAKE), text.into(), || {}).unwrap();
        asking.answer.recv_timeout(Duration::from_secs(20)).unwrap()
    }

    #[test]
    fn answers_and_problems_come_back() {
        // More than fits in a pipe at once.
        let answer = ask(&format!("What now?\n{}", "x".repeat(300_000))).unwrap();
        assert!(answer.ends_with("What now?"), "{answer}");
        assert!(answer.contains("--tools  --safe-mode"), "{answer}");
        assert_eq!(ask("SIGNED-OUT"), Err(SIGNED_OUT.into()));
        assert!(Asking::start(Path::new("/no/such/claude"), String::new(), || {}).is_err());
    }

    #[test]
    fn dropping_a_question_stops_claude() {
        let asking = Asking::start(Path::new(FAKE), "SLOW".into(), || {}).unwrap();
        assert!(asking.poll().is_none());
        let child = asking.child.clone();
        drop(asking);
        let start = Instant::now();
        while child
            .try_lock()
            .is_ok_and(|mut c| c.try_wait().unwrap().is_none())
        {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
