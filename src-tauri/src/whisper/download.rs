//! Whisper 本体（zip）と GGML モデルのダウンロード・配置。
//!
//! 専用スレッドで実行し、進捗・完了・失敗を本体は `whisper-binary-progress`、
//! モデルは `whisper-model-progress` イベントで送出する。保存先は {install}/data 配下。

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use super::model_def;
use crate::ffmpeg::exe_name;
use crate::ffmpeg::locate::{bin_dir, models_dir};

/// whisper.cpp 公式リリースの Windows 版バイナリ。
const BINARY_ZIP_URL: &str =
    "https://github.com/ggml-org/whisper.cpp/releases/download/v1.8.6/whisper-bin-x64.zip";
const BINARY_EVENT: &str = "whisper-binary-progress";
const MODEL_EVENT: &str = "whisper-model-progress";

/// 同時ダウンロードを防ぐためのフラグ（本体とモデルは独立した別リソースなので別フラグ）。
static BINARY_DOWNLOADING: AtomicBool = AtomicBool::new(false);
static MODEL_DOWNLOADING: AtomicBool = AtomicBool::new(false);

/// スコープ離脱時に対象フラグを解除するガード（本体用・モデル用で別フラグを指す）。
pub struct DownloadGuard(&'static AtomicBool);

impl Drop for DownloadGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[derive(Clone, Serialize)]
struct DownloadProgress {
    stage: String,
    downloaded: u64,
    total: u64,
    message: Option<String>,
}

/// 本体ダウンロードを開始できるなら DownloadGuard を返す（既に実行中なら None）。
pub fn begin_binary() -> Option<DownloadGuard> {
    if BINARY_DOWNLOADING.swap(true, Ordering::SeqCst) {
        None
    } else {
        Some(DownloadGuard(&BINARY_DOWNLOADING))
    }
}

/// モデルダウンロードを開始できるなら DownloadGuard を返す（既に実行中なら None）。
pub fn begin_model() -> Option<DownloadGuard> {
    if MODEL_DOWNLOADING.swap(true, Ordering::SeqCst) {
        None
    } else {
        Some(DownloadGuard(&MODEL_DOWNLOADING))
    }
}

/// whisper 本体（zip）をダウンロードして配置する。guard は呼び出し元で取得済み。
pub fn run_binary(app: &AppHandle, _guard: DownloadGuard) {
    // パニックでも必ず done/error を emit する（フロントの進捗表示が固定されないように）
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| download_binary(app)));
    match result {
        Ok(Ok(())) => emit(app, BINARY_EVENT, "done", 0, 0, None),
        Ok(Err(e)) => emit(app, BINARY_EVENT, "error", 0, 0, Some(e)),
        Err(_) => emit(
            app,
            BINARY_EVENT,
            "error",
            0,
            0,
            Some("ダウンロード処理が異常終了しました".to_string()),
        ),
    }
}

/// モデルをダウンロードして配置する。guard は呼び出し元で取得済み。
pub fn run_model(app: &AppHandle, model_id: &str, _guard: DownloadGuard) {
    // パニックでも必ず done/error を emit する（フロントの進捗表示が固定されないように）
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        download_model(app, model_id)
    }));
    match result {
        Ok(Ok(())) => emit(app, MODEL_EVENT, "done", 0, 0, None),
        Ok(Err(e)) => emit(app, MODEL_EVENT, "error", 0, 0, Some(e)),
        Err(_) => emit(
            app,
            MODEL_EVENT,
            "error",
            0,
            0,
            Some("ダウンロード処理が異常終了しました".to_string()),
        ),
    }
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        // 無通信ストール検知タイムアウト（read 単位の待ち上限。チャンク毎にリセットされ総時間の上限ではない）。
        // 大きいモデルでも各チャンクが届く限り切れず、ハングしたソケットのみ検知してフラグ固定を防ぐ。
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|e| format!("HTTP クライアント生成に失敗: {e}"))
}

fn download_binary(app: &AppHandle) -> Result<(), String> {
    let bin = bin_dir(app).ok_or("アプリデータディレクトリを取得できません")?;
    fs::create_dir_all(&bin).map_err(|e| format!("ディレクトリ作成に失敗: {e}"))?;
    emit(app, BINARY_EVENT, "downloading", 0, 0, None);

    let mut response = client()?
        .get(BINARY_ZIP_URL)
        .send()
        .map_err(|e| format!("ダウンロードに失敗: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("ダウンロード応答エラー: {}", response.status()));
    }
    let total = response.content_length().unwrap_or(0);
    let capacity = total.clamp(1, 128 * 1024 * 1024) as usize;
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
                emit(app, BINARY_EVENT, "downloading", downloaded, total, None);
            }
            None if downloaded - last_emit >= 1024 * 1024 => {
                last_emit = downloaded;
                emit(app, BINARY_EVENT, "downloading", downloaded, 0, None);
            }
            _ => {}
        }
    }

    // 早期 EOF 等で途中切断された不完全 zip を展開へ渡さない（read 単位のタイムアウトは
    // クリーンな早期切断を検知できないため、download_model と同様にここで明示的に確認する）。
    if total > 0 && downloaded != total {
        return Err(format!(
            "ダウンロードが不完全です（{downloaded}/{total} バイト）"
        ));
    }

    emit(app, BINARY_EVENT, "extracting", downloaded, total, None);
    extract_binary(&data, &bin)?;
    Ok(())
}

/// zip から whisper 実行ファイル（whisper-cli.exe / main.exe）と全 DLL を bin へ配置する。
/// 中断・失敗時に壊れた一式（exe だけ・DLL 不足など）を残さないよう、全エントリを .part に
/// 展開しきってから一括リネームする（extract_tools と同方針。部分配置を防ぐ）。
fn extract_binary(zip_bytes: &[u8], bin: &Path) -> Result<(), String> {
    let cursor = std::io::Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| format!("zip を開けません: {e}"))?;
    let cli = exe_name("whisper-cli").to_ascii_lowercase();
    let main = exe_name("main").to_ascii_lowercase();
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut found_exe = false;
    // 失敗・中断時に staged 済みの .part をまとめて削除する後始末ヘルパ
    let cleanup = |staged: &[(PathBuf, PathBuf)]| {
        for (temp, _) in staged {
            let _ = fs::remove_file(temp);
        }
    };
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("zip エントリ取得に失敗: {e}"))?;
        let name = entry.name().replace('\\', "/");
        if name.ends_with('/') {
            continue;
        }
        let base = name.rsplit('/').next().unwrap_or(name.as_str()).to_string();
        let lower = base.to_ascii_lowercase();
        let is_exe = lower == cli || lower == main;
        let is_dll = lower.ends_with(".dll");
        if !(is_exe || is_dll) {
            continue;
        }
        let temp = bin.join(format!("{base}.part"));
        let dest = bin.join(&base);
        // copy 段で失敗したら、この .part と staged 済み .part を全削除して中断する
        let copied = (|| -> Result<(), String> {
            let mut out =
                fs::File::create(&temp).map_err(|e| format!("ファイル作成に失敗: {e}"))?;
            std::io::copy(&mut entry, &mut out).map_err(|e| format!("展開に失敗: {e}"))?;
            Ok(())
        })();
        if let Err(e) = copied {
            let _ = fs::remove_file(&temp);
            cleanup(&staged);
            return Err(e);
        }
        staged.push((temp, dest));
        if is_exe {
            found_exe = true;
        }
    }
    if !found_exe {
        cleanup(&staged);
        return Err("zip 内に whisper 実行ファイルが見つかりませんでした".to_string());
    }
    // 全エントリの .part 展開に成功してから最終名へ一括リネームする。
    // 再ダウンロード時に旧版を置換するケースを壊さないよう、リネーム前に「既に存在した最終ファイル」を
    // 記録しておく（= 旧バイナリ。新規作成分と区別するため）。
    let pre_existed: Vec<bool> = staged.iter().map(|(_, dest)| dest.exists()).collect();
    // 途中の rename で失敗したら、(1) まだリネームしていない .part を削除し、
    // (2) 既にリネーム済みでも「新規作成した分」だけを巻き戻す。再DLで旧版を置換済みの分は
    // 消すと動作していた一式を壊す（exe ゼロ化）ため残す。これで新規導入時の部分配置のみを防ぐ。
    for (i, (temp, dest)) in staged.iter().enumerate() {
        if let Err(e) = fs::rename(temp, dest) {
            for (rest_temp, _) in &staged[i..] {
                let _ = fs::remove_file(rest_temp);
            }
            for (j, (_, done_dest)) in staged[..i].iter().enumerate() {
                if !pre_existed[j] {
                    let _ = fs::remove_file(done_dest);
                }
            }
            return Err(format!("配置に失敗: {e}"));
        }
    }
    Ok(())
}

fn download_model(app: &AppHandle, model_id: &str) -> Result<(), String> {
    let def = model_def(model_id).ok_or("不明なモデルです")?;
    let models = models_dir(app).ok_or("アプリデータディレクトリを取得できません")?;
    fs::create_dir_all(&models).map_err(|e| format!("ディレクトリ作成に失敗: {e}"))?;
    emit(app, MODEL_EVENT, "downloading", 0, 0, None);

    let mut response = client()?
        .get(def.url)
        .send()
        .map_err(|e| format!("ダウンロードに失敗: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("ダウンロード応答エラー: {}", response.status()));
    }
    let total = response.content_length().unwrap_or(0);

    // モデルは大きいのでメモリに載せず .part へストリーミング保存する
    let temp = models.join(format!("{}.part", def.file));
    let dest = models.join(def.file);
    let streamed = (|| -> Result<(), String> {
        let mut out = fs::File::create(&temp).map_err(|e| format!("ファイル作成に失敗: {e}"))?;
        let mut buffer = vec![0u8; 256 * 1024];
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
            out.write_all(&buffer[..read])
                .map_err(|e| format!("書き込みに失敗: {e}"))?;
            downloaded += read as u64;
            // total 既知なら整数%変化時、不明(0)なら 1MiB ごとに送出して進行を伝える
            match (downloaded * 100).checked_div(total) {
                Some(p) if p as i32 != last_percent => {
                    last_percent = p as i32;
                    emit(app, MODEL_EVENT, "downloading", downloaded, total, None);
                }
                None if downloaded - last_emit >= 1024 * 1024 => {
                    last_emit = downloaded;
                    emit(app, MODEL_EVENT, "downloading", downloaded, 0, None);
                }
                _ => {}
            }
        }
        // 早期 EOF 等で途中切断された不完全ファイルを正規モデルとして確定しないよう、
        // Content-Length が既知ならダウンロード済みバイト数と照合する（read 単位の
        // タイムアウトはクリーンな早期切断を検知できないため、ここで明示的に確認する）。
        if total > 0 && downloaded != total {
            return Err(format!(
                "ダウンロードが不完全です（{downloaded}/{total} バイト）"
            ));
        }
        Ok(())
    })();
    // 失敗時は中途半端な .part を残さない
    if let Err(e) = streamed {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&temp, &dest) {
        let _ = fs::remove_file(&temp);
        return Err(format!("配置に失敗: {e}"));
    }
    Ok(())
}

fn emit(
    app: &AppHandle,
    event: &str,
    stage: &str,
    downloaded: u64,
    total: u64,
    message: Option<String>,
) {
    // 進捗通知の失敗は致命的ではないが、握りつぶさずログに残す
    if let Err(e) = app.emit(
        event,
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
