# pyang-rust 引き継ぎ文書

作成日: 2026-12-09 / 更新: 2026-12-10 / 対象バージョン: 0.2.0 / 状態: GitHub 未公開(ローカル一式のみ)

## 1. 目的と決まっていること

* 目的: YANG から serde 用の Rust 構造体(と検証コード)を生成する pyang プラグインと、その実行時クレート。
  発端は rsoftflowd に goflowd 固有機能を取り込むこと(goflowd は YANG + ygot で Go 構造体を生成しており、Rust での再現が最大のハードル)。
* 決定事項(利用者の指示)
  * rsoftflowd の一部にはせず、**別プロジェクト**にする。goflowd 専用でなく**汎用**を目指す。
  * 名前は **pyang-rust**。ライセンスは **Apache-2.0**(誰でも使えるように)。
  * ドキュメントは README.ja.md / README.en.md に分け、ソースのコメントは英語。コミットメッセージは英語で、Conventional Commits の接頭辞なし。
* 名前の空き(2026-12-09 に確認): PyPI の `pyang-rust` / `pyang_rust`、crates.io の `pyang-rust` / `pyang-rust-runtime`、GitHub の名前検索はいずれも該当なし。公開前に再確認すること。

## 2. 現状(確認済みの事実)

実行環境(初回セッション): pyang 2.7.1、rustc / cargo / clippy 1.75(apt で導入)。
**注意: `pyang 2.7.1` は pyang のバージョンであり、Python のバージョンではない。** Python 2 に依存する記述やコードはない(`grep` で確認)。生成器は Python 3 専用。
`make test` で次がすべて通ることを確認済み(2026-12-10 の更新で Python 3.11〜3.14 と rustc 1.93.1、Rust 1.75 でも再確認。詳細は「2026-12-10 の更新」)。

* Python テスト 7 件(`generator/tests/test_generate.py`)
* Rust テスト: 例のクレート 15 件、実行時クレート 9 件
* `cargo clippy --workspace --all-targets -- -D warnings` は警告ゼロ、`cargo fmt --all -- --check` も通る

できること:

* RFC 6728(`ietf-ipfix-psamp`)+ `goflowd.yang` から 2328 行の Rust を生成し、goflowd の README の設定例を読み込める。
* 検証(`Validate`): range / length / pattern / mandatory / list キー / min・max-elements / キー重複 / choice / 絶対パス leafref の存在確認。
* 64 ビット整数と decimal64 は JSON の数値でも文字列でも読める。
* augment 由来のノードは、素の名前と `module:name` の両方を受ける。
* 例のクレートに、設定の読み込み(`load`)と名前参照の解決(`resolve::pipelines`: 観測点 → 選択処理 → キャッシュ → エクスポータ)がある。

## 3. 構成

| パス | 役割 |
|------|------|
| `generator/src/pyang_rust/plugin.py` | プラグイン本体(約 700 行)。出力形式 `-f rust-serde` |
| `generator/pyproject.toml` | entry point `pyang.plugin`。**関数**(`pyang_plugin_init`)を指す必要がある(pyang は entry point の対象を呼び出す) |
| `runtime/` | `pyang-rust-runtime` クレート: `Empty`、`de`(数値/文字列)、`Validate` と `check_*` |
| `examples/goflowd/` | YANG 4 ファイル、`config.json`(goflowd README の例)、生成物 `src/generated.rs`(コミット済み)、`resolve.rs`、テスト |
| `Makefile` | `generate`(生成物の再生成)、`lint`、`test` |
| `.github/workflows/ci.yml` | python / rust / msrv(1.75)の3ジョブ。**未実行**(ここでは GitHub Actions を動かせない) |

作業の流れ: YANG を変えたら `make generate` → `make test`。生成物が古いと Python テスト `test_committed_example_is_up_to_date` が落ちる。

## 4. 設計判断(理由つき)

* pyang プラグイン方式を採用。pyang が `uses` / `augment` / `typedef` / `choice` を展開済みの木を渡すため、YANG の解釈を自作しなくてよい。生成物はコミットし、利用側のビルドに pyang を要求しない。
* 全フィールドは `Option` か `Vec`。必須の検査は `validate()` で行う(逆シリアライズ時に落とさず、違反をまとめて報告するため)。
* `choice` / `case` は親に平坦化する(RFC 7951 の JSON には現れない)。排他は `check_choice` で検査。
* `empty` は `Option<Empty>`(`[null]`)。
* 未対応の YANG は黙って誤った型にせず、`EmitError` で止める。検査できない制約(相対 leafref など)は出力の先頭に `// Not checked:` と書く。
* 生成コードは rustfmt を掛けない(生成器がインデントを整える)。取り込む側は `#[rustfmt::skip] mod` にする。rustfmt の版差で CI が揺れるのを避けるため。
* 他案を採らなかった理由: ygot の IR は Go のライブラリで言語非依存ではない(`LangMapper` の実装が必要)。go2rust(tylerlaprade)は ygot / ytypes のリフレクションと `json.Unmarshal` を変換できず、出力も `Rc<RefCell<Option<T>>>` だらけ(README の記述に基づく評価で、実行はしていない)。RustyBGP の pyang プラグインは GoBGP 用の改造で、camelCase、`choice`、`empty` が RFC 6728 に合わず、そのままでは `choice` の判定でクラッシュした。

## 5. 既知の制限と注意点

* `identityref` は `String`(接頭辞は解釈しない)。`Serialize` なし。
* `must` / `when` / `if-feature` / `unique` / `default` は検査しない。`choice` の case 内や存在しない container 内の mandatory は検査しない。
* union は全メンバが文字列系のときだけ `String`。union メンバの制約(例: `ip-address` のパターン)は検査しない。
* `regex` クレートは XSD と意味が違う場合がある。**文字クラス減算 `[a-z-[aeiou]]` を、エラーにせず和集合として受け付ける**ことが実験で分かったため、`compile_pattern` で明示的に拒否している。`\i \I \c \C` も同様。パターン中の `.` の改行の扱いなど細部は未検証。
* 検査エラーのパスは、`validate()` を呼んだ構造体からの相対(トップレベルの名前は含まない)。
* goflowd 自身は YANG の制約を検査していない可能性がある(未確認)。goflowd の設定例は pyang-rust の検査を通るが、他の既存設定が通るかは未確認。
* `NOTICE` の著作権者は `Hitoshi Irino`、年は 2026 と仮定して書いた。要確認。
* IETF の YANG 3 ファイルは元の著作権表示のまま同梱(`NOTICE` に記載)。`goflowd.yang` は goflowd の LICENSE(Apache-2.0)の下にあるものとして記載した。

## 6. rsoftflowd への取り込みに関する事実(リポジトリを読んで確認)

* rsoftflowd は `irino/softflowd` のサブモジュール(`irino/rsoftflowd`)。edition 2024、`rust-version = "1.88"`、`rust-toolchain.toml` は 1.91.1。`#![forbid(unsafe_code)]`。依存に serde はまだない。
* `AGENTS.md` の規約: `cargo fmt` / `cargo clippy --all-targets -- -D warnings` / `cargo test`、コミットは英語・接頭辞なし・1文、**パッチは1件1修正で `git format-patch` の番号付き**、差異に関わるパッチは `doc/DIFFERENCES-FROM-C.*.md` を更新。goflowd は「現時点では移植しない。機能は最終的に Rust 版にだけ統合する」と書かれている。
* pyang-rust の実行時クレートは edition 2021 / MSRV 1.75。edition 2024 のクレートから依存して、rustc 1.93.1 でビルド・実行できることを確認済み(試験用の別クレートで。rsoftflowd 本体では未実施)。生成物は `#[rustfmt::skip] mod` で取り込めば `cargo fmt --check` が通り、`cargo clippy -- -D warnings` もクリーン(ietf-interfaces と goflowd の両方、バイナリクレートの private `mod` で確認)。
* goflowd の設定は、`ietf-ipfix-psamp` の `ipfix` コンテナの中身を直接 JSON にしたもの(`goflowd.go` の `Unmarshal` と README の例から)。`goflowd.yang` は 37 行で、`observationPoint` に 5 つの leaf(`offlineFile`、`promiscuous`、`pcapgoImplementation`、`maxObservingPackets`、`snapLength`)を足すだけ。

## 6.5 2026-12-10 の更新(Python 3 の最新対応と周辺の修正)

確認した事実:

* 対応する Python は **3.11 以上**にした(3.10 は 2026-10-01 に EOL、最新は 3.15 で 2026-10-09 リリース。いずれも検索で確認)。3.11 / 3.12 / 3.13 / 3.14.6 で `python -W error -m unittest` が通る。3.15 は uv で入手できた **3.15.0b4 のみ**で通る(正式版では未確認)。
* ユーザーの WSL 環境(Python 3.14.4 / rustc 1.93.1)に合わせ、rustc 1.93.1(conda-forge 版、clippy・rustfmt 付き)で `fmt` / `clippy -D warnings` / `cargo test` が通ることを確認。1.75(MSRV)でも `cargo test --locked` が通る(1.75 の clippy は今回入手できず未確認)。
* `make generate` の出力は、`PATTERNS` に `#[allow(dead_code)]` を足した 1 行を除いて、元の `generated.rs` とバイト単位で同一。

変更点:

* `generator/pyproject.toml`: `project.license` の TOML テーブル形式は非推奨で、ビルド時の警告に **2027-02-18 以降は不可**とあったため SPDX 文字列(`Apache-2.0`)に変更(`setuptools>=77`)。version は `pyang_rust.__version__` からの動的取得に変更(pyproject は 0.1.0、`__init__.py` と runtime は 0.2.0 と食い違っていた)。`requires-python = ">=3.11"`、classifiers 追加。
* `Makefile`: `PYTHON` 変数、`make venv` を追加。pyang は `$(PYTHON) -m pyang` で起動する。
* `generator/tests/test_generate.py`: テストが PATH 上の `pyang` ではなく `sys.executable -m pyang` を使うように変更(別の環境の pyang を使ってしまう余地をなくす)。ファイル入出力に `encoding="utf-8"` を明示。
* `.github/workflows/ci.yml`: Python を 3.11〜3.15 の行列に、rust ジョブの Python を 3.14 に変更。**未実行**のまま。
* 生成器のバグ修正 2 件(試験で発見。いずれも再現してから直した):
  * `gen` は edition 2024 で予約語。YANG に `gen` という名前のノードがあると `pub gen:` が rustc 1.93 でコンパイルエラーになった。`_RUST_KEYWORDS` に追加して `r#gen` を出す(`r#gen` は古い edition でも有効)。テスト追加。
  * `pub const PATTERNS` はテスト用に出力されるが、バイナリクレートの private `mod` で取り込むと `dead_code` になり、`clippy -D warnings` が落ちた。`#[allow(dead_code)]` を付けた。
* goflowd 以外の試験(「7」の 4 の一部): `ietf-interfaces@2018-02-20`(+ `ietf-yang-types`)を生成でき、edition 2024 のクレートでコンパイル・`validate()`(重複キー検出)まで動いた。`identityref` は `String` のまま。試験用で、リポジトリには入れていない。

## 7. 次の作業(優先順)

1. **GitHub 公開**: リポジトリ作成、`NOTICE` の著作権者確認、初回コミット(例: `Add the initial version of pyang-rust`)、CI を実際に動かして直す(ci.yml は未実行)。
2. rsoftflowd 側の取り込みパッチ案を作る(別リポジトリ。1件1修正の番号付きパッチ、serde 依存の追加、設定読み込みの追加、ドキュメント更新の順)。goflowd 固有機能のどれから入れるかは利用者と相談。
3. `identityref` の接頭辞処理、`Serialize` 対応。
4. goflowd 以外の YANG(例: `ietf-interfaces`)での試験と、未対応構文(`bits`、`union` の数値メンバなど)の対応。
5. 検査の拡張: choice の case 内 mandatory、相対 leafref、`unique`、`must` / `when`(XPath が必要で重い)。
6. PyPI / crates.io への公開(名前の再確認、`readme` と `repository` の設定)。

## 8. 次のチャットに貼る要約

> pyang-rust(YANG から serde 用 Rust 構造体と検証コードを生成する pyang プラグイン + `pyang-rust-runtime` クレート、Apache-2.0、別プロジェクト)の続きです。添付の一式(バージョン 0.2.0)と `docs/HANDOFF.ja.md` を読んでください。`make test` が通る状態です。次は「7. 次の作業」の 1(GitHub 公開)から進めたいです。事実と推測は区別し、実際のソースで確認したことだけを断定してください。
