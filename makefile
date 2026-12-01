.DEFAULT_GOAL := help

.PHONY: help build release run run-gui test run-tests all-tests lint coverage bundle-macos bundle-macos-dmg clean

help: ## Show available targets
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | sort | awk 'BEGIN {FS = ":.*?## "}; {printf "\033[36m%-24s\033[0m %s\n", $$1, $$2}'

build: ## Build all crates in the Rust workspace
	@cargo build --workspace

release: ## Build release binaries for all workspace crates
	@cargo build --workspace --release

run: ## Run the interactive / headless CLI (csv-validate)
	@cargo run -p csv-validate-cli

run-gui: ## Run the egui desktop GUI application
	@cargo run -p csv-validate-gui

test: ## Run all unit and integration tests across the Rust workspace
	@cargo test --workspace

run-tests: test ## Alias for test

all-tests: test ## Alias for test

lint: ## Check formatting and Clippy lints with warnings denied
	@cargo fmt --all -- --check
	@cargo clippy --workspace --all-targets -- -D warnings

coverage: ## Generate HTML test coverage report via cargo-llvm-cov
	@./scripts/test-and-report.sh

bundle-macos: ## Create a standalone macOS .app bundle
	@./scripts/bundle-macos.sh

bundle-macos-dmg: ## Create a standalone macOS .app bundle and .dmg installer
	@./scripts/bundle-macos.sh --dmg

clean: ## Clean Cargo and bundle build artifacts
	@cargo clean
	@rm -rf dist
