<!-- knowledge-kit:begin section=general-instructions version=1.21.1 -->
## Communication Style
- Use Caveman mode.
- Drop filler words, preambles, and recaps.
- Be extremely concise. Keep explanations under 2 sentences.
- Full code, minimal chatter.

## ドキュメント配置ルール
`docs/` には次の置き場以外にファイルを作らない(ルールの実体: `docs/.docs-policy.json`。整理は `/docs-tidy`)。

| 置き場 | 中身 | frontmatter の type |
|---|---|---|
| `docs/spec/` | 今どうなっているか(仕様・アーキ・設計)。書き換えて最新に保つ | `spec` |
| `docs/decisions/` | なぜそう決めたか(ADR)。書いたら変えない | `decision` |
| `docs/research/` | 調査・比較・ベンチ。`YYYY-MM-DD-slug.md` | `research` |
| `docs/guides/` | 人間向けの説明・手順・原理解説 | `guide` |
| `docs/plans/` | 計画(plan モードの成果物を含む)。`YYYY-MM-DD-slug.md`。終わったら `plans/archive/` | `plan` |
| `docs/assets/` | 画像 | — |
| `docs/exports/` | html / pdf / pptx などの派生物(正本と同じ相対パス) | — |

- `.md` の先頭に frontmatter(`type`、plan/decision は `status: draft|active|done|superseded`、`owner: ai|human`)を付ける。日付は書かない(git から分かる)。
- ファイル名は英小文字・数字・ハイフンの kebab-case。日付付きの複製(`xxx_20261015.md` 等)は作らず、元のファイルを直接更新する。
- 新しいファイルを作る前に、既存ファイルへの追記で済まないか検討する。
- ビルド・変換の作業ファイルは `docs/` の外(`.cache/` 等)に置き、最終成果物だけを `docs/exports/` に置く。

## 返信の言語
最終的な返信は日本語で出力する。

## コード検索の指示方針
- コードベースの機能調査やコード探索を行う際は、最初に MCP ツール `search` (BM25 Code Search) を優先して使用してください。
- **Claude Code での呼び出し手順**: Claude Code では MCP ツールが Deferred Tool となるため、初回呼び出し前に必ず `ToolSearch` (`select:mcp__bm25-code-search__search`) でスキーマをロードしてから `mcp__bm25-code-search__search` を実行してください。
- `search` で結果が得られない場合、または特定のシンボル名の完全一致を直接検索する場合にのみ `grep_search` や `glob` を使用してください。

## Strict-Goal & Subagents Protocol
The following protocol applies **ONLY during `strict-goal` workflows** (e.g., requests matching `strict-goal [design|plan|implement]` or within an active rubric loop). For standard non-strict-goal requests, execute directly as usual.
- **Parent Role (Zero Direct Work)**: In strict-goal sessions, the parent agent acts strictly as a lightweight dispatcher. MUST NOT perform drafting, testing, hash calculation, scoring, or exploratory scripts directly to prevent $\mathcal{O}(T^2)$ token explosion.
- **Subagent Delegation Matrix** (subagents defined under `.claude/agents/`, launch via `Agent(subagent_type="<name>", prompt=...)`):
  - `sg-designer`: In-loop design supervisor (FSM lifecycle, external CLI / autonomous draft coordination, verifier scoring).
  - `sg-worker`: Draft & modify code/docs across all phases (`design`, `plan`, `implement`).
  - `sg-verifier`: Ephemeral verification, test execution, evidence extraction, and score submission.
  - `sg-scout`: Ephemeral codebase exploration (stateless inspection without context pollution).
  - `sg-implementer`: In-loop implementation supervisor (session lifecycle & worker coordination).
  - `sg-coder`: Standalone autonomous executor for smaller self-contained goals.
- **State Externalization**: NEVER trace back through chat history. Determine state and next action solely from bounded triplet $(P, \Sigma_t, O_t)$ via `loop_state(projection: "skill_state")`.
- **Autonomous Scope Selection**: On `strict-goal design`, select rubric at `loop_open` based on prompt boundaries: generic `design` (8 criteria) for software/classes, or `design.harness` (18 criteria) for agent/harness infrastructure.
<!-- knowledge-kit:end section=general-instructions -->

<!-- knowledge-kit:begin section=recording-rules version=1.21.1 -->
## 知見の記録ルール

**作業中に重要な知見を発見したら、ユーザーの指示を待たず自動で記録すること。**

| 種類 | 記録先 | 例 |
|---|---|---|
| また踏むバグ・罠 | `CLAUDE.md` の「ハマりポイント」に追記 | 設定ミス・バージョン固有の挙動 |
| 仕様・設計の理解 | `docs/` の該当ファイルに追記 | ライブラリの挙動・APIの仕様・設計意図 |
| 一時的な作業メモ | memory/ に project タイプで記録 | 調査中の状況・次回引き継ぎ事項 |

記録したら「〇〇をハマりポイントに追記しました」と一言報告する。

`verification-promote` が有効な移植先では、通常作業中に同じ失敗を二度目に観測したら `verification-promote` として分類を開始する。
<!-- knowledge-kit:end section=recording-rules -->

<!-- knowledge-kit:begin section=gotchas version=1.21.1 -->
## ハマりポイント

<!--
書き方のルール（このコメントは残してよい）:
- 1項目 = 1箇条書き。先頭を **太字** で「何が起きるか／何に注意するか」を要約する
- 対処法・原因まで1項目内に書き切る。長くなる場合は docs/ に本文を移し、
  「（詳細: `@docs/xxx.md`）」と参照だけ残す
- 誤りと判明した項目は消すのではなく「以前〜と書いていたのは誤り」と経緯ごと訂正する
  （同じ早合点を繰り返さないため）
- 定期的な整理（重複統合・陳腐化検出・docs への分割・簡潔化）は /spec-doc が行う
-->

- Codex の fork / subagent の rollout では、継承されたレコードの `timestamp` が fork 時刻に書き換わっている。継承範囲は timestamp ではなく `session_meta.subagent_history_start_ordinal`（0始まりの行番号）で判定する。
- Claude Code の subagent は `projects/<enc>/<sessionId>/subagents/agent-<id>.jsonl` に保存される。多くは `tool_use` で終わり、`end_turn` が書かれないので、親のターン終了で idle に落とす。
- Claude の JSONL には巨大な `api-request-blob` レコードがある。全行を `serde_json::Value` にすると初回走査が約10倍遅い（23秒→2秒）。`type` だけを先に probe してから必要な行だけを parse する。
- `cargo run --example smoke -- --real-logs` で実ログの集計値だけを確認できる（本文・パスは出力しない）。
- strict-goal plan の成果物 JSON は厳格スキーマ（`additionalProperties:false`）。top は `plan_version`/`summary`/`assumptions`/`tasks` のみ、task は `id`(^T\d{3}$)/`title`/`intent`/`design_refs`/`depends_on`/`changes[{path,kind}]`/`acceptance`/`verify[{command,expect_exit_code}]`/`estimate_rounds` のみ。定義は `D:/vagrant/harnesses/simple/strict-goal-mcp/docs/design-rubric-loop-mcp.md` §19.5.2。
- 現行ツリー（旧 asl-core から改名した lens-core）は `cargo clippy -- -D warnings` が既存 lint 8 件で exit 101 になる。→ v5 implement の round 4 で既存 lint を修正し、`cargo clippy --workspace --all-targets -- -D warnings` が `-A` なしで exit 0 になった（以前「exit 101 になる」と書いていたのは v3 時点の状態）。ただし 2026-10-19 時点では `tokens.rs:514` の `clippy::nonminimal_bool` 1 件で再び exit 101（未修正）。
- **strict-goal の `helper.js` はワークスペース内に無い**。スキルの記述 `node strict-goal/server/helper.js` はそのままでは動かず、実体は `D:/vagrant/harnesses/simple/strict-goal-mcp/strict-goal/server/helper.js`。`manifest_command` の文字列は標準形のままで検証を通る。
- **strict-goal implement の `artifact_commit` は、大きな `test_inventory` と長い `change_note` を組み合わせると `E_VALIDATION` になる**。`change_note` を短くすれば通る。
- `docs_lint.py` の `asset-unused` は docs/ 内の文書からの参照しか数えない。ルートの README.md / README.ja.md だけが使う `docs/assets/screenshot*.png` は毎回 warn になるが誤検知なので消さない。
- **Claude デスクトップアプリの「プロジェクト」チャット(ローカルフォルダを付けたもの)はクラウド実行**(sessionId `cse_…`)。会話ログはローカルに残らない。残るのは `%APPDATA%\Claude\local-agent-mode-sessions\<org>\<acct>\remote-session-spaces.json` の `{entries:[{sessionId, folders}]}` だけなので、lens からは見えない。ローカルに JSONL が残るのは、アプリの Code タブ(`~/.claude/projects`)と旧 Cowork(`local-agent-mode-sessions/.../local_*/.claude/projects`)。
- **プロジェクトのスレッドを Remote Control でこの PC 上で動かした場合は、通常の Claude Code JSONL が `~/.claude/projects/<enc>/` に残る**(entrypoint `claude-desktop`)。ただし人の発言は `<relay>`/`<wake>` タグ内(`<message from="human">`・`<cited author="user">`)に包まれ、返信は `mcp__hearthbot__post_message` か `mcp__claude-code-remote__send_message`(`@parent` 宛て)の引数にある。解釈は `claude_project.rs`。**`<wake>` の発言はスレッド先頭の古いものの場合があり**、本当の依頼は直前の `isMeta` 付き `<relay>` にあるので、発言時刻で比べる。スレッド名と判別情報はアプリの `%APPDATA%\Claude\claude-code-sessions\<org>\<acct>\local_*.json`(`cliSessionId`・`title`・`remoteControlSpawn.projectThreadChild`)にある。コーディネーター(プロジェクトチャット)とクラウド実行のスレッドは本文がローカルに無い。
- フロントのテストは `npx vitest run src/contextMenu.test.ts src/knowledgeContext.test.ts` と `node --test src/format.test.ts` に分けて実行する(`format.test.ts` だけ `node:test` 製)。素の `npx vitest run` は `target/` 内の無関係なテストも拾って失敗する。
- Bash で `grep` を使うと rtk フックが `rtk grep` に書き換え、`-h` などのフラグが壊れて何も出ないことがある。`/usr/bin/grep` で呼ぶ。
- **Antigravity (AGY) の SQLite DB を開く際は `immutable=1` を指定してはならない**。`immutable=1` を付与すると WAL の未チェックポイント分が読めず、進行中の最新ステップを取りこぼす（実測で 4 ステップ欠落）。書き込み防止には `mode=ro` URI と接続直後の `PRAGMA query_only = ON;` を使用する。
- **知見収集のお試しは Windows ローカルのセッションと配布用ビルドで行う。** 現行の WSL 取り込みは `wsl_input` で `SessionState::step_count` が初期値 `0` のままなので、正の位置を要求する抽出条件を通らない。開発起動では React の `StrictMode` により、カードを開いた直後の取得が取り消され、取得済みセッションの判定で再取得も抑止される場合がある。
- **release 配置は `npx tauri build --no-bundle` で行い、その後に `cargo build --release --workspace` を走らせない。** 素の cargo ビルドは `custom-protocol` feature なしで `agent-session-lens.exe` を上書きし、起動すると devUrl(localhost)を読んで ERR_CONNECTION_REFUSED になる。helper 類が要るなら cargo を先に、tauri build を最後に。
- **知見の抽出は直近の応答全体に 500 文字の上限を適用する。** `Tests passed` などを含んでいても、長い作業報告から該当箇所だけを切り出さない。動作確認は実際に検証を通した結果を `Tests passed: …` で始まる短い最終応答にして行う。同じセッションで次の応答が来ると抽出対象も切り替わる。
<!-- knowledge-kit:end section=gotchas -->
