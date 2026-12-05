# AGENTS.md

# csv-validate Agent Registry & Collaboration Protocol

Welcome to the **csv-validate** AI Agent Operating Framework. This repository is configured for autonomous and pair-programming agentic development, where specialized AI personas and human developers collaborate to build, maintain, and review validation features cleanly, efficiently, and safely in the pure-Rust Cargo workspace.

---

## 🤖 Specialized Agent Roster

| Agent Name | Identifier | Primary Domain | Core Specialty | Specification Record |
| :--- | :--- | :--- | :--- | :--- |
| **Rust Validator Specialist** | `rust-validator-specialist` | `crates/csv-validate-core/`<br>`crates/csv-validate-cli/`<br>`crates/csv-validate-gui/` | Cargo workspace architecture, `FieldRule` pipeline, type/date parsing, CLI & `egui` GUI | [`.agents/agents/rust-validator-specialist/agent.md`](.agents/agents/rust-validator-specialist/agent.md) |
| **Spec & Schema Specialist** | `spec-schema-specialist` | `specifications/*.json`<br>`files/*.csv`<br>`crates/csv-validate-core/src/models.rs` | JSON specification authoring, validation rules, type mappings, sample test fixtures | [`.agents/agents/spec-schema-specialist/agent.md`](.agents/agents/spec-schema-specialist/agent.md) |
| **QA & Test Specialist** | `qa-test-specialist` | `crates/*/tests/**`<br>unit tests<br>`scripts/**`<br>`.github/workflows/build.yml` | Cargo unit/integration testing, boundary & culture-invariant cases, `cargo-llvm-cov`, CI | [`.agents/agents/qa-test-specialist/agent.md`](.agents/agents/qa-test-specialist/agent.md) |
| **Code Reviewer** | `code-reviewer` | Entire repository | Quality gatekeeping, PR reviews, architectural compliance, `clippy` & regression auditing | [`.agents/agents/code-reviewer/agent.md`](.agents/agents/code-reviewer/agent.md) |

---

## 🗺️ Repository Structure at a Glance

```
csv-validate/
├── .agents/                               # Agentic directory
│   ├── agents/                            # Specialized agent personas
│   │   ├── code-reviewer/agent.md
│   │   ├── qa-test-specialist/agent.md
│   │   ├── rust-validator-specialist/agent.md
│   │   └── spec-schema-specialist/agent.md
│   └── skills/                            # Progressive-disclosure skills
│       ├── cli-runner/SKILL.md
│       ├── field-rule-creation/SKILL.md
│       ├── run-and-test/SKILL.md
│       └── spec-authoring/SKILL.md
├── .github/workflows/                     # CI/CD pipelines (lint, cross-platform test, macOS bundle)
│   └── build.yml
├── crates/
│   ├── csv-validate-core/                 # Core library: models, rules, validators, selector, service, writer
│   ├── csv-validate-cli/                  # CLI binary (`csv-validate`): headless JSON & interactive terminal modes
│   └── csv-validate-gui/                  # Desktop `egui`/`eframe` binary (`csv-validate-gui`) using core in-process
├── files/                                 # Sample input CSV datasets
│   ├── account.csv
│   └── transactions.csv
├── scripts/                               # Developer scripts (`bundle-macos.sh`, `generate-icons.sh`, `install-macos.sh`, `test-and-report.sh`, `openreport.sh`)
├── specifications/                        # JSON file validation schemas
│   ├── Account_Spec.json
│   ├── Card_Spec.json
│   ├── Customer_Spec.json
│   └── Transaction_Spec.json
├── AGENTS.md                              # This master agent directory
├── CLAUDE.md                              # Claude Code guidance
├── Cargo.lock                             # Cargo lockfile
├── Cargo.toml                             # Workspace root
├── GEMINI.md                              # Antigravity system rules & commands
├── README.md                              # Project documentation
├── TODO.md                                # Development backlog
└── makefile                               # Build, lint, test, macOS bundle & install/update task runner
```

---

## 🔄 Agent Workflows & Collaboration Protocols

To ensure consistent quality across features and bug fixes, agents adhere to established handoff lifecycles:

### 1. Engine & Rule Development Lifecycle

```mermaid
sequenceDiagram
    autonumber
    actor Developer as Developer / User
    participant RustAgent as Rust Validator Specialist
    participant QAAgent as QA & Test Specialist
    participant Reviewer as Code Reviewer

    Developer->>RustAgent: Request validation feature (e.g., new FieldRule, CLI/GUI feature)
    RustAgent->>RustAgent: Implement rule/service in csv-validate-core, expose in CLI/GUI
    RustAgent-->>QAAgent: Handoff rule contract & behavior definition
    QAAgent->>QAAgent: Author unit & integration tests (positive, negative, boundary cases)
    QAAgent->>QAAgent: Execute `make lint` and `make test`
    QAAgent-->>Reviewer: Submit combined changes for architectural review
    Reviewer->>Reviewer: Verify error formatting, culture-invariance, gotchas & clippy cleanliness
    Reviewer-->>Developer: Present final verdict & walkthrough
```

### 2. Specification & Schema Authoring Lifecycle

```mermaid
sequenceDiagram
    autonumber
    actor Developer as Developer / User
    participant SpecAgent as Spec & Schema Specialist
    participant QAAgent as QA & Test Specialist
    participant Reviewer as Code Reviewer

    Developer->>SpecAgent: Request new delimited file type (e.g. Employee_Spec.json)
    SpecAgent->>SpecAgent: Define JSON schema in specifications/, column indices, formats, allowedValues
    SpecAgent->>SpecAgent: Create sample test CSV in files/
    SpecAgent-->>QAAgent: Handoff spec & fixture files
    QAAgent->>QAAgent: Author integration tests verifying valid & corrupt rows
    QAAgent->>QAAgent: Verify dynamic discovery via `SpecificationSelector`
    QAAgent-->>Reviewer: Submit for quality inspection
    Reviewer->>Reviewer: Verify 0-based indexing, delimiter handling, and tests passing
    Reviewer-->>Developer: Present completed specification & test results
```

---

## 🧭 Universal Operational Directives

All agents operating in `csv-validate` must respect the following core invariants:

1. **Test-First & Lint Integrity:**
   - Every modification must pass `make lint` (`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`) and `make test` (`cargo test --workspace`).
2. **Modular Rule Pipeline:**
   - Field-level validation rules must implement the `FieldRule` trait in `crates/csv-validate-core/src/rules.rs`.
   - Never embed ad-hoc parsing or field-specific validation directly into `ValidatorService::process_line`.
3. **Culture Invariance:**
   - Numbers, exact decimals (`rust_decimal`), and custom `.NET`-style date/datetime formats (`date_format.rs`) must parse culture-invariantly, never depending on system locale.
4. **Descriptive Error Messaging:**
   - Error messages must use `RuleMessageFormatter::format_error_message` to specify field index, field name, specific failure reason, and configured error message.
5. **Path Resolution Safety:**
   - `resolve_specifications_directory` checks `--spec-dir`, `CSV_VALIDATE_SPEC_DIR`, binary/bundle paths (`Contents/Resources/specifications`), current working directory, and repository ancestors. Preserve symlink paths with `std::path::absolute`.
6. **Preservation of Existing Code:**
   - Apply surgical edits. Do not rewrite files unnecessarily, and never strip unrelated comments or doc comments.
