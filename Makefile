.PHONY: check fmt lint test demo e2e live-smoke

# Must be green before every commit.
check:
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings
	@set -eu; cfg=$$(mktemp -d); home=$$(mktemp -d); \
		trap 'rm -rf "$$cfg" "$$home"' EXIT; \
		XDG_CONFIG_HOME=$$cfg HOME=$$home cargo test

fmt:
	cargo fmt

lint:
	cargo clippy --all-targets -- -D warnings

test:
	@set -eu; cfg=$$(mktemp -d); home=$$(mktemp -d); \
		trap 'rm -rf "$$cfg" "$$home"' EXIT; \
		XDG_CONFIG_HOME=$$cfg HOME=$$home cargo test

demo:
	cargo run -- --source mock --demo-history 30d

e2e:
	scripts/e2e.sh

# Real network; never part of check.
live-smoke:
	STASH_TUI_LIVE_SMOKE=1 cargo test -- --ignored
