//! 対応音楽フォーマットの定義と、フォーマットごとのタグ機能（メタデータ/アートワーク/歌詞）対応表。
//!
//! ここで定義する情報はバックエンドの「正」とし、UI の対応状況表示もこれを参照する。

use serde::Serialize;

/// TagMusic が対応する音楽ファイルフォーマット（11 種類）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AudioFormat {
    Mp3,
    M4a,
    M4b,
    Aac,
    Mp4,
    Flac,
    Ogg,
    Oga,
    Opus,
    Wav,
    WebM,
}

impl AudioFormat {
    /// 対応フォーマットの全列挙。
    pub const ALL: [AudioFormat; 11] = [
        Self::Mp3,
        Self::M4a,
        Self::M4b,
        Self::Aac,
        Self::Mp4,
        Self::Flac,
        Self::Ogg,
        Self::Oga,
        Self::Opus,
        Self::Wav,
        Self::WebM,
    ];

    /// 内部キー（小文字）。
    pub fn id(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
            Self::M4b => "m4b",
            Self::Aac => "aac",
            Self::Mp4 => "mp4",
            Self::Flac => "flac",
            Self::Ogg => "ogg",
            Self::Oga => "oga",
            Self::Opus => "opus",
            Self::Wav => "wav",
            Self::WebM => "webm",
        }
    }

    /// 表示名。
    pub fn label(self) -> &'static str {
        match self {
            Self::Mp3 => "MP3",
            Self::M4a => "M4A",
            Self::M4b => "M4B",
            Self::Aac => "AAC",
            Self::Mp4 => "MP4",
            Self::Flac => "FLAC",
            Self::Ogg => "OGG",
            Self::Oga => "OGA",
            Self::Opus => "Opus",
            Self::Wav => "WAV",
            Self::WebM => "WebM",
        }
    }

    /// 代表拡張子（先頭ドット付き）。
    pub fn primary_extension(self) -> &'static str {
        match self {
            Self::Mp3 => ".mp3",
            Self::M4a => ".m4a",
            Self::M4b => ".m4b",
            Self::Aac => ".aac",
            Self::Mp4 => ".mp4",
            Self::Flac => ".flac",
            Self::Ogg => ".ogg",
            Self::Oga => ".oga",
            Self::Opus => ".opus",
            Self::Wav => ".wav",
            Self::WebM => ".webm",
        }
    }

    /// 拡張子（ドット有無どちらでも可）からフォーマットを判定する。
    /// Phase 1 のファイル読み込みで使用する。
    pub fn from_extension(ext: &str) -> Option<Self> {
        let normalized = ext.trim_start_matches('.').to_ascii_lowercase();
        Self::ALL.into_iter().find(|f| f.id() == normalized)
    }

    /// このフォーマットの主タグが ID3v2 か（MP3/AAC/WAV）。
    /// ID3v2 の COMM フレームは description サブフィールドを持ち、iTunNORM 等の機械用コメントは
    /// description 付きで格納される。これを通常のユーザーコメント（空 description の COMM）と
    /// 区別する必要がある読み書き処理の判定に使う。
    pub fn uses_id3v2(self) -> bool {
        matches!(self, Self::Mp3 | Self::Aac | Self::Wav)
    }

    /// このフォーマットを処理するエンジン。
    pub fn engine(self) -> TagEngine {
        match self {
            // WebM (Matroska) は Lofty 非対応のため ffmpeg を使用
            Self::WebM => TagEngine::Ffmpeg,
            _ => TagEngine::Lofty,
        }
    }

    /// タグ機能の対応状況。
    pub fn capabilities(self) -> FormatCapabilities {
        use TagSupport::{Full, Partial, Unsupported};
        // (メタデータ, アートワーク, 非同期歌詞, 同期歌詞)
        // 同期歌詞は形式別タグへ埋め込む（ID3v2=SYLT / Vorbis=SYNCEDLYRICS / MP4=フリーフォーム）。
        let (metadata, artwork, unsynced_lyrics, synced_lyrics) = match self {
            // ID3v2: メタ/アート/非同期(USLT)/同期(SYLT)を標準サポート。
            Self::Mp3 => (Full, Full, Full, Full),
            // MP4 ilst: メタ/アート/非同期(©lyr)に対応。同期は標準アトムが無くフリーフォームのため限定対応。
            Self::M4a | Self::M4b | Self::Mp4 => (Full, Full, Full, Partial),
            // 生 AAC(ADTS): ID3v2 を載せるが標準外でプレイヤー依存のため限定対応。
            Self::Aac => (Partial, Partial, Partial, Partial),
            // Vorbis Comments: メタ/アート/非同期(UNSYNCEDLYRICS)/同期(SYNCEDLYRICS)に対応。
            Self::Flac | Self::Ogg | Self::Oga | Self::Opus => (Full, Full, Full, Full),
            // WAV: 主タグは ID3v2（同期/非同期とも往復可）だが ID3-in-WAV は標準外でプレイヤー依存。
            Self::Wav => (Partial, Partial, Partial, Partial),
            // WebM: ffmpeg 経由の読取中心（タグ書込不可）。歌詞は非同期・同期とも埋め込み不可。
            Self::WebM => (Partial, Partial, Unsupported, Unsupported),
        };
        FormatCapabilities {
            metadata,
            artwork,
            unsynced_lyrics,
            synced_lyrics,
        }
    }
}

/// タグ機能の対応レベル。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TagSupport {
    /// 完全対応
    Full,
    /// 限定対応（標準外・プレイヤー依存・代替手段など）
    Partial,
    /// 非対応
    Unsupported,
}

/// フォーマットごとのタグ機能対応状況。
#[derive(Debug, Clone, Copy, Serialize)]
pub struct FormatCapabilities {
    pub metadata: TagSupport,
    pub artwork: TagSupport,
    pub unsynced_lyrics: TagSupport,
    pub synced_lyrics: TagSupport,
}

/// メタデータ処理エンジン。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagEngine {
    /// Rust 製の Lofty ライブラリ（10 形式を担当）
    Lofty,
    /// ffmpeg サイドカー（WebM 専用）
    Ffmpeg,
}

impl TagEngine {
    /// 表示名。
    pub fn label(self) -> &'static str {
        match self {
            Self::Lofty => "Lofty",
            Self::Ffmpeg => "ffmpeg",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_contains_11_formats() {
        assert_eq!(AudioFormat::ALL.len(), 11);
    }

    #[test]
    fn from_extension_round_trips_all() {
        for format in AudioFormat::ALL {
            // 代表拡張子（ドット付き）から復元できる
            assert_eq!(
                AudioFormat::from_extension(format.primary_extension()),
                Some(format)
            );
            // 大文字・ドット無しでも判定できる
            let upper = format.id().to_ascii_uppercase();
            assert_eq!(AudioFormat::from_extension(&upper), Some(format));
        }
    }

    #[test]
    fn from_extension_unknown_is_none() {
        assert_eq!(AudioFormat::from_extension("txt"), None);
        assert_eq!(AudioFormat::from_extension(""), None);
    }

    #[test]
    fn engine_mapping_is_correct() {
        assert_eq!(AudioFormat::WebM.engine(), TagEngine::Ffmpeg);
        assert_eq!(AudioFormat::Mp3.engine(), TagEngine::Lofty);
        assert_eq!(AudioFormat::Opus.engine(), TagEngine::Lofty);
    }

    #[test]
    fn capabilities_spot_checks() {
        let mp3 = AudioFormat::Mp3.capabilities();
        assert_eq!(mp3.metadata, TagSupport::Full);
        assert_eq!(mp3.artwork, TagSupport::Full);
        assert_eq!(mp3.unsynced_lyrics, TagSupport::Full);
        // 同期歌詞は SYLT としてタグ埋め込みするため Full
        assert_eq!(mp3.synced_lyrics, TagSupport::Full);

        // WebM は読取中心でタグ書込不可。歌詞は非同期・同期とも埋め込み不可
        let webm = AudioFormat::WebM.capabilities();
        assert_eq!(webm.unsynced_lyrics, TagSupport::Unsupported);
        assert_eq!(webm.synced_lyrics, TagSupport::Unsupported);
    }
}
