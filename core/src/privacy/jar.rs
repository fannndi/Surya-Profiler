//! Jar read/patch/repack for the privacy framework patch.
//!
//! Every entry is copied byte-for-byte except the one `classes*.dex` that
//! contains the target method. The dex is patched in place (same size), so
//! the jar stays a normal framework jar; no signature exists to invalidate.

use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::Path;
use zip::write::FileOptions;
use zip::{ZipArchive, ZipWriter};

use super::dex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JarPatch {
    pub entry: String,
    pub method: String,
    pub stock_sha256: String,
    pub patched_sha256: String,
}

pub fn sha256_bytes(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(sha256_bytes(&data))
}

fn is_dex(name: &str) -> bool {
    name == "classes.dex"
        || name
            .strip_prefix("classes")
            .and_then(|s| s.strip_suffix(".dex"))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Copies `input` to `output`, replacing the dex that defines the method.
/// `output` should be a temp path; the caller renames it after verification.
pub fn patch_jar(
    input: &Path,
    output: &Path,
    class_name: &str,
    method: &str,
    proto: &str,
) -> Result<JarPatch, String> {
    let stock = fs::read(input).map_err(|e| format!("{}: {e}", input.display()))?;
    let stock_sha256 = sha256_bytes(&stock);

    let mut archive = ZipArchive::new(Cursor::new(stock.clone()))
        .map_err(|e| format!("{}: {e}", input.display()))?;
    let mut target: Option<(String, Vec<u8>)> = None;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().to_string();
        if !is_dex(&name) {
            continue;
        }
        let mut dex = Vec::new();
        entry.read_to_end(&mut dex).map_err(|e| e.to_string())?;
        if !dex::has_method(&dex, class_name, method, proto) {
            continue;
        }
        if target.is_some() {
            return Err(format!(
                "{method} found in more than one dex in {}",
                input.display()
            ));
        }
        dex::patch_boolean_false(&mut dex, class_name, method, proto)?;
        dex::verify_false(&dex, class_name, method, proto)?;
        target = Some((name, dex));
    }
    let Some((dex_entry, patched_dex)) = target else {
        return Err(format!(
            "{class_name}.{method}{proto} not found in {}",
            input.display()
        ));
    };

    let tmp = output.with_extension("tmp");
    let file = File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let mut writer = ZipWriter::new(file);
    let mut archive =
        ZipArchive::new(Cursor::new(stock)).map_err(|e| format!("{}: {e}", input.display()))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().to_string();
        let compression = entry.compression();
        let mode = entry.unix_mode().unwrap_or(0o644);
        let mut data = Vec::new();
        entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
        if name == dex_entry {
            data = patched_dex.clone();
        }
        let options: FileOptions<'_, ()> = FileOptions::default()
            .compression_method(compression)
            .unix_permissions(mode);
        writer
            .start_file(name.as_str(), options)
            .map_err(|e| e.to_string())?;
        writer.write_all(&data).map_err(|e| e.to_string())?;
    }
    writer.finish().map_err(|e| e.to_string())?;

    let patched = fs::read(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let patched_sha256 = sha256_bytes(&patched);
    fs::rename(&tmp, output).map_err(|e| format!("{}: {e}", output.display()))?;
    Ok(JarPatch {
        entry: dex_entry,
        method: method.to_string(),
        stock_sha256,
        patched_sha256,
    })
}
