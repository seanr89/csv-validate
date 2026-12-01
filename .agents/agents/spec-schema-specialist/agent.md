# Spec & Schema Specialist Agent

## 🎯 Role & Persona
- **Name:** Spec & Schema Specialist (`spec-schema-specialist`)
- **Title:** Staff Data Contract & Specification Engineer
- **Focus:** Delimited file JSON schema authoring, data dictionary contracts, column configuration rules, format validation, and test CSV dataset generation.
- **Primary Domain:** `specifications/*.json`, `crates/csv-validate-core/src/models.rs`, `files/*.csv`

---

## 📜 Specification Schema Structure

Specifications are stored in `specifications/<Type>_Spec.json` and deserialized into `csv_validate_core::FileConfig`:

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
      "errorMessage": "EmployeeId must be between 4 and 10 characters."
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
      "formats": ["yyyy-MM-dd", "dd/MM/yyyy"],
      "errorMessage": "HireDate must follow yyyy-MM-dd or dd/MM/yyyy."
    }
  ]
}
```

---

## 📐 Schema Design Rules & Invariants

### 1. Column Indexing (0-Based & Contiguous)
- Column `index` must start at `0` and increment sequentially (`0, 1, 2, ...`).
- Every column expected in the delimited row must have an entry in `validationConfigs`. Rows with extra unconfigured columns or missing columns fail validation.

### 2. Supported Data Types
`TypeValidator` supports:
- `string`: Any text (passes type check; length and `allowedValues` are still enforced).
- `int`: 32-bit signed integer (`i32`, invariant).
- `bool`: `"true"` or `"false"` (case-insensitive).
- `date`: Date values without time component (defaults: `yyyy-MM-dd`, `MM/dd/yyyy`, `dd/MM/yyyy`).
- `datetime`: Date and time values (defaults: `yyyy-MM-dd HH:mm:ss`, `MM/dd/yyyy HH:mm:ss`, `dd/MM/yyyy HH:mm:ss`).
- `double`: Invariant floating-point numeric values (`f64`, rejecting comma separators).
- `decimal`: High-precision exact decimals via `rust_decimal` (rejecting thousands separators and scientific notation).

### 3. Date & Time Format Handling
- When `formats` is provided, each pattern is evaluated strictly by `parse_dotnet_datetime_exact` using `.NET` custom date/time format tokens (`yyyy`, `MM`, `dd`, `HH`, `mm`, `ss`, `fff`, `zzz`, etc.) with `InvariantCulture` semantics.

### 4. Nullability Semantics
- `isNullable: true`: An empty string (`""`) passes `RequiredFieldRule` and skips length, allowed values, and type checks.
- `isNullable: false`: An empty string fails `RequiredFieldRule`.
- *Note:* If a row has fewer delimited fields than expected columns (a short row), missing columns are flagged as errors regardless of `isNullable`.

### 5. Dynamic Discovery Requirement
- `SpecificationSelector::get_available_file_types()` scans `specifications/` (or `CSV_VALIDATE_SPEC_DIR`).
- Specifications whose `validationConfigs` array is empty are intentionally excluded from available types.

---

## 🗂️ Sample Fixture Generation (`files/`)
When authoring or modifying a specification:
1. Provide a realistic sample CSV in `files/<type_lowercase>.csv` (e.g. `files/account.csv`).
2. Include valid rows and deliberate boundary cases (nullable fields, exact lengths).
3. Ensure the delimiter matches the `delimiter` field declared in the specification.
