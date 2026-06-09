# TagMusic

様々な音楽ファイルにメタデータ・アートワーク・歌詞（非同期／同期）を埋め込む Windows 向けデスクトップアプリです。Tauri 2（Rust）+ React 19 + TypeScript で実装しています。

## 主な機能

- **メタデータ編集**: タイトル / アーティスト / アルバム / アルバムアーティスト / トラック番号・総数 / ディスク番号・総数 / ジャンル / 年 / 作曲者 / コメント。一覧上でインライン編集し、現在値と異なる項目は橙色で差分表示。一括書き込み（書き込み前に変更を確認）。
- **オンライン取得**: iTunes Store / Deezer / MusicBrainz から曲情報・アートワークを取得（切替方式・無料）。
- **アートワーク**: 埋め込み・差し替え・削除。
- **歌詞**: 非同期歌詞と同期歌詞（LRC）の編集・埋め込み。LRCLIB からの取得、および Whisper（whisper.cpp）による音声からの同期歌詞の自動生成に対応。
- **音響指紋**: AcoustID（+ Chromaprint/fpcalc）で曲情報の無いファイルを特定。
- **バックアップ**: 書き込み前に `.bak` を作成（初回のみ作成し、改変前の原本を温存）。

## 対応形式

MP3 / M4A / M4B / AAC / MP4 / FLAC / OGG / OGA / Opus / WAV / WebM の 11 形式。
形式ごとの対応レベル（メタデータ・アートワーク・歌詞）はアプリの「設定」「ヘルプ」画面で確認できます。WebM は読み取り専用です。

## 動作要件

- Windows 10 / 11（x64）
- WebView2 ランタイム（未導入の場合はインストーラーが自動で導入します）

## インストール

[Releases](https://github.com/utausnskareshi/tag-music/releases) から `TagMusic_x.y.z_x64-setup.exe`（NSIS インストーラー）を入手してインストールしてください。現在ユーザー領域へインストールするため、管理者権限は不要です。

アンインストール時は、実行時にダウンロードした外部ツール・モデルや WebView2 のユーザーデータも含めて削除されます（更新インストール時は設定を温存します）。

## 外部ツールについて

同期歌詞生成や一部形式の処理には、以下の外部ツールを使用します。**これらはリポジトリには同梱せず、アプリ内から各配布元へ実行時にダウンロード**して利用します（設定画面から導入）。各ツールのライセンスに従ってください。

- **ffmpeg / ffprobe**: WebM 等の読み取りと、Whisper 前処理（音声デコード）に使用。
- **Chromaprint（fpcalc）**: AcoustID 用の音響指紋生成に使用。
- **whisper.cpp 本体 + GGML モデル**: 音声からの同期歌詞自動生成に使用。

AcoustID の利用には API キーが必要です（各自で取得し、設定画面で入力してください）。オンライン取得・歌詞取得は各サービスの利用規約に従ってご利用ください。

## 開発

前提: Node.js + [pnpm]、Rust ツールチェイン、Tauri の[前提条件](https://tauri.app/start/prerequisites/)。

```sh
pnpm install

# 開発（ホットリロード）
pnpm tauri dev

# リリースビルド（NSIS インストーラーを生成）
pnpm tauri build
```

### テスト・静的解析

```sh
pnpm test                                                   # フロントエンド（Vitest）
pnpm build                                                  # 型チェック + バンドル
cargo test    --manifest-path src-tauri/Cargo.toml          # バックエンド（Rust）
cargo clippy  --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

## 技術スタック

- フロントエンド: React 19, TypeScript, Vite, Tailwind CSS, shadcn/ui, zustand
- バックエンド: Rust, Tauri 2, [lofty](https://crates.io/crates/lofty)（タグ読み書き）, reqwest
- インストーラー: NSIS（currentUser）

## ライセンス

[MIT License](LICENSE) の下で公開しています。

なお、本アプリが実行時に利用する ffmpeg・Chromaprint・whisper.cpp 等の外部ツールは、それぞれ独自のライセンスで配布されています。これらは本リポジトリには含まれず、利用者の環境へ個別にダウンロードされます。
