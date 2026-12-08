# Logging

> Living document. Implemented in `fresnel_core::log` ([issue #5](https://github.com/PolyFacto/Fresnel/issues/5)).

## Goals

- One logging path for the whole engine and its games: no `println!` (enforced by `clippy::print_stdout`/`print_stderr`).
- Logs a player can send with a bug report: the file must hold everything up to a crash.
- A log call that is filtered out must cost nothing measurable, so engine code can log freely.

## Usage

| Macro | Level | Use |
|---|---|---|
| `error!` | Error | Something failed |
| `warn!` | Warn | Degraded but still working |
| `info!` | Info | Lifecycle events |
| `debug!`, `trace!` | Debug, Trace | Development; **compiled out of release builds** |
| `log!(level, …)` | Any | Level chosen at runtime |
| `log_every!(interval, level, …)` | Any | Messages that may repeat every frame |

All macros take `format!` syntax and only evaluate their arguments when the record passes the filters.
`log_every!` lets one message through per interval at its call site and appends
`(N similar messages suppressed)` to the next one.

The application calls `fresnel_core::log::init(LogConfig { .. })` once at startup. Until then, every call is discarded.

## Line format

```text
2026-12-08T10:15:32.123Z WARN  [main] fresnel_render::pipeline: atlas reloaded
```

Timestamp in **UTC** (ISO 8601, milliseconds), level, thread name (or id), module path of the call site, message.
UTC needs no time zone database and makes logs from players in different countries directly comparable.

## Filtering

Two layers:

1. **Compile time**: `STATIC_MAX_LEVEL` is `Trace` in debug builds and `Info` in release builds. Calls above it are
   removed by the compiler.
2. **Runtime**: a `Filter` with a default level and per-module overrides. An override applies to the module and its
   submodules (respecting `::` boundaries); the longest matching module wins. Text syntax, also read from the
   `FRESNEL_LOG` environment variable by `Filter::from_env_or`:

   ```text
   warn,fresnel_render=debug,fresnel_ecs::query=trace
   ```

The call site first compares the level with an atomic holding the most verbose level any module can emit (one
relaxed load). Only records passing it take the read lock of the per-module filter.

Measured with `cargo bench -p fresnel_core --bench filtered_log` (release, Windows desktop, December 2026):
a runtime-filtered `info!` costs the same as an empty loop iteration (≈ 0.4 ns); a `debug!` in release costs nothing.

## Outputs

- **Console**: standard error, colored when it is a terminal. Colors are disabled by `NO_COLOR` or when output is
  redirected. On Windows, ANSI support is enabled on the console through `SetConsoleMode` (the only `unsafe` code of
  `fresnel_core`, isolated in `log::console`).
- **File**: plain text, created with its directories and truncated at startup (one file per session).

Writes are **synchronous** and the file is flushed after every line: a crash loses nothing. Each output formats into a
reused buffer and writes a line with a single call under its own mutex, so lines from different threads never
interleave. Messages are formatted outside of any lock, so code formatting a message may itself log.
A dedicated writer thread would lower the cost of emitted records, at the price of losing the last lines on a crash;
it will only be considered if measurements show logging I/O in frame time.

## Not covered yet

- Writing panics to the log file (follow-up issue).
- Log file rotation, in-editor log panel, in-game console: added with the features that need them.
