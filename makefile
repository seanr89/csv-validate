.DEFAULT_GOAL := help

INSTALL_DIR ?= /Applications
MACOS_ARCH ?=
LAUNCH ?=

.PHONY: help build release run run-gui test run-tests all-tests lint coverage bundle-macos bundle-macos-dmg install-macos update-macos uninstall-macos clean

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

install-macos: ## Build and install CSV Validate.app into $(INSTALL_DIR)
	@./scripts/install-macos.sh install --install-dir "$(INSTALL_DIR)" $(if $(MACOS_ARCH),--arch "$(MACOS_ARCH)") $(if $(LAUNCH),--launch)

update-macos: ## Quit running app, rebuild, and atomically update CSV Validate.app in $(INSTALL_DIR)
	@./scripts/install-macos.sh update --install-dir "$(INSTALL_DIR)" $(if $(MACOS_ARCH),--arch "$(MACOS_ARCH)") $(if $(LAUNCH),--launch)

uninstall-macos: ## Quit running app and remove CSV Validate.app from $(INSTALL_DIR)
	@./scripts/install-macos.sh uninstall --install-dir "$(INSTALL_DIR)"

clean: ## Clean Cargo and bundle build artifacts
	@cargo clean
	@rm -rf dist
