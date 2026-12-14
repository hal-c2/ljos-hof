//! A `Terminal` whose program runs under `hof agent`, here an agent in
//! this process reached over socket pairs the test can cut.

mod support;

use std::thread;
use std::time::{Duration, Instant};

use hof_qml::Terminal;
use support::{PATIENCE, host, shown, shown_after};

#[test]
fn a_program_on_a_host_shows_here_and_takes_what_is_typed() {
    let (agent, _) = host("typed");
    let mut s = shown("typed", "echo ready; read x; echo got:$x; exit 5", -1);
    s.until_text("ready");
    assert_eq!(s.connection(), "up");
    assert!(s.remote_pane() >= 0);
    assert!(s.engine.get(s.t, Terminal::RUNNING).unwrap());
    s.type_text("hi\r");
    s.until_text("got:hi");
    s.until("its end", |s| {
        !s.engine.get(s.t, Terminal::RUNNING).unwrap()
    });
    assert_eq!(s.engine.get(s.t, Terminal::EXIT_CODE).unwrap(), 5);
    assert_eq!(s.remote_pane(), -1, "its pane there is gone");
    drop(s);
    let deadline = Instant::now() + PATIENCE;
    while !agent.is_idle() {
        assert!(Instant::now() < deadline, "the agent kept the pane");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_dropped_connection_shows_as_down_and_the_screen_stays() {
    let (_agent, made) = host("dropped");
    let mut s = shown(
        "dropped",
        "echo ready; while read x; do echo got:$x; done",
        -1,
    );
    s.until_text("ready");
    for c in made.lock().unwrap().drain(..) {
        let _ = c.shutdown(std::net::Shutdown::Both);
    }
    s.until("it to notice", |s| s.connection() != "up");
    assert!(s.text().contains("ready"), "the screen is kept");
    s.type_text("again\r");
    s.until_text("got:again");
    assert_eq!(s.connection(), "up");
    assert_eq!(s.text().matches("ready").count(), 1);
}

#[test]
fn a_restored_pane_its_host_forgot_starts_its_program_again() {
    let (_agent, _) = host("forgot");
    let mut s = shown("forgot", "echo fresh; read x", 4);
    s.until_text("fresh");
    assert_eq!(s.connection(), "up");
    assert_ne!(s.remote_pane(), 4);
}

#[test]
fn a_host_no_one_named_is_said() {
    let s = shown("nowhere", "true", -1);
    let error = s.engine.get(s.t, Terminal::ERROR).unwrap();
    assert!(error.contains("nowhere"), "{error:?}");
}

#[test]
fn what_an_agent_on_a_host_says_of_itself_is_shown_here() {
    let (_agent, _) = host("says");
    let mut s = shown(
        "says",
        "echo ready; printf '\\033]7701;waiting;codex\\007'; read x",
        -1,
    );
    s.until("its report", |s| {
        s.engine.get(s.t, Terminal::AGENT_STATE).unwrap() == "waiting"
    });
    assert_eq!(s.engine.get(s.t, Terminal::AGENT).unwrap(), "codex");
}

#[test]
fn an_agent_on_a_host_is_told_by_its_foreground_and_screen_there() {
    // A name no other test's program has: the tables are the process's.
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("fake-agent");
    std::fs::write(&script, "printf 'Proceed?\\n'; read x\n").unwrap();
    hof_qml::agents::set_tables(vec![hof_qml::agents::Table {
        name: "fake".into(),
        processes: vec!["fake-agent".into()],
        waiting: vec!["Proceed?".into()],
        working: Vec::new(),
    }]);
    let (_agent, _) = host("tables");
    let mut s = shown("tables", &format!("exec sh '{}'", script.display()), -1);
    // Looks run on the engine's clock, which a test window moves itself.
    let deadline = Instant::now() + PATIENCE;
    while s.engine.get(s.t, Terminal::AGENT_STATE).unwrap() != "waiting" {
        assert!(Instant::now() < deadline, "waiting for it: {:?}", s.text());
        thread::sleep(Duration::from_millis(5));
        s.window.advance(100).unwrap();
    }
    assert_eq!(s.engine.get(s.t, Terminal::AGENT).unwrap(), "fake");
}

#[test]
fn a_program_on_a_host_reads_and_writes_the_clipboard_here() {
    use ljos::prelude::*;
    let (_agent, _) = host("clipboard");
    // Raw, so the answer, with no newline, reaches it at once; the ESCs
    // taken out, so what it read shows as text.
    // The read is the program's first act, so the permission and the text
    // are there before it starts: set after, the read can come first and
    // wait on a question nobody answers.
    let mut s = shown_after(
        "clipboard",
        "stty raw -echo; printf '\\033]52;c;?\\007'; head -c 13 | tr -d '\\033'; \
         printf ' \\033]52;c;bGrDs3M=\\007done'; read y",
        -1,
        |engine, t| {
            engine
                .set(t, Terminal::CLIPBOARD_READ, "allow".to_owned())
                .unwrap();
            Platform::of(engine)
                .clipboard()
                .set_text(ClipboardMode::Clipboard, "hi")
                .unwrap();
        },
    );
    s.until_text("]52;c;aGk=\\ done");
    assert_eq!(
        Platform::of(&s.engine)
            .clipboard()
            .text(ClipboardMode::Clipboard)
            .as_deref(),
        Some("ljós")
    );
}

/// Where copies of remote files go, for every test here: the setting is
/// the process's, and tests run side by side.
fn cache() -> &'static std::path::Path {
    static CACHE: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let dir = CACHE.get_or_init(|| tempfile::tempdir().unwrap()).path();
    hof_qml::remote::set_cache_dir(dir);
    dir
}

#[test]
fn a_remote_programs_file_is_copied_here_and_the_copy_opened() {
    use ljos::prelude::*;
    let there = tempfile::tempdir().unwrap();
    let cache = cache();
    let remote = there.path().join("notes.md");
    std::fs::write(&remote, "# from there\n").unwrap();

    let (_agent, _) = host("opens");
    let mut s = shown("opens", "read x", -1);
    let urls = RecordedUrls::default();
    Platform::of(&s.engine).set_open_url(std::rc::Rc::new(urls.clone()));
    s.engine
        .set(s.t, Terminal::OPEN_URLS, "allow".to_owned())
        .unwrap();
    // Relative to where it is there: nothing here can say.
    for url in ["relative.desktop", "file:relative"] {
        let request = String::from_utf8(hof_vt::open_request(url)).unwrap();
        s.engine
            .invoke_by_name(s.t, "write", &[Value::from(request.as_str())])
            .unwrap();
    }
    let url = hof_remote::files::file_url(&remote);
    let request = String::from_utf8(hof_vt::open_request(&url)).unwrap();
    s.engine
        .invoke_by_name(s.t, "write", &[Value::from(request.as_str())])
        .unwrap();
    s.until("the copy to open", |_| !urls.urls().is_empty());
    let opened = urls.urls();
    assert_eq!(opened.len(), 1, "{opened:?}");
    let copy = hof_remote::files::path_of_url(&opened[0]).unwrap();
    let copy = std::path::PathBuf::from(String::from_utf8(copy).unwrap());
    assert!(copy.starts_with(cache.join("hosts/opens")), "{copy:?}");
    assert_ne!(copy, remote, "a copy, not the file there");
    assert_eq!(std::fs::read(&copy).unwrap(), b"# from there\n");

    let request = String::from_utf8(hof_vt::open_request("https://a.example")).unwrap();
    s.engine
        .invoke_by_name(s.t, "write", &[Value::from(request.as_str())])
        .unwrap();
    s.window.settle().unwrap();
    assert_eq!(urls.urls()[1..], ["https://a.example"]);
}

#[cfg(target_os = "linux")]
#[test]
fn a_remote_programs_folder_opens_where_that_machines_files_are_mounted() {
    use ljos::prelude::*;
    use std::os::unix::ffi::OsStrExt;
    /// Takes the mount away when the test ends, as it passes or fails,
    /// before what it is in is removed.
    struct Unmount(std::path::PathBuf);
    impl Drop for Unmount {
        fn drop(&mut self) {
            let _ = std::process::Command::new("fusermount3")
                .args(["-u", "-z", "-q"])
                .arg(&self.0)
                .status();
        }
    }
    let there = tempfile::tempdir().unwrap();
    let mounts = tempfile::tempdir().unwrap();
    let cache = cache();
    // Only the folder the test made is mounted, never all of this machine.
    hof_qml::remote::set_mounts(mounts.path(), there.path().as_os_str().as_bytes());
    let at = mounts.path().join("hosts/mounts");
    let _unmount = Unmount(at.clone());
    let folder = there.path().join("project");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("a.txt"), "a").unwrap();

    let (_agent, _) = host("mounts");
    let mut s = shown("mounts", "read x", -1);
    let urls = RecordedUrls::default();
    Platform::of(&s.engine).set_open_url(std::rc::Rc::new(urls.clone()));
    s.engine
        .set(s.t, Terminal::OPEN_URLS, "allow".to_owned())
        .unwrap();
    let url = hof_remote::files::file_url(&folder);
    let request = String::from_utf8(hof_vt::open_request(&url)).unwrap();
    s.engine
        .invoke_by_name(s.t, "write", &[Value::from(request.as_str())])
        .unwrap();
    s.until("the folder to open", |_| !urls.urls().is_empty());
    let opened = hof_remote::files::path_of_url(&urls.urls()[0]).unwrap();
    let opened = std::path::PathBuf::from(String::from_utf8(opened).unwrap());
    if !opened.starts_with(&at) {
        eprintln!("skipped: can't mount here; opened {opened:?}");
        return;
    }
    assert_eq!(opened, at.join("project"));
    // The folder there, not a copy: what is made there is in it.
    assert_eq!(std::fs::read(opened.join("a.txt")).unwrap(), b"a");
    std::fs::write(folder.join("b.txt"), "b").unwrap();
    assert_eq!(std::fs::read(opened.join("b.txt")).unwrap(), b"b");
    assert!(!cache.join("hosts/mounts").exists(), "nothing copied");
}
