//! fpcalc (Chromaprint) のダウンロードと配置。
//!
//! 専用スレッドで実行し、進捗・完了・失敗を `fpcalc-download-progress` イベントで送出する。

use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::ffmpeg::{exe_name, locate::bin_dir};

/// Chromaprint 公式リリースの Windows 版 fpcalc。
const FPCALC_ZIP_URL: &str = "https://github.com/acoustid/chromaprint/releases/download/v1.5.1/chromaprint-fpcalc-1.5.1-windows-x86_64.zip";
const PROGRESS_EVENT: &str = "fpcalc-download-progress";

/// 同時ダウンロードを防ぐためのフラグ。
static DOWNLOADING: AtomicBool = AtomicBool::new(false);

/// スコープ離脱時に必ず DOWNLOADING を解除するガード。
pub struct DownloadGuard;

impl Drop for DownloadGuard {
    fn drop(&mut self) {
        DOWNLOADING.store(false, Ordering::SeqCst);
    }
}

/// ダウンロードを開始できるなら DownloadGuard を返す（既に実行中なら None）。
/// コマンド側で同期的に呼び、None なら即エラーを返すことで二重実行を呼び出し元へ伝える。
pub fn begin() -> Option<DownloadGuard> {
    if DOWNLOADING.swap(true, Ordering::SeqCst) {
        None
    } else {
        Some(DownloadGuard)
    }
}

#[derive(Clone, Serialize)]
struct DownloadProgress {
    stage: String,
    downloaded: u64,
    total: u64,
    message: Option<String>,
}

/// ダウンロード〜配置を実行し、結果をイベントで通知する。guard は呼び出し元で取得済み。
pub fn run(app: &AppHandle, _guard: DownloadGuard) {
    // パニックでも必ず done/error を emit する（フロントの進捗表示が固定されないように）
    let result =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| download_and_extract(app)));
    match result {
        Ok(Ok(())) => emit(app, "done", 0, 0, None),
        Ok(Err(e)) => emit(app, "error", 0, 0, Some(e)),
        Err(_) => emit(
            app,
            "error",
            0,
            0,
            Some("ダウンロード処理が異常終了しました".to_string()),
        ),
    }
}

fn download_and_extract(app: &AppHandle) -> Result<(), String> {
    let bin = bin_dir(app).ok_or("アプリデータディレクトリを取得できません")?;
    fs::create_dir_all(&bin).map_err(|e| format!("ディレクトリ作成に失敗: {e}"))?;

    emit(app, "downloading", 0, 0, None);
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        // 無通信ストール検知タイムアウト（read 単位の待ち上限。チャンク毎にリセットされ総時間の上限ではない）。
        // ハングしたソケットを検知して DownloadGuard を解放し、フラグ固定を防ぐ。
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|e| format!("HTTP クライアント生成に失敗: {e}"))?;
    let mut response = client
        .get(FPCALC_ZIP_URL)
        .send()
        .map_err(|e| format!("ダウンロードに失敗: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("ダウンロード応答エラー: {}", response.status()));
    }

    let total = response.content_length().unwrap_or(0);
    let capacity = total.clamp(1, 64 * 1024 * 1024) as usize;
    let mut data: Vec<u8> = Vec::with_capacity(capacity);
    let mut buffer = vec![0u8; 64 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_percent: i32 = -1;
    let mut last_emit: u64 = 0;
    loop {
        let read = response
            .read(&mut buffer)
            .map_err(|e| format!("ダウンロード読み取りに失敗: {e}"))?;
        if read == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..read]);
        downloaded += read as u64;
        // total 既知なら整数%変化時、不明(0)なら 1MiB ごとに送出して進行を伝える
        match (downloaded * 100).checked_div(total) {
            Some(p) if p as i32 != last_percent => {
                last_percent = p as i32;
                emit(app, "downloading", downloaded, total, None);
            }
            None if downloaded - last_emit >= 1024 * 1024 => {
                last_emit = downloaded;
                emit(app, "downloading", downloaded, 0, None);
            }
            _ => {}
        }
    }

    // 早期 EOF 等で途中切断された不完全 zip を展開へ渡さない（read 単位の timeout は
    // クリーンな早期切断を検知できないため、whisper/download.rs と同様にここで確認する）。
    if total > 0 && downloaded != total {
        return Err(format!(
            "ダウンロードが不完全です（{downloaded}/{total} バイト）"
        ));
    }

    emit(app, "extracting", downloaded, total, None);
    extract(&data, &bin)?;
    Ok(())
}

/// zip から fpcalc 実行ファイルを取り出して bin に配置する（.part 経由でアトミックに）。
fn extract(zip_bytes: &[u8], bin: &Path) -> Result<(), String> {
    let cursor = std::io::Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| format!("zip を開けません: {e}"))?;
    let wanted = exe_name("fpcalc");
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("zip エントリ取得に失敗: {e}"))?;
        let name = entry.name().replace('\\', "/");
        if name.ends_with(&format!("/{wanted}")) || name == wanted {
            let temp = bin.join(format!("{wanted}.part"));
            let final_path = bin.join(&wanted);
            // copy / rename いずれの失敗でも中途半端な .part を残さない（whisper 側と挙動を統一）
            let extracted = (|| -> Result<(), String> {
                let mut out =
                    fs::File::create(&temp).map_err(|e| format!("ファイル作成に失敗: {e}"))?;
                std::io::copy(&mut entry, &mut out).map_err(|e| format!("展開に失敗: {e}"))?;
                Ok(())
            })();
            if let Err(e) = extracted {
                let _ = fs::remove_file(&temp);
                return Err(e);
            }
            if let Err(e) = fs::rename(&temp, &final_path) {
                let _ = fs::remove_file(&temp);
                return Err(format!("配置に失敗: {e}"));
            }
            return Ok(());
        }
    }
    Err("zip 内に fpcalc が見つかりませんでした".to_string())
}

fn emit(app: &AppHandle, stage: &str, downloaded: u64, total: u64, message: Option<String>) {
    // 進捗通知の失敗は致命的ではないが、握りつぶさずログに残す
    if let Err(e) = app.emit(
        PROGRESS_EVENT,
        DownloadProgress {
            stage: stage.to_string(),
            downloaded,
            total,
            message,
        },
    ) {
        eprintln!("ダウンロード進捗の通知に失敗しました: {e}");
    }
}
