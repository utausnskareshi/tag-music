//! Deezer プロバイダ（無料・高解像度アートワーク）。

use serde::Deserialize;

use super::{client, MetadataCandidate, ProviderError};
use crate::metadata::read::parse_leading_year;

#[derive(Debug, Deserialize)]
struct DeezerResponse {
    #[serde(default)]
    data: Vec<DeezerTrack>,
    // Deezer は HTTP 200 のまま本文に error オブジェクトを返すことがある（クォータ超過・不正パラメータ等）
    error: Option<DeezerError>,
}

/// Deezer がエラー時に返すオブジェクト。
#[derive(Debug, Deserialize)]
struct DeezerError {
    #[serde(rename = "type")]
    kind: Option<String>,
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DeezerTrack {
    title: Option<String>,
    artist: Option<DeezerArtist>,
    album: Option<DeezerAlbum>,
}

#[derive(Debug, Deserialize)]
struct DeezerArtist {
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DeezerAlbum {
    title: Option<String>,
    cover_medium: Option<String>,
    cover_xl: Option<String>,
    // 発売日（"2021-05-03" 形式）。search 応答に含まれれば年を補完する
    release_date: Option<String>,
}

/// Deezer で楽曲を検索する。
pub fn search(query: &str, limit: u32) -> Result<Vec<MetadataCandidate>, ProviderError> {
    let limit = limit.to_string();
    let resp = client()?
        .get("https://api.deezer.com/search")
        .query(&[("q", query), ("limit", limit.as_str())])
        .send()
        .map_err(|e| ProviderError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(super::http_error(resp));
    }
    let text = resp
        .text()
        .map_err(|e| ProviderError::Network(e.to_string()))?;
    parse(&text)
}

/// JSON 応答を候補へ変換する（テスト可能なよう分離）。
fn parse(text: &str) -> Result<Vec<MetadataCandidate>, ProviderError> {
    let parsed: DeezerResponse =
        serde_json::from_str(text).map_err(|e| ProviderError::Parse(e.to_string()))?;
    // 200 でも本文に error がある場合はエラーとして扱う（候補なしに握りつぶさない）。
    // ただし中身の無い error{}（成功時の名残）は無視して通常結果を返す。
    if let Some(err) = parsed.error {
        if err.message.is_some() || err.kind.is_some() {
            let msg = err.message.unwrap_or_else(|| "不明なエラー".to_string());
            // クォータ/レート制限は専用エラーにして他プロバイダと体験を揃える
            let lower = msg.to_lowercase();
            if lower.contains("quota")
                || lower.contains("limit")
                || lower.contains("too many")
            {
                return Err(ProviderError::RateLimited);
            }
            let kind = err.kind.unwrap_or_default();
            let suffix = if kind.is_empty() {
                String::new()
            } else {
                format!("（{kind}）")
            };
            return Err(ProviderError::Network(format!("Deezer API エラー: {msg}{suffix}")));
        }
    }
    Ok(parsed.data.into_iter().map(to_candidate).collect())
}

fn to_candidate(t: DeezerTrack) -> MetadataCandidate {
    let mut candidate = MetadataCandidate::empty("deezer");
    candidate.title = t.title;
    candidate.artist = t.artist.and_then(|a| a.name);
    // アルバムアーティストは主アーティストで補完する（Deezer は専用フィールドを返さない）
    candidate.album_artist = candidate.artist.clone();
    if let Some(album) = t.album {
        candidate.album = album.title;
        // iTunes/MusicBrainz と揃え、取得できれば発売年を補完する
        candidate.year = album.release_date.as_deref().and_then(parse_leading_year);
        candidate.artwork_url = album.cover_medium;
        candidate.artwork_url_large = album.cover_xl;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_deezer_response() {
        let json = r#"{
            "data": [{
                "title": "Song",
                "artist": { "name": "Artist" },
                "album": { "title": "Album", "cover_medium": "m.jpg", "cover_xl": "xl.jpg", "release_date": "2021-05-03" }
            }]
        }"#;
        let candidates = parse(json).unwrap();
        assert_eq!(candidates.len(), 1);
        let c = &candidates[0];
        assert_eq!(c.title.as_deref(), Some("Song"));
        assert_eq!(c.artist.as_deref(), Some("Artist"));
        assert_eq!(c.album.as_deref(), Some("Album"));
        // アルバムアーティストは主アーティストで補完される
        assert_eq!(c.album_artist.as_deref(), Some("Artist"));
        // release_date から年を補完する
        assert_eq!(c.year, Some(2021));
        assert_eq!(c.artwork_url.as_deref(), Some("m.jpg"));
        assert_eq!(c.artwork_url_large.as_deref(), Some("xl.jpg"));
    }

    #[test]
    fn parse_returns_error_on_api_error_body() {
        // HTTP 200 でも本文に error があればエラーにする（候補なしに握りつぶさない）
        let json = r#"{"error":{"type":"Exception","message":"Quota limit exceeded"}}"#;
        assert!(parse(json).is_err());
    }

    #[test]
    fn parse_ignores_empty_error_object() {
        // 中身の無い error{} は成功時の名残として無視し、候補を返す
        let json = r#"{"data":[{"title":"S","artist":{"name":"A"}}],"error":{}}"#;
        let candidates = parse(json).unwrap();
        assert_eq!(candidates.len(), 1);
    }
}
