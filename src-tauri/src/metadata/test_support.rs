//! テスト用の音声フィクスチャ生成ヘルパ（write.rs / read.rs の回帰テスト共通）。
//!
//! lofty 0.24 はコンテナ自体を生成できず、OGG Vorbis 等の手組みバイトも
//! コーデックの setup ヘッダが複雑で非現実的なため、ffmpeg で一度だけ生成した
//! 極小ファイル（無音 0.05 秒・`-bitexact`）を同梱し `include_bytes!` で読み込む。
//! 各フィクスチャはタグを持たない素のファイルで、テスト側がタグを書いて往復を検証する。

use std::io::Write;

use tempfile::{Builder, TempPath};

// 同梱フィクスチャ（無音・極小）。実体は同ディレクトリの fixtures/ に置く。
const FLAC: &[u8] = include_bytes!("fixtures/flac.flac");
const OGG: &[u8] = include_bytes!("fixtures/ogg.ogg");
const OPUS: &[u8] = include_bytes!("fixtures/opus.opus");
const MP3: &[u8] = include_bytes!("fixtures/mp3.mp3");
const M4A: &[u8] = include_bytes!("fixtures/m4a.m4a");
/// アートワーク埋め込み用の極小 PNG（2x2）。
const COVER_PNG: &[u8] = include_bytes!("fixtures/cover.png");

/// バイト列を指定拡張子の一時ファイルへ書き出し、書込ハンドルを閉じて `TempPath` を返す。
/// 読み取り前にハンドルを閉じることで Windows の共有違反を避ける（既存テストと同方針）。
fn temp_with(bytes: &[u8], suffix: &str) -> TempPath {
    let mut file = Builder::new()
        .suffix(suffix)
        .tempfile()
        .expect("一時ファイルの作成に失敗");
    file.write_all(bytes).expect("フィクスチャの書き込みに失敗");
    file.into_temp_path()
}

pub(crate) fn flac_temp() -> TempPath {
    temp_with(FLAC, ".flac")
}

pub(crate) fn ogg_temp() -> TempPath {
    temp_with(OGG, ".ogg")
}

/// `.oga` 専用フィクスチャは持たず、Ogg Vorbis のバイトを `.oga` 拡張で書き出す。
/// lofty は `.oga` 拡張を知らないため、これにより read.rs/write.rs の `guess_file_type`
/// フォールバック経路（bug 6）を実際に通すテストになる。
pub(crate) fn oga_temp() -> TempPath {
    temp_with(OGG, ".oga")
}

pub(crate) fn opus_temp() -> TempPath {
    temp_with(OPUS, ".opus")
}

pub(crate) fn mp3_temp() -> TempPath {
    temp_with(MP3, ".mp3")
}

pub(crate) fn m4a_temp() -> TempPath {
    temp_with(M4A, ".m4a")
}

/// アートワーク用の極小 PNG を一時ファイルに書き出す（`set_track_artwork` の入力に使う）。
pub(crate) fn cover_png_temp() -> TempPath {
    temp_with(COVER_PNG, ".png")
}
