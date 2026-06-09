//! MusicBrainz + Cover Art Archive プロバイダ（無料）。

use serde::Deserialize;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::{client, MetadataCandidate, ProviderError};
use crate::metadata::read::parse_leading_year;

/// MusicBrainz は概ね 1 リクエスト/秒の制限がある（超過で 503 を返す）。
/// プロセス全体で直前リクエストからの最小間隔を守り、超過を予防する。
static LAST_REQUEST: Mutex<Option<Instant>> = Mutex::new(None);

/// 前回リクエストから最低 1.1 秒空ける。
/// ロックは「次に許可される時刻」の予約・更新のみに使い、sleep はロック解放後に行う
/// （ロック保持中の sleep を避け、後続リクエストが先発の待機に張り付くのを防ぐ）。
fn throttle() {
    let wait = {
        let mut last = LAST_REQUEST.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        // 直前の予約時刻＋1.1秒 と 現在 の遅い方を、今回の発火予定時刻とする
        let next = last.map_or(now, |prev| (prev + Duration::from_millis(1100)).max(now));
        *last = Some(next);
        next.checked_duration_since(now)
    };
    if let Some(d) = wait {
        std::thread::sleep(d);
    }
}

#[derive(Debug, Deserialize)]
struct MbResponse {
    #[serde(default)]
    recordings: Vec<MbRecording>,
}

#[derive(Debug, Deserialize)]
struct MbRecording {
    title: Option<String>,
    #[serde(rename = "artist-credit", default)]
    artist_credit: Vec<MbArtistCredit>,
    #[serde(default)]
    releases: Vec<MbRelease>,
}

#[derive(Debug, Deserialize)]
struct MbArtistCredit {
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MbRelease {
    id: Option<String>,
    title: Option<String>,
    date: Option<String>,
}

/// MusicBrainz で録音を検索する。アートワークは Cover Art Archive の URL を構築する
/// （存在しなければ画像取得側で 404 になる）。
pub fn search(query: &str, limit: u32) -> Result<Vec<MetadataCandidate>, ProviderError> {
    // 1 リクエスト/秒の制限を超えないよう間隔を空ける
    throttle();
    let limit = limit.to_string();
    let resp = client()?
        .get("https://musicbrainz.org/ws/2/recording")
        .query(&[("query", query), ("fmt", "json"), ("limit", limit.as_str())])
        .send()
        .map_err(|e| ProviderError::Network(e.to_string()))?;
    // 非成功(429/503 はレート制限)は http_error で共通分類する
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
    let parsed: MbResponse =
        serde_json::from_str(text).map_err(|e| ProviderError::Parse(e.to_string()))?;
    Ok(parsed.recordings.into_iter().map(to_candidate).collect())
}

fn to_candidate(r: MbRecording) -> MetadataCandidate {
    let mut candidate = MetadataCandidate::empty("musicbrainz");
    candidate.title = r.title;
    candidate.artist = r.artist_credit.into_iter().next().and_then(|a| a.name);
    // アルバムアーティストは主アーティストで補完する（MusicBrainz の recording 検索は持たない）
    candidate.album_artist = candidate.artist.clone();
    if let Some(release) = r.releases.into_iter().next() {
        candidate.album = release.title;
        candidate.year = release.date.as_deref().and_then(parse_leading_year);
        if let Some(id) = release.id {
            candidate.artwork_url = Some(format!(
                "https://coverartarchive.org/release/{id}/front-250"
            ));
            candidate.artwork_url_large = Some(format!(
                "https://coverartarchive.org/release/{id}/front-500"
            ));
        }
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_musicbrainz_response() {
        let json = r#"{
            "recordings": [{
                "title": "Song",
                "artist-credit": [{ "name": "Artist" }],
                "releases": [{ "id": "abc-123", "title": "Album", "date": "2019-08-01" }]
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
        assert_eq!(c.year, Some(2019));
        assert!(c
            .artwork_url
            .as_deref()
            .is_some_and(|u| u.contains("abc-123")));
    }
}
