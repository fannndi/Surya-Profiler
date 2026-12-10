//! Privacy patcher tests (host; no device, no /system access).

use super::dex;
use super::jar;
use super::script;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

const FIXTURE: &[u8] = include_bytes!("../../tests/fixtures/privacy/target.dex");

fn tmpdir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "surya-privacy-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn dex_fixture_is_patchable_and_verifiable() {
    let mut dex = FIXTURE.to_vec();
    assert!(dex::has_method(
        &dex,
        "Ltest/Target;",
        "isSecureLocked",
        "()Z"
    ));
    let patch = dex::patch_boolean_false(&mut dex, "Ltest/Target;", "isSecureLocked", "()Z")
        .expect("patch");
    assert!(patch.insns_size >= 2);
    dex::verify_false(&dex, "Ltest/Target;", "isSecureLocked", "()Z").expect("verify");
    // The unrelated method is still present.
    assert!(dex::has_method(
        &dex,
        "Ltest/Target;",
        "other",
        "()Ljava/lang/String;"
    ));
    // The header was refreshed.
    assert_ne!(&dex[8..12], &FIXTURE[8..12]);
}

#[test]
fn dex_patch_is_idempotent() {
    let mut once = FIXTURE.to_vec();
    dex::patch_boolean_false(&mut once, "Ltest/Target;", "isSecureLocked", "()Z").unwrap();
    let mut twice = once.clone();
    dex::patch_boolean_false(&mut twice, "Ltest/Target;", "isSecureLocked", "()Z").unwrap();
    dex::verify_false(&twice, "Ltest/Target;", "isSecureLocked", "()Z").unwrap();
    assert_eq!(once, twice);
}

#[test]
fn missing_method_is_an_error() {
    let mut dex = FIXTURE.to_vec();
    let e = dex::patch_boolean_false(&mut dex, "Ltest/Target;", "nope", "()Z").unwrap_err();
    assert!(e.contains("not found"), "{e}");
}

#[test]
fn jar_repack_preserves_other_entries() {
    let dir = tmpdir("jar");
    let input = dir.join("in.jar");
    let output = dir.join("out.jar");
    {
        let mut w = zip::ZipWriter::new(File::create(&input).unwrap());
        let opts: zip::write::FileOptions<'_, ()> =
            zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.start_file("classes.dex", opts).unwrap();
        w.write_all(FIXTURE).unwrap();
        w.start_file("note.txt", opts).unwrap();
        w.write_all(b"keep me").unwrap();
        w.finish().unwrap();
    }
    let patch =
        jar::patch_jar(&input, &output, "Ltest/Target;", "isSecureLocked", "()Z").expect("repack");
    assert_eq!(patch.entry, "classes.dex");
    let mut z = zip::ZipArchive::new(File::open(&output).unwrap()).unwrap();
    let mut dex = Vec::new();
    std::io::Read::read_to_end(&mut z.by_name("classes.dex").unwrap(), &mut dex).unwrap();
    dex::verify_false(&dex, "Ltest/Target;", "isSecureLocked", "()Z").unwrap();
    let mut note = String::new();
    std::io::Read::read_to_string(&mut z.by_name("note.txt").unwrap(), &mut note).unwrap();
    assert_eq!(note, "keep me");
    assert_ne!(patch.stock_sha256, patch.patched_sha256);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn real_jar_if_env_is_set() {
    let Ok(input) = std::env::var("SURYAPROFILER_PRIVACY_JAR") else {
        return;
    };
    let (class, method, proto) = if input.contains("miui-services") {
        (
            "Lcom/android/server/wm/WindowStateAnimatorImpl;",
            "isAllowedDisableScreenshot",
            "(Lcom/android/server/wm/WindowState;)Z",
        )
    } else {
        (
            "Lcom/android/server/wm/WindowState;",
            "isSecureLocked",
            "()Z",
        )
    };
    let dir = tmpdir("real");
    let out = dir.join("out.jar");
    let patch = jar::patch_jar(Path::new(&input), &out, class, method, proto).expect("real patch");
    let mut z = zip::ZipArchive::new(File::open(&out).unwrap()).unwrap();
    let mut dex = Vec::new();
    std::io::Read::read_to_end(&mut z.by_name(&patch.entry).unwrap(), &mut dex).unwrap();
    dex::verify_false(&dex, class, method, proto).expect("real verify");
    assert_ne!(patch.stock_sha256, patch.patched_sha256);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn boot_script_has_the_hash_gate_and_bind_mount() {
    let script = script::boot_script(&[script::Mount {
        stock: "/system/framework/services.jar",
        patched: "/data/adb/suryaprofiler/privacy/services.jar",
        stock_sha256: "aaaa",
        patched_sha256: "bbbb",
    }]);
    assert!(script.starts_with("#!/system/bin/sh"));
    assert!(script.contains("mount -o bind"));
    assert!(script.contains("stock hash mismatch"));
    assert!(script.contains("aaaa"));
    assert!(script.contains("bbbb"));
    assert!(script.contains("boot counter"));
}

#[test]
fn unapply_without_a_mount_skips_the_zygote_restart() {
    // No manifest + never-mounted jars (umount answers failure): restarting
    // zygote would kill every app for a no-op. The undo must report
    // success without touching setprop.
    let dir = tmpdir("unapply-nomount");
    let prop_flag = dir.join("setprop-ran");
    fs::write(
        dir.join("nsenter.sh"),
        "#!/bin/sh\nexit 1\n", // every umount fails (EINVAL-equivalent)
    )
    .unwrap();
    fs::write(
        dir.join("setprop.sh"),
        format!(
            "#!/bin/sh\ntouch {:?}\nexit 0\n",
            prop_flag.display().to_string()
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for s in ["nsenter.sh", "setprop.sh"] {
            fs::set_permissions(dir.join(s), fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    std::env::set_var("SURYAPROFILER_NSENTER_BIN", dir.join("nsenter.sh"));
    std::env::set_var("SURYAPROFILER_SETPROP_BIN", dir.join("setprop.sh"));
    let result = super::apply::unapply_now();
    std::env::remove_var("SURYAPROFILER_NSENTER_BIN");
    std::env::remove_var("SURYAPROFILER_SETPROP_BIN");

    assert!(result.is_ok(), "{result:?}");
    assert!(
        !prop_flag.exists(),
        "zygote must not be restarted for a no-op undo"
    );
    let _ = fs::remove_dir_all(&dir);
}
