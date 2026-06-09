//! 音楽ファイルのメタデータ読み書きエンジン。
//!
//! Phase 1 以降で Lofty を用いた読み書きを実装する。
//! WebM のみ Lofty 非対応のため ffmpeg サイドカーで扱う（Phase 2）。

pub mod format;
pub mod model;
pub mod read;
pub mod write;

/// テスト用の音声フィクスチャ生成ヘルパ（read/write の回帰テストで共用）。
#[cfg(test)]
pub(crate) mod test_support;
