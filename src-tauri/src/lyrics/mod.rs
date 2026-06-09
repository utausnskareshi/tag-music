//! 歌詞の取得（LRCLIB）。
//!
//! 取得結果の埋め込みは `metadata::write::write_lyrics` を使う
//! （非同期歌詞・同期歌詞(LRC)とも形式別タグへ直接埋め込む。サイドカー .lrc は作らない）。
//! 同期歌詞の Whisper によるローカル自動生成は実装済み（`whisper` モジュール）。

pub mod lrclib;
pub mod text;

use std::time::Duration;

use serde::Serialize;
use thiserror::Error;

/// 取得した歌詞。plain=非同期、synced=同期(LRC)。
#[derive(Debug, Clone, Serialize)]
pub struct LyricsResult {
    pub plain: Option<String>,
    pub synced: Option<String>,
}

impl LyricsResult {
    pub fn empty() -> Self {
        Self {
            plain: None,
            synced: None,
        }
    }

    /// 同期歌詞(LRC)から、非同期(時間除去版)も補完した結果を作る（Whisper 生成用）。
    pub fn from_synced(lrc: String) -> Self {
        // タイムタグのみで本文がゼロ（無音・インスト曲で whisper が空セグメント行だけ出す）場合も
        // 「歌詞なし」として扱う。lrc_to_plain は本文行のみ残すため、これが空＝有効な歌詞は無い。
        let plain = text::lrc_to_plain(&lrc);
        if plain.trim().is_empty() {
            Self::empty()
        } else {
            Self {
                plain: Some(plain),
                synced: Some(lrc),
            }
        }
    }

    /// plain が無く synced だけある場合、synced から時間を除いた plain を補完する（LRCLIB 取得用）。
    /// 本文ゼロ（タイムタグのみ）の synced は from_synced と同方針で「歌詞なし」として扱う。
    pub fn fill_plain_from_synced(self) -> Self {
        match (self.plain, self.synced) {
            (None, Some(synced)) => {
                let plain = text::lrc_to_plain(&synced);
                if plain.trim().is_empty() {
                    Self::empty()
                } else {
                    Self {
                        plain: Some(plain),
                        synced: Some(synced),
                    }
                }
            }
            (plain, synced) => Self { plain, synced },
        }
    }
}

/// 歌詞取得のエラー。
#[derive(Debug, Error)]
pub enum LyricsError {
    #[error("ネットワークエラー: {0}")]
    Network(String),
    #[error("応答の解析に失敗しました: {0}")]
    Parse(String),
}

/// 共通 HTTP クライアント（LRCLIB は User-Agent を推奨）。
pub(crate) fn client() -> Result<reqwest::blocking::Client, LyricsError> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!(
            "TagMusic/",
            env!("CARGO_PKG_VERSION"),
            " (https://github.com/utausnskareshi/tag-music)"
        ))
        .build()
        .map_err(|e| LyricsError::Network(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// タイムタグのみ（本文ゼロ）の Whisper 出力は「歌詞なし」として扱う（無音・インスト曲）。
    #[test]
    fn from_synced_is_empty_when_no_lyric_body() {
        let r = LyricsResult::from_synced("[00:00.00]\n[00:30.00]".to_string());
        assert!(r.plain.is_none(), "本文ゼロなら plain は None");
        assert!(r.synced.is_none(), "本文ゼロなら synced も None");
    }

    /// 本文を伴う同期歌詞は保持し、非同期も補完する。
    #[test]
    fn from_synced_keeps_lyric_with_body() {
        let r = LyricsResult::from_synced("[00:01.00] hello\n[00:02.00] world".to_string());
        assert_eq!(
            r.synced.as_deref(),
            Some("[00:01.00] hello\n[00:02.00] world")
        );
        assert!(r.plain.as_deref().unwrap_or("").contains("hello"));
    }

    /// LRCLIB 経路でも本文ゼロ（タイムタグのみ）の synced は「歌詞なし」にする（from_synced と統一）。
    #[test]
    fn fill_plain_from_synced_is_empty_when_no_body() {
        let r = LyricsResult {
            plain: None,
            synced: Some("[00:00.00]\n[00:30.00]".to_string()),
        }
        .fill_plain_from_synced();
        assert!(r.plain.is_none(), "本文ゼロなら plain は None");
        assert!(r.synced.is_none(), "本文ゼロなら synced も None");
    }

    /// 本文付きの synced は plain を補完して保持する。
    #[test]
    fn fill_plain_from_synced_fills_plain_with_body() {
        let r = LyricsResult {
            plain: None,
            synced: Some("[00:01.00] hello".to_string()),
        }
        .fill_plain_from_synced();
        assert!(r.synced.as_deref().unwrap_or("").contains("hello"));
        assert!(r.plain.as_deref().unwrap_or("").contains("hello"));
    }
}
