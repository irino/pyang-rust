# Roadmap

Priority order. Update the status when an item is done or its scope changes.

1. **Publication.** The repository is on GitHub (irino/pyang-rust). Still to
   do: confirm that `.github/workflows/ci.yml` passes (it has not been seen
   to run) and fix it if not.
2. **Integration into rsoftflowd.** A patch series for the other repository
   (numbered, one fix per patch: serde dependency, configuration loading,
   documentation). Which goflowd-specific feature goes in first is to be
   decided with the maintainer.
3. **`identityref` and `Serialize`.** Done: identityref values are checked
   (RFC 7951 section 6.8) and `Serialize` writes RFC 7951 JSON. Open:
   identityref inside `union`, and normalizing the plain / qualified forms.
4. **YANG other than goflowd.** ietf-interfaces already generates, compiles
   and validates (tried by hand, not in the repository). Add it as a test,
   and support `bits` and numeric union members.
5. **More validation.** `mandatory` inside `case`, relative leafref,
   `unique`, `must` / `when` (XPath, heavy).
6. **Publishing to PyPI and crates.io.** Re-check the names
   (`pyang-rust`, `pyang_rust`, `pyang-rust-runtime`; all were free on
   2026-12-09), set `readme` and `repository`. The sdist currently warns that
   it has no README.

## rsoftflowd facts (read from the repository)

* `rsoftflowd` is a submodule of `irino/softflowd` (`irino/rsoftflowd`):
  edition 2024, `rust-version = "1.88"`, toolchain 1.91.1,
  `#![forbid(unsafe_code)]`, no serde dependency yet.
* Its `AGENTS.md`: run `cargo fmt`, `cargo clippy --all-targets -- -D warnings`
  and `cargo test`; commits in English, no prefix, one sentence; patches are
  one fix per numbered `git format-patch`; patches that change behavior
  update `doc/DIFFERENCES-FROM-C.*.md`. It says goflowd is not ported for now
  and its features will be integrated only into the Rust version.
* goflowd's configuration is the content of the `ipfix` container of
  `ietf-ipfix-psamp` written directly as JSON (from `goflowd.go` `Unmarshal`
  and the README example). `goflowd.yang` is 37 lines and adds five leaves to
  `observationPoint`: `offlineFile`, `promiscuous`, `pcapgoImplementation`,
  `maxObservingPackets`, `snapLength`.
* Checked: an edition 2024 crate can depend on `pyang-rust-runtime` and
  include generated code with `#[rustfmt::skip] mod`; `fmt` and
  `clippy -D warnings` pass (rustc 1.93.1, private module in a binary crate).
  Not checked inside rsoftflowd itself.
