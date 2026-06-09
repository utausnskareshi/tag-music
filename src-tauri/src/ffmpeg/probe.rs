//! ffprobe を用いた WebM のメタデータ読み取りと、ffmpeg によるアートワーク抽出。

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::Deserialize;

use crate::ffmpeg::locate::FfmpegTools;
use crate::ffmpeg::output_with_timeout;
use crate::metadata::format::AudioFormat;
use crate::metadata::model::{AudioProperties, TagFields, TrackMetadata};
use crate::metadata::read::{
    file_name_of, parse_first_number, parse_leading_year, parse_total_after_slash, MetadataError,
};

/// ffprobe の JSON 出力。
#[derive(Debug, Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    streams: Vec<FfStream>,
    format: Option<FfFormat>,
}

#[derive(Debug, Deserialize)]
struct FfStream {
    index: Option<u32>,
    codec_type: Option<String>,
    sample_rate: Option<String>,
    channels: Option<u8>,
    bit_rate: Option<String>,
    #[serde(default)]
    disposition: HashMap<String, i64>,
    #[serde(default)]
    tags: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct FfFormat {
    duration: Option<String>,
    bit_rate: Option<String>,
    #[serde(default)]
    tags: HashMap<String, String>,
}

/// ffprobe を実行して JSON 出力をパースする（タイムアウト・入力パス安全化付き）。
fn run_ffprobe(path: &Path, tools: &FfmpegTools) -> Result<FfprobeOutput, MetadataError> {
    let mut command = Command::new(&tools.ffprobe);
    // `-v error` で異常時のみ stderr に出す。入力は `-i` 明示で `-` 始まりパスの誤認を防ぐ。
    command.args([
        "-v",
        "error",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
        "-i",
    ]);
    command.arg(path);
    let output = output_with_timeout(&mut command, Duration::from_secs(60))
        .map_err(|e| MetadataError::Parse(format!("ffprobe の実行に失敗: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim();
        return Err(MetadataError::Parse(if detail.is_empty() {
            "ffprobe がエラーを返しました".to_string()
        } else {
            format!("ffprobe がエラーを返しました: {detail}")
        }));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|e| MetadataError::Parse(format!("ffprobe 出力の解析に失敗: {e}")))
}

/// ffprobe で WebM のメタデータ・プロパティを読み取る。
pub fn probe_track(
    path: &Path,
    format: AudioFormat,
    tools: &FfmpegTools,
) -> Result<TrackMetadata, MetadataError> {
    let probe = run_ffprobe(path, tools)?;

    // タグはフォーマット側を基本に、ストリーム側で補完（キーは小文字化して大小無視）
    let mut tag_map: HashMap<String, String> = HashMap::new();
    if let Some(fmt) = &probe.format {
        for (k, v) in &fmt.tags {
            tag_map.insert(k.to_ascii_lowercase(), v.clone());
        }
    }
    for stream in &probe.streams {
        for (k, v) in &stream.tags {
            tag_map
                .entry(k.to_ascii_lowercase())
                .or_insert_with(|| v.clone());
        }
    }
    let get = |keys: &[&str]| -> Option<String> {
        keys.iter()
            .filter_map(|k| tag_map.get(*k))
            .find(|v| !v.is_empty())
            .cloned()
    };

    let audio = probe
        .streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("audio"));
    // extract_artwork は attached_pic ストリームしか取り出せない。Matroska の attachment
    // (フォント・字幕・任意バイナリも同じ codec_type=attachment になる)を「あり」と数えると、
    // 抽出できない/画像でない実体に対してバッジだけ「アートワークあり」になる偽陽性が出る。
    // バッジと抽出可否を一致させるため、判定を extract_artwork 側と揃える。
    let has_artwork = probe
        .streams
        .iter()
        .any(|s| s.disposition.get("attached_pic").copied().unwrap_or(0) == 1);

    let duration_secs = probe
        .format
        .as_ref()
        .and_then(|f| f.duration.as_deref())
        .and_then(|d| d.parse::<f64>().ok())
        .map(|d| d.max(0.0) as u64)
        .unwrap_or(0);
    let bitrate_kbps = probe
        .format
        .as_ref()
        .and_then(|f| f.bit_rate.as_deref())
        .or_else(|| audio.and_then(|a| a.bit_rate.as_deref()))
        .and_then(|b| b.parse::<u64>().ok())
        .map(|b| (b / 1000) as u32);
    let sample_rate_hz = audio
        .and_then(|a| a.sample_rate.as_deref())
        .and_then(|s| s.parse::<u32>().ok());
    let channels = audio.and_then(|a| a.channels);

    let tags = TagFields {
        title: get(&["title"]),
        artist: get(&["artist"]),
        album: get(&["album"]),
        album_artist: get(&["album_artist", "albumartist", "album artist"]),
        track_number: get(&["track", "tracknumber"])
            .as_deref()
            .and_then(parse_first_number),
        // 専用キー優先。無ければ結合形 "3/12" の総数側を補完する（Matroska は TOTAL_PARTS も使う）
        track_total: get(&["tracktotal", "totaltracks", "total_parts"])
            .as_deref()
            .and_then(parse_first_number)
            .or_else(|| {
                get(&["track", "tracknumber"])
                    .as_deref()
                    .and_then(parse_total_after_slash)
            }),
        disc_number: get(&["disc", "discnumber"])
            .as_deref()
            .and_then(parse_first_number),
        // disc も結合形 "1/2" の総数側を補完する（total_parts は track 用のため disc には足さない）
        disc_total: get(&["disctotal", "totaldiscs"])
            .as_deref()
            .and_then(parse_first_number)
            .or_else(|| {
                get(&["disc", "discnumber"])
                    .as_deref()
                    .and_then(parse_total_after_slash)
            }),
        genre: get(&["genre"]),
        year: get(&["date", "year", "date_released"])
            .as_deref()
            .and_then(parse_leading_year),
        composer: get(&["composer"]),
        comment: get(&["comment", "description"]),
    };
    // WebM は歌詞本文を読み出せず(read_embedded_lyrics は空を返す)、書き込みも不可(capabilities=Unsupported)。
    // タグに LYRICS 等があってもパネルでは本文を出せないため、バッジと実体を一致させ常に「歌詞なし」とする。
    let has_lyrics = false;
    let has_synced_lyrics = false;

    Ok(TrackMetadata {
        path: path.display().to_string(),
        file_name: file_name_of(path),
        format: format.id().to_string(),
        format_label: format.label().to_string(),
        engine: format.engine().label().to_string(),
        read_supported: true,
        tags,
        properties: AudioProperties {
            duration_secs,
            bitrate_kbps,
            sample_rate_hz,
            channels,
        },
        has_artwork,
        artwork_count: u32::from(has_artwork),
        has_lyrics,
        has_synced_lyrics,
    })
}

/// WebM のアートワーク（attached_pic ストリーム）を抽出し Data URL で返す（best-effort）。
pub fn extract_artwork(path: &Path, tools: &FfmpegTools) -> Result<Option<String>, MetadataError> {
    // 実映像トラックを丸ごとコピーしてメモリ膨張させないよう、添付画像(attached_pic)の
    // ストリーム index を ffprobe で特定し、そのストリームの静止画1枚だけを取り出す。
    let probe = run_ffprobe(path, tools)?;
    let Some(index) = probe
        .streams
        .iter()
        .find(|s| s.disposition.get("attached_pic").copied().unwrap_or(0) == 1)
        .and_then(|s| s.index)
    else {
        return Ok(None);
    };

    let mut command = Command::new(&tools.ffmpeg);
    command.args(["-v", "error", "-i"]);
    command.arg(path);
    command.args([
        "-map",
        &format!("0:{index}"),
        "-frames:v",
        "1",
        "-c",
        "copy",
        "-f",
        "image2pipe",
        "pipe:1",
    ]);
    let output = output_with_timeout(&mut command, Duration::from_secs(60))
        .map_err(|e| MetadataError::Parse(format!("ffmpeg の実行に失敗: {e}")))?;
    if !output.status.success() || output.stdout.is_empty() {
        return Ok(None);
    }
    // 添付画像は静止画1枚で通常は小さい。万一巨大なら異常としてメモリ保護のため捨てる。
    if output.stdout.len() > 30 * 1024 * 1024 {
        return Ok(None);
    }
    let mime = detect_image_mime(&output.stdout);
    let encoded = STANDARD.encode(&output.stdout);
    Ok(Some(format!("data:{mime};base64,{encoded}")))
}

/// 画像バイト列から MIME を推定する。
fn detect_image_mime(data: &[u8]) -> &'static str {
    if data.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        "image/png"
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        "image/jpeg"
    }
}
