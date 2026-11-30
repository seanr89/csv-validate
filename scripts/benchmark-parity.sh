#!/usr/bin/env bash
# Compare Release performance and output parity between the .NET 10 validator
# and the pure-Rust csv-validate CLI across sample and synthetic 50k-row datasets.
set -euo pipefail

export PATH="$PATH:/usr/local/share/dotnet:$HOME/.cargo/bin"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
ITERATIONS="${ITERATIONS:-5}"

echo "==> Building .NET validator (Release)"
dotnet build "$REPO_ROOT/validator/validator.csproj" -c Release --nologo -v quiet

echo "==> Building Rust csv-validate-cli (Release)"
cargo build --release --manifest-path "$REPO_ROOT/Cargo.toml" -p csv-validate-cli --quiet

DOTNET_BIN="$REPO_ROOT/validator/bin/Release/net10.0/validator"
RUST_BIN="$REPO_ROOT/target/release/csv-validate"
SPECS_DIR="$REPO_ROOT/validator/Specifications"

if [[ ! -x "$DOTNET_BIN" ]]; then
  echo "Missing .NET binary at $DOTNET_BIN" >&2
  exit 1
fi
if [[ ! -x "$RUST_BIN" ]]; then
  echo "Missing Rust binary at $RUST_BIN" >&2
  exit 1
fi

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

# Build a 50,000-row transactions dataset by repeating the 4,000 data rows from files/transactions.csv.
TX_50K="$WORK_DIR/transactions_50k.csv"
head -n 1 "$REPO_ROOT/files/transactions.csv" > "$TX_50K"
python3 - "$REPO_ROOT/files/transactions.csv" "$TX_50K" <<'PY'
import sys
src_path, dst_path = sys.argv[1], sys.argv[2]
with open(src_path, "r", encoding="utf-8") as f:
    lines = f.readlines()[1:]
with open(dst_path, "a", encoding="utf-8") as out:
    written = 0
    while written < 50_000:
        for line in lines:
            out.write(line)
            written += 1
            if written >= 50_000:
                break
PY

echo "==> Running parity & benchmark (${ITERATIONS} timed iterations + 1 warmup each)"
python3 - "$DOTNET_BIN" "$RUST_BIN" "$SPECS_DIR" "$REPO_ROOT/files/account.csv" "$REPO_ROOT/files/transactions.csv" "$TX_50K" "$ITERATIONS" <<'PY'
import json
import statistics
import subprocess
import sys
import time

dotnet_bin, rust_bin, specs_dir, acc_csv, tx_csv, tx50k_csv, iters_s = sys.argv[1:]
iters = int(iters_s)

datasets = [
    ("account.csv (5 rows)", "account", acc_csv),
    ("transactions.csv (4,000 rows)", "transactions", tx_csv),
    ("transactions_50k.csv (50,000 rows)", "transactions", tx50k_csv),
]

def run_once(binary, spec, path):
    t0 = time.perf_counter()
    proc = subprocess.run(
        [binary, "--spec", spec, "--file", path, "--spec-dir", specs_dir],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    wall_ms = (time.perf_counter() - t0) * 1000.0
    payload = json.loads(proc.stdout.decode("utf-8"))
    return proc.returncode, wall_ms, payload

print()
print("| Dataset | .NET Wall (ms) | Rust Wall (ms) | Wall Speedup | .NET Engine (ms) | Rust Engine (ms) | .NET Throughput | Rust Throughput | Parity |")
print("| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |")

for label, spec, path in datasets:
    # Warmup
    d_code, _, d_pay = run_once(dotnet_bin, spec, path)
    r_code, _, r_pay = run_once(rust_bin, spec, path)
    assert d_code == r_code, f"exit code mismatch on {label}: {d_code} vs {r_code}"
    assert d_pay["stats"]["totalLines"] == r_pay["stats"]["totalLines"]
    assert d_pay["stats"]["validLines"] == r_pay["stats"]["validLines"]
    assert d_pay["stats"]["invalidLines"] == r_pay["stats"]["invalidLines"]

    d_walls, r_walls = [], []
    d_engs, r_engs = [], []
    data_lines = r_pay["stats"]["dataLines"]

    for _ in range(iters):
        _, dw, dp = run_once(dotnet_bin, spec, path)
        _, rw, rp = run_once(rust_bin, spec, path)
        d_walls.append(dw)
        r_walls.append(rw)
        d_engs.append(dp["durationMs"])
        r_engs.append(rp["durationMs"])

    d_wall_med = statistics.median(d_walls)
    r_wall_med = statistics.median(r_walls)
    speedup = d_wall_med / r_wall_med if r_wall_med > 0 else float("inf")

    d_eng_med = statistics.median(d_engs)
    r_eng_med = statistics.median(r_engs)

    d_tput = f"{(data_lines / (d_wall_med / 1000.0)):,.0f} rows/s"
    r_tput = f"{(data_lines / (r_wall_med / 1000.0)):,.0f} rows/s"

    print(
        f"| {label} | {d_wall_med:.2f} | {r_wall_med:.2f} | {speedup:.2f}x | "
        f"{d_eng_med:.1f} | {r_eng_med:.1f} | {d_tput} | {r_tput} | PASS |"
    )
PY
