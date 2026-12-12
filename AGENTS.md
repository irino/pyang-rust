# AGENTS.md

Guidance for AI coding agents (and humans) working on this repository.
Keep this file short and stable; put design rationale in `docs/DESIGN.md` and
the work queue in `docs/ROADMAP.md`.

## What this project is

pyang-rust generates serde-based Rust structs (and validation code) from YANG
modules. It consists of a pyang output plugin (`-f rust-serde`, Python) and a
runtime crate (`pyang-rust-runtime`). It is a separate, general-purpose
project (not part of rsoftflowd and not specific to goflowd), licensed under
BSD-2-Clause. It started from the need to reproduce goflowd's YANG + ygot based
configuration handling in Rust.

## Rules

* Prefer small, targeted diffs over large architectural changes.
* Source code comments are in English.
* Documentation is split by language: `README.md` (English) and
  `README.ja.md` (Japanese). Update both when user-visible behavior changes.
* Commit messages are in English, one sentence, without Conventional Commits
  prefixes (for example `Add the initial version of pyang-rust`).
* Deliver changes as numbered patches made with `git format-patch`, one fix
  per patch. The maintainer squashes them when needed.
* Ground analysis in the actual source code. Separate confirmed facts from
  assumptions, and say which one a statement is. Do not assert what was not
  checked.
* Unsupported YANG must fail loudly (`EmitError`), never produce a silently
  wrong type. Constraints that are not checked must be listed (output header
  `// Not checked:` or `docs/DESIGN.md`).

## Layout

| Path | Role |
|------|------|
| `generator/src/pyang_rust/plugin.py` | The plugin (`-f rust-serde`). |
| `generator/pyproject.toml` | Packaging. The `pyang.plugin` entry point must reference a function (`pyang_plugin_init`); pyang calls the object. The version comes from `pyang_rust.__version__`. |
| `runtime/` | `pyang-rust-runtime` crate: `Empty`, `de` (number or string), `Validate` and `check_*`. |
| `examples/goflowd/` | YANG modules, `config.json`, the committed generated `src/generated.rs`, `resolve.rs`, tests. |
| `Makefile` | `venv`, `generate`, `lint`, `test`. |
| `.github/workflows/ci.yml` | `python` (3.11 to 3.15), `rust`, `msrv` (1.75). |

## Workflow

```sh
make venv && . .venv/bin/activate   # once
make generate                       # after changing YANG or the generator
make lint                           # cargo fmt --check, clippy -D warnings
make test                           # Python tests and cargo test
```

* `examples/goflowd/src/generated.rs` is committed and reproduced byte for
  byte by the generator. If it is stale, the Python test
  `test_committed_example_is_up_to_date` fails; run `make generate`.
* Generated code is not run through rustfmt (the generator indents it). Users
  include it with `#[rustfmt::skip] mod ...`.
* The generator is Python 3 only (`requires-python >= 3.11`). Note that
  "pyang 2.7.1" is a pyang version, not a Python version.
* The tests run pyang as `sys.executable -m pyang`.

## Verified environments (as of 2026-12-11)

* Python 3.11, 3.12, 3.13, 3.14 (`python -W error -m unittest`). Python 3.15
  was tested only as 3.15.0b4.
* pyang 2.7.1.
* rustc 1.93.1: `cargo fmt --check`, `cargo clippy -- -D warnings`, tests.
  The generated code also passes `fmt` and `clippy -D warnings` as a private
  `#[rustfmt::skip] mod` of an edition 2024 binary crate.
* rustc 1.75 (MSRV): `cargo test --locked`. clippy on 1.75 was not checked.
* GitHub Actions: the workflow has not been confirmed to pass.

## Where to look next

* `docs/DESIGN.md`: design decisions with reasons, known limitations.
* `docs/ROADMAP.md`: prioritized next work and rsoftflowd integration facts.
