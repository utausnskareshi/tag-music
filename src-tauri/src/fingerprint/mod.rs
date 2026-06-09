//! 音響指紋（アコースティック・フィンガープリント）による楽曲特定。
//!
//! 曲情報が無いファイル向けのオプション機能。
//! Chromaprint(fpcalc) で指紋生成 → AcoustID で楽曲を特定し、メタデータ候補を返す。
//! ユーザーが明示的に実行する（要件⑤）。

pub mod acoustid;
pub mod download;
pub mod fpcalc;

use std::path::Path;

use serde::Serialize;
use thiserror::Error;

use crate::providers::MetadataCandidate;

/// 音響指紋処理のエラー。
#[derive(Debug, Error)]
pub enum FingerprintError {
    #[error("fpcalc が見つかりません。設定からダウンロードしてください。")]
    FpcalcMissing,
    #[error("AcoustID API キーが未設定です。設定で入力してください。")]
    NoApiKey,
    #[error("fpcalc エラー: {0}")]
    Fpcalc(String),
    #[error("ネットワークエラー: {0}")]
    Network(String),
    #[error("AcoustID エラー: {0}")]
    Api(String),
    #[error("AcoustID が混雑しています。少し時間をおいて再試行してください。")]
    RateLimited,
    #[error("応答の解析に失敗しました: {0}")]
    Parse(String),
}

/// fpcalc の検出状況。
#[derive(Debug, Serialize)]
pub struct FpcalcStatus {
    pub available: bool,
}

/// fpcalc が利用可能か返す。
pub fn status(app: &tauri::AppHandle) -> FpcalcStatus {
    FpcalcStatus {
        available: fpcalc::locate(app).is_some(),
    }
}

/// ファイルを音響指紋で特定し、候補メタデータを返す。
pub fn identify(
    app: &tauri::AppHandle,
    path: &Path,
    api_key: &str,
) -> Result<Vec<MetadataCandidate>, FingerprintError> {
    if api_key.trim().is_empty() {
        return Err(FingerprintError::NoApiKey);
    }
    let fpcalc_path = fpcalc::locate(app).ok_or(FingerprintError::FpcalcMissing)?;
    let (fingerprint, duration) = fpcalc::run(&fpcalc_path, path)?;
    acoustid::lookup(api_key, duration, &fingerprint)
}
