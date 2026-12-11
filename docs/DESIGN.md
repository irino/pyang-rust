# Design

## Decisions and reasons

* **pyang plugin.** pyang hands the plugin a tree in which `uses`, `augment`,
  `typedef` and `choice` are already expanded, so YANG semantics are not
  reimplemented. The generated code is committed; users of the generated code
  do not need pyang at build time.
* **Every field is an `Option` or a `Vec`.** Required nodes are checked in
  `validate()`, not while deserializing, so that all violations are reported
  together.
* **`choice` / `case` are flattened into the parent** (they do not appear in
  RFC 7951 JSON). Exclusivity is checked by `check_choice`.
* **`empty` is `Option<Empty>`** (JSON `[null]`).
* **Unsupported YANG stops the generator** with `EmitError`. Constraints that
  cannot be checked (for example relative leafrefs) are listed at the top of
  the output as `// Not checked:`.
* **Generated code is not formatted by rustfmt.** The generator does the
  indentation itself; users include it with `#[rustfmt::skip] mod`. This
  avoids CI flakiness from rustfmt version differences.
* **Names that are Rust keywords** are emitted as raw identifiers, including
  `gen`, which is reserved in edition 2024.

## Alternatives not taken

* ygot's IR is a Go library and not language independent (a `LangMapper`
  implementation is needed).
* go2rust (tylerlaprade) cannot translate ygot / ytypes reflection and
  `json.Unmarshal`, and its output is full of `Rc<RefCell<Option<T>>>`. This
  judgement is based on its README; it was not run.
* The RustyBGP pyang plugin is modified for GoBGP: camelCase naming, and
  `choice` and `empty` do not match RFC 6728; it crashed on `choice` as is.

## Known limitations

* `identityref` is a `String`. Values are checked against the identities
  derived from the base among the modules given to pyang. A qualified value
  whose module defines none of them is accepted (that module may not have
  been given to the generator); a leaf with no known derived identity is not
  checked. The value is not normalized (plain and qualified forms are kept as
  read and written). `identityref` inside a `union` is not checked.
* `decimal64` is an `f64`: fraction-digits and the exact decimal text are not kept (`Serialize` writes the shortest text that reads back as the same value, with at least one fraction digit).
* `must`, `when`, `if-feature`, `unique` and `default` are not checked.
  `mandatory` inside a `case` or inside a non-existent container is not
  checked.
* A union becomes `String` only when all members are string-like. Constraints
  of union members (for example the pattern of `ip-address`) are not checked.
* The `regex` crate can differ from XSD. Character class subtraction
  (`[a-z-[aeiou]]`) was found to be accepted silently as a union, so
  `compile_pattern` rejects it explicitly; `\i \I \c \C` too. Details such as
  how `.` treats newlines are unverified.
* Paths in validation errors are relative to the struct `validate()` was
  called on (the top-level name is not included).
* Unsupported syntax: `bits`, unions with numeric members, `anydata`,
  `anyxml`, `rpc`, `action`, `notification`.
* goflowd itself may not check YANG constraints (unconfirmed). The goflowd
  example configuration passes pyang-rust validation; other existing
  configurations were not tried.
* `NOTICE` says "Copyright 2026 Hitoshi Irino". The IETF YANG modules keep
  their original notices. `goflowd.yang` is listed as under goflowd's LICENSE
  (Apache-2.0).
