---
type: spec
owner: ai
related: [docs/spec/architecture-v5.md, docs/spec/implementation-v5.md]
---
# プロジェクト知見収集・再提供設計

## 1. 目的と非対象

Agent Session Lens が収集済みの各エージェント・セッションから、後続作業で再利用できる**根拠付き知見**をプロジェクト単位で保存し、同一プロジェクトで新しい作業が始まった時に候補を自動提供する。知見は「検証済みの事実、操作上の注意、設計判断、その訂正又は失効」であり、本文ログの検索インデックスではない。

知見の収集対象は、Lens が取り込む Windows/WSL の Claude Code、Codex、AGY とする。`claude-app-remote` はローカル会話本文を持たないため抽出せず、開始通知だけを扱う。未対応形式は保存せず診断する。エージェントへの配信は §5 の起動フックを有効にしたローカルセッションを対象とする。

## 2. 用語、識別子、既定値

| 用語 | 正式な定義 |
|---|---|
| projectKey | 既存 `ProjectResolver` が返す `ProjectRef.key`。cwd が無い又は `unattributed` のセッションは知見処理しない。 |
| sessionUid | 既存 `${sourceId}:${nativeId}`。根拠の出所を表し、知見の所属先ではない。 |
| evidence | 元ログの位置と、伏字化済み 240 文字以下の抜粋、その抜粋の SHA-256。表示・監査用で、元の行全体は保存しない。 |
| knowledge | projectKey に一意に所属する、状態付きの再利用候補。`active` だけが通常検索対象。 |
| claimKey | `projectKey + "\n" + normalizedClaim` の SHA-256。重複候補の安定キー。 |
| canonical record | 同じ claimKey の active 知見群で `confidence` 最大、同値なら `updatedAt` 最大、さらに同値なら `knowledgeId` の辞書順最小の 1 件。 |
| kind | `fact | procedure | decision | warning` のいずれか。 |
| state | `active | stale | retracted | expired` のいずれか。 |
| locator | 保存時点の `line:<1以上>` 又は AGY の `step:<1以上>`。 |
| suppressed | `no_project | no_active_knowledge | source_partial | store_disabled` のいずれか。 |

すべて UTC RFC 3339、文字列比較は Unicode NFC・前後空白除去・連続空白 1 個化を行う。`knowledgeId` は UUID v4、`revision` は作成時 1 で更新ごとに 1 増加する。既定値はこの表だけで定義する。

| 定数 | 値 | 規則 |
|---|---:|---|
| KNOWLEDGE_SCHEMA_VERSION | 1 | 永続ファイル形式 |
| EXTRACT_MIN_CONFIDENCE | 0.70 | `confidence` は 0.00〜1.00。これ未満の自動候補は保存しない |
| AUTO_PROVIDE_LIMIT | 5 | 新規作業に返す最大 active 件数 |
| SEARCH_LIMIT_DEFAULT / MAX | 20 / 50 | API の未指定値と上限 |
| EVIDENCE_MAX_CHARS | 240 | 伏字化後の抜粋上限 |
| CLAIM_MAX_CHARS | 500 | 正規化前の主張上限。超過は拒否 |
| STALE_AFTER_DAYS | 180 | `verifiedAt` がこの日数より古い active は `stale` |
| PURGE_AFTER_DAYS | 30 | `retracted` / `expired` の最終改訂から削除するまでの日数 |
| EXTRACTION_DEBOUNCE_SECS | 15 | 同じ sessionUid の最終活動後、この時間静止してから抽出 |

### 検査不変条件

読込・保存・command 応答ごとに、(I1) §2 の列挙以外の `kind`、`state`、`locator`、`suppressed` は拒否し、(I2) record は同一 projectKey の evidence 1〜3 件、NFC 済み claimKey、単調増加 revision を満たすことを検査する。(I3) query/context は projectKey 完全一致かつ canonical record だけを返し、`active` 以外は自動提供しない。(I4) 原子保存失敗時はファイル bytes とメモリ snapshot が同一であることを比較する。数値の検査値は §6 だけで定義し、§2 の定数表と一致しなければ読込・保存を拒否する。

## 3. 構成とプロジェクト境界

`Aggregator` が既存どおり `sessionUid → UnifiedSession → ProjectRef` を作る。その `ProjectRef.key` がある完了又は waiting_input のセッションだけを `KnowledgeCoordinator` に渡す。本文中のパス、タイトル、親子関係、時刻の近さから projectKey を推測してはならない。fork/subagent は各レコードの cwd が同じ resolver 結果なら同じ projectKey に入る。automated と `projects=[]` は対象外である。

Coordinator は source adapter（Claude/Codex/AGY）、extractor、redactor、`KnowledgeStore`、retriever で構成する。adapter は既存パーサが既に読んだ安定レコードとそのログ位置だけを渡す。extractor は候補 JSON を返す純粋処理で、保存・UI・IPC を直接操作しない。Store はプロジェクト単位の索引と追記型 revision を所有する。既存の session 表、`settings.json`、トークンキャッシュ、元ログは変更しない。

保存先は `%APPDATA%\\agent-session-lens\\knowledge-v1.json`（`APPDATA` が無い場合は既存 settings と同じ config directory）とする。一時ファイル `knowledge-v1.json.tmp` に UTF-8 JSON を全量書込み、同一ディレクトリ内 rename 後にだけメモリ状態を更新する。作成時に current user のみ read/write の ACL を要求し、要求又は検証に失敗した場合はストアを `disabled` として永続化しない。WSL 由来でも保存先は Windows 側の同じユーザーストアで、projectKey に WSL distro を含む既存キーを用いる。

## 4. 永続モデル、抽出、重複

### 4.1 レコード形式

```json
{
  "version": 1,
  "records": [{
    "knowledgeId": "uuid-v4",
    "projectKey": "c:\\work\\app",
    "claim": "設定変更後はアプリ再起動が必要",
    "normalizedClaim": "設定変更後はアプリ再起動が必要",
    "claimKey": "sha256-hex",
    "kind": "fact",
    "confidence": 0.92,
    "state": "active",
    "createdAt": "2026-12-01T00:00:00Z",
    "updatedAt": "2026-12-01T00:00:00Z",
    "verifiedAt": "2026-12-01T00:00:00Z",
    "revision": 1,
    "evidence": [{"sessionUid":"codex-local:x","source":"codex","locator":"line:42","excerpt":"…","excerptSha256":"sha256-hex","observedAt":"2026-12-01T00:00:00Z"}],
    "supersedes": null,
    "reason": null
  }]
}
```

`evidence` は 1〜3 件、同一 `(sessionUid, locator, excerptSha256)` は 1 件に正規化する。後から元ログを再読して表示しない。`excerpt` は既存 `redact::sanitize(..., Field::Text)` の後に EVIDENCE_MAX_CHARS で切詰める。抜粋が空、`[REDACTED]` だけ、又は秘密形状を再検出した場合、候補を破棄する。

### 4.2 抽出規則

各 adapter は安定した user/assistant/tool-result レコードから候補を生成する。候補には claim、kind、confidence、1〜3 evidence を必須とする。明示的な検証（テスト成功、コマンドの exit 0、仕様への参照）が無い推測は `confidence < EXTRACT_MIN_CONFIDENCE` として保存しない。エラーだけ、未解決の質問、秘密を含む値、プロジェクト外の一般会話は候補外である。

同じ sessionUid は、最後の活動から EXTRACTION_DEBOUNCE_SECS 静止し、かつその活動 ordinal/step が前回抽出済みの値より大きい場合だけ再抽出する。抽出水準は `sourceId`、native session ID、最終 ordinal/step、projectKey の組で Store に保持し、ログの置換・縮小・fork 境界不明・partial/unknown は再抽出せず `knowledge_source_partial` を記録する。

### 4.3 重複、訂正、失効

新候補の claimKey が同じ active/stale レコードに一致したら、新レコードを作らず既存 record の evidence を和集合にし、confidence は `max(existing, candidate)`、`verifiedAt` は最大、`updatedAt` は現在時刻、revision は +1 とする。claimKey が異なっても完全に同じ evidence は同一 session の重複として捨てる。

明示的な「以前の X は誤り、正しくは Y」又は API `correct_knowledge` は、対象の state を `retracted`、reason を `corrected`、revision を +1 とし、後継 record を `supersedes=対象 knowledgeId` として作成する。訂正元は検索も自動提供もしない。根拠が撤回された、又は `verifiedAt + STALE_AFTER_DAYS <= now` の active は `stale` に移す。stale は検索で `includeStale=true` の時だけ返し、自動提供しない。expired/retracted は PURGE_AFTER_DAYS 経過後、次の起動又は保存成功後の GC で削除する。削除前に同じ claimKey の active 後継が無いなら audit-only の `knowledge_purged_without_successor` を記録する。

## 5. 外部インターフェース

既存 Tauri command と同じ invoke を使う。全エラーは `{code, message}` で、message は固定文言で入力値、claim、パス、抜粋を含めない。キーは Tauri 規約により camelCase で送る。

| command | 入力 JSON | 成功 JSON | エラー code |
|---|---|---|---|
| `get_project_knowledge` | `{projectKey, query?, limit?, includeStale?}` | `KnowledgeQueryResult` | `invalid_argument`, `project_not_found`, `knowledge_store_unavailable` |
| `get_session_knowledge_context` | `{sessionUid}` | `KnowledgeContext` | `invalid_argument`, `session_not_found`, `knowledge_store_unavailable` |
| `correct_knowledge` | `{knowledgeId, replacementClaim, kind, evidence[]}` | `KnowledgeRecord` | `invalid_argument`, `knowledge_not_found`, `knowledge_store_unavailable`, `knowledge_save_failed` |

`projectKey` と `sessionUid` は空文字不可。query は空白のみなら未指定扱い、NFC 後 CLAIM_MAX_CHARS を超えると `invalid_argument`。limit 未指定は SEARCH_LIMIT_DEFAULT、1〜SEARCH_LIMIT_MAX の整数だけを受ける。`get_project_knowledge` は正規化 query のトークンを claim に AND 一致させ、`canonical record` のみを `confidence desc, verifiedAt desc, knowledgeId asc` に並べる。`projectKey` が Aggregator に無い時だけ `project_not_found` とし、知見が 0 件なら空配列成功である。

```json
{"items":[{"knowledgeId":"uuid-v4","projectKey":"…","claim":"…","kind":"warning","confidence":0.92,"state":"active","verifiedAt":"RFC3339","revision":2,"evidence":[{"source":"codex","excerpt":"…","observedAt":"RFC3339"}]}],"truncated":false}
```

`KnowledgeContext` は sessionUid の現在の projectKey に限定し、`items`（最大 AUTO_PROVIDE_LIMIT）、`projectKey`、`suppressed` を返す。自動提供は `suppressed` が無い場合だけ、セッションの最初の user message 後一度だけ UI の非モーダル「過去の知見」領域に表示する。

### エージェント起動時の連携

`lens-knowledge install <codex|claude|agy> <project-root>` は、各クライアントのプロジェクト設定に `SessionStart` フックを追記する。`uninstall` は同じヘルパーが登録したフックを削除する。配信は既定で無効であり、ユーザーデータディレクトリの `knowledge-delivery.json` の `enabledProjects` に該当する絶対パスがある場合に限る。ヘルパーは起動ごとにこの設定を読み、設定を読み込めない場合は知見ストアを開かず空の応答を返す。設定手順とクライアントごとの信頼操作は [README.ja.md](../../README.ja.md#新規セッションで過去の知見を使う) を参照。

フックはイベントの作業ディレクトリを実ファイルシステムで解決し、登録時の正規化済みプロジェクトルートと `ProjectResolver` のキーの両方を照合する。登録済みの Git 作業ツリーのサブディレクトリでは同じルートを使う。別のクローン、別の worktree、入れ子の Git リポジトリでは応答を空にする。Antigravity ではワークスペースが1件で、そのプロジェクトも一致する場合に限る。

フックは起動ごとにコミット済みスナップショットを読み、失効ルールをメモリ上で適用して、同じ projectKey の active な正本を既存の `KnowledgeService::context` で選ぶ。最大5件の claim を歴史的な参考情報として渡す。ストアが欠損・不正・アクセス不可の場合は空の応答を返す。フックの読み取りではストアの保存や隔離を行わない。Codex と Claude Code は `additionalContext`、Antigravity は `injectSteps` を使う。

`correct_knowledge` の replacementClaim は sanitize 後に空でなく、evidence 1〜3 件すべてが同じ projectKey の既知 sessionUid に属し、各 excerpt が EVIDENCE_MAX_CHARS 以下でなければならない。新 claim の重複規則は §4.3 を適用する。成功時は旧 record と後継 record の両方を原子的に保存する。

## 6. 数値境界、往復復元、検算

各 probe は開始前に store の bytes とメモリ snapshot を退避し、表の入力を保存又は command に渡し、再読込した出力を確認する。最後に退避 bytes を原子的に戻して再読込し、入力 snapshot と record 集合・revision・watermark が完全一致することを確認する。これが各行の「復元」であり、失敗時は test を失敗させる。

| 規則 | 境界入力 → 観測出力 | 復元後の return-to-input check |
|---|---|---|
| schema version | 1 / 0 / 2 → 読込可 / `knowledge_store_unavailable` / 同左 | `version=1` の退避 bytes と同一 |
| confidence | 0.69 / 0.70 / 1.00 / 1.01 → 非保存 / 保存 / 保存 / `extractor_invalid` | candidate 数と既存 record が入力 snapshot と同一 |
| 自動提供件数 | active 4 / 5 / 6 件 → items 4 / 5 / 5、6 件で `truncated=true` | active 4/5/6 件集合と表示済み印が入力どおり |
| 検索 limit | omitted / 1 / 50 / 51 → 20 / 1 / 50 / `invalid_argument` | query 前の record 順序と bytes が入力どおり |
| claim/evidence 長 | claim 500 / 501 → 保存 / 拒否、抽出 evidence 240 / 241 chars → 保存 / 240 へ切詰め、訂正 evidence 240 / 241 chars → 保存 / `invalid_argument` | claim と evidence 配列が入力 snapshot と同一 |
| evidence 件数 | 0 / 1 / 3 / 4 件 → `invalid_argument` / 保存 / 保存 / `invalid_argument` | evidence 配列、hash、revision が入力どおり |
| revision | 新規 1、更新前 1 → 更新後 2 | 戻した record の revision=1 |
| 失効 | `now=verifiedAt+179d23:59:59` / `+180d` → active / stale | `verifiedAt` と state が入力 snapshot と同一 |
| 物理削除 | retract 時点 +29d23:59:59 / +30d → 保持 / GC 対象 | GC 前の retracted record が入力どおり復元 |
| 抽出待機 | 最終活動 +14 / +15 秒 → 未抽出 / 抽出可 | watermark と debounce 前の candidate 数が入力どおり |

### 6.1 抽出待機の再現可能な端末 probe

実装は wall clock を直接読まず、`KnowledgeClock` を注入する。`knowledge_extraction_waiting_roundtrip` は temp store と、`waiting_input` の安定 fixture（最後の活動 `2026-12-01T00:00:00Z`、検証済み候補 1 件）を使う。次の PowerShell 手順を CI と開発端末でそのまま実行する。`--exact` により同名以外を実行せず、`--nocapture` の 3 行をテストが必ず出力する。

```powershell
cargo test -p lens-core knowledge_extraction_waiting_roundtrip -- --exact --nocapture
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
```

成功ログはこの順序で完全一致する。`t+14` で clock を 14 秒へ進めた直後は `watermark=0 records=0`、続く `advance(1s)` 後の `t+15` で抽出と原子保存を 1 回だけ行い `watermark=1 records=1`、最後の退避 bytes 復元・再読込で初期状態へ戻る。テストはこの 3 行の後に `test result: ok` を出し、端末の `$LASTEXITCODE` は 0 でなければならない。

```text
knowledge_waiting t+14 extracted=0 watermark=0 records=0
knowledge_waiting t+15 extracted=1 watermark=1 records=1
knowledge_waiting restored watermark=0 records=0 bytes=initial
```

### 6.2 数値規則の独立 synthesize probe

実装テストとは独立に、`.cache/verify-project-knowledge-design-rules.ps1` はストア実装・clock・fixture を使わない純粋規則 probe とする。各行は新規に合成した snapshot を変化させ、JSON bytes を比較して元 snapshot へ復元したことを確認する。schema version、confidence、提供件数、limit、claim/evidence 長と件数、revision、expiry/GC、debounce の表中の全境界を入力する。CI と端末では次を実行し、stdout を evidence として残す。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .cache/verify-project-knowledge-design-rules.ps1 2>&1 | Tee-Object -FilePath .cache/verify-project-knowledge-design-rules.output.txt
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
```

成功 evidence は `numeric_rule_cases=31 status=ok` と `roundtrip_cases=10 status=ok` の 2 行だけで、command の exit は 0 でなければならない。この probe は §6 の数値契約を誤記なく実装可能な形で固定する設計検査であり、実装時の同名 Rust 回帰テストを置換しない。

## 7. 失敗モードと一対一の動作

| failure ID | 検出条件 | diagnostic（1:1） | 外部結果 | 状態変化 | 再試行 |
|---|---|---|---|---|---|
| K1 `no_project` | projects が空又は unattributed | `knowledge_no_project` | context の suppressed | 保存なし | 次の project 確定時 |
| K2 `source_partial` | session health が partial/unknown、縮小、fork 境界不明 | `knowledge_source_partial` | context の `source_partial` | watermark 不変 | 次の完全な更新 |
| K3 `redaction_rejected` | 秘密検出又は空抜粋 | `knowledge_redaction_rejected` | API 成功（候補なし） | 保存なし | 同じ本文は再試行しない |
| K4 `extractor_invalid` | schema/長さ/confidence 不正 | `knowledge_extractor_invalid` | API 成功（候補なし） | 保存なし | 次の watermark |
| K5 `knowledge_save_failed` | tmp 書込み・rename・ACL 失敗 | `knowledge_save_failed` | 書込み command は同 code、read は `knowledge_store_unavailable` | 旧メモリ/ファイル不変、store disabled | 次の明示操作又は再起動 |
| K6 `knowledge_store_corrupt` | JSON/版/record 検証失敗 | `knowledge_store_corrupt` | read は `knowledge_store_unavailable` | `.bad` へ退避を試み、空 disabled | 利用者が修復後に再起動 |
| K7 `project_not_found` | query の projectKey が Aggregator に無い | `knowledge_project_not_found` | command error | 保存なし | 呼出側が正しい key で再試行 |
| K8 `correction_conflict` | 対象が retracted/expired 又は evidence が別 project | `knowledge_correction_conflict` | `invalid_argument` | 保存なし | 最新 record を再取得 |

K6 で `.bad` への退避 rename が失敗した時だけ、K6 の通常 diagnostic を二重発火させず、追加の失敗原因を表す唯一の diagnostic `knowledge_quarantine_failed` を 1 回記録する。この diagnostic は K1〜K8 の他の条件では記録しない。したがって `knowledge_store_corrupt` は「不正 store 検出」、`knowledge_quarantine_failed` は「その K6 での `.bad` 退避失敗」にそれぞれ一対一で対応する。いずれの場合も元 bytes は書換えず、空 disabled のままとする。

K1〜K8 は同時に返さない。優先順位は K5/K6（Store 不可）→入力検証→K7→K8→K1→K2→K3→K4 で、最初の該当だけを観測可能にする。収集失敗は既存のセッション表示・ログ監視・トークン計算を停止させない。

## 8. 機密分離と防御上の選択

| 防御 | 選択 | トレードオフ |
|---|---|---|
| プロジェクト隔離 | projectKey の完全一致のみで query/context/correction を許可 | 同じ内容を別 clone へ自動再利用できない。誤帰属による漏えいを優先して防ぐ。 |
| 最小保存 | claim と短い sanitize 済み evidence のみ、元行・tool output・embedding を保存しない | 後日の詳細再現性と曖昧検索の精度は下がる。 |
| 秘密防止 | Rust 側 redaction を抽出前・永続化前・IPC 前の三段で実施し、検出時は捨てる | 未知の秘密形式を完全には保証できないため、ローカル ACL と `correct_knowledge` による訂正が必要。 |
| 根拠必須 | evidence 1〜3 件、hash、出所、時刻を要求 | 根拠の無いが有用な経験則は自動記録しない。 |
| 訂正優先 | retraction + successor の追記型 revision | ストアは肥大化するが、古い誤りを無言で上書きしない。 |
| ローカル保存 | Windows のユーザーデータディレクトリ。ヘルパーはファイルをローカルで読む | フックを有効にした場合、配信した claim はクライアントのモデル入力に含まれる。 |
| 再提供 | UI に候補表示。プロジェクト別の有効化で新規セッションにも claim を提供 | 過去の観察として提示し、根拠抜粋、セッション識別子、他プロジェクトの知見は渡さない。 |

## 9. 受入れシナリオ

| ID | 入力・準備 | 期待出力 | pass 条件 |
|---|---|---|---|
| A1 Claude/Codex/AGY | 各 client の complete session、同一 cwd、検証付き候補 | 同一 projectKey の active record | source ごとに evidence source/locator/hash を持ち、元ログは変更されない |
| A2 WSL 境界 | `/mnt/c/work/a` と `C:\\work\\a`、及び `wsl:Ubuntu:/home/u/a` | 前者は 1 project、後者は別 project | `/mnt` だけ統合し、別 query に他方の claim が出ない |
| A3 重複 | 同一 claimKey の候補を 2 session から投入 | 1 canonical record、evidence は最大 3 の和集合 | knowledgeId は増えず revision が 1 増える |
| A4 訂正 | active X と同 project の根拠付き replacement Y | X=retracted、Y=active、Y.supersedes=X.id | 通常 query/context に X が無く、includeStale でも retracted は出ない |
| A5 失効 | verifiedAt を 180 日ちょうど前にした active | `state=stale` | context に出ず `includeStale=true` の query にだけ出る |
| A6 秘密 | `OPENAI_API_KEY`へのテスト値の代入 だけを含む候補 | 候補なし | knowledge-v1.json と IPC payload のどちらにも値・hash・locator が無い |
| A7 書込み失敗 | rename 又は ACL 失敗を注入 | `knowledge_save_failed` / `knowledge_store_unavailable` | 既存ストアの bytes とメモリ record が不変、通常監視は継続 |
| A8 境界値 | limit omitted/1/50/51、evidence 240/241 chars、静止 14/15 秒 | §6 の各結果 | 成功値と error code が表と完全一致 |
| A9 remote/partial | claude-app-remote、partial Codex fork | suppressed=`no_active_knowledge` 又は `source_partial` | 知見を保存せず既存 project/session 表示は残る |
| A10 UI 自動表示 | active 6 件の project の新しい session | 5 items, truncated=true を一度だけ表示 | 元ログと別 project の IPC payload に書込みがない |
| A11 knowledge_store_corrupt | `knowledge-v1.json` に不正 JSON、及び version=2 と不正 locator の各 fixture を個別に置いて再起動する | `get_project_knowledge` と `get_session_knowledge_context` はともに `knowledge_store_unavailable` | 各 fixture で record は 0、保存 API は動かず、元 bytes は変更されず、`.bad` 退避が成功した時だけ同一 bytes の退避物が 1 個ある |
| A12 correction_conflict | active X を作成後、(a) X を retracted にして同じ correction を送る、(b) 別 project の sessionUid を evidence に含めて active X を訂正する | 両方 `invalid_argument` | 各 case の前後で store bytes、全 record の revision、X の state、後継件数が完全一致し、canonical query に変更がない |
| A13 起動フック | フック登録後に知見を訂正し、ユーザー設定を変更しながら新規セッションを開始 | 許可された同一プロジェクトに有効な新しい claim を渡し、未指定・設定不正・別フォルダでは空の応答を返す | クライアントごとの起動イベントと出力、失効・訂正の除外、設定の維持を試験する |

実装時は、Store の原子保存・schema migration・redaction・dedup/correction/expiry を `lens-core` の単体テストで、Tauri command の schema/error を IPC テストで、3 client と WSL の fixture を ingest integration test で検証する。A6/A7/A8/A11/A12 と §6.1 は必須の回帰テストとする。

## 10. 非対象

- 元ログへの書込み、クラウド同期、別 OS ユーザー又は別端末との共有、会話本文・秘密値の恒久保存、プロジェクト間の自動提供、知見に記載された操作の自動実行。
