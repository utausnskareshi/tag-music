//! 読み取ったトラックのメタデータを表すデータモデル（フロントエンドへ返す形）。

use serde::Serialize;

/// 1ファイル分の読み取り結果。
#[derive(Debug, Clone, Serialize)]
pub struct TrackMetadata {
    /// 絶対パス
    pub path: String,
    /// ファイル名（拡張子含む）
    pub file_name: String,
    /// フォーマット内部キー（例: "mp3"）
    pub format: String,
    /// 表示名（例: "MP3"）
    pub format_label: String,
    /// 処理エンジン名（"Lofty" / "ffmpeg"）
    pub engine: String,
    /// 現フェーズで読み取りに対応しているか（WebM 等は false）
    pub read_supported: bool,
    /// タグ項目
    pub tags: TagFields,
    /// 音声プロパティ
    pub properties: AudioProperties,
    /// アートワークを保持しているか
    pub has_artwork: bool,
    /// アートワーク枚数
    pub artwork_count: u32,
    /// 非同期歌詞を保持しているか
    pub has_lyrics: bool,
    /// 同期歌詞(LRC)を保持しているか
    pub has_synced_lyrics: bool,
}

/// 共通タグ項目。未設定は None。
#[derive(Debug, Clone, Default, Serialize)]
pub struct TagFields {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_number: Option<u32>,
    pub track_total: Option<u32>,
    pub disc_number: Option<u32>,
    pub disc_total: Option<u32>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub composer: Option<String>,
    pub comment: Option<String>,
}

/// 音声のプロパティ。
#[derive(Debug, Clone, Default, Serialize)]
pub struct AudioProperties {
    /// 再生時間（秒）
    pub duration_secs: u64,
    /// ビットレート（kbps）
    pub bitrate_kbps: Option<u32>,
    /// サンプルレート（Hz）
    pub sample_rate_hz: Option<u32>,
    /// チャンネル数
    pub channels: Option<u8>,
}

/// 埋め込み済み歌詞（歌詞パネルでオンデマンド取得して表示・差分比較に使う）。
#[derive(Debug, Clone, Default, Serialize)]
pub struct EmbeddedLyrics {
    /// 非同期歌詞（時間情報なし。USLT / ©lyr / UNSYNCEDLYRICS）
    pub plain: Option<String>,
    /// 同期歌詞 LRC（時間情報あり。SYLT / フリーフォーム / SYNCEDLYRICS）
    pub synced: Option<String>,
    /// 非同期歌詞に時間タグが混入しているか（他ツールが LRC を非同期欄へ入れた場合の警告用）
    pub plain_has_timestamps: bool,
}
