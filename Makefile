.PHONY: check fmt lint test demo e2e live-smoke

# Must be green before every commit.
check:
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings
	cargo test

fmt:
	cargo fmt

lint:
	cargo clippy --all-targets -- -D warnings

test:
	cargo test

demo:
	cargo run -- --source mock --demo-history 30d

e2e:
	scripts/e2e.sh

# Real network; never part of check.
live-smoke:
	cargo test -- --ignored
