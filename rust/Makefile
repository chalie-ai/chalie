# The machine-enforced gate for the Rust side (PORTING_PLAN.md §12.17 and §16.5
# item 2): §12.17 measured 42,013 lines of Python tests and ZERO machine-enforced
# gates, and the Rust side must not inherit that.
#
# A `justfile` was the first choice, but `just` is not installed on this machine
# (`just: command not found`), and a gate nobody can run is not a gate. GNU Make
# 3.81 is at /usr/bin/make, so the gate is a Makefile.
#
# Every target runs through the toolchain pinned in rust-toolchain.toml (1.99),
# which is what cargo resolves to inside this directory — no --ignore-rust-version
# anywhere.
#
#   make check    fmt --check + clippy -D warnings + tests   (the gate)
#   make hooks    wire the commit-signature hook into this repository
#   make fmt      write the formatting
#   make migrate  run the migrations against the configured database
#   make seed     run the default seeder

# Resolve cargo for a NON-login shell. Measured 5 Dec 2026: `make` from a plain shell
# — an agent, a CI runner, an IDE task — died with `cargo: No such file or directory`,
# because rustup installs to ~/.cargo/bin and a non-login shell never sources the
# profile line that adds it. A gate nobody can invoke is not a gate.
#
# `command -v cargo` wins when it exists (a pinned CI image, a Homebrew rust), and the
# rustup default is the fallback. An attempt to fix this with `export PATH :=` was
# measured to NOT work with this make (GNU Make 3.81 on macOS): the recipe still saw
# `cargo: No such file or directory`. Resolving the binary once, here, is what works.
#
# `?=` keeps the override ergonomic: `make check CARGO=/path/to/cargo`.
CARGO ?= $(shell command -v cargo 2>/dev/null || echo $(HOME)/.cargo/bin/cargo)
RUSTC ?= $(shell command -v rustc 2>/dev/null || echo $(HOME)/.cargo/bin/rustc)
GIT ?= $(shell command -v git 2>/dev/null || echo /usr/bin/git)
PREFIX := $(shell $(GIT) rev-parse --show-prefix 2>/dev/null)

.DEFAULT_GOAL := check
.PHONY: check fmt clippy test build migrate seed clean tools hooks

check: hooks fmt-check clippy test
	@echo "gate: fmt + clippy + test all passed"

tools:
	@$(RUSTC) --version
	@$(CARGO) --version
	@$(CARGO) --version | grep -q ' 1\.99' || \
		echo "WARNING: cargo is not the 1.99 pinned in rust-toolchain.toml"

hooks:
	@$(GIT) rev-parse --git-dir >/dev/null 2>&1 || { echo "hooks: not a git repository, skipping"; exit 0; }
	@test -n "$(PREFIX)" || { echo "hooks: run make from the rust/ directory so the hook path resolves"; exit 1; }
	@test -f githooks/prepare-commit-msg || { echo "hooks: githooks/prepare-commit-msg missing"; exit 1; }
	@chmod +x githooks/prepare-commit-msg
	@$(GIT) config core.hooksPath $(PREFIX)githooks
	@echo "hooks: core.hooksPath = $(PREFIX)githooks"

fmt:
	$(CARGO) fmt --all

fmt-check:
	$(CARGO) fmt --all -- --check

clippy:
	$(CARGO) clippy --all-targets -- -D warnings

test:
	$(CARGO) test --all-targets -- --nocapture

build:
	$(CARGO) build

migrate:
	$(CARGO) run -- migrate

seed:
	$(CARGO) run -- db:seed

clean:
	$(CARGO) clean
