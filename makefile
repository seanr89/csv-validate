.DEFAULT_GOAL := help

INSTALL_DIR ?= $(HOME)/Applications
INSTALL_DIR_ORIGIN := $(origin INSTALL_DIR)
MACOS_ARCH ?=
LAUNCH ?=
RELAUNCH ?=

INSTALL_DIR_FLAG := $(if $(filter command line environment environment override,$(INSTALL_DIR_ORIGIN)),--install-dir "$(INSTALL_DIR)")
LAUNCH_FLAG := $(if $(filter 1 true,$(LAUNCH) $(RELAUNCH)),--launch)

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

install-macos: ## Build and install CSV Validate.app into $(INSTALL_DIR) (defaults to ~/Applications)
	@./scripts/install-macos.sh install --install-dir "$(INSTALL_DIR)" $(if $(MACOS_ARCH),--arch "$(MACOS_ARCH)") $(LAUNCH_FLAG)

update-macos: ## Quit running app, rebuild, and atomically update CSV Validate.app (auto-detects ~/Applications or /Applications)
	@./scripts/install-macos.sh update $(INSTALL_DIR_FLAG) $(if $(MACOS_ARCH),--arch "$(MACOS_ARCH)") $(LAUNCH_FLAG)

uninstall-macos: ## Quit running app and remove CSV Validate.app (auto-detects ~/Applications or /Applications)
	@./scripts/install-macos.sh uninstall $(INSTALL_DIR_FLAG)

clean: ## Clean Cargo and bundle build artifacts
	@cargo clean
	@rm -rf dist
