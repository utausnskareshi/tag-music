//! 音楽ファイルのタグ読み取り・フォルダ走査・アートワーク抽出。
//!
//! Lofty 対応10形式はここで直接読み取り、WebM のみ ffmpeg に委譲する。

use std::borrow::Cow;
use std::path::Path;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use lofty::aac::AacFile;
use lofty::config::ParseOptions;
use lofty::file::{AudioFile, TaggedFile, TaggedFileExt};
use lofty::flac::FlacFile;
use lofty::id3::v2::{Frame, FrameFlags, FrameId, Id3v2Tag, SynchronizedTextFrame};
use lofty::iff::wav::WavFile;
use lofty::mp4::{Atom, AtomData, AtomIdent, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::ogg::{OpusFile, VorbisComments, VorbisFile};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag};
use thiserror::Error;
use walkdir::WalkDir;

use crate::ffmpeg::locate::FfmpegTools;
use crate::metadata::format::{AudioFormat, TagEngine};
use crate::metadata::model::{AudioProperties, EmbeddedLyrics, TagFields, TrackMetadata};

/// メタデータ読み取りに関するエラー。
#[derive(Debug, Error)]
pub enum MetadataError {
    #[error("ファイルまたはフォルダが見つかりません: {0}")]
    NotFound(String),
    #[error("未対応の拡張子です: {0}")]
    UnsupportedExtension(String),
    #[error("タグの解析に失敗しました: {0}")]
    Parse(String),
}

/// パスの拡張子から対応フォーマットを判定する。
fn detect_format(path: &Path) -> Option<AudioFormat> {
    path.extension()
        .and_then(|e| e.to_str())
        .and_then(AudioFormat::from_extension)
}

/// lofty でファイルを読む。拡張子で形式が判定できない(.oga 等、lofty が拡張子を知らない)場合は
/// 内容(マジックバイト)から推定してから読む。これが無いと .oga が UnknownFormat で全滅する。
fn read_tagged(path: &Path) -> Result<TaggedFile, MetadataError> {
    let mut probe = Probe::open(path).map_err(|e| MetadataError::Parse(e.to_string()))?;
    if probe.file_type().is_none() {
        probe = probe
            .guess_file_type()
            .map_err(|e| MetadataError::Parse(e.to_string()))?;
    }
    probe
        .read()
        .map_err(|e| MetadataError::Parse(e.to_string()))
}

/// `.oga`(AudioFormat::Oga) の実際の中身を内容から判定して実フォーマットへ解決する。
/// `.oga` は Ogg Vorbis / Opus / FLAC-in-Ogg を内包し得るため、形式別経路(歌詞読取・書込・
/// 同期歌詞退避など、拡張子由来の AudioFormat で LoftyFile 型を固定する経路)で正しい型を
/// 選べるよう、Oga を Ogg(Vorbis)/Opus/Flac のいずれかへ解決する。Oga 以外はそのまま返す。
pub(crate) fn resolve_oga_format(path: &Path, format: AudioFormat) -> AudioFormat {
    use lofty::file::FileType;
    if format != AudioFormat::Oga {
        return format;
    }
    let guessed = Probe::open(path)
        .ok()
        .and_then(|p| p.guess_file_type().ok())
        .and_then(|p| p.file_type());
    match guessed {
        Some(FileType::Opus) => AudioFormat::Opus,
        Some(FileType::Flac) => AudioFormat::Flac,
        // Vorbis または判定不能は Ogg(Vorbis) として扱う。
        // 注: Speex-in-Ogg もここに落ちる。Speex は廃れた音声コーデックで音楽用途では実質想定外のため
        // 専用対応はせず、VorbisFile 経路で歌詞読取・書込が安全に失敗する（原本は無傷）に留める。
        _ => AudioFormat::Ogg,
    }
}

/// 画像バイト列の先頭シグネチャから MIME を推定する（MP4 covr の implicit 型など MIME 欠落時用）。
fn sniff_image_mime(data: &[u8]) -> &'static str {
    if data.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        "image/png"
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if data.starts_with(b"GIF8") {
        "image/gif"
    } else if data.starts_with(&[0x42, 0x4D]) {
        "image/bmp"
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        // ffmpeg 経路(probe.rs の detect_image_mime)と WebP 判定を揃える
        "image/webp"
    } else {
        "image/jpeg"
    }
}

/// 対応フォーマットのファイルか判定する。
pub fn is_supported(path: &Path) -> bool {
    detect_format(path).is_some()
}

/// このパスの読み取りに ffmpeg が必要か（= WebM か）。
pub fn needs_ffmpeg(path: &Path) -> bool {
    detect_format(path).is_some_and(|f| f.engine() == TagEngine::Ffmpeg)
}

/// パスからファイル名（拡張子含む）を取り出す。
pub(crate) fn file_name_of(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string()
}

/// 1ファイルのメタデータを読み取る。
///
/// WebM は Lofty 非対応のため、`ffmpeg` が利用可能なら ffprobe で読み取り、
/// 無ければ `read_supported = false` の最小情報を返す。
pub fn read_track(
    path: &Path,
    ffmpeg: Option<&FfmpegTools>,
) -> Result<TrackMetadata, MetadataError> {
    if !path.is_file() {
        return Err(MetadataError::NotFound(path.display().to_string()));
    }
    let format = detect_format(path)
        .ok_or_else(|| MetadataError::UnsupportedExtension(path.display().to_string()))?;

    if format.engine() == TagEngine::Ffmpeg {
        return match ffmpeg {
            Some(tools) => crate::ffmpeg::probe::probe_track(path, format, tools),
            None => Ok(unsupported_metadata(path, format)),
        };
    }

    // --- Lofty 経路（10形式）---
    let tagged = read_tagged(path)?;

    let props = tagged.properties();
    let properties = AudioProperties {
        duration_secs: props.duration().as_secs(),
        bitrate_kbps: props.overall_bitrate(),
        sample_rate_hz: props.sample_rate(),
        channels: props.channels(),
    };

    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let (tags, has_artwork, artwork_count) = match tag {
        Some(t) => {
            let count = t.pictures().len() as u32;
            (extract_tag_fields(t, format), count > 0, count)
        }
        None => (TagFields::default(), false, 0),
    };
    // 歌詞は形式別タグで非同期・同期を判定する（read_embedded_lyrics と判定を統一）
    let lyrics = read_embedded_lyrics(path).unwrap_or_default();

    Ok(TrackMetadata {
        path: path.display().to_string(),
        file_name: file_name_of(path),
        format: format.id().to_string(),
        format_label: format.label().to_string(),
        engine: format.engine().label().to_string(),
        read_supported: true,
        tags,
        properties,
        has_artwork,
        artwork_count,
        has_lyrics: lyrics.plain.is_some(),
        has_synced_lyrics: lyrics.synced.is_some(),
    })
}

/// 読み取り未対応（WebM かつ ffmpeg 未導入）時の最小メタデータ。
fn unsupported_metadata(path: &Path, format: AudioFormat) -> TrackMetadata {
    TrackMetadata {
        path: path.display().to_string(),
        file_name: file_name_of(path),
        format: format.id().to_string(),
        format_label: format.label().to_string(),
        engine: format.engine().label().to_string(),
        read_supported: false,
        tags: TagFields::default(),
        properties: AudioProperties::default(),
        has_artwork: false,
        artwork_count: 0,
        has_lyrics: false,
        has_synced_lyrics: false,
    }
}

/// Lofty の Tag から共通項目を抽出する。
fn extract_tag_fields(tag: &Tag, format: AudioFormat) -> TagFields {
    TagFields {
        title: tag.title().map(|c| c.to_string()),
        artist: tag.artist().map(|c| c.to_string()),
        album: tag.album().map(|c| c.to_string()),
        album_artist: tag.get_string(ItemKey::AlbumArtist).map(str::to_string),
        track_number: tag.track(),
        track_total: tag.track_total(),
        disc_number: tag.disk(),
        disc_total: tag.disk_total(),
        genre: tag.genre().map(|c| c.to_string()),
        year: read_year(tag),
        composer: tag.get_string(ItemKey::Composer).map(str::to_string),
        comment: read_comment(tag, format),
    }
}

/// コメントを読み取る。
///
/// ID3v2(MP3/AAC/WAV) では COMM フレームの description サブフィールドが空のもの
/// （= 通常のユーザーコメント）だけを採用する。iTunNORM 等の機械用 COMM は
/// description 付き（"iTunNORM" 等）のため、これを誤ってユーザーコメントとして読まない。
/// lofty の汎用 Tag::comment() は description を問わず先頭の Comment 項目を返すため、
/// ここで明示的にフィルタする（lofty 自身の Id3v2Tag::comment() と同じ「空 description 優先」挙動）。
///
/// それ以外の形式（MP4/Vorbis 等）は iTunNORM が別アトム/別キーで COMM に混ざらないため、
/// 従来どおり汎用 Tag::comment() を使う。
/// いずれも COMMENT が無ければ DESCRIPTION も見る（Vorbis の DESCRIPTION や WebM(ffmpeg)経路と挙動を揃える）。
fn read_comment(tag: &Tag, format: AudioFormat) -> Option<String> {
    let comment = if format.uses_id3v2() {
        tag.get_items(ItemKey::Comment)
            .find(|item| item.description().is_empty())
            .and_then(|item| item.value().text())
            .map(str::to_string)
    } else {
        tag.comment().map(|c| c.to_string())
    };
    comment.or_else(|| tag.get_string(ItemKey::Description).map(str::to_string))
}

/// 年を読み取る。RecordingDate（正準）→ Year の順に先頭の連続4桁を年として取り出す。
/// 書き込みは RecordingDate に統一しているため、こちらを優先する。
fn read_year(tag: &Tag) -> Option<u32> {
    [ItemKey::RecordingDate, ItemKey::Year]
        .into_iter()
        .filter_map(|key| tag.get_string(key))
        .find_map(parse_leading_year)
}

/// 文字列の先頭付近にある連続4桁を年として解釈する。
/// "2021"・"2021-05-03"・"May 2021" などに対応。
pub(crate) fn parse_leading_year(value: &str) -> Option<u32> {
    let digits: String = value
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take(4)
        .collect();
    if digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()) {
        digits.parse().ok()
    } else {
        None
    }
}

/// 文字列の先頭の数字列を整数として取り出す（"3/12" → 3 など）。
pub(crate) fn parse_first_number(value: &str) -> Option<u32> {
    let digits: String = value
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// "3/12" のスラッシュ以降（総数）を整数として取り出す。スラッシュが無ければ None。
/// ffmpeg/Matroska が track="3/12" の結合形で総数を返す場合の補完に使う。
pub(crate) fn parse_total_after_slash(value: &str) -> Option<u32> {
    value
        .split_once('/')
        .and_then(|(_, total)| parse_first_number(total))
}

/// フォルダ内の対応音楽ファイルのパス一覧を返す。
pub fn scan_folder(folder: &Path, recursive: bool) -> Result<Vec<String>, MetadataError> {
    if !folder.is_dir() {
        return Err(MetadataError::NotFound(folder.display().to_string()));
    }
    let max_depth = if recursive { usize::MAX } else { 1 };
    let mut files = Vec::new();
    for entry in WalkDir::new(folder)
        .max_depth(max_depth)
        .into_iter()
        .filter_map(Result::ok)
    {
        if entry.file_type().is_file() && detect_format(entry.path()).is_some() {
            files.push(entry.path().display().to_string());
        }
    }
    files.sort();
    Ok(files)
}

/// 指定インデックスのアートワークを Data URL で返す。無ければ None。
pub fn artwork_data_url(
    path: &Path,
    index: usize,
    ffmpeg: Option<&FfmpegTools>,
) -> Result<Option<String>, MetadataError> {
    let format = detect_format(path)
        .ok_or_else(|| MetadataError::UnsupportedExtension(path.display().to_string()))?;

    if format.engine() == TagEngine::Ffmpeg {
        return match ffmpeg {
            Some(tools) => crate::ffmpeg::probe::extract_artwork(path, tools),
            None => Ok(None),
        };
    }

    let tagged = read_tagged(path)?;
    let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) else {
        return Ok(None);
    };
    let Some(pic) = tag.pictures().get(index) else {
        return Ok(None);
    };
    // MP4 covr の implicit 型などで MIME が欠落している場合は実体バイトから推定する
    let mime = pic
        .mime_type()
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| sniff_image_mime(pic.data()).to_string());
    let encoded = STANDARD.encode(pic.data());
    Ok(Some(format!("data:{mime};base64,{encoded}")))
}

/// ID3v2 を持つ形式別ファイル（MP3/AAC/WAV）から歌詞を読むマクロ。
macro_rules! read_id3v2_lyrics {
    ($ty:ty, $path:expr) => {{
        let mut reader =
            std::fs::File::open($path).map_err(|e| MetadataError::Parse(e.to_string()))?;
        // 歌詞抽出のみなので音声プロパティの再解析を省く（一覧読込時の二重パース負荷を軽減）
        let f = <$ty>::read_from(&mut reader, ParseOptions::new().read_properties(false))
            .map_err(|e| MetadataError::Parse(e.to_string()))?;
        match f.id3v2() {
            Some(tag) => extract_id3v2_lyrics(tag),
            None => EmbeddedLyrics::default(),
        }
    }};
}

/// Vorbis Comments が任意（FLAC）な形式別ファイルから歌詞を読むマクロ。
macro_rules! read_vorbis_lyrics_opt {
    ($ty:ty, $path:expr) => {{
        let mut reader =
            std::fs::File::open($path).map_err(|e| MetadataError::Parse(e.to_string()))?;
        // 歌詞抽出のみなので音声プロパティの再解析を省く（一覧読込時の二重パース負荷を軽減）
        let f = <$ty>::read_from(&mut reader, ParseOptions::new().read_properties(false))
            .map_err(|e| MetadataError::Parse(e.to_string()))?;
        match f.vorbis_comments() {
            Some(vc) => extract_vorbis_lyrics(vc),
            None => EmbeddedLyrics::default(),
        }
    }};
}

/// Vorbis Comments を必ず持つ（OGG/OGA/Opus）形式別ファイルから歌詞を読むマクロ。
macro_rules! read_vorbis_lyrics_direct {
    ($ty:ty, $path:expr) => {{
        let mut reader =
            std::fs::File::open($path).map_err(|e| MetadataError::Parse(e.to_string()))?;
        // 歌詞抽出のみなので音声プロパティの再解析を省く（一覧読込時の二重パース負荷を軽減）
        let f = <$ty>::read_from(&mut reader, ParseOptions::new().read_properties(false))
            .map_err(|e| MetadataError::Parse(e.to_string()))?;
        extract_vorbis_lyrics(f.vorbis_comments())
    }};
}

/// 既存ファイルに埋め込まれた歌詞（非同期・同期）を読み取る。
///
/// 歌詞パネル表示時にオンデマンドで呼ぶ（一覧読込では本文を持たず軽量に保つ）。
/// 形式別タグから直接読むため、SYLT（バイナリ）や SYNCEDLYRICS（任意キー）も復元できる。
pub fn read_embedded_lyrics(path: &Path) -> Result<EmbeddedLyrics, MetadataError> {
    if !path.is_file() {
        return Err(MetadataError::NotFound(path.display().to_string()));
    }
    let format = detect_format(path)
        .ok_or_else(|| MetadataError::UnsupportedExtension(path.display().to_string()))?;
    // .oga は中身(Vorbis/Opus/FLAC)を内容判定して実形式へ解決する（VorbisFile 固定だと Opus 等で失敗）
    let format = resolve_oga_format(path, format);

    use AudioFormat::{Aac, Flac, M4a, M4b, Mp3, Mp4, Oga, Ogg, Opus, Wav, WebM};
    let lyrics = match format {
        Mp3 => read_id3v2_lyrics!(MpegFile, path),
        Aac => read_id3v2_lyrics!(AacFile, path),
        Wav => read_id3v2_lyrics!(WavFile, path),
        Flac => read_vorbis_lyrics_opt!(FlacFile, path),
        Ogg | Oga => read_vorbis_lyrics_direct!(VorbisFile, path),
        Opus => read_vorbis_lyrics_direct!(OpusFile, path),
        M4a | M4b | Mp4 => read_mp4_lyrics(path)?,
        // WebM は歌詞タグ非対応
        WebM => EmbeddedLyrics::default(),
    };
    Ok(lyrics)
}

/// ID3v2 から USLT(非同期)・SYLT(同期) を取り出す。
fn extract_id3v2_lyrics(tag: &Id3v2Tag) -> EmbeddedLyrics {
    let plain = tag
        .get(&FrameId::Valid(Cow::Borrowed("USLT")))
        .and_then(|f| match f {
            Frame::UnsynchronizedText(u) => Some(u.content.to_string()),
            _ => None,
        });
    let synced = tag
        .get(&FrameId::Valid(Cow::Borrowed("SYLT")))
        .and_then(|f| match f {
            Frame::Binary(b) => {
                SynchronizedTextFrame::parse(b.data.as_ref(), FrameFlags::default())
                    .ok()
                    .map(|s| {
                        // SYLT は各セグメント先頭に改行(行区切り 0x0A)を置く慣習がある(他タガー由来)。
                        // format_lrc に渡す前に前後の改行を除去し、本文が空行扱いにならないよう正規化する。
                        let cleaned: Vec<(u32, String)> = s
                            .content
                            .iter()
                            .map(|(t, txt)| {
                                (*t, txt.trim_matches(|c| c == '\n' || c == '\r').to_string())
                            })
                            .collect();
                        crate::lyrics::text::format_lrc(&cleaned)
                    })
            }
            _ => None,
        });
    finalize_lyrics(plain, synced)
}

/// Vorbis Comments から UNSYNCEDLYRICS/SYNCEDLYRICS/LYRICS を取り出す。
fn extract_vorbis_lyrics(vc: &VorbisComments) -> EmbeddedLyrics {
    let unsynced = vc.get("UNSYNCEDLYRICS").map(str::to_string);
    let synced = vc.get("SYNCEDLYRICS").map(str::to_string);
    let lyrics = vc.get("LYRICS").map(str::to_string);
    resolve_lyrics(unsynced, synced, lyrics)
}

/// MP4 から ©lyr(非同期)・フリーフォーム SYNCEDLYRICS(同期) を取り出す。
fn read_mp4_lyrics(path: &Path) -> Result<EmbeddedLyrics, MetadataError> {
    let mut reader = std::fs::File::open(path).map_err(|e| MetadataError::Parse(e.to_string()))?;
    // 歌詞抽出のみなので音声プロパティの再解析を省く（一覧読込時の二重パース負荷を軽減）
    let f = Mp4File::read_from(&mut reader, ParseOptions::new().read_properties(false))
        .map_err(|e| MetadataError::Parse(e.to_string()))?;
    let Some(ilst) = f.ilst() else {
        return Ok(EmbeddedLyrics::default());
    };
    let plain = ilst
        .get(&AtomIdent::Fourcc(*b"\xa9lyr"))
        .and_then(atom_utf8);
    let synced = ilst
        .get(&AtomIdent::Freeform {
            mean: Cow::Borrowed("com.apple.iTunes"),
            name: Cow::Borrowed("SYNCEDLYRICS"),
        })
        .and_then(atom_utf8);
    Ok(finalize_lyrics(plain, synced))
}

/// MP4 アトムから最初の UTF-8 文字列を取り出す。
fn atom_utf8(atom: &Atom) -> Option<String> {
    atom.data().find_map(|d| match d {
        AtomData::UTF8(s) => Some(s.clone()),
        _ => None,
    })
}

/// LYRICS キーの曖昧さ（時間タグ有=同期 / 無=非同期）を解決して確定する。
fn resolve_lyrics(
    unsynced: Option<String>,
    synced: Option<String>,
    lyrics: Option<String>,
) -> EmbeddedLyrics {
    let (lyrics_synced, lyrics_plain) = match lyrics {
        Some(text) if crate::lyrics::text::has_timestamps(&text) => (Some(text), None),
        Some(text) => (None, Some(text)),
        None => (None, None),
    };
    finalize_lyrics(unsynced.or(lyrics_plain), synced.or(lyrics_synced))
}

/// 非同期・同期を EmbeddedLyrics にまとめ、非同期への時間混入を検知する。
fn finalize_lyrics(plain: Option<String>, synced: Option<String>) -> EmbeddedLyrics {
    let plain_has_timestamps = plain
        .as_deref()
        .map(crate::lyrics::text::has_timestamps)
        .unwrap_or(false);
    EmbeddedLyrics {
        plain,
        synced,
        plain_has_timestamps,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::Path;

    use super::*;

    #[test]
    fn parse_leading_year_handles_common_formats() {
        assert_eq!(parse_leading_year("2021"), Some(2021));
        assert_eq!(parse_leading_year("2021-05-03"), Some(2021));
        assert_eq!(parse_leading_year("May 2021"), Some(2021));
        assert_eq!(parse_leading_year("99"), None);
        assert_eq!(parse_leading_year("20x1"), None);
        assert_eq!(parse_leading_year(""), None);
    }

    #[test]
    fn parse_first_number_handles_slash_form() {
        assert_eq!(parse_first_number("3"), Some(3));
        assert_eq!(parse_first_number("3/12"), Some(3));
        assert_eq!(parse_first_number("07"), Some(7));
        assert_eq!(parse_first_number("none"), None);
        assert_eq!(parse_first_number(""), None);
    }

    #[test]
    fn parse_total_after_slash_extracts_denominator() {
        assert_eq!(parse_total_after_slash("3/12"), Some(12));
        assert_eq!(parse_total_after_slash("1/2"), Some(2));
        assert_eq!(parse_total_after_slash("07/20"), Some(20));
        // スラッシュ無し・分母なしは None
        assert_eq!(parse_total_after_slash("5"), None);
        assert_eq!(parse_total_after_slash("3/"), None);
        assert_eq!(parse_total_after_slash(""), None);
    }

    #[test]
    fn supported_and_needs_ffmpeg_by_extension() {
        assert!(is_supported(Path::new("song.mp3")));
        assert!(is_supported(Path::new("SONG.FLAC")));
        assert!(!is_supported(Path::new("note.txt")));
        assert!(needs_ffmpeg(Path::new("clip.webm")));
        assert!(!needs_ffmpeg(Path::new("song.mp3")));
        assert!(!needs_ffmpeg(Path::new("note.txt")));
    }

    #[test]
    fn read_track_reports_missing_file() {
        let err = read_track(Path::new("Z:/does/not/exist.mp3"), None).unwrap_err();
        assert!(matches!(err, MetadataError::NotFound(_)));
    }

    #[test]
    fn webm_without_ffmpeg_returns_unsupported() {
        // 内容は問わない（ffmpeg=None 経路はファイル内容を読まない）
        let file = tempfile::Builder::new().suffix(".webm").tempfile().unwrap();
        let path = file.into_temp_path();
        let md = read_track(&path, None).expect("最小情報は返るはず");
        assert!(!md.read_supported);
        assert_eq!(md.format, "webm");
        assert_eq!(md.engine, "ffmpeg");
    }

    #[test]
    fn reads_minimal_wav() {
        let mut file = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
        file.write_all(&minimal_wav()).unwrap();
        // 読み取り前に書き込みハンドルを閉じる（Windows の共有違反回避）
        let path = file.into_temp_path();
        let md = read_track(&path, None).expect("WAV を読み取れるはず");
        assert!(md.read_supported);
        assert_eq!(md.format, "wav");
        assert_eq!(md.properties.sample_rate_hz, Some(8000));
        assert_eq!(md.properties.channels, Some(1));
    }

    /// iTunNORM 等の description 付き COMM だけを持つ ID3v2 を、ユーザーコメントとして
    /// 誤読しないことを保証する（空 description の COMM のみをコメントとして採用する）。
    #[test]
    fn id3v2_machine_comment_is_not_read_as_user_comment() {
        use lofty::config::WriteOptions;
        use lofty::id3::v2::CommentFrame;
        use lofty::tag::TagExt;
        use lofty::TextEncoding;

        let mut file = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
        file.write_all(&minimal_wav()).unwrap();
        let path = file.into_temp_path();

        // description="iTunNORM" の機械用 COMM のみ（ユーザーコメントなし）
        let mut id3 = Id3v2Tag::new();
        id3.insert(Frame::Comment(CommentFrame::new(
            TextEncoding::UTF8,
            *b"eng",
            "iTunNORM",
            " 00000123 00000456",
        )));
        id3.save_to_path(&path, WriteOptions::default()).unwrap();

        let md = read_track(&path, None).expect("読み取り成功");
        assert_eq!(
            md.tags.comment, None,
            "機械用 COMM(iTunNORM)をユーザーコメントとして誤読している"
        );
    }

    /// 空 description の COMM(ユーザーコメント)と iTunNORM が併存する場合、
    /// ユーザーコメントの方を読むことを保証する（先頭順に依存せず description で選ぶ）。
    #[test]
    fn id3v2_user_comment_preferred_over_machine_comment() {
        use lofty::config::WriteOptions;
        use lofty::id3::v2::CommentFrame;
        use lofty::tag::TagExt;
        use lofty::TextEncoding;

        let mut file = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
        file.write_all(&minimal_wav()).unwrap();
        let path = file.into_temp_path();

        let mut id3 = Id3v2Tag::new();
        // 機械用 COMM を先に入れて、先頭順に頼ると誤読する状況を作る
        id3.insert(Frame::Comment(CommentFrame::new(
            TextEncoding::UTF8,
            *b"eng",
            "iTunNORM",
            " 00000123 00000456",
        )));
        id3.insert(Frame::Comment(CommentFrame::new(
            TextEncoding::UTF8,
            *b"eng",
            String::new(),
            "real user comment",
        )));
        id3.save_to_path(&path, WriteOptions::default()).unwrap();

        let md = read_track(&path, None).expect("読み取り成功");
        assert_eq!(
            md.tags.comment.as_deref(),
            Some("real user comment"),
            "空 description のユーザーコメントを優先して読むべき"
        );
    }

    /// 同梱フィクスチャ（FLAC/OGG/OGA/Opus/MP3/M4A）を lofty が読み取れることを保証する。
    /// 書込テストの前提（フィクスチャが妥当）を独立に担保し、拡張子からの形式判定も確認する。
    /// `.oga` は lofty が拡張子を知らないため、read_tagged の guess_file_type フォールバックを通る（bug 6）。
    #[test]
    fn reads_all_bundled_fixtures() {
        use crate::metadata::test_support::{
            flac_temp, m4a_temp, mp3_temp, oga_temp, ogg_temp, opus_temp,
        };

        let fixtures = [
            ("flac", flac_temp()),
            ("ogg", ogg_temp()),
            ("oga", oga_temp()),
            ("opus", opus_temp()),
            ("mp3", mp3_temp()),
            ("m4a", m4a_temp()),
        ];
        for (id, path) in fixtures {
            let md = read_track(&path, None)
                .unwrap_or_else(|e| panic!("{id}: フィクスチャを読めない: {e}"));
            assert!(md.read_supported, "{id}: read_supported であるべき");
            assert_eq!(md.format, id, "{id}: 拡張子からの形式判定");
            // 無音でも音声プロパティ（サンプルレート）が取得できること
            assert!(
                md.properties.sample_rate_hz.is_some(),
                "{id}: サンプルレートが読めるべき"
            );
        }
    }

    /// テスト用の最小 PCM WAV（8kHz / モノラル / 16bit）を生成する。
    fn minimal_wav() -> Vec<u8> {
        let sample_rate: u32 = 8000;
        let channels: u16 = 1;
        let bits: u16 = 16;
        let data_len: u32 = 800;
        let byte_rate = sample_rate * u32::from(channels) * u32::from(bits) / 8;
        let block_align = channels * bits / 8;

        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + data_len).to_le_bytes());
        w.extend_from_slice(b"WAVE");
        w.extend_from_slice(b"fmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes()); // PCM
        w.extend_from_slice(&channels.to_le_bytes());
        w.extend_from_slice(&sample_rate.to_le_bytes());
        w.extend_from_slice(&byte_rate.to_le_bytes());
        w.extend_from_slice(&block_align.to_le_bytes());
        w.extend_from_slice(&bits.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&data_len.to_le_bytes());
        w.resize(w.len() + data_len as usize, 0u8);
        w
    }
}
