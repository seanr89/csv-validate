
.DEFAULT_GOAL := help


help:
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | sort | awk 'BEGIN {FS = ":.*?## "}; {printf "\033[36m%-30s\033[0m   %s\n", $$1, $$2}'

build: ## Build the validator
	@echo "Building validator"
	@dotnet build ./validator/validator.csproj

build-client: ## Build the Rust desktop client
	@echo "Building Rust client"
	@cargo build -p csv-validate-gui

run-client: ## Run the Rust desktop client
	@echo "Running Rust client"
	@cargo run -p csv-validate-gui

test-client: ## Run Rust client tests (including integration tests)
	@echo "Running Rust client tests"
	@cargo test -p csv-validate-gui

bundle-macos: ## Create a standalone macOS .app bundle
	@echo "Bundling macOS application"
	@./scripts/bundle-macos.sh

release: ## Build the release version
	@echo "Building validator"
	@dotnet publish ./validator/validator.csproj -c Release -o ./bin

run-tests: ## Run the tests
	@echo "Running tests"
	@dotnet test ./validator.Tests/validator.Tests.csproj --verbosity normal

all-tests: run-tests test-client ## Run both .NET and Rust test suites


