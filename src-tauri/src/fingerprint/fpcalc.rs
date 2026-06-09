//! fpcalc (Chromaprint) の検出と実行。

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Deserialize;

use super::FingerprintError;
use crate::ffmpeg::locate::bin_dir;
use crate::ffmpeg::{command_works, exe_name, output_with_timeout};

/// fpcalc 実行ファイルを検出する（アプリ管理 bin → システム PATH）。
pub fn locate(app: &tauri::AppHandle) -> Option<PathBuf> {
    if let Some(bin) = bin_dir(app) {
        let fpcalc = bin.join(exe_name("fpcalc"));
        if fpcalc.is_file() {
            return Some(fpcalc);
        }
    }
    if command_works("fpcalc") {
        return Some(PathBuf::from("fpcalc"));
    }
    None
}

#[derive(Debug, Deserialize)]
struct FpcalcOutput {
    duration: f64,
    fingerprint: String,
}

/// fpcalc でファイルの指紋と長さ（秒）を得る。
pub fn run(fpcalc: &Path, file: &Path) -> Result<(String, u32), FingerprintError> {
    let mut command = Command::new(fpcalc);
    command.arg("-json").arg(file);
    let output = output_with_timeout(&mut command, Duration::from_secs(120))
        .map_err(|e| FingerprintError::Fpcalc(format!("fpcalc の実行に失敗: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim();
        return Err(FingerprintError::Fpcalc(if detail.is_empty() {
            "fpcalc がエラーを返しました".to_string()
        } else {
            format!("fpcalc がエラーを返しました: {detail}")
        }));
    }
    let parsed: FpcalcOutput = serde_json::from_slice(&output.stdout)
        .map_err(|e| FingerprintError::Fpcalc(format!("fpcalc 出力の解析に失敗: {e}")))?;
    Ok((parsed.fingerprint, parsed.duration.max(0.0) as u32))
}
