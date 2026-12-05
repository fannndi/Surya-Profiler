//! CLI usage text (split from `cli.rs` to keep the production cap).

pub(crate) const USAGE: &str =
    "usage: surya-prof <command> [--json] [--state-dir DIR] [--profiles FILE] [--config FILE]
commands:
  probe                 read device state (read-only)
  profiles              list bundled/available profiles
  plan <id>             validate a profile against the live device
  apply <id>            snapshot + write + verify (root)
  restore               write snapshot back + release all holds (root)
  clean                 release saver/input-suspend/thermal holds (root)
  verify <id>           check live values vs profile, detect drift
  status                active profile, snapshot, framework evidence
  insight <wakeups|topdrain|cpunow|cpufreq|uid|battery> [--mark]
                        read-only battery/heat snapshot (--mark = baseline)
  debug env             read-only live freq/thermal report (floor drift)
  trace qos [--seconds N]
                        capture cpu_frequency_limits from tracefs and
                        attribute the floor writer (root; default 30 s)
  log [--last N] [--follow] [--level LEVEL]  daemon log file (read-only)
  serve                 stdio daemon (JSON-lines on stdin/stdout)
  doctor [--fix-thermal]
                        environment self-check; --fix-thermal also removes
                        foreign thermal ships (root, daemon must be stopped)
  thermal-clean         remove an orphaned Surya thermal takeover (root)
  privacy <status|install|remove|apply|unapply>
                        bind-mount patched jars from /data; never /system
  catalog               dump the full parameter catalog as JSON
  apply runs one automatic re-plan pass when a governor switch reveals
                      previously hidden governor-specific nodes";
