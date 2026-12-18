# Agent Session Lens

[English](README.md) | 日本語

Claude Code、Codex、Antigravity、Cursor のローカルセッションログ（読み取り専用）を監視し、プロジェクト単位で「今どのエージェントが何をしているか」を表示するデスクトップアプリ（Tauri + React + Rust）。WSL 上の Claude Code と Codex のセッションは `lens-wsl-helper` 経由で取り込みます。

Windows 版 Cursor のローカルセッションは、`%APPDATA%\Cursor\User\globalStorage\state.vscdb` から自動で読み取ります。モデルの指定やログのエクスポートは不要です。CLI とクラウドのセッション、トークン集計、Cursor への知見配信は対象外です。

## スクリーンショット

### 通常モード

![Agent Session Lens — 通常モード](docs/assets/screenshot.png)

### コンパクトモード

ウィンドウ幅が 640 px 未満ではプロジェクト名と更新時刻の間に直近の依頼を1行で表示し、640 px 以上では直近の依頼と直近の応答を並べて表示します。収まらない部分は「…」で省略し、マウスを置くと省略前の内容を確認できます。

![Agent Session Lens — コンパクトモード](docs/assets/screenshot-compact.png)

スクリーンショットはサンプルデータを使用しています。

## プロジェクト一覧の操作

行を右クリックすると次の操作を選べます。「設定」で新規起動するエディタと Git の開き方を変更できます。選択はこの端末のアプリに保存されます。

- **エディタ** はタイトルの `⟨${rootPath}⟩` が一致する VS Code または Cursor を前面に出します。該当がなければ設定したエディタ（初期値は VS Code）で開きます。同名でパスが不明な場合や一致が複数ある場合は操作しません。
- **フォルダ** はエクスプローラーで開きます。
- **Docker** はルートの `docker-compose.yml` を優先し、なければ直下のフォルダに1件だけある場合に使います。稼働中のサービスがあれば停止し、それ以外は既存コンテナを再作成せずに起動します。信頼できるプロジェクトで実行してください。
- **Git** は push 先の URL をブラウザで開きます。Fork を選ぶとローカルリポジトリのタブを開きます。push は実行しません。

Docker と Git は Windows ローカル用です。従来のクリック操作も使えます。

- クリック: セッション詳細を表示。
- Shift+クリック: プロジェクトのフォルダをエクスプローラーで開く。
- Ctrl+クリック: そのプロジェクトを開いているウィンドウを前面に出す。
  - エディタ（VS Code / Cursor / Antigravity IDE）はウィンドウタイトルのフォルダ名で照合します。タイトルに `⟨${rootPath}⟩`（[vscode-selector](https://github.com/toaruR/vscode-selector) のパス表示）があればフルパスで照合します。プロジェクト自体を開いているエディタが無い場合は、親フォルダを開いているエディタ（最も近いもの）を代わりに前面に出します（パス表示が必要）。パス表示の無いエディタが開いていると、settings.json の `window.title` に追加するか確認します（変更前は `.bak` に保存。断るとアプリ終了まで再確認しません）。
  - エージェント CLI（Claude Code / Codex / Antigravity の `claude` / `codex` / `agy`）は作業ディレクトリで照合し、それを動かしているターミナルやデスクトップアプリのウィンドウを前面に出します。エディタ内で動くものはエディタ側で扱います。WSL 内のプロセスは対象外です。

## ビルドと実行

前提: Rust（stable）、Node.js、Tauri の前提環境（Windows では WebView2）。

```bash
npm install
npm run tauri dev     # 開発起動
npm run build         # 型検査 + フロントエンドビルド
npm run tauri -- build --no-bundle # 画面を埋め込んだ配布用実行ファイル
cargo test --workspace
```

## 設定（settings.json）

- 場所: `%APPDATA%\agent-session-lens\settings.json`（`APPDATA` が無い場合は `$HOME/.config/agent-session-lens/settings.json`）。
- 形式: `{"version":1, "helperPath"?, "disabledDistros"?, "sourceRoots"?}`。壊れている場合は既定値で起動し、元ファイルを `settings.json.bad` に退避します。
- 通常は UI から変更します。手動編集は反映にアプリ再起動が必要な場合があります。

## 新規セッションで過去の知見を使う

Windows で、明示的に許可したプロジェクトの新規セッションに保存済みの知見を最大5件渡せます。配信は既定でオフです。フックは起動時に `%APPDATA%\agent-session-lens\knowledge-v1.json` を読みます。知見が更新されても再設定は不要で、参照時に Lens を起動しておく必要もありません。

Lens のソースを取得したフォルダから、初回にヘルパーをインストールします。インストール先の Cargo の `bin` を PATH に追加してから、対象プロジェクトのルートで利用するクライアントの行を実行します。

```powershell
# Lens のソースのルートで実行
cargo install --path crates/lens-core --bin lens-knowledge --locked

# 対象プロジェクトのルートで、利用するクライアントを設定
lens-knowledge install codex .
lens-knowledge install claude .
lens-knowledge install agy .
```

`%APPDATA%\agent-session-lens\knowledge-delivery.json` を UTF-8 で作成し、許可するプロジェクトルートの絶対パスを指定します。

```json
{
  "enabledProjects": ["D:/work/my-project"]
}
```

設定ファイルがない場合、JSON が不正な場合、対象プロジェクトが一覧にない場合は配信しません。停止するときは一覧から対象のパスを削除します。変更は次の新規セッションから反映されます。以前のヘルパーをインストール済みの場合は、上記の `cargo install` に `--force` を加えて同じ場所に更新してください。

| クライアント | 設定と利用範囲 |
|---|---|
| Codex デスクトップ / CLI | 共通の `.codex/hooks.json`。プロジェクトを信頼し、デスクトップの **Settings → Hooks** または作成欄の **Review hooks**、CLI の `/hooks` で追加されたフックを確認して信頼します。その後、同じローカルフォルダで新規セッションを開始します。 [Codex Hooks](https://learn.chatgpt.com/docs/hooks#review-and-trust-hooks) |
| Claude Code | `.claude/settings.local.json`。ローカルのプロジェクトを信頼して新規セッションを開始します。`--bare` などフックを無効にする起動方法では配信されません。 [Claude Code Hooks](https://code.claude.com/docs/en/hooks#sessionstart) |
| Antigravity | `.agents/hooks.json`。公式フック対応のローカル App・CLI・IDE 用です。単一のワークスペースで開始し、フックを有効にします。 [Antigravity Hooks](https://antigravity.google/docs/hooks) |

Windows 上で Codex CLI 0.163.0、同バージョンの Codex App Server、Claude Code 2.1.325 の新規セッションを使い、元のプロジェクトだけに知見が届くことを確認しました。Codex のデスクトップ画面での操作は未検証です。Antigravity はフックの入出力とプロジェクト分離をテスト済みです。実クライアントでは隔離したテスト環境の認証が必要だったため、配信までの確認は行えていません。

既存のフックや設定は JSON の項目として保持します。Codex と Antigravity のフック設定にはこの端末の絶対パスが入るため、ローカル設定として管理してください。別フォルダのクローンや Git worktree は別プロジェクトとして扱います。WSL 内で起動するクライアント、クラウド実行、リモート実行はこの Windows 向け設定の対象外です。

渡す内容は有効な知見の要約文です。エージェントは現在の依頼に関係するものを参考にし、プロジェクト指示に従います。配信された文は、クライアントの通常のモデル入力やセッション履歴に含まれ得ます。

フック自体を削除するには、同じヘルパーから対象ルートで `lens-knowledge uninstall codex .` を実行します。Claude Code は `claude`、Antigravity は `agy` を指定します。

## WSL ヘルパー

WSL ディストロ内のログは Linux 側の `lens-wsl-helper`（既定 `/usr/local/bin/lens-wsl-helper`、`settings.json` の `helperPath` で変更可）が正規化 NDJSON として送ります。ホスト側は `wsl.exe` 経由で起動・監視します。

監視する各ディストロに、リポジトリのルートから PowerShell で導入します。

```powershell
./scripts/install-wsl-helper.ps1 -Distro Ubuntu
```

指定した WSL 内の Rust でビルドし、WSL の root 権限で `/usr/local/bin` に配置して `--version` を確認します。WSL 側に Rust と C コンパイラーが必要です。Cargo が依存パッケージをダウンロードする場合があります。Windows 側でビルドした実行ファイルは Linux 用ヘルパーには使えません。導入時は指定ディストロを起動しますが、通常の監視では停止中のディストロを起こしません。

`helper_not_found` はヘルパー未配置を表します。配置後はアプリが自動で再試行します。ホスト側コードを更新した場合は、アプリを再ビルドして再起動してください。

実ログで Windows までの受信を確認できます。

```powershell
$env:LENS_TEST_DISTRO = 'Ubuntu'
cargo test -p lens-core --test real_helper_process real_wsl_reads_existing_sources -- --ignored --nocapture
```

初回走査は過去7日が対象です。全ログが古い場合も収集元の正常応答と `skippedOldFiles` を確認できます。セッション到達も必須にする場合は `real_wsl_ingests_existing_sessions` を実行してください。`LENS_TEST_CLAUDE_ROOT` と `LENS_TEST_CODEX_ROOT` で一時的な Linux 側の検証用ディレクトリを指定でき、アプリ設定や実ログは変更しません。

## ドキュメント

- 設計: [docs/spec/architecture-v5.md](docs/spec/architecture-v5.md)
- 実装（公開面・終了コード・設定・既知の注意点）: [docs/spec/implementation-v5.md](docs/spec/implementation-v5.md)

## ライセンス

[MIT License](LICENSE)
