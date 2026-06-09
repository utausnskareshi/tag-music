//! ffmpeg 本体（Windows 版）のダウンロードと配置。
//!
//! ブロッキング処理のため呼び出し側は専用スレッドで実行すること。
//! 進捗・完了・失敗は `ffmpeg-download-progress` イベントで送出する。

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::ffmpeg::{exe_name, locate::bin_dir};

/// gyan.dev の Windows 版 ffmpeg essentials（ffmpeg / ffprobe / ffplay を含む安定版）。
const FFMPEG_ZIP_URL: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
/// 進捗イベント名。
const PROGRESS_EVENT: &str = "ffmpeg-download-progress";

/// 進捗ペイロード。`stage` は downloading / extracting / done / error。
#[derive(Clone, Serialize)]
struct DownloadProgress {
    stage: String,
    downloaded: u64,
    total: u64,
    message: Option<String>,
}

/// 同時ダウンロードを防ぐためのフラグ。
static DOWNLOADING: AtomicBool = AtomicBool::new(false);

/// スコープ離脱時に必ず DOWNLOADING を解除するガード（panic による巻き戻し時も解除される）。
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

/// ダウンロード〜配置を実行し、結果をイベントで通知する。guard は呼び出し元で取得済み。
pub fn run(app: &AppHandle, _guard: DownloadGuard) {
    // パニックでも必ず done/error を emit する（さもないとフロントの進捗表示が永久に固定される）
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
        // 無通信ストール検知タイムアウト。blocking の timeout は本来リクエスト全体の待ち時間だが、
        // 本コードは Response の Read impl 経由で手動 read ループ受信するため read 呼び出し毎に
        // deadline が取り直され、実質チャンク単位の無通信待ち上限として機能する
        // （.bytes()/.text() で一括取得に変えると総時間の上限になり大容量で中断し得る点に注意）。
        // ハングしたソケットを検知して DownloadGuard を必ず解放し、フラグ固定を防ぐ。
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|e| format!("HTTP クライアント生成に失敗: {e}"))?;
    let mut response = client
        .get(FFMPEG_ZIP_URL)
        .send()
        .map_err(|e| format!("ダウンロードに失敗: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("ダウンロード応答エラー: {}", response.status()));
    }

    let total = response.content_length().unwrap_or(0);
    // content-length を信頼しすぎず、事前確保は上限(256MiB)を設ける（過大値による確保を防止）
    let capacity = total.clamp(1, 256 * 1024 * 1024) as usize;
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
        // total 既知なら整数%変化時に送出。不明(0)なら 1MiB ごとに送出して「生きている」ことを伝える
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
    extract_tools(&data, &bin)?;
    Ok(())
}

/// zip から ffmpeg / ffprobe を取り出し、一時ファイル(.part)経由で bin に配置する。
/// 中断時に壊れた実行ファイルを残さないよう、両方そろってからリネームする。
fn extract_tools(zip_bytes: &[u8], bin: &Path) -> Result<(), String> {
    let cursor = std::io::Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| format!("zip を開けません: {e}"))?;
    let wanted = [exe_name("ffmpeg"), exe_name("ffprobe")];
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("zip エントリ取得に失敗: {e}"))?;
        // zip 内は ".../bin/ffmpeg.exe" 形式。配置先は固定名なので zip-slip の懸念はない。
        let name = entry.name().replace('\\', "/");
        let Some(target) = wanted.iter().find(|w| name.ends_with(&format!("bin/{w}"))) else {
            continue;
        };
        let final_path = bin.join(target);
        let temp_path = bin.join(format!("{target}.part"));
        // copy 段で失敗したら、この .part と staged 済みの .part を全削除して部分残骸を残さない
        // （whisper extract_binary と同方針。all-then-rename の意図を copy 段でも守る）。
        let copied = (|| -> Result<(), String> {
            let mut out =
                fs::File::create(&temp_path).map_err(|e| format!("ファイル作成に失敗: {e}"))?;
            std::io::copy(&mut entry, &mut out).map_err(|e| format!("展開に失敗: {e}"))?;
            Ok(())
        })();
        if let Err(e) = copied {
            let _ = fs::remove_file(&temp_path);
            for (t, _) in &staged {
                let _ = fs::remove_file(t);
            }
            return Err(e);
        }
        staged.push((temp_path, final_path));
    }
    if staged.len() < 2 {
        for (temp, _) in &staged {
            let _ = fs::remove_file(temp);
        }
        return Err("zip 内に ffmpeg / ffprobe が見つかりませんでした".into());
    }
    // 両方の展開に成功してから最終名へリネームする（各 File は反復終了時に閉じられている）。
    // 再ダウンロード時に旧版を置換するケースを壊さないよう、リネーム前に既存の最終ファイルを記録する。
    let pre_existed: Vec<bool> = staged.iter().map(|(_, dest)| dest.exists()).collect();
    // 途中の rename 失敗時は、(1) 未リネームの .part を削除し、(2) 既リネーム済みでも「新規作成分」
    // だけを巻き戻す（再DLで置換済みの旧版分は消すと動作中の一式を壊すため残す）。
    // whisper extract_binary と同方針。新規導入時の部分配置のみを防ぐ。
    for (i, (temp, final_path)) in staged.iter().enumerate() {
        if let Err(e) = fs::rename(temp, final_path) {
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
