//! AcoustID lookup（指紋 → 楽曲特定）。

use std::time::Duration;

use serde::Deserialize;

use super::FingerprintError;
use crate::providers::MetadataCandidate;

#[derive(Debug, Deserialize)]
struct AcoustidResponse {
    status: String,
    #[serde(default)]
    results: Vec<AcoustidResult>,
    error: Option<AcoustidError>,
}

#[derive(Debug, Deserialize)]
struct AcoustidError {
    message: String,
}

#[derive(Debug, Deserialize)]
struct AcoustidResult {
    #[serde(default)]
    recordings: Vec<AcoustidRecording>,
}

#[derive(Debug, Deserialize)]
struct AcoustidRecording {
    title: Option<String>,
    #[serde(default)]
    artists: Vec<AcoustidArtist>,
    #[serde(default)]
    releasegroups: Vec<AcoustidReleaseGroup>,
}

#[derive(Debug, Deserialize)]
struct AcoustidArtist {
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AcoustidReleaseGroup {
    title: Option<String>,
}

/// 指紋と長さで AcoustID に問い合わせ、候補メタデータを返す。
pub fn lookup(
    api_key: &str,
    duration: u32,
    fingerprint: &str,
) -> Result<Vec<MetadataCandidate>, FingerprintError> {
    // コピペで前後に空白・改行が混入したキーでも正しく送るため正規化する。
    // 空判定と送信値を同一(trim 済み)に揃える。
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err(FingerprintError::NoApiKey);
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("TagMusic/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| FingerprintError::Network(e.to_string()))?;
    let duration = duration.to_string();
    // 指紋は長くなり得るため、URL 長制限を避けて POST(フォーム送信)で問い合わせる
    let resp = client
        .post("https://api.acoustid.org/v2/lookup")
        .form(&[
            ("client", api_key),
            ("duration", duration.as_str()),
            ("fingerprint", fingerprint),
            ("meta", "recordings+releasegroups"),
        ])
        .send()
        .map_err(|e| FingerprintError::Network(e.to_string()))?;
    // HTTP 非成功を分類する。429/503 はレート制限として再試行を促し、
    // それ以外は status と本文先頭を添えて「解析失敗」と誤認させない(他プロバイダの http_error と同方針)。
    if !resp.status().is_success() {
        let status = resp.status();
        if status.as_u16() == 429 || status.as_u16() == 503 {
            return Err(FingerprintError::RateLimited);
        }
        // 本文取得失敗も握りつぶさず、ステータスのみの応答と区別する（providers::http_error と同方針）
        let body = match resp.text() {
            Ok(b) => b,
            Err(e) => {
                return Err(FingerprintError::Network(format!(
                    "HTTP {status}（本文取得失敗: {e}）"
                )))
            }
        };
        let snippet: String = body.trim().chars().take(200).collect();
        return Err(if snippet.is_empty() {
            FingerprintError::Api(format!("HTTP {status}"))
        } else {
            FingerprintError::Api(format!("HTTP {status}: {snippet}"))
        });
    }
    let text = resp
        .text()
        .map_err(|e| FingerprintError::Network(e.to_string()))?;
    parse(&text)
}

/// JSON 応答を候補へ変換する（テスト可能なよう分離）。
fn parse(text: &str) -> Result<Vec<MetadataCandidate>, FingerprintError> {
    let resp: AcoustidResponse =
        serde_json::from_str(text).map_err(|e| FingerprintError::Parse(e.to_string()))?;
    if resp.status != "ok" {
        let message = resp
            .error
            .map(|e| e.message)
            .unwrap_or_else(|| "AcoustID が異常を返しました".to_string());
        return Err(FingerprintError::Api(message));
    }
    let mut candidates = Vec::new();
    for result in resp.results {
        for rec in result.recordings {
            let mut candidate = MetadataCandidate::empty("acoustid");
            candidate.title = rec.title;
            candidate.artist = rec.artists.into_iter().next().and_then(|a| a.name);
            candidate.album = rec.releasegroups.into_iter().next().and_then(|r| r.title);
            if candidate.title.is_some() || candidate.artist.is_some() {
                candidates.push(candidate);
            }
        }
    }
    Ok(candidates)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_acoustid_ok() {
        let json = r#"{
            "status": "ok",
            "results": [{
                "id": "r1", "score": 0.95,
                "recordings": [{
                    "id": "rec1",
                    "title": "Song",
                    "artists": [{ "name": "Artist" }],
                    "releasegroups": [{ "title": "Album" }]
                }]
            }]
        }"#;
        let candidates = parse(json).unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].title.as_deref(), Some("Song"));
        assert_eq!(candidates[0].artist.as_deref(), Some("Artist"));
        assert_eq!(candidates[0].album.as_deref(), Some("Album"));
    }

    #[test]
    fn returns_api_error_on_non_ok() {
        let json = r#"{"status":"error","error":{"code":4,"message":"invalid API key"}}"#;
        let err = parse(json).unwrap_err();
        assert!(matches!(err, FingerprintError::Api(_)));
    }
}
