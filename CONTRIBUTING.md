# Contributing

## Build and test

Requires Rust 1.85 or newer.

```bash
make check       # fmt + clippy -D warnings + all tests under temporary config/data roots
make demo        # cargo run -- --source mock --demo-history 30d
make e2e         # drive the real binary in tmux and save captures locally
make live-smoke  # ignored network tests; never part of make check
```

`make check` sets fresh temporary `HOME`/`XDG_CONFIG_HOME`/`XDG_DATA_HOME` directories. Never point
tests at the real config or data directory.

## Pull requests

- Keep each change focused and run `make check` before opening a PR.
- UI changes should include reviewed snapshots at 110×100, 100×60, 130×90, 53×116 and 116×50.
- Do not commit credentials, cookies, tokens, logs, databases or personal stash data.
- New behaviour needs a test; bug fixes start with a test that reproduces the bug.
