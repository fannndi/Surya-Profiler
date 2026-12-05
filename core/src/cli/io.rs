//! Panic-free stdout/stderr writers (a closed pipe must not abort a
//! `--json` consumer such as the app).

use std::io::Write;

pub(super) fn out(line: impl std::fmt::Display) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

pub(super) fn err(line: impl std::fmt::Display) {
    let _ = writeln!(std::io::stderr(), "{line}");
}
