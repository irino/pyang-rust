# pyang-rust

A [pyang](https://github.com/mbj4668/pyang) output plugin that generates Rust
structs for [serde](https://serde.rs/) from YANG modules, plus a small runtime
crate. The generated types read YANG-modeled JSON (RFC 7951) such as
configuration files.

> Status: experimental (0.2.0). The supported YANG subset is deliberately
> small; anything outside it makes the generator fail instead of emitting a
> wrong type.

Japanese: [README.ja.md](README.ja.md)

## Why

The original use case is reading [goflowd](https://github.com/irino/goflowd)
configuration files, which follow the `ietf-ipfix-psamp` model (RFC 6728) plus
a small augment. goflowd generates Go structs with
[ygot](https://github.com/openconfig/ygot); this project provides the Rust
counterpart, and is meant to be usable for other YANG models as well.

## Quick start

```sh
python3 -m venv .venv && . .venv/bin/activate
pip install ./generator            # installs the plugin into pyang
pyang -f rust-serde -p yang/ ietf-ipfix-psamp.yang goflowd.yang -o generated.rs
```

Add `pyang-rust-runtime`, `serde` (with `derive`) and `serde_json` to your
crate, include `generated.rs`, and parse:

```rust
let config: Ipfix = serde_json::from_str(&text)?;
```

See `examples/goflowd/` for a complete, tested example (`make test`).

## Mapping

| YANG | Rust |
|------|------|
| container | `Option<Struct>` |
| list | `Vec<Struct>` (key is noted in a doc comment) |
| leaf / leaf-list | `Option<T>` / `Vec<T>` |
| choice / case | flattened into the parent struct (they are not part of the JSON data tree) |
| `empty` | `Option<pyang_rust_runtime::Empty>` (`[null]`) |
| enumeration | generated `enum` with `#[serde(rename)]` |
| intN / uintN, boolean, decimal64 | `iN` / `uN`, `bool`, `f64` (64-bit integers and `decimal64` accept a JSON number or string, see `pyang_rust_runtime::de`) |
| string, binary, identityref, instance-identifier | `String` |
| leafref | the type of the referenced leaf |
| union | `String` if every member is string-like, otherwise an error |
| node from an augmenting module | `rename` = plain name, `alias` = `module:name` |
| `config false` nodes | skipped (`--rust-serde-include-state` to keep them) |

Every struct uses `deny_unknown_fields`. Names are kept exactly as in YANG via
`#[serde(rename)]`; Rust field names are snake_case.

## Validation

Unless `--rust-serde-no-validate` is given, every struct implements
`pyang_rust_runtime::Validate`; `config.validate()` returns every violation
with its location (for example `/observationPoint[name="pcap"]/ifName[0]`).

Checked: `range`, `length`, `pattern` (XSD patterns on the `regex` crate),
`mandatory` and list keys, `min-elements` / `max-elements`, duplicate list
keys, `choice` (one case at most; `mandatory` choice), and `leafref`
existence for absolute paths below the same top-level container.

Not checked (the generator lists unchecked leafrefs in the output header):
`must`, `when`, `if-feature`, `unique`, `default`, relative or predicated
`leafref` paths, mandatory nodes inside a `choice` case or inside an absent
container, constraints of union members.

Pattern checks: XSD character class subtraction and the escapes `\i \I \c \C`
are rejected instead of being misread. Generated code exports `PATTERNS`; call
`compile_pattern` on each in a test. `--rust-serde-skip-patterns` omits them.

## Current limitations

* `identityref` is a plain `String`. `validate()` checks it against the identities derived from the base among the modules given to pyang (RFC 7951, section 6.8: `module:name`, or a plain name for an identity of the leaf's own module). A qualified value of a module that defines none of them is accepted; if no derived identity is known, the leaf is not checked (see the `// Not checked:` header). `identityref` inside a `union` is not checked.
* `Serialize` writes RFC 7951 JSON: nodes of another module (augments) are module-qualified, `int64` / `uint64` / `decimal64` are strings, `empty` is `[null]`. `decimal64` has no fraction-digits (`f64`), so the shortest text that reads back as the same value is written.
* Generated code is not rustfmt-formatted; put `#[rustfmt::skip]` on the
  `mod` that includes it.
* Unsupported (error): `bits`, `anydata`, `anyxml`, `rpc`, `action`,
  `notification`, unions with non-string members.

## Layout

* `generator/` — the pyang plugin (Python, `-f rust-serde`)
* `runtime/` — `pyang-rust-runtime` crate (`Empty`, ...)
* `examples/goflowd/` — goflowd configuration example with committed output

## Development

Requires Python >= 3.11 (Python 3.10 reached end of life on 2026-10-01),
pyang >= 2.5 and a Rust toolchain. Tested with Python 3.11 to 3.14 and
pyang 2.7.1; Python 3.15 was tested only with 3.15.0b4 so far. Rust was
tested with rustc 1.93.1 (fmt, clippy, tests) and 1.75 (MSRV, tests).

```sh
make venv                         # .venv with the plugin and pyang (python3 -m venv)
. .venv/bin/activate
make generate   # regenerate examples/goflowd/src/generated.rs
make lint       # cargo fmt --check and clippy
make test       # Python tests + cargo test
```

Use `make PYTHON=python3.14 venv` to pick another interpreter. The Makefile
runs pyang as `$(PYTHON) -m pyang`, so the interpreter that has the plugin
installed is the one that is used.

## License

Two-clause BSD license (BSD-2-Clause). See [LICENSE](LICENSE) and [NOTICE](NOTICE).
