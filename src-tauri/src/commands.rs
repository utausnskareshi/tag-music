//! フロントエンドへ公開する Tauri コマンド群。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::metadata::format::{AudioFormat, FormatCapabilities};
use crate::metadata::model::TrackMetadata;
use crate::metadata::read;

/// アプリ名とバージョン。
#[derive(Debug, Serialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
}

/// アプリ情報を返す。
#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        name: "TagMusic".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

/// UI 表示用のフォーマット情報。
#[derive(Debug, Serialize)]
pub struct FormatInfo {
    /// 内部キー（例: "mp3"）
    pub id: String,
    /// 表示名（例: "MP3"）
    pub label: String,
    /// 代表拡張子（例: ".mp3"）
    pub extension: String,
    /// 処理エンジン名（"Lofty" / "ffmpeg"）
    pub engine: String,
    /// タグ機能の対応状況
    pub capabilities: FormatCapabilities,
}

/// 対応する全フォーマットと、その機能対応状況の一覧を返す。
#[tauri::command]
pub fn supported_formats() -> Vec<FormatInfo> {
    AudioFormat::ALL
        .iter()
        .map(|&f| FormatInfo {
            id: f.id().to_string(),
            label: f.label().to_string(),
            extension: f.primary_extension().to_string(),
            engine: f.engine().label().to_string(),
            capabilities: f.capabilities(),
        })
        .collect()
}

/// バッチ読み取り結果の1要素（成功/失敗を個別に保持）。
#[derive(Debug, Serialize)]
pub struct TrackResult {
    pub path: String,
    pub metadata: Option<TrackMetadata>,
    pub error: Option<String>,
}

/// 複数ファイルのメタデータをまとめて読み取る。ファイル毎のエラーは個別に保持する。
///
/// 多数のファイル読取（Lofty 解析・WebM の ffprobe 起動）はブロッキングのため、
/// `spawn_blocking` で別スレッドへ退避し UI を止めない。
#[tauri::command]
pub async fn read_tracks_metadata(
    app: tauri::AppHandle,
    paths: Vec<String>,
) -> Result<Vec<TrackResult>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        // WebM が含まれる場合のみ ffmpeg を検出する（不要なサブプロセス起動を避ける）
        let tools = if paths.iter().any(|p| read::needs_ffmpeg(Path::new(p))) {
            crate::ffmpeg::find(&app)
        } else {
            None
        };
        paths
            .into_iter()
            .map(|p| {
                let path = PathBuf::from(&p);
                match read::read_track(&path, tools.as_ref()) {
                    Ok(md) => TrackResult {
                        path: p,
                        metadata: Some(md),
                        error: None,
                    },
                    Err(e) => TrackResult {
                        path: p,
                        metadata: None,
                        error: Some(e.to_string()),
                    },
                }
            })
            .collect()
    })
    .await
    .map_err(|e| format!("読み取りタスクに失敗しました: {e}"))
}

/// ファイル/フォルダ混在のパス群から、対応音楽ファイルのパスを解決する（選択・DnD 共通）。
///
/// 大きなフォルダの再帰走査はブロッキングのため `spawn_blocking` で UI を止めない。
#[tauri::command]
pub async fn resolve_audio_files(
    paths: Vec<String>,
    recursive: bool,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::new();
        for p in paths {
            let path = PathBuf::from(&p);
            if path.is_dir() {
                if let Ok(found) = read::scan_folder(&path, recursive) {
                    out.extend(found);
                }
            } else if path.is_file() && read::is_supported(&path) {
                out.push(p);
            }
        }
        out.sort();
        out.dedup();
        out
    })
    .await
    .map_err(|e| format!("解決タスクに失敗しました: {e}"))
}

/// 指定ファイルのアートワークを Data URL で返す（index 省略時は先頭）。
///
/// 画像の読取・base64 変換はブロッキングのため `spawn_blocking` で UI を止めない。
#[tauri::command]
pub async fn get_artwork_data_url(
    app: tauri::AppHandle,
    path: String,
    index: Option<usize>,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = PathBuf::from(path);
        let tools = if read::needs_ffmpeg(&path) {
            crate::ffmpeg::find(&app)
        } else {
            None
        };
        read::artwork_data_url(&path, index.unwrap_or(0), tools.as_ref()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("アートワーク取得タスクに失敗しました: {e}"))?
}

/// ffmpeg の検出状況。
#[derive(Debug, Serialize)]
pub struct FfmpegStatus {
    pub available: bool,
    pub source: Option<crate::ffmpeg::locate::FfmpegSource>,
    pub version: Option<String>,
}

/// ffmpeg / ffprobe の検出状況を返す。
///
/// 検出・バージョン取得は `-version` サブプロセスを起動するため `spawn_blocking` で UI を止めない。
#[tauri::command]
pub async fn ffmpeg_status(app: tauri::AppHandle) -> Result<FfmpegStatus, String> {
    tauri::async_runtime::spawn_blocking(move || match crate::ffmpeg::find(&app) {
        Some(tools) => FfmpegStatus {
            available: true,
            source: Some(tools.source),
            version: crate::ffmpeg::locate::version(&tools.ffmpeg),
        },
        None => FfmpegStatus {
            available: false,
            source: None,
            version: None,
        },
    })
    .await
    .map_err(|e| format!("ffmpeg 状態取得タスクに失敗しました: {e}"))
}

/// ffmpeg を別スレッドでダウンロード・配置する。進捗は "ffmpeg-download-progress" で送出。
#[tauri::command]
pub fn download_ffmpeg(app: tauri::AppHandle) -> Result<(), String> {
    // フラグ取得を spawn 前に同期実行し、二重実行なら即エラーを呼び出し元へ返す
    let guard = crate::ffmpeg::download::begin()
        .ok_or_else(|| "既にダウンロード中です".to_string())?;
    std::thread::spawn(move || crate::ffmpeg::download::run(&app, guard));
    Ok(())
}

/// メタデータ取得プロバイダの一覧を返す。
#[tauri::command]
pub fn list_providers() -> Vec<crate::providers::ProviderInfo> {
    crate::providers::list()
}

/// 指定プロバイダでメタデータを検索する。ネットワーク処理は別スレッドへオフロードしUIを止めない。
#[tauri::command]
pub async fn search_metadata(
    provider: String,
    query: String,
    limit: Option<u32>,
) -> Result<Vec<crate::providers::MetadataCandidate>, String> {
    let limit = limit.unwrap_or(8).clamp(1, 25);
    tauri::async_runtime::spawn_blocking(move || crate::providers::search(&provider, &query, limit))
        .await
        .map_err(|e| format!("検索タスクに失敗しました: {e}"))?
        .map_err(|e| e.to_string())
}

/// 書き込み対象（パスと適用候補）。
#[derive(Debug, Deserialize)]
pub struct WriteItem {
    pub path: String,
    pub candidate: crate::providers::MetadataCandidate,
}

/// 書き込み結果（ファイル毎）。
#[derive(Debug, Serialize)]
pub struct WriteResult {
    pub path: String,
    pub ok: bool,
    pub error: Option<String>,
}

/// 適用候補を実ファイルへ書き込む（バッチ）。ネットワーク・ファイル I/O を別スレッドへオフロードする。
#[tauri::command]
pub async fn write_tracks(
    items: Vec<WriteItem>,
    mode: String,
    backup: bool,
) -> Result<Vec<WriteResult>, String> {
    use crate::metadata::write::{write_track, WriteMode};
    let write_mode = if mode == "overwrite" {
        WriteMode::Overwrite
    } else {
        WriteMode::SkipExisting
    };
    tauri::async_runtime::spawn_blocking(move || {
        items
            .into_iter()
            .map(|item| {
                let path = PathBuf::from(&item.path);
                match write_track(&path, &item.candidate, write_mode, backup) {
                    Ok(()) => WriteResult {
                        path: item.path,
                        ok: true,
                        error: None,
                    },
                    Err(e) => WriteResult {
                        path: item.path,
                        ok: false,
                        error: Some(e.to_string()),
                    },
                }
            })
            .collect()
    })
    .await
    .map_err(|e| format!("書き込みタスクに失敗しました: {e}"))
}

/// 指定タグ項目をファイルから削除する（インライン編集での「意図的に空」用）。
#[tauri::command]
pub async fn clear_track_fields(
    path: String,
    fields: Vec<String>,
    backup: bool,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::metadata::write::clear_track_fields(&PathBuf::from(path), &fields, backup)
    })
    .await
    .map_err(|e| format!("削除タスクに失敗しました: {e}"))?
    .map_err(|e| e.to_string())
}

/// ローカル画像ファイルをアートワークとして埋め込む。
#[tauri::command]
pub async fn set_track_artwork(
    path: String,
    image_path: String,
    backup: bool,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::metadata::write::set_track_artwork(
            &PathBuf::from(path),
            &PathBuf::from(image_path),
            backup,
        )
    })
    .await
    .map_err(|e| format!("アートワーク設定タスクに失敗しました: {e}"))?
    .map_err(|e| e.to_string())
}

/// アートワークを削除する。
#[tauri::command]
pub async fn remove_track_artwork(path: String, backup: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::metadata::write::remove_track_artwork(&PathBuf::from(path), backup)
    })
    .await
    .map_err(|e| format!("アートワーク削除タスクに失敗しました: {e}"))?
    .map_err(|e| e.to_string())
}

/// LRCLIB から歌詞を取得する。
#[tauri::command]
pub async fn fetch_lyrics(
    artist: Option<String>,
    track: Option<String>,
    album: Option<String>,
) -> Result<crate::lyrics::LyricsResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::lyrics::lrclib::search(artist.as_deref(), track.as_deref(), album.as_deref())
    })
    .await
    .map_err(|e| format!("歌詞取得タスクに失敗しました: {e}"))?
    .map_err(|e| e.to_string())
}

/// 既存ファイルに埋め込まれた歌詞（非同期・同期）を読み取る。
#[tauri::command]
pub async fn read_embedded_lyrics(
    path: String,
) -> Result<crate::metadata::model::EmbeddedLyrics, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::metadata::read::read_embedded_lyrics(&PathBuf::from(path))
    })
    .await
    .map_err(|e| format!("歌詞読み取りタスクに失敗しました: {e}"))?
    .map_err(|e| e.to_string())
}

/// 歌詞をファイルのタグへ書き込む（非同期・同期を形式別フレーム/キーに格納）。
#[tauri::command]
pub async fn write_lyrics(
    path: String,
    plain: Option<String>,
    synced: Option<String>,
    mode: String,
    backup: bool,
) -> Result<(), String> {
    use crate::metadata::write::{write_lyrics as write, WriteMode};
    let write_mode = if mode == "overwrite" {
        WriteMode::Overwrite
    } else {
        WriteMode::SkipExisting
    };
    tauri::async_runtime::spawn_blocking(move || {
        write(
            &PathBuf::from(path),
            plain.as_deref(),
            synced.as_deref(),
            write_mode,
            backup,
        )
    })
    .await
    .map_err(|e| format!("歌詞書き込みタスクに失敗しました: {e}"))?
    .map_err(|e| e.to_string())
}

/// fpcalc（音響指紋ツール）の検出状況を返す。
///
/// PATH 上の fpcalc 検出は `-version` サブプロセスを起動し得るため `spawn_blocking` で UI を止めない。
#[tauri::command]
pub async fn fpcalc_status(
    app: tauri::AppHandle,
) -> Result<crate::fingerprint::FpcalcStatus, String> {
    tauri::async_runtime::spawn_blocking(move || crate::fingerprint::status(&app))
        .await
        .map_err(|e| format!("fpcalc 状態取得タスクに失敗しました: {e}"))
}

/// fpcalc を別スレッドでダウンロード・配置する。進捗は "fpcalc-download-progress" で送出。
#[tauri::command]
pub fn download_fpcalc(app: tauri::AppHandle) -> Result<(), String> {
    let guard = crate::fingerprint::download::begin()
        .ok_or_else(|| "既にダウンロード中です".to_string())?;
    std::thread::spawn(move || crate::fingerprint::download::run(&app, guard));
    Ok(())
}

/// 音響指紋でファイルを特定し、候補メタデータを返す（オプション機能）。
#[tauri::command]
pub async fn identify_track(
    app: tauri::AppHandle,
    path: String,
    api_key: String,
) -> Result<Vec<crate::providers::MetadataCandidate>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::fingerprint::identify(&app, &PathBuf::from(path), &api_key)
    })
    .await
    .map_err(|e| format!("特定タスクに失敗しました: {e}"))?
    .map_err(|e| e.to_string())
}

/// Whisper の状況（本体・モデル）を返す。
///
/// ファイル存在確認のみで軽量だが、他のステータス取得（ffmpeg/fpcalc）と挙動を揃えて
/// `spawn_blocking` で実行し、I/O がメインスレッドを塞がないようにする。
#[tauri::command]
pub async fn whisper_status(
    app: tauri::AppHandle,
) -> Result<crate::whisper::WhisperStatus, String> {
    tauri::async_runtime::spawn_blocking(move || crate::whisper::status(&app))
        .await
        .map_err(|e| format!("Whisper 状態取得タスクに失敗しました: {e}"))
}

/// Whisper 本体を別スレッドでダウンロードする。進捗は "whisper-binary-progress" で送出。
#[tauri::command]
pub fn download_whisper_binary(app: tauri::AppHandle) -> Result<(), String> {
    let guard = crate::whisper::download::begin_binary()
        .ok_or_else(|| "既にダウンロード中です".to_string())?;
    std::thread::spawn(move || crate::whisper::download::run_binary(&app, guard));
    Ok(())
}

/// Whisper モデルを別スレッドでダウンロードする。進捗は "whisper-model-progress" で送出。
#[tauri::command]
pub fn download_whisper_model(app: tauri::AppHandle, model: String) -> Result<(), String> {
    // 不正な model id は spawn 前に同期検証して即エラーを返す（無駄なフラグ取得・スレッド起動を避ける）
    crate::whisper::model_def(&model).ok_or_else(|| "不明なモデルです".to_string())?;
    let guard = crate::whisper::download::begin_model()
        .ok_or_else(|| "既にダウンロード中です".to_string())?;
    std::thread::spawn(move || crate::whisper::download::run_model(&app, &model, guard));
    Ok(())
}

/// 音声から同期歌詞(LRC)を生成する（時間がかかるため別スレッドで実行）。
#[tauri::command]
pub async fn generate_synced_lyrics(
    app: tauri::AppHandle,
    path: String,
    model: String,
    language: String,
) -> Result<crate::lyrics::LyricsResult, String> {
    let lrc = tauri::async_runtime::spawn_blocking(move || {
        crate::whisper::generate_synced_lyrics(&app, &PathBuf::from(path), &model, &language)
    })
    .await
    .map_err(|e| format!("生成タスクに失敗しました: {e}"))?
    .map_err(|e| e.to_string())?;
    // Whisper は同期歌詞(LRC)を返す。非同期欄用に時間を除いたテキストも補完する。
    Ok(crate::lyrics::LyricsResult::from_synced(lrc))
}
