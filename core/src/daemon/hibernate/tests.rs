use super::*;
use std::fs;
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "surya-hibernate-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn pid(root: &Path, id: u32, cmdline: &str, adj: i32) {
    let dir = root.join(id.to_string());
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("cmdline"), cmdline.as_bytes()).unwrap();
    fs::write(dir.join("oom_score_adj"), format!("{adj}\n")).unwrap();
}

#[test]
fn selects_only_background_processes_of_the_package() {
    let root = temp_dir("select");
    pid(&root, 1, "com.foo\u{0}", 900);
    pid(&root, 2, "com.foo\u{0}", 100); // foreground main process
    pid(&root, 3, "com.bar\u{0}", 900);
    pid(&root, 4, "com.foo:remote\u{0}", 900);
    assert!(has_background_process(&root, "com.foo"));
    assert!(has_background_process(&root, "com.bar"));
    // A package with only a foreground process has nothing to stop.
    let fg_only = temp_dir("select-fg-only");
    pid(&fg_only, 1, "com.foo\u{0}", 100);
    assert!(!has_background_process(&fg_only, "com.foo"));
    let _ = fs::remove_dir_all(root);
    let _ = fs::remove_dir_all(fg_only);
}

#[test]
fn visible_process_blocks_force_stop() {
    let root = temp_dir("visible");
    pid(&root, 1, "com.foo\u{0}", 900);
    pid(&root, 2, "com.foo\u{0}", 100);
    assert!(has_visible(&root, "com.foo"));
    assert!(!has_visible(&root, "com.bar"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn missing_oom_adj_is_not_foreground() {
    let root = temp_dir("missing");
    let dir = root.join("7");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("cmdline"), "com.foo\u{0}").unwrap();
    assert!(has_background_process(&root, "com.foo"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn empty_root_is_empty() {
    let root = temp_dir("empty");
    assert!(!has_background_process(&root, "com.foo"));
    let _ = fs::remove_dir_all(root);
}
