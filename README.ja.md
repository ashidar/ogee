[English](README.md) | 日本語

# ogee

キーボード操作の Git TUI。ターミナルでファイルを見て、編集し、差分を確認して
ステージ・コミットする。

![ogee のデモ](docs/demo.gif)

ogee は作業ツリーをファイルマネージャーとして開き、その場でファイルを編集し、
VS Code 風の Source Control ビューを同じ画面に置きます。キーボードから離れずに
ここまで完結できます。コマンド名は `og` で、画面上部の入力欄から残りの操作も
呼び出せます（`ctrl+p`・`ctrl+shift+p`・`F1` でファイル名検索、`>` を入力すると
キー付きのコマンド一覧、`ctrl+g` で行移動）。2.0 より前の名前は `ongit` ですが、
コマンド名は当初から `og` です。

- **コマンドパレット** — 画面上部の入力欄から、ファイル名のあいまい検索、
  ショートカット付きの全コマンド、行移動、ライブプレビュー付きのテーマ選択を呼び出す。
- **Explorer / file manager** — ツリーをたどり、タブで開き、作業ツリーを移動する。
- **Search** — 作業ツリー全体のテキストを include／exclude の glob 付きで検索し、
  一致箇所をまとめて置換する。
- **Terminal** — リポジトリルートで開く統合シェル。スクロールバック、リサイズ、
  ANSI カラー、bracketed paste に対応する。
- **Editor** — その場で編集・保存し、シンタックスハイライトと行番号で読む。
  画像は読み取り専用のプレビューで表示する。
- **Source Control** — 変更と差分を確認し、ファイル・ハンク・行単位でステージして
  コミットする。

バージョン 2.6.1（macOS と Linux）。Source Control ビューは最近のエディタと同じく
**Repositories**、**Changes**、**Graph** のセクションに分かれています。ステータスと差分の
表示、折り返しと左右分割の調整ができるインライン／サイドバイサイドの差分表示、
ホバーで表示されるファイル単位のステージ／破棄アイコン、ファイル／ハンク／行単位の
ステージ、アンステージ、破棄、フック付きのコミット、コミット履歴の閲覧、
fetch / pull / push、エディタタブ付きの Explorer、ファイルの直接編集、置換付きの
プロジェクト全体検索、統合ターミナル、ファイル名検索とテーマ選択を備えたコマンドパレット、
シンタックスハイライトに対応しています。ブランチ管理、スタッシュ、rebase、コンフリクト解決は
未実装です。ファイル履歴と blame もまだ実装されていません。

## インストール

macOS は Homebrew tap で配布しています:

```sh
brew install ashidar/tap/ogee
```

Rust 1.88 以降の toolchain があればどのプラットフォームでも:

```sh
cargo install ogee
```

- Releases: <https://github.com/ashidar/ogee/releases>
- Tap: <https://github.com/ashidar/homebrew-tap>
- crates.io: <https://crates.io/crates/ogee>
- 変更履歴: [CHANGELOG.md](CHANGELOG.md)

各リリースには universal（Apple Silicon + Intel）の tarball と、すぐ使える formula が
含まれます。tap を使わない場合は、リリースから
`ogee-v<version>-universal-apple-darwin.tar.gz` と `ogee.rb` をダウンロードして:

```sh
brew install --formula ./ogee.rb
```

更新は `brew upgrade ogee` で行えます。

Linux ではリリースから静的な
`ogee-v<version>-x86_64-unknown-linux-musl.tar.gz` をダウンロードして展開し、
バイナリを `PATH` の通った場所に置いてください。

チェックアウトからインストールする場合:

```sh
cargo install --path .
```

### ongit からの移行

2.0 より前の名前は `ongit` でしたが、コマンド名は当初から `og` です。設定は
`~/.config/ogee/config.toml` に移ります。旧 `~/.config/ongit/config.toml` は、
UI が新しいパスへ保存するまでそのまま読み込まれます。

Homebrew:

```sh
brew uninstall ongit
brew install ashidar/tap/ogee
```

`brew uninstall ongit` が「No available formula」と言う場合は先に `brew update`
してください。tap 側は旧名を無効化した formula として残してあるので、アンインストール
だけは可能です。Homebrew の `git` は旧 formula の依存としてだけ入っていた場合、
一緒に外れることがあります（`ogee` を入れると戻ります）。

Cargo:

```sh
cargo uninstall ongit
cargo install ogee
```

先にアンインストールしてください。どちらの crate も `og` というバイナリを入れるため、
別の crate が持つバイナリは `cargo install` が上書きしません。

## 使い方

```sh
og            # カレントディレクトリを含むリポジトリを開く
og ~/src/app  # パスを指定することもできます
```

git リポジトリでないディレクトリも開けます。その場合は Explorer とファイル編集は
通常どおり使え、Source Control と Graph は空のまま「git リポジトリではありません」と
表示されます。起動時は Explorer（ファイルマネージャー）が選択された状態です。

### キー

**Explorer**

| キー | 動作 |
| --- | --- |
| `j` / `k` | ファイルツリー内を移動 |
| `g` / `G`, `Home` / `End` | 先頭／末尾へ移動 |
| `h` / `l`, `←` / `→` | フォルダを折りたたみ／1 階層だけ展開。開いたフォルダで `→` を押すと中の先頭へ移動し、ファイルで `←` を押すと親フォルダへ戻る |
| `enter`, `space` | 選択中のファイルを開く／フォルダを展開・折りたたみ |
| 行をホバー | ⊞ すべて展開／⊟ すべて折りたたみ（フォルダ）、⧉ 名前をコピー、✎ 名前変更、✕ 削除 のアイコンを表示 |
| `tab` | ファイルツリー／変更一覧とエディタを切り替え |

**Search**

| キー | 動作 |
| --- | --- |
| `tab` | 表示中のフィールドを切り替え（検索語 → 置換後 → 対象ファイル → 除外ファイル） |
| `enter` | 検索を実行（置換後フィールドではすべて置換） |
| `esc` | 入力から離れて結果にフォーカス |
| `/` | 検索語フィールドにフォーカス |
| `j` / `k`, `↑` / `↓` | ファイルと一致箇所を移動 |
| `h` / `l`, `←` / `→` | ファイルグループを折りたたみ／展開 |
| `enter`, `space` | ファイルグループを展開／一致箇所をエディタで開く |
| `ctrl+h` | 置換後フィールドの表示／非表示 |
| `ctrl+shift+h` | 対象ファイル／除外ファイルの表示／非表示 |
| `alt+c` | 大文字・小文字の区別を切り替え |
| `ctrl+enter` | すべて置換 |

**Terminal**

| キー | 動作 |
| --- | --- |
| `` Ctrl+` ``, `F12` | Terminal アクティビティを開く／閉じる |
| `ctrl+shift+e` / `ctrl+shift+f` / `ctrl+shift+g` | ターミナルから Explorer / Search / Source Control へ移動 |
| `ctrl+shift+p`, `F1` | コマンドパレットを開く |
| `ctrl+q`, `ctrl+shift+q` | ターミナルにフォーカスがある状態で終了 |
| マウスホイール | ターミナルの履歴をスクロール |
| `enter` | シェル終了後に再起動 |

**Editor**

| キー | 動作 |
| --- | --- |
| `enter` | 開いているファイルの編集を再開 |
| `esc` | ファイル編集を終了して閲覧モードへ |
| `shift+矢印` | テキスト選択を拡張 |
| `ctrl+f` | 開いているファイルのバッファ内を検索（未保存の編集も対象） |
| `enter` / `shift+enter` | 検索中: 次の一致／前の一致 |
| `ctrl+s` | 開いているファイルを保存 |
| `ctrl+z` / `ctrl+shift+z`、`ctrl+y` | 直前の編集を Undo / Redo |
| `ctrl+c` | 選択範囲をコピー（選択がなければ強制終了） |
| `ctrl+v` | クリップボードのテキストをカーソル位置にペースト |
| `tab` | ファイルツリー／変更一覧とエディタを切り替え |

**Source Control と差分**

| キー | 動作 |
| --- | --- |
| `j` / `k`, `↑` / `↓` | 選択／差分カーソルを移動 |
| `g` / `G`, `Home` / `End` | 先頭／末尾へ移動 |
| `PgUp` / `PgDn` | ページ移動 |
| `h` / `l`, `←` / `→` | サイドバー／差分へフォーカス |
| `space` | ファイル・ハンク・選択行をステージ／アンステージ |
| `v` | 差分内で行範囲の選択を開始 |
| `t` | インライン／サイドバイサイド表示を切り替え |
| `w` | 長い行の折り返しを切り替え |
| `[` / `]` | サイドバイサイドの左右分割を調整 |
| `d` / `D` | ファイル／作業ツリーの変更をすべて破棄（確認あり） |
| `s` / `u` | すべてステージ／アンステージ |
| `c` / `A` | コミットメッセージを書く／HEAD を amend |
| `m` | セクションメニュー（Repositories、Changes、Graph の表示／非表示） |
| `tab` | changes → graph → diff → コミットメッセージ |
| `enter` | 選択中のファイルを開く／編集を再開、またはメッセージ編集中にコミット |
| `alt+enter` | コミットメッセージ内で改行 |
| `↑` / `↓` | 編集中にメッセージの行を移動 |
| `esc` | コミットメッセージの編集を終了／一覧に戻る |

**コマンドパレット**

ウィンドウ最上部の中央に、常設のコマンド入力欄があります。一覧を開いているときは
検索語、それ以外はショートカットを表示し、クリックするとファイル検索が開きます。
空の入力欄で `>` を入力するとコマンド一覧に切り替わり、空のファイル一覧の先頭にも
`> Type a command` の候補が出て、選択するとコマンド一覧に切り替わります。一覧を開いている間は、
入力欄の左右にアクセント色の縦線が入り、右側のモード名もアクセント色になるので、
入力欄にフォーカスがあることが一目で分かります。待機中の入力欄にマウスを重ねたときも
同じ強調表示になり、クリックできることが分かります。左端の記号はモードごとに変わり、
ファイル検索は検索アイコン、コマンド一覧だけが `>`、テーマは `◐`、行移動は `↦` です。

| キー | 動作 |
| --- | --- |
| `ctrl+p`, `ctrl+shift+p`, `F1` | ファイルへ移動（作業ツリーをあいまい検索）。`>` でコマンド一覧に切り替え |
| `ctrl+g` | 開いているファイルの指定行へ移動 |
| `↑` / `↓`, `PgUp` / `PgDn` | 候補を移動 |
| `enter` | ファイルを開く／コマンドを実行 |
| `esc` | パレットを閉じる |

各コマンドには短い `/別名`（`/help`、`/theme`、`/save` など）があります。`/` で
別名を絞り込み、一致しなければ VS Code 流のタイトルでも探せるので `/word wrap`
のような書き方も通ります。現在の画面に当てはまらないコマンドは一覧に出ません。

**グローバル**

| キー | 動作 |
| --- | --- |
| `ctrl+shift+e` / `ctrl+shift+f` / `ctrl+shift+g` | Explorer / Search / Source Control |
| `` Ctrl+` ``, `F12` | Terminal |
| `f` / `p` / `P` | fetch / pull / push |
| `r` | 更新 |
| `L` | git コマンドログ |
| `?` | ヘルプ |
| `q`, `Ctrl+Q` | 終了（未保存ファイルがあれば保存するか確認） |
| `Ctrl+C` | 選択中なら選択範囲をコピー、なければ強制終了 |

## Explorer / file manager

左端のアクティビティバーで、作業ツリーの Explorer、Source Control、Search、Terminal を
切り替えられます。アイコンは Nerd Font を既定で使い、設定で
`icons = "unicode"` にするとどのフォントでも表示できる Unicode 記号になります。
Source Control アイコンには、ステージ済みと未ステージを合わせた変更ファイル数が
小さなバッジで表示されます。

Explorer は追跡済みと未追跡のファイルを一覧し（git リポジトリでは `.gitignore` を
尊重します）、フォルダをクリックして展開／折りたたみ、ファイルをクリックしてタブで
開けます。ファイル名の左には拡張子に応じた言語アイコンが付き（対応がない場合は
ファイルアイコン）、`icons = "unicode"` の場合は汎用のドキュメント記号になります。
行にマウスを重ねると右側に操作アイコンが現れ、フォルダなら「すべて展開」
「すべて折りたたみ」「名前をコピー」「名前変更」「削除」、ファイルなら「名前をコピー」
「名前変更」「削除」を選べます。削除はゴミ箱への移動になり、名前変更しても開いている
タブは新しいパスを指したままです。
git リポジトリでないディレクトリはディスクを直接読むため、リポジトリがなくても
同じツリーとエディタが使えます。

![作業ツリーの Explorer とファイルエディタ](docs/screenshot-explorer.png)

差分とファイルはエディタ上部のタブバーを共有します。タブをクリックすると切り替え、
`×` で閉じられます。Explorer から開くのも差分を開くのも同じタブ操作なので、
ファイルを見る・直す・変更を確認する、という流れが途切れません。

## Search

Search アクティビティは、追跡済みと未追跡のファイル（`.gitignore` を尊重）から
リテラルテキストを検索し、ファイルごとに一致箇所をまとめて、該当行をクエリの
ハイライト付きで表示します。入力後しばらくすると自動で検索され、`Enter` で即座に
検索して結果へフォーカスを移します。一致箇所を `Enter` またはクリックすると、
エディタでそのファイルの行を開きます。

検索ボックスは通常はシンプルな灰色の入力欄で、検索語が折り返されると最大10行まで
縦に広がります。フォーカス中だけ上下左右が青い枠で囲われます。文字の位置は動きません。
検索ボックスの右端にある `☰` ボタンは **Match Case**、**Match Whole Word**、
**Use Regular Expression**、**Replace**、**files to include**、
**files to exclude** のメニューを開きます。マッチングの項目は検索条件を切り替え、
入力欄の項目は表示／非表示を切り替えます。有効または表示中の項目にはチェックマークが
付きます。`Ctrl+H` は Replace、`Ctrl+Shift+H` は両方のフィルタを切り替えます。
フィルタにはカンマ区切りの glob を指定できます。正規表現は Rust の `regex` 構文を
使います（先読み・後読みや後方参照は使えません）。
`*` と `?` は 1 つのパス要素内、`**` はディレクトリをまたぎ、スラッシュを含まない
パターンはファイル名または任意のディレクトリ要素に一致します。そのため `*.rs`、
`src/**/*.rs`、`**/target/**`、`node_modules` は期待どおりに動きます。

`Replace All`（または置換後フィールドで `Ctrl+Enter`）は結果内のすべての一致を
置換します。未保存のエディタタブがあるファイルはスキップされ、トーストで通知されます。
それ以外はディスクに書き込まれ、検索結果が更新されます。バイナリファイル、
UTF-8 でないファイル、2 MiB を超えるファイルはスキップされ、結果が膨大な場合は上限を
設けて UI の応答性を保ちます。

## Terminal

Terminal アクティビティは、リポジトリルートでシェル（`$SHELL`、なければ `/bin/sh`）を
メイン領域に開き、サイドバーにはシェルの状態、作業ディレクトリ、キーのヒントを表示します。
サイドバー、ヘッダー行、外周の1セル枠は他のアクティビティと同じ灰色になります。ファイル閲覧や
差分確認、検索をしている間もシェルは裏で動き続け、戻るとそのままの状態です。ANSI カラー、全画面
アプリケーション、ホイールによるスクロールバック、ウィンドウに合わせたリサイズ、
貼り付けテキストの bracketed paste に対応します。シェルが終了したら `Enter` で
新しいシェルを起動できます。

ターミナルにフォーカスがある間、`Ctrl+C`、`Ctrl+P`、`q`、`Esc` などはシェルに
渡されます。抜けるには `` Ctrl+` ``（`` Ctrl+` `` を区別できない端末では `F12`）、
別のアクティビティへ移るには `Ctrl+Shift+E/F/G` を使います。`Ctrl+Shift+P` / `F1` は
パレット、`Ctrl+Q`（または `Ctrl+Shift+Q`）は ogee の終了です。現在は 1 セッションのみで、
ターミナルアプリへのマウスイベント転送と、ターミナル内のテキスト選択は未実装です。

## Editor

Explorer から開いたファイルは編集モードで開き、`Ctrl+S` で保存、`Ctrl+Z` で Undo
（`Ctrl+Shift+Z` / `Ctrl+Y` で Redo）、`Esc` で閲覧モード、`Enter` で編集モードに
戻れます。`Ctrl+V` でクリップボードのテキストをカーソル位置にペーストできます。
Undo とペーストはコミットメッセージ、検索・find の入力欄、リネーム、パレットでも
使えます。
本文をクリックするとその位置にカーソルが移動して
編集できます。マウスでドラッグするか、Shift＋矢印キーで複数行を選択し、`Ctrl+C` で
コピーできます。上下端までドラッグすると、ポインタを止めたままでもスクロールして
選択を伸ばせます。ドラッグ中はホイールでもポインタ下まで選択が広がります。コピーは
`pbcopy`／`wl-copy`／`xclip`／`xsel` を使い、なければ OSC 52 にフォールバックします。
未保存のファイルがある状態で終了すると、保存するか破棄するかを確認します。
カーソルがファイル内にあるときの `Ctrl+F` は、画面に見えている範囲だけでなく
メモリ上のバッファ全体（未保存の編集を含む）を検索する検索バーを開きます。
`Enter`／`Shift+Enter` で一致箇所を移動し、`Esc` で閉じます。プロジェクト全体の
Search はこれまで通り `Ctrl+Shift+F` です。

開いたファイルは Rust、Markdown、TOML、JSON、YAML、Python、
JavaScript/TypeScript、シェルスクリプト、C/C++、Go のシンタックスハイライト付きで
表示され、論理行の行番号が本文の左に表示されます。256 KiB を超えるファイルは編集の
応答性を保つためプレーンテキストで表示され、2 MiB を超えるファイルは開けません。

画像ファイル（PNG、JPEG、GIF、WebP、BMP、ICO、TIFF）はテキストエディタではなく
読み取り専用のプレビューで開きます。Kitty グラフィックスプロトコル、iTerm2 の
インライン画像、Sixel に対応する端末（Ghostty、Kitty、WezTerm、iTerm2 など）では、
端末のピクセル解像度で画像を描画し、エディタに収まるように縮小・中央寄せします。
対応していない truecolor 端末では上半ブロック文字にフォールバックするため、どの端末でも
表示できます。アニメーション GIF は記録されたフレーム間隔で再生され、ツールバーには
元画像のピクセルサイズとフレーム数が表示されます。

差分内の行を選んで `Enter` を押すと、その行を作業ツリーのファイルエディタで開きます。
変更を確認する操作と、その場で直す操作が 1 ステップでつながります。

## Source Control

Source Control ビューは **Repositories**、**Changes**、**Graph** のセクションに分かれ、
Changes の上部にコミット入力があります。差分の確認、一部のステージ、メッセージの入力、
コミットまでを同じウィンドウで完結できます。

### 変更と差分

ハンク間の折りたたまれた領域は `⋯ N lines hidden` の行として表示され、クリックすると
その周辺のコンテキストを追加で読み込みます。右端の2列のオーバービュールーラーは、
ファイル全体の削除（左）と追加（右）をマッピングし、灰色のつまみが差分ペインで現在
見えている範囲を示します。ルーラーは飾りではなく、長いファイルの現在のハンクが
どこまでを覆っているかを確認するためのものです。

![Source Control の変更と差分](docs/screenshot-changes.png)

変更行にホバーするとファイル単位のステージ／破棄アイコンが表示されます。差分は
インラインでもサイドバイサイドでも読め、どちらも同じファイル単位の差分から描画される
ため、ステージと破棄はどちらの表示でも機能します。`t`、`w`、`[`、`]` の動作は上の
キー表を参照してください。

メッセージボックスをクリックすると入力でき、コミットエリアは入力に応じて1行から10行まで
伸びる下線付きのメッセージフィールドを使います（`Alt+Enter` で改行）。その下にコンパクトな
`✓` / `▾` の分割ボタンがあります。編集中は青い枠で囲われますが、
メッセージの位置は動きません。ogee は
編集中にターミナルの実際のカーソルをフィールド内に置くので、IME の変換（日本語入力など）
も入力ボックス内に表示されます。スクロールホイールはリストと差分を移動します。
（ターミナルのテキスト選択は通常どおり修飾キー、macOS なら Option などで使えます。）

未追跡ファイルはすべて追加のハンクとして表示されます。未追跡ファイルを破棄すると、
削除するのではなく Trash に移動します（macOS と Linux の freedesktop.org trash）。

### Graph

**Graph** セクションはすべての ref の `git log --graph` を表示します。`j` / `k`
（またはホイール）で移動でき、選択したコミットのメッセージとパッチがメインペインに
表示されます。`tab` で Graph と差分を行き来できます。

![Source Control Graph](docs/screenshot-graph.png)

### fetch / pull / push

`f`、`p`、`P` で UI を離れずに fetch / pull / push を実行できます。バックグラウンドで
動くため、ネットワークが遅くても画面は固まりません。進行状況と結果は右下の小さな
トーストに表示されます（git の完全な出力は `L`）。pull と push は現在のブランチに設定
された upstream を使います。ネットワーク系コマンドはプロンプトを出さないため、認証が
足りない場合はターミナルが固まる代わりに git のエラーを表示します。

## 設定

`$XDG_CONFIG_HOME/ogee/config.toml`（または `~/.config/ogee/config.toml`）:

```toml
watch = true
refresh_debounce_ms = 300
context_lines = 3
theme = "ayu"               # テーマピッカーの名前、または "terminal"
icons = "nerd"              # "unicode" で Nerd Font なしでも表示可能
diff_mode = "auto"          # auto, inline, side-by-side
wrap = true                 # 両レイアウトで長い行を折り返す
side_by_side_split = 50     # 左ペインの割合（10〜90）
sidebar_width = 36          # 任意。省略時はレスポンシブ
show_repositories = true
show_changes = true
show_graph = true
show_explorer = true
show_source_control = true
show_search = true
show_terminal = true
```

`show_explorer`、`show_source_control`、`show_search`、`show_terminal` で
アクティビティバーの各アイコンの表示・非表示を切り替えられます。アクティビティバー
下端の歯車ボタン、またはパレットの `View: Toggle ... Icon` コマンドからも変更でき、
4つすべてを非表示にするとバー自体が折りたたまれます。

`watch` はファイルが変わったときにステータスと差分を自動更新します。
`refresh_debounce_ms` は最後のファイルシステムイベントから更新までの待ち時間です。
遅いファイルシステムやネットワーク越しに作業するときは `watch = false` にしてください。

`theme` にはピッカーに出る名前をそのまま書けます。`ayu` が既定で、Ike Kurghinyan さんの
暖かい琥珀色のテーマの移植です。`ogee` と `ogee-paper` はアイコンの ink と cream から
作った手書きのパレット、`dark` は以前の既定だった VS Code 風パレット（`vscode` 表記も可）、
`terminal` はターミナル自身の16色、残りは opencode の組み込みテーマの移植です：
`aura`、`carbonfox`、`catppuccin`（`catppuccin-frappe` / `catppuccin-macchiato` も）、
`cobalt2`、`cursor`、`dracula`、`everforest`、`flexoki`、`github`、`gruvbox`、`kanagawa`、
`lucent-orng`、`material`、`matrix`、`mercury`、`monokai`、`nightowl`、`nord`、`one-dark`、
`opencode`、`opencode-classic`、`orng`、`osaka-jade`、`palenight`、`rosepine`、`solarized`、
`synthwave84`、`tokyonight`、`vercel`、`vesper`、`zenburn`。未知の名前は設定の読み込み時に
エラーになります。`/theme` でピッカーが開き、`↑` / `↓` でカーソル上のテーマを
プレビュー、`Enter` で確定、`Esc` で保存済みのテーマに戻ります。`Enter` するまで
設定ファイルには書き込まれません。

サイドバー幅、サイドバイサイドの分割、セクションメニュー、`t` による差分レイアウト、
`w` による折り返し設定は同じファイルに書き戻されるため、レイアウトは次回起動時に
復元されます。ファイルはアトミックに書き換えられます。ogee 自身の UI 変更はファイルを
置き換えるので、手書きのコメントは保持されません。

`diff_mode = "auto"` は差分ペインが70桁以上ならサイドバイサイド、それ未満ならインラインを
使います。`t` を押すと実行中に切り替えられます。既定では両レイアウトとも長い行を折り返し、
`wrap = false` または `w` で切り捨て表示に切り替えられます。サイドバイサイド表示では
中央の境界をドラッグするか `[` / `]` を押すと左右分割を変更でき、`side_by_side_split` に
左ペインの割合が保存されます。

設定は XDG の慣習（`$XDG_CONFIG_HOME`）に従います。これは macOS でも Linux でも
CLI ツールで一般的な方式です。ogee は Homebrew のプレフィックス内には決して
書き込みません。未知のキーが含まれる場合はファイル全体を無視し、その旨を stderr に
表示したうえで、その起動では既定値を使います。

## 設計

- **Explorer は `git ls-files -co --exclude-standard` を使う**ため、追跡済みと未追跡の
  ファイルを `.gitignore` に従って表示します。git リポジトリでないディレクトリは
  ディスクを直接読みます。
- **ファイルタブはメモリ上のプレーンなバッファを保持します。** 編集と `Ctrl+S` は
  ファイルを直接書き戻し、シンタックスハイライトは組み込みで language server を
  必要としません。
- **すべての git 操作は `git` CLI 経由。** コミットフック、フィルタ、credential
  helper はターミナルとまったく同じように動作し、バイナリに C 依存はありません。
- **ステータスは `git status --porcelain=v2 -z` から取得。** 人間向け出力のパースも、
  クォートによる思わぬ落とし穴もありません。
- **差分はファイル単位で要求する**ため、巨大なリポジトリでもツリー全体の差分を
  生成しません。インライン／サイドバイサイドの両レイアウトは同じファイル単位の差分から
  描画されるので、どちらの表示でもステージできます。
- **部分ステージは最小パッチを組み立て**、選択した行だけを含めて
  `git apply --cached` に渡します。アンステージと破棄は逆パッチを組み立てるので、
  選択していない変更はそのまま残ります。
- **未追跡ファイル**は VS Code と同様にすべて追加のハンクとして描画されます。
- **fetch / pull / push はワーカースレッドで実行**し、ターミナルプロンプトとエディタを
  無効にします。UI は固まらず、認証情報がない場合も TUI をブロックせず即座に失敗します。
- **レイアウトは VS Code の Source Control ビューに従います**: Explorer と Source
  Control を切り替えるアクティビティバー、Changes セクション上部のコミット入力、
  Changes の上に Staged Changes、右寄せのステータス文字、ステージアクション付きの
  ハンクヘッダー、差分とファイル用のタブ。既定の **Ayu** パレットは暖かい琥珀色の移植で、
  `ogee` と `ogee-paper` はアイコンの ink と cream を使った手書きのパレットです。
  `/theme` からこれらのテーマ、または `terminal`（ターミナルの色を継承）を選べます。

## 開発

```sh
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo run -- .
```

`demo/` ディレクトリは手動で UI を確認するためのローカルなスクラッチ
リポジトリで、Git では無視され、新しく clone したリポジトリには含まれません。
録画用スクリプトは、既存の GIF で使っている小さな checkout プロジェクト
（または同様の未コミット変更を持つプロジェクト）が `demo/` にあることを前提に
しています。`docs/run-demo.sh` は先端のローカルなスクラッチコミットを巻き戻し、
変更済みファイルを一時リポジトリにコピーします。

スクリーンショットとデモ GIF は [VHS](https://github.com/charmbracelet/vhs) で
記録します。`docs/run-demo.sh` が demo リポジトリの一時コピーを用意し、毎回同じ
ステージ済み／未ステージの変更を適用してから、`expect` 経由で ogee を起動します。
これにより、記録中に Source Control アクティビティをクリックできます。GIF は
Explorer から始まり、まずコマンドパレットで `/theme` のテーマをプレビューして
適用し、続いて `src/checkout.rs` を開いて編集し、Source Control に移って
選択した行をコミットします:

```sh
brew install vhs expect   # macOS。Linux では expect をパッケージマネージャーで導入
cargo build --release
vhs docs/demo.tape
vhs docs/screenshots.tape
```

どちらの tape も `CaskaydiaCove Nerd Font` を使います。別のフォントを使う場合は
Nerd Font を導入し、tape の `Set FontFamily` を変更してください。スクリーンショットは
`docs/screenshot-changes.png`、`docs/screenshot-graph.png`、
`docs/screenshot-explorer.png` に書き出され、GIF は `docs/demo.gif` を置き換えます。

翻訳はこのファイルの隣に `README.<言語>.md` として置きます（日本語なら
`README.ja.md`）。追加・更新するときは、各ファイル先頭の言語バーを揃えてください。

移植したカラーテーマは手書きではなく生成物です。`scripts/gen-themes.py` が opencode の
`themes.json` を解決して `src/ui/theme/themes.rs` を書き出します。opencode 側でテーマが
変わったら再実行してください（生成ファイルは直接編集しないでください）。

### バージョニングとリリース

ogee はセマンティックバージョニングを使います。Homebrew のバージョンは Git タグから、
バイナリは `Cargo.toml` のバージョンを報告するので、両方を一緒に更新してください:

1. `Cargo.toml` で `version = "1.2.0"` を設定する。
2. `cargo check` を実行して、`Cargo.lock` に新しいバージョンを反映させる。
3. コミットしてタグを付ける:

```sh
git add Cargo.toml Cargo.lock CHANGELOG.md
git commit -m "release: v1.2.0"
git tag v1.2.0
git push origin main --tags
```

1 コマンドでリリースするには `scripts/release.sh` を使います。作業ツリーの確認、
fmt／clippy／test の実行、`Cargo.toml` と `Cargo.lock` の更新、`Unreleased` の
変更履歴を新しいバージョンに変換、コミットとタグ付け、ブランチとタグの push、
`cargo publish` までをまとめて行います。`Unreleased` 見出しはリリース後に
残らないので、次の変更を書くときに `CHANGELOG.md` の先頭へ追加します:

```sh
scripts/release.sh              # patch／minor／major を対話式で選択
scripts/release.sh 1.3.0        # バージョンを明示（スクリプトや CI 向け）
scripts/release.sh --status     # リリースせずに最新リリースの状態を確認
scripts/release.sh --dry-run
```

スクリプトはデフォルトでリリースワークフローを追跡し、最後にワークフロー、
GitHub Release、Homebrew tap の状態を表示するので、リリースが完了したかどうか
その場で分かります。`--status [version]` は既存リリースについて同じ状態を表示
します。`--skip-checks`、`--skip-publish`、`--no-changelog`、`--no-watch`、
`--branch` で動作を調整できます。途中で失敗した場合はログを保存し、git 認証なら
`gh auth setup-git`、crates.io なら `cargo login` など、手動で実行するコマンドを
表示します。

その後 GitHub Actions（`.github/workflows/release.yml`）が次を行います:

- `aarch64-apple-darwin` と `x86_64-apple-darwin` をビルドし、`lipo` で universal
  な macOS バイナリにまとめる
- `x86_64-unknown-linux-musl` 向けの静的な Linux バイナリをビルドする
- 両方の tarball、チェックサム、記入済みの `ogee.rb` を含む GitHub リリースを
  公開する
- Homebrew tap の `Formula/ogee.rb` を更新する

macOS 向けリリースビルドは `macos-15-intel`（標準の Intel ランナー）で実行されます
（macOS 13 は廃止され、このプロジェクトでは arm64 の標準ランナーが使えないため）。
両アーキテクチャはクロスコンパイルされるので、生成されるバイナリは universal です。
Linux バイナリは `ubuntu-latest` で musl 向けにビルドされるため、静的にリンクされ、
ホストの glibc バージョンに依存しません。

tap は `<owner>/homebrew-tap` です。formula の自動更新を有効にするには:

1. `<owner>/homebrew-tap` を作成して GitHub に push する。
2. tap に対する **Contents: Read and write** 権限の fine-grained トークンを作成し、
   `TAP_TOKEN` リポジトリシークレットとして保存する。
3. `v*` タグを push する。

`TAP_TOKEN` がない場合でもリリースは成功し、tap の更新はログメッセージとともに
スキップされます。別の tap 名を使うには、ワークフローの `TAP_REPOSITORY` を設定して
ください。formula の homepage とダウンロード URL は実際のリポジトリから生成されます
（`packaging/ogee.rb.in` の `@REPOSITORY@`）。

crates.io への公開は GitHub リリースとは別に行います:

```sh
cargo publish
```

### ロードマップと制限

- ブランチ管理、スタッシュ、rebase、コンフリクト解決はまだ実装されていません。
  コンフリクト中のファイルは一覧に表示されますが、ogee の外で解決するまでステージと
  破棄は拒否されます。これらの操作には `git` を使ってください。
- Graph は読み取り専用です（checkout、ブランチ作成、コミット操作はなし）。ファイル履歴と
  blame は未実装です。
- 展開した差分のギャップは、展開後に再び折りたたむことはできません。
- Explorer とエディタはプレーンテキストです。検索はリテラルテキストのみで、正規表現、
  単語単位、シンボル検索には対応していません。LSP、診断、自動フォーマットもなく、
  256 KiB を超えるファイルはハイライトされません。
- アクティビティバー自体のクリックはマウス専用です。キーボードからは
  `Ctrl+Shift+E`、`Ctrl+Shift+G`、`Ctrl+Shift+F` で Explorer、Source Control、
  Search に切り替えられます。ターミナルは `` Ctrl+` `` または `F12` で切り替えます。
- ターミナルは 1 セッションのみです。全画面アプリへのマウスイベント転送と、
  ターミナル内のテキスト選択はまだ実装されていません。
- 公開する Linux バイナリは x86_64（musl）向けです。その他のアーキテクチャはソースから
  ビルドできます。
- tap なしの `brew install ogee` には homebrew-core への採用が必要です。現在の tap
  formula はビルド済みの universal バイナリをインストールしますが、core formula は
  ソースからビルドする必要があります。

## ライセンス

MIT

## 商標

Visual Studio Code は Microsoft Corporation の商標です。ogee は独立したプロジェクトで
あり、Microsoft と提携しておらず、承認も受けていません。
