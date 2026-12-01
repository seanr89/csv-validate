---
name: spec-authoring
description: >-
  Procedures for authoring, updating, and testing JSON specifications for delimited files in csv-validate. Use this skill when adding support for a new CSV or delimited file type, editing column validation rules, or creating sample test fixtures.
---

# Specification Authoring Skill

This skill guides the end-to-end process of defining a new delimited file specification in `specifications/`, adding sample test fixtures, and writing automated verification tests.

---

## 1. Specification Lifecycle Workflow

```mermaid
flowchart TD
    CreateJSON[1. Create specifications/Type_Spec.json] --> DefineCols[2. Define Column Rules: index, type, nullability, bounds]
    DefineCols --> AddSample[3. Create sample CSV in files/type.csv]
    AddSample --> AddTests[4. Add integration tests in crates/csv-validate-core/tests/]
    AddTests --> VerifyDiscovery[5. Run make test & verify dynamic discovery]
```

---

## 2. Specification Template

Create a new file `specifications/<Type>_Spec.json`:

```json
{
  "fileType": "employee",
  "delimiter": ",",
  "headerLine": true,
  "validationConfigs": [
    {
      "index": 0,
      "name": "EmployeeId",
      "type": "string",
      "isNullable": false,
      "minLength": 4,
      "maxLength": 10,
      "errorMessage": "EmployeeId must be 4 to 10 characters."
    },
    {
      "index": 1,
      "name": "Department",
      "type": "string",
      "isNullable": false,
      "allowedValues": ["Engineering", "Sales", "Support", "HR"],
      "errorMessage": "Department must be Engineering, Sales, Support, or HR."
    },
    {
      "index": 2,
      "name": "Salary",
      "type": "decimal",
      "isNullable": false,
      "errorMessage": "Salary must be a valid decimal number."
    },
    {
      "index": 3,
      "name": "HireDate",
      "type": "date",
      "isNullable": true,
      "formats": ["yyyy-MM-dd"],
      "errorMessage": "HireDate must follow yyyy-MM-dd."
    }
  ]
}
```

### Key Checklist
- **`index`**: Must be 0-based and contiguous (`0, 1, 2, ...`).
- **`type`**: Must be one of `string`, `int`, `bool`, `date`, `datetime`, `double`, `decimal`.
- **`isNullable`**: Set `false` for mandatory columns, `true` for optional fields where `""` is valid (short rows still fail missing columns).
- **`validationConfigs`**: Must be non-empty; otherwise `SpecificationSelector` excludes it from available types.

---

## 3. Creating Sample Fixtures (`files/`)

Create `files/<type>.csv` with sample records covering valid and boundary inputs matching the `delimiter` in `<Type>_Spec.json`.

---

## 4. Writing Integration Tests & Verifying

Add tests in `crates/csv-validate-core/tests/spec_integration.rs` using `SpecificationSelector`, `ValidatorService::new()`, and `tempfile::tempdir()`, then verify:

```bash
make test
```
