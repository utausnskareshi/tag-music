//! iTunes Search API プロバイダ（既定・APIキー不要）。

use serde::Deserialize;

use super::{client, MetadataCandidate, ProviderError};
use crate::metadata::read::parse_leading_year;

#[derive(Debug, Deserialize)]
struct ItunesResponse {
    #[serde(default)]
    results: Vec<ItunesTrack>,
}

#[derive(Debug, Deserialize)]
struct ItunesTrack {
    #[serde(rename = "trackName")]
    track_name: Option<String>,
    #[serde(rename = "artistName")]
    artist_name: Option<String>,
    #[serde(rename = "collectionName")]
    collection_name: Option<String>,
    #[serde(rename = "collectionArtistName")]
    collection_artist_name: Option<String>,
    #[serde(rename = "trackNumber")]
    track_number: Option<u32>,
    #[serde(rename = "trackCount")]
    track_count: Option<u32>,
    #[serde(rename = "discNumber")]
    disc_number: Option<u32>,
    #[serde(rename = "discCount")]
    disc_count: Option<u32>,
    #[serde(rename = "releaseDate")]
    release_date: Option<String>,
    #[serde(rename = "primaryGenreName")]
    primary_genre_name: Option<String>,
    #[serde(rename = "artworkUrl100")]
    artwork_url100: Option<String>,
}

/// iTunes で楽曲を検索する。
pub fn search(query: &str, limit: u32) -> Result<Vec<MetadataCandidate>, ProviderError> {
    let limit = limit.to_string();
    let resp = client()?
        .get("https://itunes.apple.com/search")
        .query(&[
            ("term", query),
            ("media", "music"),
            ("entity", "song"),
            // country 未指定だと既定が US ストアになり日本の曲が英語表記で返るため、JP（日本ストア）を指定する
            ("country", "JP"),
            ("limit", limit.as_str()),
        ])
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
    let parsed: ItunesResponse =
        serde_json::from_str(text).map_err(|e| ProviderError::Parse(e.to_string()))?;
    Ok(parsed.results.into_iter().map(to_candidate).collect())
}

fn to_candidate(t: ItunesTrack) -> MetadataCandidate {
    // 100x100bb を 600x600bb に差し替えて高解像度版にする
    let artwork_large = t
        .artwork_url100
        .as_ref()
        .map(|u| u.replace("100x100bb", "600x600bb"));
    let year = t.release_date.as_deref().and_then(parse_leading_year);

    MetadataCandidate {
        provider: "itunes".to_string(),
        title: t.track_name,
        artist: t.artist_name.clone(),
        album: t.collection_name,
        // アルバムアーティストが無ければ主アーティストで補完する（タグの一般的慣習）
        album_artist: t.collection_artist_name.or(t.artist_name),
        track_number: t.track_number,
        track_total: t.track_count,
        disc_number: t.disc_number,
        disc_total: t.disc_count,
        year,
        genre: t.primary_genre_name,
        composer: None,
        comment: None,
        artwork_url: t.artwork_url100,
        artwork_url_large: artwork_large,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_itunes_response() {
        let json = r#"{
            "resultCount": 1,
            "results": [{
                "trackName": "Song",
                "artistName": "Artist",
                "collectionName": "Album",
                "trackNumber": 3,
                "trackCount": 12,
                "discNumber": 1,
                "discCount": 1,
                "releaseDate": "2021-05-03T07:00:00Z",
                "primaryGenreName": "Pop",
                "artworkUrl100": "https://example.com/a/100x100bb.jpg"
            }]
        }"#;
        let candidates = parse(json).unwrap();
        assert_eq!(candidates.len(), 1);
        let c = &candidates[0];
        assert_eq!(c.title.as_deref(), Some("Song"));
        assert_eq!(c.artist.as_deref(), Some("Artist"));
        assert_eq!(c.album.as_deref(), Some("Album"));
        // collectionArtistName 無し → 主アーティストで補完される
        assert_eq!(c.album_artist.as_deref(), Some("Artist"));
        assert_eq!(c.track_number, Some(3));
        assert_eq!(c.track_total, Some(12));
        assert_eq!(c.year, Some(2021));
        assert_eq!(c.genre.as_deref(), Some("Pop"));
        assert_eq!(
            c.artwork_url_large.as_deref(),
            Some("https://example.com/a/600x600bb.jpg")
        );
    }

    #[test]
    fn parses_empty_results() {
        let candidates = parse(r#"{"resultCount":0,"results":[]}"#).unwrap();
        assert!(candidates.is_empty());
    }
}
