# pyang-rust

YANG モジュールから [serde](https://serde.rs/) 用の Rust 構造体を生成する
[pyang](https://github.com/mbj4668/pyang) の出力プラグインと、小さな実行時クレートです。
生成された型は、設定ファイルのような YANG 由来の JSON (RFC 7951) を読み込めます。

> 状態: 実験的 (0.2.0)。対応する YANG の範囲は意図的に小さくしています。
> 範囲外のものは、誤った型を黙って出力せず、エラーで止まります。

English: [README.md](README.md)

## 目的

元々の用途は [goflowd](https://github.com/irino/goflowd) の設定ファイルの読み込みです。
設定は `ietf-ipfix-psamp` モデル (RFC 6728) と小さな augment に従っています。
goflowd は [ygot](https://github.com/openconfig/ygot) で Go の構造体を生成しています。
このプロジェクトはその Rust 版にあたり、他の YANG モデルにも使えることを目指しています。

## クイックスタート

```sh
python3 -m venv .venv && . .venv/bin/activate
pip install ./generator            # プラグインを pyang に導入
pyang -f rust-serde -p yang/ ietf-ipfix-psamp.yang goflowd.yang -o generated.rs
```

利用するクレートに `pyang-rust-runtime`、`serde` (`derive` 付き)、`serde_json` を追加し、
`generated.rs` を取り込んで読み込みます。

```rust
let config: Ipfix = serde_json::from_str(&text)?;
```

テスト付きの完全な例は `examples/goflowd/` にあります (`make test`)。

## 型の対応

| YANG | Rust |
|------|------|
| container | `Option<構造体>` |
| list | `Vec<構造体>` (キーは doc コメントに記載) |
| leaf / leaf-list | `Option<T>` / `Vec<T>` |
| choice / case | 親の構造体に平坦化 (JSON のデータ木には現れないため) |
| `empty` | `Option<pyang_rust_runtime::Empty>` (`[null]`) |
| enumeration | `#[serde(rename)]` 付きの `enum` を生成 |
| intN / uintN、boolean、decimal64 | `iN` / `uN`、`bool`、`f64` (64 ビット整数と `decimal64` は JSON の数値でも文字列でも可。`pyang_rust_runtime::de` 参照) |
| string、binary、identityref、instance-identifier | `String` |
| leafref | 参照先 leaf の型 |
| union | 全メンバが文字列系なら `String`、それ以外はエラー |
| augment 元の別モジュールのノード | `rename` は素の名前、`alias` は `module:name` |
| `config false` のノード | 生成しない (`--rust-serde-include-state` で含める) |

全構造体に `deny_unknown_fields` を付けます。名前は `#[serde(rename)]` で YANG のとおりに保ち、
Rust のフィールド名は snake_case にします。

## 検証

`--rust-serde-no-validate` を付けない限り、全構造体が `pyang_rust_runtime::Validate` を実装します。
`config.validate()` は、違反をすべて場所付きで返します
(例: `/observationPoint[name="pcap"]/ifName[0]`)。

検査するもの: `range`、`length`、`pattern` (`regex` クレートによる XSD パターン)、
`mandatory` と list のキー、`min-elements` / `max-elements`、list キーの重複、
`choice` (case は高々1つ、`mandatory` な choice)、同じトップレベル container 内の
絶対パスの `leafref` の存在確認。

検査しないもの (検査できない `leafref` は出力の先頭コメントに列挙します):
`must`、`when`、`if-feature`、`unique`、`default`、相対パスや述語付きの `leafref`、
`choice` の case の中や存在しない container の中の mandatory、union メンバの制約。

パターン: XSD の文字クラス減算と `\i \I \c \C` は、誤解釈せずに未対応として拒否します。
生成コードは `PATTERNS` を公開するので、各パターンを `compile_pattern` で確認するテストを
置いてください。`--rust-serde-skip-patterns` でパターン検査を省けます。

## 現在の制限

* `identityref` は `String` のままですが、`validate()` が pyang に渡したモジュールの範囲で、base から派生した identity かどうかを検査します (RFC 7951 6.8: `module:name`、またはリーフと同じモジュールの identity なら素の名前)。派生 identity が1つもない/分からないモジュールの修飾名は受け入れ、派生 identity が1つも分からないリーフは検査しません (出力先頭の `// Not checked:` に出ます)。`union` の中の `identityref` は検査しません。
* `Serialize` は RFC 7951 の JSON を書き出します。他モジュールのノード (augment) はモジュール名付き、`int64` / `uint64` / `decimal64` は文字列、`empty` は `[null]` です。`decimal64` は fraction-digits を持たない (`f64`) ので、同じ値として読み戻せる最短の文字列で書きます。
* 生成コードは rustfmt で整形していません。取り込む `mod` に `#[rustfmt::skip]` を付けてください。
* 未対応 (エラー): `bits`、`anydata`、`anyxml`、`rpc`、`action`、`notification`、
  文字列系以外のメンバを含む union。

## 構成

* `generator/` — pyang プラグイン (Python、`-f rust-serde`)
* `runtime/` — `pyang-rust-runtime` クレート (`Empty` など)
* `examples/goflowd/` — goflowd 設定の例と、コミット済みの生成結果

## 開発

Python 3.11 以上(Python 3.10 は 2026-10-01 にサポート終了)、pyang 2.5 以上、
Rust のツールチェインが必要です。確認済みの組み合わせは、Python 3.11〜3.14 と pyang 2.7.1
(Python 3.15 は 3.15.0b4 のみ)、Rust は rustc 1.93.1(fmt・clippy・テスト)と
1.75(MSRV、テスト)です。

```sh
make venv                         # プラグインと pyang を入れた .venv を作る (python3 -m venv)
. .venv/bin/activate
make generate   # examples/goflowd/src/generated.rs を再生成
make lint       # cargo fmt --check と clippy
make test       # Python のテストと cargo test
```

別のインタプリタを使うときは `make PYTHON=python3.14 venv` とします。Makefile は pyang を
`$(PYTHON) -m pyang` で起動するので、プラグインを入れたインタプリタがそのまま使われます。

## ライセンス

2 条項 BSD ライセンス(BSD-2-Clause)。[LICENSE](LICENSE) と [NOTICE](NOTICE) を参照してください。
