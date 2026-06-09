//! メタデータ取得プロバイダ。
//!
//! iTunes（既定）/ Deezer / MusicBrainz を切替方式で利用する（同時取得はしない）。
//! ネットワーク呼び出しはブロッキング。Tauri コマンド側で `spawn_blocking` すること。

pub mod deezer;
pub mod itunes;
pub mod musicbrainz;

use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// 取得した候補メタデータ（プロバイダ共通形）。未取得項目は None。
/// 書き込みコマンドでフロントから受け取るため Deserialize も導出する。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataCandidate {
    pub provider: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_number: Option<u32>,
    pub track_total: Option<u32>,
    pub disc_number: Option<u32>,
    pub disc_total: Option<u32>,
    pub year: Option<u32>,
    pub genre: Option<String>,
    /// 作曲者（プロバイダは未取得。手動編集で使用）
    pub composer: Option<String>,
    /// コメント（プロバイダは未取得。手動編集で使用）
    pub comment: Option<String>,
    /// プレビュー用サムネイル URL
    pub artwork_url: Option<String>,
    /// 埋め込み用の高解像度 URL（Phase 4 で使用）
    pub artwork_url_large: Option<String>,
}

impl MetadataCandidate {
    /// 指定プロバイダの空候補を作る。
    pub fn empty(provider: &str) -> Self {
        Self {
            provider: provider.to_string(),
            title: None,
            artist: None,
            album: None,
            album_artist: None,
            track_number: None,
            track_total: None,
            disc_number: None,
            disc_total: None,
            year: None,
            genre: None,
            composer: None,
            comment: None,
            artwork_url: None,
            artwork_url_large: None,
        }
    }
}

/// UI 表示用のプロバイダ情報。
#[derive(Debug, Clone, Serialize)]
pub struct ProviderInfo {
    pub id: String,
    pub name: String,
    pub description: String,
}

/// 取得時のエラー。
#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("不明なプロバイダです: {0}")]
    Unknown(String),
    #[error("ネットワークエラー: {0}")]
    Network(String),
    #[error("応答の解析に失敗しました: {0}")]
    Parse(String),
    #[error("取得元が混雑しています。少し時間をおいて再試行してください。")]
    RateLimited,
}

/// 非成功 HTTP 応答を、ステータスと本文先頭（最大200文字）を含むエラーへ変換する。
/// 429/503 は全プロバイダ共通でレート制限として扱い、それ以外は本文も拾う（握りつぶさない）。
pub(crate) fn http_error(resp: reqwest::blocking::Response) -> ProviderError {
    let status = resp.status();
    // レート制限(429/503)は専用エラーにして UI で再試行を促す（プロバイダ横断で統一）
    if status.as_u16() == 429 || status.as_u16() == 503 {
        return ProviderError::RateLimited;
    }
    // 本文取得自体の失敗も握りつぶさず、ステータスのみの応答と区別して通知する
    let body = match resp.text() {
        Ok(b) => b,
        Err(e) => return ProviderError::Network(format!("HTTP {status}（本文取得失敗: {e}）")),
    };
    let snippet: String = body.trim().chars().take(200).collect();
    if snippet.is_empty() {
        ProviderError::Network(format!("HTTP {status}"))
    } else {
        ProviderError::Network(format!("HTTP {status}: {snippet}"))
    }
}

/// 利用可能なプロバイダ一覧。
pub fn list() -> Vec<ProviderInfo> {
    vec![
        ProviderInfo {
            id: "itunes".to_string(),
            name: "iTunes Store".to_string(),
            description: "曲名・アルバム・アートワークを無料取得（既定・API キー不要）".to_string(),
        },
        ProviderInfo {
            id: "deezer".to_string(),
            name: "Deezer".to_string(),
            description: "高解像度アートワークと楽曲情報（無料）".to_string(),
        },
        ProviderInfo {
            id: "musicbrainz".to_string(),
            name: "MusicBrainz".to_string(),
            description: "オープンな音楽DB＋Cover Art Archive（無料）".to_string(),
        },
    ]
}

/// プロバイダを指定して検索する（ブロッキング）。
pub fn search(
    provider: &str,
    query: &str,
    limit: u32,
) -> Result<Vec<MetadataCandidate>, ProviderError> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    match provider {
        "itunes" => itunes::search(query, limit),
        "deezer" => deezer::search(query, limit),
        "musicbrainz" => musicbrainz::search(query, limit),
        other => Err(ProviderError::Unknown(other.to_string())),
    }
}

/// 共通 HTTP クライアント（User-Agent・タイムアウト付き）。
/// MusicBrainz は意味のある User-Agent を要求するため必須。
pub(crate) fn client() -> Result<reqwest::blocking::Client, ProviderError> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!(
            "TagMusic/",
            env!("CARGO_PKG_VERSION"),
            " (https://github.com/utausnskareshi/tag-music)"
        ))
        .build()
        .map_err(|e| ProviderError::Network(e.to_string()))
}
