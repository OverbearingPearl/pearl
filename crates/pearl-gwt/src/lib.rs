//! Stories in Given-When-Then clauses, with their side effects in a room.
//!
//! A story is one test written as the three sentences a person would say: the
//! state it starts in, the one action it takes, and what is then seen. The
//! `gwt!` macro turns those sentences into a test whose name is the sentences,
//! and hands the body a [`Story`] to work inside.
//!
//! The shape is three sentences and a body:
//!
//! ```text
//! gwt! {
//!     given "a queue"
//!     when "a task is asked for"
//!     then "the task is handed back" {
//!         assert!(queue.next().is_some(), "nothing was handed back");
//!     }
//! }
//! ```
//!
//! That story is filed as
//! `given_a_queue_when_a_task_is_asked_for_then_the_task_is_handed_back`, so a
//! failure in the run names the three sentences instead of a line number.
//! A body that needs nothing but its own values needs no room at all, and the
//! framework audits it anyway: a story with no effects and nothing left
//! behind fails only when its `then` fails.
//!
//! A story that does need a place to write in asks for one:
//!
//! ```
//! use pearl_gwt::Story;
//!
//! let mut story = Story::begin("readme", &[], None);
//! let note = story.file("note.txt");
//! std::fs::write(&note, "the lexer").unwrap();
//! assert_eq!(std::fs::read_to_string(&note).unwrap(), "the lexer");
//! story.finish(Ok(()));
//! ```
//!
//! # The room
//!
//! `story.dir()` is a directory of the story's own, under the target
//! directory, deleted when the story passes and kept when it fails so the
//! files that explain the failure are still there. `story.file("out.txt")`
//! names a file in it and refuses an absolute path or a `..`.
//!
//! A story may not write into the working directory. That one rule is what
//! keeps a run honest: a test that drops a log beside the crate leaves the
//! repository different every time it runs, and the next reader cannot tell
//! what is source and what is a leftover.
//!
//! # The effects
//!
//! A story that reaches outside its room has to say so, once, at the top of
//! the macro:
//!
//! ```text
//! gwt! {
//!     effects(home);
//!     given "a story that keeps a configuration at home"
//!     when "it starts"
//!     then "HOME is a directory inside the story" {
//!         assert!(story.home().is_some(), "the home was not made");
//!     }
//! }
//! ```
//!
//! The tickets are `home`, `env` and `process`:
//!
//! - `home` makes `HOME`, `USERPROFILE` and the `XDG_*` directories point
//!   inside the story, so a program that keeps a configuration keeps it where
//!   the story can read it and nobody else can.
//! - `env` allows [`Story::env`] to set any other variable.
//! - `process` allows [`Story::command`], [`Story::spawn`] and
//!   [`Story::run`] to start a program, in the story's directory.
//!
//! Asking for an effect that was not declared fails where it is asked for, so
//! the declaration and the body cannot drift apart. Declaring an effect and
//! never using it fails too. Both failures name the line to write.
//!
//! # What is audited
//!
//! When a story ends, the framework compares the world it started in with the
//! world it left: every environment variable (a change nobody declared, a
//! change to a variable the story set itself), the working directory and its
//! entries, and the effects that were declared and never used. A difference is
//! a failure that names the variable or the file. A story with no effects and
//! no leak therefore fails only when its `then` fails.
//!
//! The audit runs while the environment the story changed is still in place.
//! Only a story that holds the lock -- one that declared `home` or `env` --
//! compares variables, because the environment belongs to the process:
//! stories run in parallel threads over it, and a story that asked for
//! nothing cannot be the one that moved `HOME`. Comparing it anyway meant
//! blaming whichever story had the bad luck to finish beside another's
//! `set_var`. The price is that a raw `set_var` in a story that declared no
//! effect is not caught by the audit; the effect inventory in the source is
//! what names it, and it is greppable.
//!
//! A synchronous story is wrapped so that a failing `then` still gets the
//! audit and the cleanup; the original panic is resumed afterwards,
//! unchanged. An asynchronous story is not wrapped -- `catch_unwind` needs a
//! synchronous body -- so its audit and cleanup happen at the end of a passing
//! story and its `Drop` alone cleans up after a failing one.
//!
//! # The name of this crate
//!
//! `gwt!` expands to paths rooted at `::pearl_gwt`, so a crate that renames
//! the dependency loses the expansion. The name is part of the interface.

#![warn(missing_docs)]

pub use pearl_gwt_macros::gwt;

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Mutex, MutexGuard};

/// What a failing clause leaves behind, as `catch_unwind` caught it.
pub type Payload = Box<dyn Any + Send + 'static>;

/// Writing the environment is not safe beside another reader, so a story that
/// declares `env` or `home` holds this for as long as it runs.
static ENVIRONMENT: Mutex<()> = Mutex::new(());

/// The tickets a story may declare, named after what they let it touch.
const TICKETS: [&str; 3] = ["home", "env", "process"];

/// One story's room and the account of what it touched outside it.
///
/// `gwt!` makes one of these and hands it to the body as `story`. A story
/// written by hand (a test of the framework itself) calls [`Story::begin`].
pub struct Story {
    id: &'static str,
    root: PathBuf,
    tickets: Vec<&'static str>,
    used: BTreeSet<&'static str>,
    home: Option<PathBuf>,
    ours: Vec<(OsString, Option<OsString>, OsString)>,
    baseline_env: BTreeMap<OsString, OsString>,
    baseline_cwd: PathBuf,
    baseline_entries: Vec<OsString>,
    lock: Option<MutexGuard<'static, ()>>,
    finished: bool,
}

impl Story {
    /// Opens a room for one story, under `tmp` when the harness gives one.
    ///
    /// `id` names the story and the directory it is given; it is the name the
    /// test is filed under. `tickets` is the effect declaration from `gwt!`,
    /// and `tmp` is `option_env!("CARGO_TARGET_TMPDIR")`.
    ///
    /// # Panics
    ///
    /// Panics when a ticket is not one of `home`, `env` and `process`, or when
    /// the room cannot be made.
    pub fn begin(id: &'static str, tickets: &'static [&'static str], tmp: Option<&'static str>) -> Story {
        for ticket in tickets {
            assert!(
                TICKETS.contains(ticket),
                "`{ticket}` is not an effect: the tickets are `home`, `env` and `process`"
            );
        }
        let base = tmp.map_or_else(std::env::temp_dir, PathBuf::from);
        // The id carries the test binary's name in front of the story's, so
        // two binaries that happen to share a story name cannot share a room.
        let root = base.join("gwt").join(id);
        // The hold comes first: the baseline has to be the world the story
        // starts in, not one another story has half put back.
        let lock = if tickets.contains(&"home") || tickets.contains(&"env") {
            Some(lock())
        } else {
            None
        };
        let baseline_env = std::env::vars_os().collect();
        // The room is made here, not on first use: a program the story starts
        // is started in it, and a program cannot start in a directory that
        // does not exist.
        std::fs::create_dir_all(&root).unwrap_or_else(|e| {
            panic!("cannot make the room {}: {e}", root.display());
        });
        let baseline_cwd = std::env::current_dir().unwrap_or_default();
        let baseline_entries = entries(&baseline_cwd);
        let mut story = Story {
            id,
            root,
            tickets: tickets.to_vec(),
            used: BTreeSet::new(),
            home: None,
            ours: Vec::new(),
            baseline_env,
            baseline_cwd,
            baseline_entries,
            lock,
            finished: false,
        };
        if story.tickets.contains(&"home") {
            story.make_home();
        }
        story
    }

    /// The story's name, as the test is filed under it.
    pub fn id(&self) -> &'static str {
        self.id
    }

    /// The story's directory, made on first use.
    ///
    /// # Panics
    ///
    /// Panics when the directory cannot be made.
    pub fn dir(&mut self) -> &Path {
        if !self.root.exists() {
            std::fs::create_dir_all(&self.root)
                .unwrap_or_else(|e| panic!("cannot make {}: {e}", self.root.display()));
        }
        &self.root
    }

    /// A file inside the story's directory, with its parent made.
    ///
    /// # Panics
    ///
    /// Panics when `name` is absolute or contains `..`, so a story cannot walk
    /// out of its room by naming a path.
    pub fn file(&mut self, name: &str) -> PathBuf {
        let named = Path::new(name);
        assert!(
            !named.is_absolute(),
            "a story's file is named inside its room, not {name}"
        );
        assert!(
            !named
                .components()
                .any(|part| matches!(part, Component::ParentDir)),
            "a story's file is named inside its room, and {name} walks out of it"
        );
        let path = self.root.join(named);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .unwrap_or_else(|e| panic!("cannot make {}: {e}", parent.display()));
        }
        path
    }

    /// The story's home, when it declared `home`.
    pub fn home(&self) -> Option<&Path> {
        self.home.as_deref()
    }

    /// Sets an environment variable for the length of the story.
    ///
    /// The variable is put back when the story ends, whether it passed or
    /// failed. Requires the `env` ticket.
    ///
    /// # Panics
    ///
    /// Panics when the story did not declare `effects(env)`.
    pub fn env(&mut self, key: &str, value: impl AsRef<OsStr>) -> &mut Story {
        self.require("env");
        self.set(OsStr::new(key), value.as_ref());
        self
    }

    /// A command that starts in the story's directory.
    ///
    /// Requires the `process` ticket.
    ///
    /// # Panics
    ///
    /// Panics when the story did not declare `effects(process)`.
    pub fn command(&mut self, program: impl AsRef<OsStr>) -> Command {
        self.require("process");
        let dir = self.dir().to_path_buf();
        let mut command = Command::new(program);
        command.current_dir(dir);
        command
    }

    /// Runs a command to the end and hands back what it wrote.
    ///
    /// Requires the `process` ticket.
    ///
    /// # Panics
    ///
    /// Panics when the story did not declare `effects(process)`, or when the
    /// program cannot be started or read.
    pub fn run(&mut self, mut command: Command) -> Output {
        self.require("process");
        let program = format!("{:?}", command.get_program());
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        // A program starts where the story lives, so that what it writes is
        // inside the room the audit owns; a caller that named a directory
        // keeps it.
        if command.get_current_dir().is_none() {
            command.current_dir(&self.root);
        }
        let child = command
            .spawn()
            .unwrap_or_else(|e| panic!("cannot start {program}: {e}"));
        child
            .wait_with_output()
            .unwrap_or_else(|e| panic!("cannot read {program}: {e}"))
    }

    /// Starts a command and hands back a guard that kills it if it outlives
    /// the statement it is bound to.
    ///
    /// Requires the `process` ticket.
    ///
    /// # Panics
    ///
    /// Panics when the story did not declare `effects(process)`, or when the
    /// program cannot be started.
    pub fn spawn(&mut self, mut command: Command) -> Running {
        self.require("process");
        let program = format!("{:?}", command.get_program());
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        // A program starts where the story lives, so that what it writes is
        // inside the room the audit owns; a caller that named a directory
        // keeps it.
        if command.get_current_dir().is_none() {
            command.current_dir(&self.root);
        }
        let child = command
            .spawn()
            .unwrap_or_else(|e| panic!("cannot start {program}: {e}"));
        Running { child: Some(child) }
    }

    /// Ends the story: audits what it touched, puts the machine back, and
    /// removes the room when the story left nothing behind.
    ///
    /// `body` is what `catch_unwind` caught around the clauses. A failing body
    /// is resumed after the audit, so the failure the person reads is the one
    /// the clause raised, not the audit's.
    ///
    /// # Panics
    ///
    /// Panics when the story left a side effect behind (a variable set or
    /// removed without being put back, the working directory changed or
    /// added to, a declared effect never used). The message names each one and
    /// the directory that was kept.
    pub fn finish(mut self, body: Result<(), Payload>) {
        let findings = self.audit();
        self.restore();
        self.finished = true;
        let kept = !findings.is_empty() || body.is_err();
        if !kept {
            let _ = std::fs::remove_dir_all(&self.root);
        }
        let report = self.report(&findings, kept);
        match body {
            Err(payload) => {
                if !findings.is_empty() {
                    eprintln!("{report}");
                }
                std::panic::resume_unwind(payload);
            }
            Ok(()) => {
                if !findings.is_empty() {
                    panic!("{report}");
                }
            }
        }
    }

    /// Makes the home a story keeps its configuration in: a directory of its
    /// own, named by the environment the platform and `XDG` agree on.
    fn make_home(&mut self) {
        self.used.insert("home");
        let home = self.root.join("home");
        let mut dirs = vec![home.clone()];
        for room in ["config", "cache", "data", "state"] {
            dirs.push(home.join(room));
        }
        for dir in &dirs {
            std::fs::create_dir_all(dir)
                .unwrap_or_else(|e| panic!("cannot make {}: {e}", dir.display()));
        }
        self.set(OsStr::new("HOME"), &home);
        self.set(OsStr::new("USERPROFILE"), &home);
        self.set(OsStr::new("XDG_CONFIG_HOME"), home.join("config"));
        self.set(OsStr::new("XDG_CACHE_HOME"), home.join("cache"));
        self.set(OsStr::new("XDG_DATA_HOME"), home.join("data"));
        self.set(OsStr::new("XDG_STATE_HOME"), home.join("state"));
        self.home = Some(home);
    }

    /// Writes one variable, remembering the value it had first.
    fn set(&mut self, key: &OsStr, value: impl AsRef<OsStr>) {
        let value = value.as_ref().to_os_string();
        let original = std::env::var_os(key);
        match self.ours.iter_mut().find(|(named, _, _)| named == key) {
            Some(slot) => slot.2 = value.clone(),
            None => self
                .ours
                .push((key.to_os_string(), original, value.clone())),
        }
        // SAFETY: a story that writes the environment holds `ENVIRONMENT`, so
        // no other story is reading or writing it while this call runs.
        unsafe { std::env::set_var(key, &value) };
    }

    /// Refuses an effect the story did not declare, and records the one it did.
    fn require(&mut self, ticket: &'static str) {
        assert!(
            self.tickets.contains(&ticket),
            "story {} uses the `{ticket}` effect without declaring it: write \
             `effects({ticket});` at the top of its `gwt!`",
            self.id
        );
        self.used.insert(ticket);
    }

    /// Compares the machine now with the machine the story started with.
    fn audit(&self) -> Vec<String> {
        let mut findings = Vec::new();
        let ours: BTreeSet<&OsString> = self.ours.iter().map(|(key, _, _)| key).collect();
        // The environment is only this story's to read while it holds the
        // hold. A story without it cannot have written a variable through the
        // framework, and another story writing one is not its doing.
        let now: BTreeMap<OsString, OsString> = if self.lock.is_some() {
            std::env::vars_os().collect()
        } else {
            self.baseline_env.clone()
        };
        for (key, value) in &now {
            if ours.contains(key) {
                continue;
            }
            match self.baseline_env.get(key) {
                None => findings.push(format!(
                    "{} was set and not put back",
                    show(key.as_os_str())
                )),
                Some(before) if before != value => findings.push(format!(
                    "{} was changed and not put back",
                    show(key.as_os_str())
                )),
                Some(_) => {}
            }
        }
        for key in self.baseline_env.keys() {
            if !ours.contains(key) && !now.contains_key(key) {
                findings.push(format!(
                    "{} was removed and not put back",
                    show(key.as_os_str())
                ));
            }
        }
        for (key, _, value) in &self.ours {
            if std::env::var_os(key).as_deref() != Some(value.as_os_str()) {
                findings.push(format!(
                    "{} was changed again after the story set it",
                    show(key.as_os_str())
                ));
            }
        }
        match std::env::current_dir() {
            Ok(dir) if dir == self.baseline_cwd => {}
            Ok(dir) => findings.push(format!(
                "the working directory was moved to {}",
                dir.display()
            )),
            Err(_) => findings.push(String::from("the working directory is gone")),
        }
        let now_entries = entries(&self.baseline_cwd);
        for entry in &now_entries {
            if !self.baseline_entries.contains(entry) {
                findings.push(format!(
                    "{} appeared in the working directory",
                    show(entry)
                ));
            }
        }
        for entry in &self.baseline_entries {
            if !now_entries.contains(entry) {
                findings.push(format!(
                    "{} disappeared from the working directory",
                    show(entry)
                ));
            }
        }
        for ticket in &self.tickets {
            if !self.used.contains(ticket) {
                findings.push(format!("`effects({ticket})` is declared and never used"));
            }
        }
        findings
    }

    /// Puts back every variable the story wrote and lets the next one run.
    fn restore(&mut self) {
        for (key, original, _) in &self.ours {
            // SAFETY: the story still holds `ENVIRONMENT` here, or held it
            // while it wrote, and `restore` runs inside the same story.
            unsafe {
                match original {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
        self.ours.clear();
        self.lock.take();
    }

    /// What the person reads when the story did not put the machine back.
    fn report(&self, findings: &[String], kept: bool) -> String {
        let mut report = format!("story {} did not put the machine back:", self.id);
        for finding in findings {
            report.push_str("\n  ");
            report.push_str(finding);
        }
        if kept {
            report.push_str(&format!(
                "\nthe story's directory was kept: {}",
                self.root.display()
            ));
        }
        report
    }
}

impl Drop for Story {
    /// A story dropped without `finish` (an asynchronous body panicked, or a
    /// body written by hand returned early) still puts the machine back.
    fn drop(&mut self) {
        if !self.finished {
            self.restore();
            self.finished = true;
        }
    }
}

/// A child a story started, killed when the guard drops.
///
/// Without the guard a failing story leaves a program running against the
/// story's directory after the directory is gone, and the next run inherits
/// its output. [`Running::wait`] ends it by hand and hands back what it wrote.
pub struct Running {
    child: Option<Child>,
}

impl Running {
    /// The child itself, for a story that has to watch it.
    ///
    /// # Panics
    ///
    /// Panics when [`Running::wait`] already took the child.
    pub fn child(&mut self) -> &mut Child {
        self.child
            .as_mut()
            .expect("the child was already waited for")
    }

    /// Waits for it to end and hands back what it wrote.
    ///
    /// # Panics
    ///
    /// Panics when the child cannot be read.
    pub fn wait(mut self) -> Output {
        let child = self.child.take().expect("the child was already waited for");
        child
            .wait_with_output()
            .unwrap_or_else(|e| panic!("cannot read the child: {e}"))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// One variable's name, readable whether or not it is valid Unicode.
fn show(name: &OsStr) -> String {
    name.to_string_lossy().into_owned()
}

/// The entries of a directory, sorted, or nothing when it cannot be read.
fn entries(dir: &Path) -> Vec<OsString> {
    let mut names: Vec<OsString> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// The process-wide hold a story takes before it writes the environment.
fn lock() -> MutexGuard<'static, ()> {
    // A story that panicked while holding the lock poisoned it, but its
    // `Drop` put the variables back, so the lock is good to take again.
    ENVIRONMENT.lock().unwrap_or_else(|held| held.into_inner())
}
