# Windows Office compatibility checks

Compare production calculator and Word date-picture code with results measured in real Microsoft Excel and Word for Windows. This is a correctness check, separate from the performance measurements in `tools/ibis-bench`.

## Replay the recorded measurements

Run from the repository root:

```powershell
cargo test --locked --manifest-path tools/office-compat/Cargo.toml --target-dir target/office-compat-build
```

The small standalone workspace uses `ibis-calc` directly and includes the production `ibis-doc-model/src/date_field.rs` module. It needs neither GPUI submodules nor an Office installation. Its lockfile is independent of the desktop workspace; verify the desktop's locked dependencies too when changing production code:

```powershell
cargo test --locked -p ibis-calc --lib --test windows_excel
```

The recorded cases live in `test/compat/windows/`:

| File | Cases | Scope |
| --- | ---: | --- |
| `excel-numfmt.tsv` | 142 | Vietnamese month/day names and SA/CH; AM/PM with explicit locales; numeric formats; both date systems |
| `excel-formulas.tsv` | 58 | NUMBERVALUE, date coercion, currency/percentages, scalar formulas and array functions reduced to scalar results |
| `word-dates.tsv` | 55 | Fixed date/time pictures at midnight, morning, noon, evening and late evening |

`measurement.json` and `word-measurement.json` record the Office versions and measurement settings. The Excel measurements use Windows Excel build 20625, country setting 1, decimal separator `.`, date order MDY. Word fields use English language ID 1033. Expected text retains the Unicode characters Office returned, including Vietnamese combining accents.

The test compares text, booleans and error types exactly. Formula numbers allow relative/absolute rounding differences up to `1e-12 * max(1, abs(expected))`. Every parsed case contributes to the result, and unsupported formulas fail even if a placeholder happens to equal Excel's value. The CLI exits 1 on differences and 2 on malformed or empty input.

## Measure the installed Office again

On a Windows desktop with Excel and Word installed:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/compare-excel-windows.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/compare-word-windows.ps1
```

Each script creates its own hidden Office instance and a temporary unsaved document, disables macros, and closes that instance after measurement. User documents are not opened. Results go to `target/office-compat/windows/`, followed by comparison against the engine. `-MeasureOnly` collects without running Cargo; `-Offline` avoids network access by Cargo. `-OutputDirectory` selects another results directory.

The `*-cases.tsv` files are literal UTF-8 tab-separated inputs. Output TSVs escape backslashes, tabs, CR and LF. To update a recorded expectation, review the newly measured results and version metadata before copying them into `test/compat/windows/`; never generate expectations from ibisOffice itself.

Individual comparisons:

```powershell
cargo run --locked --manifest-path tools/office-compat/Cargo.toml -- numfmt test/compat/windows/excel-numfmt.tsv
cargo run --locked --manifest-path tools/office-compat/Cargo.toml -- formulas test/compat/windows/excel-formulas.tsv
cargo run --locked --manifest-path tools/office-compat/Cargo.toml -- word-dates test/compat/windows/word-dates.tsv
```

## Scope and remaining work

These cases establish correctness for the measured inputs, not full Office compatibility. They do not verify page layout, fonts, PDF/printer geometry, file round trips, VBA, connectors, Power Pivot, or array spill dimensions. The existing corpus and format tests remain necessary for those areas.

Ambiguous short numeric dates still use the engine's existing coercion rules. For example, Windows Excel under the recorded MDY settings rejects `NUMBERVALUE("24/12/31")`, while the engine accepts its year-first interpretation. Selecting date conventions by workbook/application locale is separate work. The added coercion cases cover explicit years and previously invalid, unambiguous month/day/year inputs.

For the full Windows application, initialize submodules and use Rust 1.95 or later (the locked `delharc` dependency requires it), with the MSVC build tools installed:

```powershell
git submodule update --init --recursive
cargo +1.95.0 check --locked -p ibis-office-app
cargo +1.95.0 build --release --locked -p ibis-office-app
```

The executable is `target/release/ibisOffice.exe`.
