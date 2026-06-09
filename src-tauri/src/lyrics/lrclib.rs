//! LRCLIB 歌詞取得（無料・APIキー不要・レート制限なし）。

use serde::Deserialize;

use super::{client, LyricsError, LyricsResult};

#[derive(Debug, Deserialize)]
struct LrcLibItem {
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
}

/// artist/track/album で検索し、歌詞のある最初の結果を返す。
pub fn search(
    artist: Option<&str>,
    track: Option<&str>,
    album: Option<&str>,
) -> Result<LyricsResult, LyricsError> {
    let mut query: Vec<(&str, &str)> = Vec::new();
    if let Some(t) = track.filter(|s| !s.is_empty()) {
        query.push(("track_name", t));
    }
    if let Some(a) = artist.filter(|s| !s.is_empty()) {
        query.push(("artist_name", a));
    }
    if let Some(al) = album.filter(|s| !s.is_empty()) {
        query.push(("album_name", al));
    }
    if query.is_empty() {
        return Ok(LyricsResult::empty());
    }

    let resp = client()?
        .get("https://lrclib.net/api/search")
        .query(&query)
        .send()
        .map_err(|e| LyricsError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        // 本文先頭も拾って診断性を上げる（providers::http_error と同方針）。
        // LRCLIB は無料・レート制限が緩いため RateLimited 分類は設けない。
        let status = resp.status();
        let body = match resp.text() {
            Ok(b) => b,
            Err(e) => {
                return Err(LyricsError::Network(format!(
                    "HTTP {status}（本文取得失敗: {e}）"
                )))
            }
        };
        let snippet: String = body.trim().chars().take(200).collect();
        return Err(if snippet.is_empty() {
            LyricsError::Network(format!("HTTP {status}"))
        } else {
            LyricsError::Network(format!("HTTP {status}: {snippet}"))
        });
    }
    let text = resp
        .text()
        .map_err(|e| LyricsError::Network(e.to_string()))?;
    parse(&text)
}

/// JSON 応答から歌詞のある最初の結果を取り出す。
fn parse(text: &str) -> Result<LyricsResult, LyricsError> {
    let items: Vec<LrcLibItem> =
        serde_json::from_str(text).map_err(|e| LyricsError::Parse(e.to_string()))?;
    let result = items
        .into_iter()
        .find(|i| i.plain_lyrics.is_some() || i.synced_lyrics.is_some())
        .map(|i| {
            // 非同期が無く同期だけの場合に備え、同期から時間を除いた非同期を補完する
            LyricsResult {
                plain: i.plain_lyrics,
                synced: i.synced_lyrics,
            }
            .fill_plain_from_synced()
        })
        .unwrap_or_else(LyricsResult::empty);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lrclib_search_picks_first_with_lyrics() {
        let json = r#"[
            {"id":1,"plainLyrics":null,"syncedLyrics":null,"instrumental":true},
            {"id":2,"plainLyrics":"line1\nline2","syncedLyrics":"[00:01.00] line1"}
        ]"#;
        let r = parse(json).unwrap();
        assert_eq!(r.plain.as_deref(), Some("line1\nline2"));
        assert_eq!(r.synced.as_deref(), Some("[00:01.00] line1"));
    }

    #[test]
    fn parses_empty_array() {
        let r = parse("[]").unwrap();
        assert!(r.plain.is_none() && r.synced.is_none());
    }
}
