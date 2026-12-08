<!-- PR title must follow Conventional Commits: <type>(<scope>): <summary>. It becomes the squash commit on main. -->

## Summary

<!-- What changes, in a few lines. -->

## Motivation

<!-- Why. Link the issue (Closes #N) and any approved proposal this PR implements. -->

## How to test

<!-- Exact steps for the founder: commands to run, what to look at, expected result. -->

## Screenshots / video

<!-- Required for any visible change. -->

## Checklist

- [ ] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass
- [ ] No god object, no magic number, no duplicated code, no dead code (see coding conventions)
- [ ] Tests or benchmarks added for new behavior
- [ ] Profiling zones and counters added for new systems; before/after measurements if performance is affected
- [ ] `docs/` updated if the design changed
- [ ] No new dependency without approval
