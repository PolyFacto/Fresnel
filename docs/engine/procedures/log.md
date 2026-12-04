# Log procedure

This document describes how to log from the engine and from a game, and how to read what was logged, through the `fresnel_log` crate (see [`overview.md`](../design/overview.md)). It covers starting the logs, the levels, where the log files and the crash reports are written, and what a crash report holds.

## 1. Start the logs

The game starts the logs once, at its start, before anything else logs:

```rust
let config = fresnel_log::Config::new(directory, "my_game", "1.0.0");
fresnel_log::init(config)?;
```

| Setting        | Use                                                                                                |
|----------------|----------------------------------------------------------------------------------------------------|
| `directory`    | Folder of the log files and of the crash reports, created if it does not exist                     |
| `game_name`    | Names the log file, `<game_name>.log`, so it must be a valid file name. Shown in the crash reports |
| `game_version` | Shown in the log file and in the crash reports                                                     |
| `max_level`    | Most detailed level written: `Debug` in debug builds and `Info` in release builds by default       |
| `console`      | Whether each line is also written to the standard error output. On by default                      |

Before `init`, messages are dropped. The game calls `fresnel_log::flush()` before it exits, so that the last lines reach the file.

## 2. Log

A crate of the engine depends on `fresnel_log` and logs with its macros, which take the same arguments as `format!`:

| Macro                   | Use                                                                    |
|-------------------------|------------------------------------------------------------------------|
| `fresnel_log::error!()` | Something failed, and the game cannot do what was asked                |
| `fresnel_log::warn!()`  | Something unexpected happened, and the game carries on                 |
| `fresnel_log::info!()`  | A step worth knowing in the life of the game: start, loading, shutdown |
| `fresnel_log::debug!()` | Details useful to understand a bug                                     |
| `fresnel_log::trace!()` | Very detailed steps, enabled only to follow one problem                |

```rust
fresnel_log::info!("scene {name} loaded in {elapsed:?}");
```

The dependencies that log through the [`log`](https://crates.io/crates/log) facade, such as wgpu, write to the same file.

A log is not placed inside a loop over entities, tiles or pixels: each line is formatted and written to the file. Errors and warnings are written to the file at once; the other lines are buffered.

## 3. Read the log file

The log of the current run is `<directory>/<game_name>.log`. At the next start, it is renamed `<game_name>_<date>.log`, with the UTC date it was last written, and only the 5 most recent of these logs are kept. If an old log cannot be renamed or deleted, for example because another program holds it open, the game still logs, and the new log warns about it after its first line.

The first line gives the game, its version, the version of the engine and the UTC date of the start. Each line then gives the time since the start, the level, the thread and the module that logged it:

```
[     1.234s] WARN  [worker 3] fresnel_assets::load: texture grass.png is missing
```

## 4. Read a crash report

When a thread panics, the panic is logged as an error, and a crash report is written to `<directory>/crashes/crash_<date>.txt`. The report holds:

- the game and its version, the version of the engine, the UTC date, the platform;
- the thread that panicked, the message of the panic and its location in the code;
- the backtrace;
- the last 100 lines of the log.

The backtrace shows function names only in builds that keep their debug info.

Crash reports cover the panics of Rust code. A crash in native code, such as a driver or SDL3, does not write one.

## 5. Try it

The example of the crate writes a few lines, then panics:

```
cargo run -p fresnel_log --example crash
```

Its log file and its crash report are written to the `fresnel_log_example` folder of the temporary folder of the system.
