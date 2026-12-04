# Profile procedure

This document describes how to instrument the engine code and how to profile a program with [Tracy](https://github.com/wolfpld/tracy), through the `fresnel_profile` crate (see [`overview.md`](../design/overview.md)). It covers the Tracy version to use, the instrumentation macros and functions, and how to record a profile with or without the Tracy interface.

## 1. Get Tracy

`fresnel_profile` bundles the client of Tracy **0.15.0**. Tracy refuses to read data from another version, so its tools must be the same version.

Download the archive of your platform from the [Tracy 0.15.0 release](https://github.com/wolfpld/tracy/releases/tag/v0.15.0) (`windows-0.15.0.zip` or `linux-0.15.0.zip`) and extract it. It holds:

| Tool              | Use                                                     |
|-------------------|---------------------------------------------------------|
| `tracy-profiler`  | The Tracy interface: records and shows the profile      |
| `tracy-capture`   | Records a profile to a `.tracy` file, without interface |
| `tracy-csvexport` | Lists the zones of a `.tracy` file as CSV               |

## 2. Instrument the code

A crate of the engine depends on `fresnel_profile` and marks its work with:

| Item                                     | Use                                                                      |
|------------------------------------------|--------------------------------------------------------------------------|
| `fresnel_profile::zone!("name")`         | Measures a zone, from this line to the end of the enclosing block        |
| `fresnel_profile::zone_named(name)`      | Measures a zone named at run time, until the guard it returns is dropped |
| `fresnel_profile::mark_frame()`          | Marks the end of a frame, once per frame, on the thread that drives them |
| `fresnel_profile::set_thread_name(name)` | Names the calling thread, once, at its start                             |

```rust
fn update(world: &mut World) {
    fresnel_profile::zone!("update");
    // ...
}
```

`zone_named` is for names known only at run time, such as the systems of the ECS: Tracy copies the name each time, so `zone!` is the cheaper choice for a literal.

A zone measures a piece of work: a system, a job, a pass. It is not placed inside a loop over entities, tiles or pixels: when profiling is enabled, each zone costs a few nanoseconds.

## 3. Enable profiling

Without the `tracy` feature of `fresnel_profile`, the instrumentation compiles to nothing. To profile, build with the feature, for example with the example of the crate:

```
cargo run -p fresnel_profile --example zones --features tracy
```

Profile a release build to measure real performance: `--release`.

## 4. Record a profile

### With the interface

1. Start `tracy-profiler`.
2. Start the program built with the `tracy` feature.
3. In `tracy-profiler`, connect to the program, listed under its name. The zones, the frames and the threads show up live.

The program keeps the data in memory until Tracy connects, so the start of the program is recorded too.

### Without the interface

Useful for an agent or a script: the profile is read as text.

1. Start `tracy-capture`, which waits for the program:

   ```
   tracy-capture -o profile.tracy -f -a 127.0.0.1
   ```

2. Start the program built with the `tracy` feature, with the environment variable `TRACY_NO_EXIT=1`, so that it waits for `tracy-capture` to receive all the data before it exits.
3. List the zones, with their count and their durations:

   ```
   tracy-csvexport profile.tracy
   ```

`profile.tracy` can also be opened later in `tracy-profiler`.
