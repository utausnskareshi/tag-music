//! ffmpeg / ffprobe 実行ファイルの検出。

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Serialize;
use tauri::AppHandle;

use crate::ffmpeg::{command_works, exe_name, output_with_timeout};

/// 検出した ffmpeg / ffprobe の実行パスと取得元。
#[derive(Debug, Clone)]
pub struct FfmpegTools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub source: FfmpegSource,
}

/// ffmpeg の取得元。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FfmpegSource {
    /// アプリ管理ディレクトリ（ダウンロード済み）
    Bundled,
    /// システム PATH
    System,
}

/// インストール先（実行ファイルのあるフォルダ）配下のデータルート（`{install}/data`）。
///
/// インストール後にダウンロードするツール/モデルはここに保存する。
/// これによりアンインストール時に `data/` ごと完全削除できる。
pub fn data_dir(_app: &AppHandle) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.parent().map(|p| p.join("data"))
}

/// 実行ファイル配置用ディレクトリ（`{install}/data/bin`）。
pub fn bin_dir(app: &AppHandle) -> Option<PathBuf> {
    data_dir(app).map(|d| d.join("bin"))
}

/// モデル配置用ディレクトリ（`{install}/data/models`）。Whisper の GGML モデル保存に使用する。
pub fn models_dir(app: &AppHandle) -> Option<PathBuf> {
    data_dir(app).map(|d| d.join("models"))
}

/// ffmpeg / ffprobe を検出する。アプリ管理 bin → システム PATH の順。
pub fn find(app: &AppHandle) -> Option<FfmpegTools> {
    if let Some(bin) = bin_dir(app) {
        let ffmpeg = bin.join(exe_name("ffmpeg"));
        let ffprobe = bin.join(exe_name("ffprobe"));
        if ffmpeg.is_file() && ffprobe.is_file() {
            return Some(FfmpegTools {
                ffmpeg,
                ffprobe,
                source: FfmpegSource::Bundled,
            });
        }
    }
    if command_works("ffmpeg") && command_works("ffprobe") {
        return Some(FfmpegTools {
            ffmpeg: PathBuf::from("ffmpeg"),
            ffprobe: PathBuf::from("ffprobe"),
            source: FfmpegSource::System,
        });
    }
    None
}

/// ffmpeg のバージョン文字列（出力先頭行）を取得する。
pub fn version(ffmpeg: &Path) -> Option<String> {
    let mut command = Command::new(ffmpeg);
    command.arg("-version");
    let output = output_with_timeout(&mut command, Duration::from_secs(10)).ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let first = text.lines().next()?.trim();
    // "ffmpeg version 7.1-essentials_build-www.gyan.dev ..." → "7.1-essentials_build-..."
    let token = first.split_whitespace().nth(2).unwrap_or(first);
    Some(token.to_string())
}
