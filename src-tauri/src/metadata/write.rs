//! タグ・アートワーク・歌詞の書き込みエンジン（安全な原子的書込）。
//!
//! 安全性のため、原本を一時ファイルへコピーしてから一時ファイルにタグを適用し、
//! 最後にアトミックなリネームで原本を置き換える。途中で失敗しても原本は無傷。
//! WebM は Lofty 非対応のためタグ書込は未対応（明示エラー）。
//! 歌詞は非同期(USLT/©lyr/UNSYNCEDLYRICS)・同期(SYLT/SYNCEDLYRICS/フリーフォーム)を形式別タグへ埋め込む。

use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use lofty::aac::AacFile;
use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::flac::FlacFile;
use lofty::id3::v2::{
    BinaryFrame, Frame, FrameId, Id3v2Tag, SyncTextContentType, SynchronizedTextFrame,
    TimestampFormat, UnsynchronizedTextFrame,
};
use lofty::iff::wav::WavFile;
use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::ogg::{OpusFile, VorbisComments, VorbisFile};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, ItemValue, Tag, TagExt, TagItem};
use lofty::TextEncoding;
use thiserror::Error;

use crate::lyrics::text::parse_lrc;
use crate::metadata::format::{AudioFormat, TagEngine};
use crate::providers::MetadataCandidate;

/// 書き込みモード。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    /// 既存タグを上書きする
    Overwrite,
    /// 既存タグが空の項目だけ補完する
    SkipExisting,
}

/// 書き込み時のエラー。
#[derive(Debug, Error)]
pub enum WriteError {
    #[error("ファイルが見つかりません: {0}")]
    NotFound(String),
    #[error("未対応の拡張子です: {0}")]
    UnsupportedExtension(String),
    #[error("この形式は書き込みに対応していません: {0}")]
    UnsupportedFormat(String),
    #[error("タグ処理に失敗しました: {0}")]
    Tag(String),
    #[error("入出力エラー: {0}")]
    Io(String),
    #[error("アートワークの取得に失敗しました: {0}")]
    Artwork(String),
}

impl From<std::io::Error> for WriteError {
    fn from(e: std::io::Error) -> Self {
        WriteError::Io(e.to_string())
    }
}

fn detect(path: &Path) -> Option<AudioFormat> {
    path.extension()
        .and_then(|e| e.to_str())
        .and_then(AudioFormat::from_extension)
}

/// 一時ファイル名の連番（プロセス内で一意な temp 名を作るため）。
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// 一時ファイルのパス（同一ディレクトリ・同一拡張子・プロセス内で一意）。
/// 万一同一ファイルへ並行書込されても temp が衝突しないよう、PID と連番を付与する。
fn temp_path(path: &Path) -> PathBuf {
    let unique = format!(
        ".tagmusic-{}-{}.tmp",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::SeqCst)
    );
    let mut name = path
        .file_stem()
        .map(|s| s.to_os_string())
        .unwrap_or_default();
    name.push(unique);
    if let Some(ext) = path.extension() {
        name.push(".");
        name.push(ext);
    }
    path.with_file_name(name)
}

/// バックアップのパス（元ファイル名 + ".bak"）。
/// .bak は初回の書込時のみ作成し、以降の書込では上書きせず保持する（改変前の原本を守る）。
fn backup_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|s| s.to_os_string())
        .unwrap_or_default();
    name.push(".bak");
    path.with_file_name(name)
}

/// 空文字でない値だけを通す。
fn nonempty(value: Option<&str>) -> Option<&str> {
    value.filter(|v| !v.is_empty())
}

/// Vorbis Comments を使う形式か（FLAC/OGG/OGA/Opus）。
fn is_vorbis_format(format: AudioFormat) -> bool {
    use AudioFormat::{Flac, Oga, Ogg, Opus};
    matches!(format, Flac | Ogg | Oga | Opus)
}

/// MP4 コンテナ（ilst の covr アトム）を使う形式か（M4A/M4B/MP4）。
fn is_mp4_format(format: AudioFormat) -> bool {
    use AudioFormat::{M4a, M4b, Mp4};
    matches!(format, M4a | M4b | Mp4)
}

/// MP4 の covr アトムへ書き込めるアートワーク MIME か。
/// lofty 0.24 の MP4 ライターは Jpeg/Png/Gif/Bmp のみ対応し、それ以外（WebP 等）は
/// 書込時に FileEncodingError になるため、埋め込み前に弾く必要がある。
fn mp4_supports_artwork_mime(mime: &MimeType) -> bool {
    matches!(
        mime,
        MimeType::Jpeg | MimeType::Png | MimeType::Gif | MimeType::Bmp
    )
}

/// 安全な原子的書込の共通スケルトン。
///
/// 原本→一時ファイルへコピー → `modify` で主タグを編集 → 一時ファイルへ保存
/// →（任意でバックアップ）→ アトミックに原本を置換する。失敗時は原本を残す。
/// Vorbis 系（FLAC/OGG/OGA/Opus）では汎用 Tag 変換で脱落する同期歌詞(SYNCEDLYRICS)を、
/// 保存の前に退避し保存後に書き戻して保持する（脱落防止のため `safe_apply` 内で処理する）。
fn safe_apply<F>(path: &Path, backup: bool, modify: F) -> Result<(), WriteError>
where
    F: FnOnce(&mut Tag) -> Result<(), WriteError>,
{
    if !path.is_file() {
        return Err(WriteError::NotFound(path.display().to_string()));
    }
    let format =
        detect(path).ok_or_else(|| WriteError::UnsupportedExtension(path.display().to_string()))?;
    if format.engine() == TagEngine::Ffmpeg {
        return Err(WriteError::UnsupportedFormat(format.label().to_string()));
    }
    // .oga は中身(Vorbis/Opus/FLAC)で同期歌詞退避の LoftyFile 型が変わるため実形式へ解決する
    let format = crate::metadata::read::resolve_oga_format(path, format);

    let temp = temp_path(path);
    fs::copy(path, &temp)?;

    // Vorbis系(FLAC/OGG/OGA/Opus)では、汎用 Tag への変換時に ItemKey マッピングの無い
    // SYNCEDLYRICS(同期歌詞)が脱落する（lofty 0.24 の From<VorbisComments> for Tag は
    // 非マップキーを破棄し、ID3v2/MP4 のような companion 保持が無い）。
    // アプリ中核の同期歌詞を守るため、保存前に退避し保存後に書き戻す。
    let preserved_synced = if is_vorbis_format(format) {
        // 退避の読み取り失敗は安全側に倒す（temp を捨てて原本を残す）。
        // 失敗を None=「歌詞なし」と誤認すると保存で同期歌詞を失うため。
        match read_vorbis_synced_lyrics(&temp, format) {
            Ok(s) => s,
            Err(e) => {
                let _ = fs::remove_file(&temp);
                return Err(e);
            }
        }
    } else {
        None
    };

    let apply = || -> Result<(), WriteError> {
        // 拡張子で形式が判定できない(.oga 等、lofty が拡張子を知らない)場合は内容から推定する
        let mut probe = Probe::open(&temp).map_err(|e| WriteError::Tag(e.to_string()))?;
        if probe.file_type().is_none() {
            probe = probe
                .guess_file_type()
                .map_err(|e| WriteError::Tag(e.to_string()))?;
        }
        let tagged = probe.read().map_err(|e| WriteError::Tag(e.to_string()))?;
        let tag_type = tagged.primary_tag_type();
        // 読み取り(read_track)と同じ優先順位(primary→first)で既存タグを採用する。
        // 副タグ(RIFF INFO/ID3v1 等)にしか値が無いファイルでも、SkipExisting が
        // ユーザーに見えている値を保護できるようにするため。
        let source = tagged.primary_tag().or_else(|| tagged.first_tag());
        // 副タグを採用した場合は、その旧タグ型を控えておく（保存後に旧チャンクを除去するため）。
        let stale_tag_type = match source {
            Some(t) if t.tag_type() != tag_type => Some(t.tag_type()),
            _ => None,
        };
        let mut tag = source.cloned().unwrap_or_else(|| Tag::new(tag_type));
        // 副タグを採用した場合は主タグ型へ正規化する。
        if tag.tag_type() != tag_type {
            tag.re_map(tag_type);
        }
        modify(&mut tag)?;
        tag.save_to_path(&temp, WriteOptions::default())
            .map_err(|e| WriteError::Tag(e.to_string()))?;
        // 主タグへ正規化した場合、save では消えない旧副タグチャンク(RIFF INFO/ID3v1 等)を
        // 明示的に除去し、主タグ(新)と副タグ(旧)の併存・齟齬を防ぐ。
        if let Some(stale) = stale_tag_type {
            stale
                .remove_from_path(&temp)
                .map_err(|e| WriteError::Tag(e.to_string()))?;
        }
        Ok(())
    };
    if let Err(e) = apply() {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }

    // 退避した同期歌詞を書き戻す（汎用 Tag 経由で脱落した SYNCEDLYRICS を復元）。
    if let Some(synced) = preserved_synced {
        if let Err(e) = restore_vorbis_synced_lyrics(&temp, format, &synced) {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
    }

    if backup {
        // .bak は初回のみ作成し、以降は保持する。毎回上書きすると 2 回目以降の書込で
        // 「すでに改変済みのファイル」を .bak へコピーしてしまい、最も価値のある
        // 改変前の原本のバックアップが恒久的に失われるため、既存時はコピーしない。
        let bak = backup_path(path);
        if !bak.exists() {
            if let Err(e) = fs::copy(path, &bak) {
                let _ = fs::remove_file(&temp);
                return Err(WriteError::Io(format!("バックアップに失敗: {e}")));
            }
        }
    }

    if let Err(e) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(WriteError::Io(format!("ファイルの置換に失敗: {e}")));
    }
    Ok(())
}

/// 候補メタデータをファイルへ安全に書き込む。
pub fn write_track(
    path: &Path,
    candidate: &MetadataCandidate,
    mode: WriteMode,
    backup: bool,
) -> Result<(), WriteError> {
    let overwrite = mode == WriteMode::Overwrite;
    // track/disc 総数の書込可否は形式で異なる（Vorbis は番号と独立）。.oga は実形式へ解決して渡す。
    let format =
        detect(path).ok_or_else(|| WriteError::UnsupportedExtension(path.display().to_string()))?;
    let format = crate::metadata::read::resolve_oga_format(path, format);
    safe_apply(path, backup, |tag| {
        apply_candidate(tag, candidate, overwrite, format)
    })
}

/// 指定したタグ項目をファイルから削除する（インライン編集で「意図的に空」にした場合用）。
pub fn clear_track_fields(path: &Path, fields: &[String], backup: bool) -> Result<(), WriteError> {
    // 形式により番号/総数の格納方法が異なるため、clear_field へ形式を渡す（Vorbis は番号と総数が独立）。
    let format =
        detect(path).ok_or_else(|| WriteError::UnsupportedExtension(path.display().to_string()))?;
    safe_apply(path, backup, |tag| {
        for field in fields {
            clear_field(tag, field, format);
        }
        Ok(())
    })
}

/// タグから1項目を削除する。フィールド名はフロントの TagFields のキーに対応。
fn clear_field(tag: &mut Tag, field: &str, format: AudioFormat) {
    match field {
        "title" => {
            tag.remove_title();
        }
        "artist" => {
            tag.remove_artist();
        }
        "album" => {
            tag.remove_album();
        }
        "genre" => {
            tag.remove_genre();
        }
        "comment" => {
            if format.uses_id3v2() {
                // ID3v2 は空 description の COMM(=ユーザーコメント)のみ削除し、
                // iTunNORM 等の機械用 COMM(description 付き)は温存する。
                remove_id3v2_user_comment(tag);
            } else {
                tag.remove_comment();
            }
            // read_comment は COMMENT が無いとき DESCRIPTION をコメントとして読むため、
            // クリア対象も揃える。さもないと DESCRIPTION のみ持つ MP4/Vorbis では
            // コメントをクリアしても再読込で復活する（ID3v2 では Description は未マップで no-op）。
            tag.remove_key(ItemKey::Description);
        }
        "track_number" => {
            tag.remove_track();
            // ID3v2/MP4 は番号と総数が1フレーム(TRCK/trkn)のため、番号だけ消すと "0/総数" が残る。
            // それを防ぐため総数も併せて削除する。Vorbis は番号/総数が独立キーなので巻き添えにしない。
            if !is_vorbis_format(format) {
                tag.remove_key(ItemKey::TrackTotal);
            }
        }
        "track_total" => {
            tag.remove_track_total();
        }
        "disc_number" => {
            tag.remove_disk();
            // 同上（Vorbis 以外のみ総数を併せて削除して "0/総数" を防ぐ）
            if !is_vorbis_format(format) {
                tag.remove_key(ItemKey::DiscTotal);
            }
        }
        "disc_total" => {
            tag.remove_disk_total();
        }
        "album_artist" => {
            tag.remove_key(ItemKey::AlbumArtist);
        }
        "composer" => {
            tag.remove_key(ItemKey::Composer);
        }
        // 年は RecordingDate に統一しているが、旧 Year が残っている場合に備えて両方削除
        "year" => {
            tag.remove_key(ItemKey::RecordingDate);
            tag.remove_key(ItemKey::Year);
        }
        _ => {}
    }
}

/// ID3v2 に空 description の COMM(=ユーザーコメント)が存在するか。
/// skip モードで「ユーザーコメントが既にあるか」を正しく判定するために使う
/// （汎用 Tag::comment() は iTunNORM 等の description 付き COMM も「コメントあり」と誤判定するため）。
fn has_id3v2_user_comment(tag: &Tag) -> bool {
    tag.get_items(ItemKey::Comment)
        .any(|item| item.description().is_empty())
}

/// ID3v2 のユーザーコメント(空 description の COMM)だけを value で置換する。
/// iTunNORM 等の description 付き COMM は温存する。
/// 汎用 Tag::set_comment() は description を問わず全 Comment 項目を消すため、ここでは使わない。
/// （lofty の split/merge は COMM の description を TagItem に保持するため、汎用 Tag のまま
///   description 付き項目を残しておけば保存時に元の COMM へ復元される。）
fn set_id3v2_comment(tag: &mut Tag, value: &str) {
    remove_id3v2_user_comment(tag);
    // description は空のまま push する（= 通常のユーザーコメント COMM になる）
    tag.push(TagItem::new(
        ItemKey::Comment,
        ItemValue::Text(value.to_string()),
    ));
}

/// ID3v2 のユーザーコメント(空 description の COMM)だけを削除する。
/// description 付き COMM(iTunNORM 等)は残す。
fn remove_id3v2_user_comment(tag: &mut Tag) {
    tag.retain(|item| item.key() != ItemKey::Comment || !item.description().is_empty());
}

/// タグから全アートワークを削除する。
/// read 側の artwork_count は全 picture type を数えるため、削除も全 type を対象にして整合させる。
fn remove_all_pictures(tag: &mut Tag) {
    while tag.picture_count() > 0 {
        tag.remove_picture(0);
    }
}

/// ローカル画像ファイルをアートワーク（前面カバー）として埋め込む。
pub fn set_track_artwork(path: &Path, image_path: &Path, backup: bool) -> Result<(), WriteError> {
    let bytes = fs::read(image_path)
        .map_err(|e| WriteError::Artwork(format!("画像の読み取りに失敗: {e}")))?;
    if bytes.len() > 20 * 1024 * 1024 {
        return Err(WriteError::Artwork(
            "画像が大きすぎます（20MiB まで）".to_string(),
        ));
    }
    let mime = detect_mime(&bytes);
    // MP4(covr) は Jpeg/Png/Gif/Bmp のみ格納でき、WebP 等は lofty が書込時にエラーにする。
    // UI のファイル選択は jpg/png に限定済みだが、防御的に明確なメッセージで先に弾く。
    let format =
        detect(path).ok_or_else(|| WriteError::UnsupportedExtension(path.display().to_string()))?;
    if is_mp4_format(format) && !mp4_supports_artwork_mime(&mime) {
        return Err(WriteError::Artwork(
            "MP4 形式は JPEG / PNG / GIF / BMP のカバーのみ対応しています（WebP 等は使用できません）"
                .to_string(),
        ));
    }
    safe_apply(path, backup, move |tag| {
        // 前面カバー1枚に正規化するため、既存の全アートワークを消してから追加する
        remove_all_pictures(tag);
        let picture = Picture::unchecked(bytes)
            .pic_type(PictureType::CoverFront)
            .mime_type(mime)
            .build();
        tag.push_picture(picture);
        Ok(())
    })
}

/// アートワークを削除する（全 picture type）。
pub fn remove_track_artwork(path: &Path, backup: bool) -> Result<(), WriteError> {
    safe_apply(path, backup, |tag| {
        // CoverFront/Other に限らず全 picture を削除（read 側の artwork_count と整合させる）
        remove_all_pictures(tag);
        Ok(())
    })
}

/// 候補の各項目をタグへ反映する（モードに従う）。
fn apply_candidate(
    tag: &mut Tag,
    candidate: &MetadataCandidate,
    overwrite: bool,
    format: AudioFormat,
) -> Result<(), WriteError> {
    // --- テキスト系（Accessor セッター）---
    if let Some(v) = nonempty(candidate.title.as_deref()) {
        if overwrite || tag.title().is_none() {
            tag.set_title(v.to_string());
        }
    }
    if let Some(v) = nonempty(candidate.artist.as_deref()) {
        if overwrite || tag.artist().is_none() {
            tag.set_artist(v.to_string());
        }
    }
    if let Some(v) = nonempty(candidate.album.as_deref()) {
        if overwrite || tag.album().is_none() {
            tag.set_album(v.to_string());
        }
    }
    if let Some(v) = nonempty(candidate.genre.as_deref()) {
        if overwrite || tag.genre().is_none() {
            tag.set_genre(v.to_string());
        }
    }
    if let Some(v) = nonempty(candidate.comment.as_deref()) {
        if format.uses_id3v2() {
            // ID3v2 は空 description の COMM(=ユーザーコメント)だけを置換し、
            // iTunNORM 等の description 付き COMM を温存する。
            if overwrite || !has_id3v2_user_comment(tag) {
                set_id3v2_comment(tag, v);
            }
        } else {
            // read_comment は COMMENT 不在時に DESCRIPTION/desc をコメントとして読む。
            // skip 判定でも DESCRIPTION を「既存コメントあり」とみなして温存しないと、
            // DESCRIPTION のみ持つファイルへ skip 書込した際にユーザー可視コメントを上書きしてしまう。
            let has_comment =
                tag.comment().is_some() || tag.get_string(ItemKey::Description).is_some();
            if overwrite || !has_comment {
                tag.set_comment(v.to_string());
                // 上書き時は年(RecordingDate)と同様に正準キー(COMMENT/©cmt)へ一本化し、
                // read のフォールバック対象である旧 DESCRIPTION を残さない。
                if overwrite {
                    tag.remove_key(ItemKey::Description);
                }
            }
        }
    }

    // --- 数値系（Accessor セッター）---
    if let Some(n) = candidate.track_number {
        if overwrite || tag.track().is_none() {
            tag.set_track(n);
        }
    }
    if let Some(n) = candidate.track_total {
        // ID3v2/MP4 は番号と総数が1フレーム(TRCK/trkn)のため、番号が無いまま総数だけ書くと "0/総数" に
        // なり読み直しで番号0が出る→番号がある時のみ書く。Vorbis は番号/総数が独立キーなので番号無しでも可。
        if (overwrite || tag.track_total().is_none())
            && (tag.track().is_some() || is_vorbis_format(format))
        {
            tag.set_track_total(n);
        }
    }
    if let Some(n) = candidate.disc_number {
        if overwrite || tag.disk().is_none() {
            tag.set_disk(n);
        }
    }
    if let Some(n) = candidate.disc_total {
        // disc も同様。Vorbis は番号無しでも総数を書ける（番号/総数が独立キーのため）
        if (overwrite || tag.disk_total().is_none())
            && (tag.disk().is_some() || is_vorbis_format(format))
        {
            tag.set_disk_total(n);
        }
    }

    // --- Accessor に無い項目（ItemKey 経由）---
    if let Some(v) = nonempty(candidate.album_artist.as_deref()) {
        if overwrite || tag.get_string(ItemKey::AlbumArtist).is_none() {
            tag.insert_text(ItemKey::AlbumArtist, v.to_string());
        }
    }
    if let Some(v) = nonempty(candidate.composer.as_deref()) {
        if overwrite || tag.get_string(ItemKey::Composer).is_none() {
            tag.insert_text(ItemKey::Composer, v.to_string());
        }
    }
    // 年は RecordingDate（正準の日付キー）に格納する。
    // ItemKey::Year は ID3v2 で TYER にマップされるが、Lofty が既定で書く ID3v2.4 では
    // TYER が廃止されているため保存時に脱落し、年が失われる（MP3/AAC/WAV。実測で確認）。
    // RecordingDate は ID3v2=TDRC / MP4=©day / Vorbis=DATE にマップされ確実に往復する（Lofty 公式推奨）。
    if let Some(y) = candidate.year {
        let has_year = tag.get_string(ItemKey::RecordingDate).is_some()
            || tag.get_string(ItemKey::Year).is_some();
        if overwrite || !has_year {
            // 上書き時は、旧実装が書いた可能性のある ItemKey::Year（Vorbis の YEAR 等）を除去し、
            // 年を RecordingDate に一本化する（年フィールドの二重化・齟齬を防ぐ）。
            if overwrite {
                tag.remove_key(ItemKey::Year);
            }
            tag.insert_text(ItemKey::RecordingDate, y.to_string());
        }
    }

    // --- アートワーク ---
    if let Some(url) = candidate
        .artwork_url_large
        .as_deref()
        .or(candidate.artwork_url.as_deref())
    {
        let should_write = overwrite || tag.picture_count() == 0;
        if should_write {
            let bytes = download_artwork(url)?;
            let mime = detect_mime(&bytes);
            // MP4(covr) は Jpeg/Png/Gif/Bmp のみ格納でき、WebP 等 lofty 非対応 MIME は書込が失敗する。
            // その場合はアートワークだけスキップし（既存カバーも消さず、他フィールドの書込は継続）、
            // カバー形式違いのために曲情報全体の書込まで巻き添えで失敗させない。
            let mp4_unsupported = is_mp4_format(format) && !mp4_supports_artwork_mime(&mime);
            if !mp4_unsupported {
                if overwrite {
                    // 上書き時は前面カバー1枚に正規化する（既存の全アートワークを消す）
                    remove_all_pictures(tag);
                }
                let picture = Picture::unchecked(bytes)
                    .pic_type(PictureType::CoverFront)
                    .mime_type(mime)
                    .build();
                tag.push_picture(picture);
            }
        }
    }
    Ok(())
}

/// USLT/SYLT の言語フィールド。未指定を表す ISO-639-2 の "und"。
const LANG_UND: [u8; 3] = *b"und";
/// MP4 の同期歌詞を入れるフリーフォーム識別子の名前空間（reverse-DNS）。
const MP4_FREEFORM_MEAN: &str = "com.apple.iTunes";
/// 同期歌詞のキー名（MP4 フリーフォーム名 / Vorbis キー）。
const SYNCED_LYRICS_KEY: &str = "SYNCEDLYRICS";
/// Vorbis の非同期歌詞キー名。
const UNSYNCED_LYRICS_KEY: &str = "UNSYNCEDLYRICS";
/// Vorbis の旧来の曖昧な歌詞キー（read 側が互換目的で読む。書込時は正規キーへ一本化するため除去する）。
const LEGACY_LYRICS_KEY: &str = "LYRICS";

/// ID3v2 を持つ形式別ファイル（MP3/AAC/WAV）へ歌詞を適用する。
/// LoftyFile 由来の `id3v2()`/`id3v2_mut()`/`set_id3v2()` を用いる。
macro_rules! apply_id3v2_file {
    ($file:expr, $plain:expr, $synced:expr, $overwrite:expr) => {{
        if $file.id3v2().is_none() {
            $file.set_id3v2(Id3v2Tag::new());
        }
        let tag = $file
            .id3v2_mut()
            .ok_or_else(|| WriteError::Tag("ID3v2 タグを初期化できません".to_string()))?;
        apply_id3v2_lyrics(tag, $plain, $synced, $overwrite)
    }};
}

/// Vorbis Comments が任意（Option）な形式別ファイル（FLAC）へ歌詞を適用する。
macro_rules! apply_vorbis_file_opt {
    ($file:expr, $plain:expr, $synced:expr, $overwrite:expr) => {{
        if $file.vorbis_comments().is_none() {
            $file.set_vorbis_comments(VorbisComments::new());
        }
        let vc = $file
            .vorbis_comments_mut()
            .ok_or_else(|| WriteError::Tag("Vorbis コメントを初期化できません".to_string()))?;
        apply_vorbis_lyrics(vc, $plain, $synced, $overwrite);
        Ok(())
    }};
}

/// Vorbis Comments を必ず持つ形式別ファイル（OGG/OGA/Opus）へ歌詞を適用する。
macro_rules! apply_vorbis_file_direct {
    ($file:expr, $plain:expr, $synced:expr, $overwrite:expr) => {{
        apply_vorbis_lyrics($file.vorbis_comments_mut(), $plain, $synced, $overwrite);
        Ok(())
    }};
}

/// MP4 ilst を持つ形式別ファイル（M4A/M4B/MP4）へ歌詞を適用する。
macro_rules! apply_mp4_file {
    ($file:expr, $plain:expr, $synced:expr, $overwrite:expr) => {{
        if $file.ilst().is_none() {
            $file.set_ilst(Ilst::new());
        }
        let ilst = $file
            .ilst_mut()
            .ok_or_else(|| WriteError::Tag("MP4 タグを初期化できません".to_string()))?;
        apply_mp4_lyrics(ilst, $plain, $synced, $overwrite);
        Ok(())
    }};
}

/// 同期歌詞の書込操作。「空入力（クリア指示）」と「タイムタグ無しの無効入力」を区別するために使う。
#[derive(Clone, Copy)]
enum SyncedOp<'a> {
    /// タイムタグ付き LRC を書き込む
    Write(&'a str),
    /// 同期歌詞を削除する（overwrite 時。ユーザーが明示的に空にした）
    Clear,
    /// 同期歌詞に触れない（タイムタグ無しの無効入力時に、既存の同期歌詞を保護する）
    Keep,
}

/// 歌詞をファイルのタグへ書き込む（非同期=plain / 同期=synced[LRC] を別々のフレーム/キーに格納）。
///
/// 形式ごとの格納先:
/// - ID3v2 (MP3/AAC/WAV): USLT(非同期) / SYLT(同期・バイナリ)
/// - Vorbis (FLAC/OGG/OGA/Opus): UNSYNCEDLYRICS(非同期) / SYNCEDLYRICS(同期)
/// - MP4 (M4A/M4B/MP4): ©lyr(非同期) / フリーフォーム com.apple.iTunes:SYNCEDLYRICS(同期)
///
/// 空（None・空文字）の側の挙動:
/// - overwrite: その歌詞フレームを削除する
/// - skip: 既存があれば保持、無ければ何もしない
///
/// WebM はタグ書込に非対応（UI で抑止するが、ここでも明示エラーを返す）。
pub fn write_lyrics(
    path: &Path,
    plain: Option<&str>,
    synced: Option<&str>,
    mode: WriteMode,
    backup: bool,
) -> Result<(), WriteError> {
    if !path.is_file() {
        return Err(WriteError::NotFound(path.display().to_string()));
    }
    let format =
        detect(path).ok_or_else(|| WriteError::UnsupportedExtension(path.display().to_string()))?;
    // .oga は中身(Vorbis/Opus/FLAC)で書込先 LoftyFile 型が変わるため実形式へ解決する
    let format = crate::metadata::read::resolve_oga_format(path, format);
    let overwrite = mode == WriteMode::Overwrite;
    let plain = nonempty(plain);
    // 同期歌詞の扱いを決める。タイムタグを含む LRC のみ書き込み、空はクリア指示、
    // 非空でタイムタグ無し（無効入力）は既存を消さず保護する。
    // これにより、誤って同期欄にプレーンテキストを入れて適用しても既存の同期歌詞を失わない。
    let synced_op = match nonempty(synced) {
        Some(s) if crate::lyrics::text::has_timestamps(s) => SyncedOp::Write(s),
        Some(_) => SyncedOp::Keep,
        None => SyncedOp::Clear,
    };

    use AudioFormat::{Aac, Flac, M4a, M4b, Mp3, Mp4, Oga, Ogg, Opus, Wav, WebM};
    match format {
        Mp3 => safe_apply_file::<MpegFile, _>(path, backup, |f| {
            apply_id3v2_file!(f, plain, synced_op, overwrite)
        }),
        Aac => safe_apply_file::<AacFile, _>(path, backup, |f| {
            apply_id3v2_file!(f, plain, synced_op, overwrite)
        }),
        Wav => safe_apply_file::<WavFile, _>(path, backup, |f| {
            apply_id3v2_file!(f, plain, synced_op, overwrite)
        }),
        Flac => safe_apply_file::<FlacFile, _>(path, backup, |f| {
            apply_vorbis_file_opt!(f, plain, synced_op, overwrite)
        }),
        Ogg | Oga => safe_apply_file::<VorbisFile, _>(path, backup, |f| {
            apply_vorbis_file_direct!(f, plain, synced_op, overwrite)
        }),
        Opus => safe_apply_file::<OpusFile, _>(path, backup, |f| {
            apply_vorbis_file_direct!(f, plain, synced_op, overwrite)
        }),
        M4a | M4b | Mp4 => safe_apply_file::<Mp4File, _>(path, backup, |f| {
            apply_mp4_file!(f, plain, synced_op, overwrite)
        }),
        WebM => Err(WriteError::UnsupportedFormat(format.label().to_string())),
    }
}

/// 形式別ファイル（`AudioFile` 実装）向けの安全な原子的書込スケルトン。
///
/// 原本→一時ファイルへコピー → `read_from` で読込 → `modify` で編集
/// → `save_to_path` で一時ファイルへ保存 →（任意でバックアップ）→ アトミックに原本を置換する。
fn safe_apply_file<F, M>(path: &Path, backup: bool, modify: M) -> Result<(), WriteError>
where
    F: AudioFile,
    M: FnOnce(&mut F) -> Result<(), WriteError>,
{
    let temp = temp_path(path);
    fs::copy(path, &temp)?;

    let apply = || -> Result<(), WriteError> {
        let mut reader = fs::File::open(&temp).map_err(|e| WriteError::Io(e.to_string()))?;
        let mut file = F::read_from(&mut reader, ParseOptions::default())
            .map_err(|e| WriteError::Tag(e.to_string()))?;
        // 読み取りハンドルを閉じてから書き込む（Windows の共有違反回避）
        drop(reader);
        modify(&mut file)?;
        file.save_to_path(&temp, WriteOptions::default())
            .map_err(|e| WriteError::Tag(e.to_string()))?;
        Ok(())
    };
    if let Err(e) = apply() {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }

    if backup {
        // .bak は初回のみ作成し、以降は保持する。毎回上書きすると 2 回目以降の書込で
        // 「すでに改変済みのファイル」を .bak へコピーしてしまい、最も価値のある
        // 改変前の原本のバックアップが恒久的に失われるため、既存時はコピーしない。
        let bak = backup_path(path);
        if !bak.exists() {
            if let Err(e) = fs::copy(path, &bak) {
                let _ = fs::remove_file(&temp);
                return Err(WriteError::Io(format!("バックアップに失敗: {e}")));
            }
        }
    }
    if let Err(e) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(WriteError::Io(format!("ファイルの置換に失敗: {e}")));
    }
    Ok(())
}

/// 同期歌詞(LRC)から SYLT バイナリフレームを生成する。
fn make_sylt_frame(synced: &str) -> Result<Frame<'static>, WriteError> {
    // SYLT は各セグメント先頭の改行(0x0A)を行区切りとする慣習のため、本文に先頭改行を付ける。
    // これが無いと準拠プレーヤー(foobar2000 等)で全行が連結表示される。
    // 読み側 extract_id3v2_lyrics で前後改行は除去するため自家往復は保たれる。
    let content: Vec<(u32, String)> = parse_lrc(synced)
        .into_iter()
        .map(|(ms, text)| (ms, format!("\n{text}")))
        .collect();
    let sylt = SynchronizedTextFrame::new(
        TextEncoding::UTF8,
        LANG_UND,
        TimestampFormat::MS,
        SyncTextContentType::Lyrics,
        None,
        content,
    );
    let bytes = sylt
        .as_bytes(WriteOptions::default())
        .map_err(|e| WriteError::Tag(format!("SYLT 生成に失敗: {e}")))?;
    Ok(Frame::Binary(BinaryFrame::new(
        FrameId::Valid(Cow::Borrowed("SYLT")),
        bytes,
    )))
}

/// ID3v2 タグへ歌詞を適用する（USLT=非同期 / SYLT=同期）。
fn apply_id3v2_lyrics(
    tag: &mut Id3v2Tag,
    plain: Option<&str>,
    synced: SyncedOp,
    overwrite: bool,
) -> Result<(), WriteError> {
    let uslt = FrameId::Valid(Cow::Borrowed("USLT"));
    let sylt = FrameId::Valid(Cow::Borrowed("SYLT"));

    // 非同期歌詞(USLT)
    match plain {
        Some(text) => {
            if overwrite || tag.get(&uslt).is_none() {
                let _ = tag.remove(&uslt); // 言語違い等の重複を避けるため一旦除去
                tag.insert(Frame::UnsynchronizedText(UnsynchronizedTextFrame::new(
                    TextEncoding::UTF8,
                    LANG_UND,
                    String::new(),
                    text.to_string(),
                )));
            }
        }
        None => {
            if overwrite {
                let _ = tag.remove(&uslt);
            }
        }
    }

    // 同期歌詞(SYLT)
    match synced {
        SyncedOp::Write(lrc) => {
            if overwrite || tag.get(&sylt).is_none() {
                let _ = tag.remove(&sylt);
                tag.insert(make_sylt_frame(lrc)?);
            }
        }
        SyncedOp::Clear => {
            if overwrite {
                let _ = tag.remove(&sylt);
            }
        }
        SyncedOp::Keep => {}
    }
    Ok(())
}

/// Vorbis Comments へ歌詞を適用する（UNSYNCEDLYRICS=非同期 / SYNCEDLYRICS=同期）。
/// `insert` は同キーを置換するため、書込は insert のみでよい。
fn apply_vorbis_lyrics(
    vc: &mut VorbisComments,
    plain: Option<&str>,
    synced: SyncedOp,
    overwrite: bool,
) {
    // read 側は旧来の曖昧キー LYRICS も互換目的で読み、タイムタグ有無で同期/非同期へ振り分ける。
    // overwrite 書込時は正規キー(UNSYNCEDLYRICS/SYNCEDLYRICS)へ一本化するため、確定した側に対応する
    // 旧 LYRICS を除去する（クリアしたのに再読込で復活する／新旧キーが併存する齟齬を防ぐ）。
    // ただし同期側が Keep（無効入力で既存保護）の場合は、同期相当の LYRICS も保護のため触らない。
    let legacy_is_synced = vc
        .get(LEGACY_LYRICS_KEY)
        .map(crate::lyrics::text::has_timestamps);

    match plain {
        Some(text) => {
            if overwrite || vc.get(UNSYNCED_LYRICS_KEY).is_none() {
                vc.insert(UNSYNCED_LYRICS_KEY.to_string(), text.to_string());
            }
        }
        None => {
            if overwrite {
                let _ = vc.remove(UNSYNCED_LYRICS_KEY);
            }
        }
    }
    // 非同期を確定（書込/クリア）したら、非同期相当（タイムタグ無し）の旧 LYRICS を除去する
    if overwrite && legacy_is_synced == Some(false) {
        let _ = vc.remove(LEGACY_LYRICS_KEY);
    }

    match synced {
        SyncedOp::Write(lrc) => {
            if overwrite || vc.get(SYNCED_LYRICS_KEY).is_none() {
                vc.insert(SYNCED_LYRICS_KEY.to_string(), lrc.to_string());
            }
            // 同期を確定書込したら、同期相当（タイムタグ有り）の旧 LYRICS を除去する
            if overwrite && legacy_is_synced == Some(true) {
                let _ = vc.remove(LEGACY_LYRICS_KEY);
            }
        }
        SyncedOp::Clear => {
            if overwrite {
                let _ = vc.remove(SYNCED_LYRICS_KEY);
                if legacy_is_synced == Some(true) {
                    let _ = vc.remove(LEGACY_LYRICS_KEY);
                }
            }
        }
        SyncedOp::Keep => {}
    }
}

/// Vorbis系ファイル(FLAC/OGG/OGA/Opus)から同期歌詞(SYNCEDLYRICS)を読み出す。
/// 汎用 Tag 経由の保存で脱落する前に退避するために使う。プロパティは不要なので読まない。
///
/// ここでの読み取り失敗(open/parse)を握りつぶすと「同期歌詞なし」と誤認し、
/// 後段の保存で原本の同期歌詞を恒久的に失うため、エラーは Err で呼び出し元へ伝播する。
/// 「キーが存在しない」場合のみ Ok(None) を返す。
fn read_vorbis_synced_lyrics(
    path: &Path,
    format: AudioFormat,
) -> Result<Option<String>, WriteError> {
    use AudioFormat::{Flac, Oga, Ogg, Opus};
    let opts = ParseOptions::new().read_properties(false);
    let mut reader = fs::File::open(path).map_err(|e| WriteError::Io(e.to_string()))?;
    let synced = match format {
        Flac => FlacFile::read_from(&mut reader, opts)
            .map_err(|e| WriteError::Tag(e.to_string()))?
            .vorbis_comments()
            .and_then(|vc| vc.get(SYNCED_LYRICS_KEY).map(str::to_string)),
        Ogg | Oga => VorbisFile::read_from(&mut reader, opts)
            .map_err(|e| WriteError::Tag(e.to_string()))?
            .vorbis_comments()
            .get(SYNCED_LYRICS_KEY)
            .map(str::to_string),
        Opus => OpusFile::read_from(&mut reader, opts)
            .map_err(|e| WriteError::Tag(e.to_string()))?
            .vorbis_comments()
            .get(SYNCED_LYRICS_KEY)
            .map(str::to_string),
        _ => None,
    };
    Ok(synced)
}

/// 退避した同期歌詞(SYNCEDLYRICS)を Vorbis系ファイルへ書き戻す。
/// 形式別タグを直接編集するため、汎用 Tag 変換による非マップキーの脱落を回避できる。
fn restore_vorbis_synced_lyrics(
    path: &Path,
    format: AudioFormat,
    synced: &str,
) -> Result<(), WriteError> {
    use AudioFormat::{Flac, Oga, Ogg, Opus};
    let mut reader = fs::File::open(path).map_err(|e| WriteError::Io(e.to_string()))?;
    match format {
        Flac => {
            let mut f = FlacFile::read_from(&mut reader, ParseOptions::default())
                .map_err(|e| WriteError::Tag(e.to_string()))?;
            drop(reader);
            if f.vorbis_comments().is_none() {
                f.set_vorbis_comments(VorbisComments::new());
            }
            let vc = f
                .vorbis_comments_mut()
                .ok_or_else(|| WriteError::Tag("Vorbis コメントを初期化できません".to_string()))?;
            vc.insert(SYNCED_LYRICS_KEY.to_string(), synced.to_string());
            f.save_to_path(path, WriteOptions::default())
                .map_err(|e| WriteError::Tag(e.to_string()))
        }
        Ogg | Oga => {
            let mut f = VorbisFile::read_from(&mut reader, ParseOptions::default())
                .map_err(|e| WriteError::Tag(e.to_string()))?;
            drop(reader);
            f.vorbis_comments_mut()
                .insert(SYNCED_LYRICS_KEY.to_string(), synced.to_string());
            f.save_to_path(path, WriteOptions::default())
                .map_err(|e| WriteError::Tag(e.to_string()))
        }
        Opus => {
            let mut f = OpusFile::read_from(&mut reader, ParseOptions::default())
                .map_err(|e| WriteError::Tag(e.to_string()))?;
            drop(reader);
            f.vorbis_comments_mut()
                .insert(SYNCED_LYRICS_KEY.to_string(), synced.to_string());
            f.save_to_path(path, WriteOptions::default())
                .map_err(|e| WriteError::Tag(e.to_string()))
        }
        _ => Ok(()),
    }
}

/// MP4 ilst へ歌詞を適用する（©lyr=非同期 / フリーフォーム=同期）。
fn apply_mp4_lyrics(ilst: &mut Ilst, plain: Option<&str>, synced: SyncedOp, overwrite: bool) {
    let lyr = AtomIdent::Fourcc(*b"\xa9lyr");
    let sync_ident = AtomIdent::Freeform {
        mean: Cow::Borrowed(MP4_FREEFORM_MEAN),
        name: Cow::Borrowed(SYNCED_LYRICS_KEY),
    };

    match plain {
        Some(text) => {
            if overwrite || ilst.get(&lyr).is_none() {
                ilst.replace_atom(Atom::new(lyr.clone(), AtomData::UTF8(text.to_string())));
            }
        }
        None => {
            if overwrite {
                let _ = ilst.remove(&lyr);
            }
        }
    }
    match synced {
        SyncedOp::Write(lrc) => {
            if overwrite || ilst.get(&sync_ident).is_none() {
                ilst.replace_atom(Atom::new(
                    sync_ident.clone(),
                    AtomData::UTF8(lrc.to_string()),
                ));
            }
        }
        SyncedOp::Clear => {
            if overwrite {
                let _ = ilst.remove(&sync_ident);
            }
        }
        SyncedOp::Keep => {}
    }
}

/// アートワーク画像をダウンロードする。
fn download_artwork(url: &str) -> Result<Vec<u8>, WriteError> {
    use std::io::Read;

    // URL は候補メタデータ（コマンド境界でフロントから受け取る、信頼境界外の文字列）由来のため、
    // http(s) スキームのみ許可し、file://・data: 等のローカル資源参照や別スキームを拒否する。
    // 注: ホスト/IP の検証までは行わないため、内部ホスト向け SSRF は本関数では未対策（デスクトップ用途で許容）。
    let parsed = reqwest::Url::parse(url)
        .map_err(|e| WriteError::Artwork(format!("不正な画像 URL: {e}")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(WriteError::Artwork(format!(
            "対応していない URL スキームです: {}",
            parsed.scheme()
        )));
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        // リダイレクト追従回数を明示的に制限する（既定の追従先も http(s) のみ）
        .redirect(reqwest::redirect::Policy::limited(5))
        .user_agent(concat!("TagMusic/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| WriteError::Artwork(e.to_string()))?;
    let mut resp = client
        .get(parsed)
        .send()
        .map_err(|e| WriteError::Artwork(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(WriteError::Artwork(format!("HTTP {}", resp.status())));
    }
    // 過大画像によるメモリ枯渇を防ぐ。Content-Length 提示時は本文を読まずに即拒否し、
    // 詐称/欠落時も上限超で打ち切る（resp.bytes() による全量バッファリングを避ける）。
    const MAX_BYTES: usize = 20 * 1024 * 1024;
    let declared = resp.content_length();
    if matches!(declared, Some(len) if len > MAX_BYTES as u64) {
        return Err(WriteError::Artwork("画像が大きすぎます".to_string()));
    }
    let cap = declared
        .map(|l| l.min(MAX_BYTES as u64) as usize)
        .unwrap_or(64 * 1024);
    let mut buf: Vec<u8> = Vec::with_capacity(cap);
    let mut chunk = [0u8; 64 * 1024];
    loop {
        let read = resp
            .read(&mut chunk)
            .map_err(|e| WriteError::Artwork(e.to_string()))?;
        if read == 0 {
            break;
        }
        if buf.len() + read > MAX_BYTES {
            return Err(WriteError::Artwork("画像が大きすぎます".to_string()));
        }
        buf.extend_from_slice(&chunk[..read]);
    }
    Ok(buf)
}

/// 画像バイト列の先頭シグネチャから MIME を推定する（既定は JPEG）。
fn detect_mime(data: &[u8]) -> MimeType {
    if data.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        MimeType::Png
    } else if data.starts_with(b"GIF8") {
        MimeType::Gif
    } else if data.starts_with(&[0x42, 0x4D]) {
        MimeType::Bmp
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        // read.rs::sniff_image_mime / probe.rs::detect_image_mime と WebP 判定を揃え、
        // WebP を image/jpeg と誤ラベルしてタグへ埋め込まないようにする（lofty 0.24 は WebP
        // 専用 variant を持たないため Unknown で正しい MIME 文字列を保持する）。
        MimeType::Unknown("image/webp".to_string())
    } else {
        MimeType::Jpeg
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// テスト用の最小 PCM WAV（8kHz / モノラル / 16bit）。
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
        w.extend_from_slice(&1u16.to_le_bytes());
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

    fn wav_temp() -> tempfile::TempPath {
        let mut file = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
        file.write_all(&minimal_wav()).unwrap();
        file.into_temp_path()
    }

    /// 年・アルバムアーティストの往復を保証する回帰テスト。
    /// 年は ItemKey::Year だと ID3v2.4 で脱落していたため RecordingDate に格納している。
    /// WAV の主タグは ID3v2 のため、ここで ID3v2 形式（MP3/AAC 共通）の往復を検証できる。
    #[test]
    fn year_and_album_artist_roundtrip() {
        let path = wav_temp();
        let mut c = MetadataCandidate::empty("test");
        c.title = Some("T".to_string());
        c.year = Some(2021);
        c.album_artist = Some("Album Artist".to_string());
        c.composer = Some("My Composer".to_string());
        c.comment = Some("My Comment".to_string());
        write_track(&path, &c, WriteMode::Overwrite, false).expect("書き込み成功");

        let md = crate::metadata::read::read_track(&path, None).expect("読み取り成功");
        assert_eq!(
            md.tags.year,
            Some(2021),
            "年が往復しない（RecordingDate 格納の回帰）"
        );
        assert_eq!(md.tags.album_artist.as_deref(), Some("Album Artist"));
        assert_eq!(md.tags.composer.as_deref(), Some("My Composer"));
        assert_eq!(md.tags.comment.as_deref(), Some("My Comment"));
    }

    /// description 付き COMM(iTunNORM 等の機械用コメント)を持つ ID3v2 で、
    /// ユーザーコメントを上書きしても description 付き COMM が温存されることを保証する。
    /// 汎用 Tag::set_comment() は description を問わず全 COMM を消すため、本回帰テストで防ぐ。
    #[test]
    fn write_comment_preserves_description_comm_id3v2() {
        use lofty::id3::v2::CommentFrame;

        let path = wav_temp();

        // 空 description のユーザーコメント + description="iTunNORM" の機械用 COMM を用意する
        let mut id3 = Id3v2Tag::new();
        id3.insert(Frame::Comment(CommentFrame::new(
            TextEncoding::UTF8,
            *b"eng",
            String::new(),
            "old user comment",
        )));
        id3.insert(Frame::Comment(CommentFrame::new(
            TextEncoding::UTF8,
            *b"eng",
            "iTunNORM",
            " 00000ABC 00000DEF",
        )));
        id3.save_to_path(&path, WriteOptions::default()).unwrap();

        // ユーザーコメントを上書きする
        let mut c = MetadataCandidate::empty("test");
        c.comment = Some("new user comment".to_string());
        write_track(&path, &c, WriteMode::Overwrite, false).expect("書き込み成功");

        // ユーザーコメント(空 description COMM)は置換されていること
        let md = crate::metadata::read::read_track(&path, None).unwrap();
        assert_eq!(
            md.tags.comment.as_deref(),
            Some("new user comment"),
            "ユーザーコメント(空 description COMM)が置換されていない"
        );
        // description 付き COMM(iTunNORM)が巻き添えで消えていないこと（生バイトで根拠を確認）
        let bytes = std::fs::read(&path).unwrap();
        let contains = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
        assert!(
            contains(b"iTunNORM"),
            "description 付き COMM(iTunNORM)が巻き添えで消えた"
        );
        assert!(
            contains(b"00000ABC 00000DEF"),
            "iTunNORM COMM の内容が失われた"
        );
        // 旧ユーザーコメントは置換されて残っていないこと
        assert!(
            !contains(b"old user comment"),
            "旧ユーザーコメントが置換されず残っている"
        );
    }

    /// クリア時も同様に、空 description の COMM(ユーザーコメント)だけが消え、
    /// description 付き COMM(iTunNORM 等)が温存されることを保証する（ID3v2）。
    #[test]
    fn clear_comment_preserves_description_comm_id3v2() {
        use lofty::id3::v2::CommentFrame;

        let path = wav_temp();

        let mut id3 = Id3v2Tag::new();
        id3.insert(Frame::Comment(CommentFrame::new(
            TextEncoding::UTF8,
            *b"eng",
            String::new(),
            "user comment to clear",
        )));
        id3.insert(Frame::Comment(CommentFrame::new(
            TextEncoding::UTF8,
            *b"eng",
            "iTunNORM",
            " 00000ABC 00000DEF",
        )));
        id3.save_to_path(&path, WriteOptions::default()).unwrap();

        clear_track_fields(&path, &["comment".to_string()], false).expect("クリア成功");

        // ユーザーコメントは消え、iTunNORM の COMM は残ること
        let md = crate::metadata::read::read_track(&path, None).unwrap();
        assert_eq!(md.tags.comment, None, "ユーザーコメントが削除されていない");
        let bytes = std::fs::read(&path).unwrap();
        let contains = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
        assert!(
            contains(b"iTunNORM") && contains(b"00000ABC 00000DEF"),
            "description 付き COMM(iTunNORM)がクリアで巻き添えになった"
        );
        assert!(
            !contains(b"user comment to clear"),
            "ユーザーコメントがクリアされず残っている"
        );
    }

    /// 非同期歌詞がタグに埋め込まれ、読み取れることを保証する（ID3v2 USLT 往復）。
    #[test]
    fn plain_lyrics_embedded_and_read() {
        let path = wav_temp();
        write_lyrics(
            &path,
            Some("hello lyrics"),
            None,
            WriteMode::Overwrite,
            false,
        )
        .expect("歌詞書き込み成功");
        let md = crate::metadata::read::read_track(&path, None).expect("読み取り成功");
        assert!(md.has_lyrics, "非同期歌詞が埋め込まれているはず");
    }

    /// アプリの書込が、管理対象外の既存フレーム（ItemKey に対応しない TXXX 等）を失わないことを保証する。
    /// 同一フォーマットへの保存では format-specific 項目が汎用 Tag に保持されるため欠落しない（実測で確認）。
    #[test]
    fn write_preserves_unmanaged_frames() {
        use lofty::config::WriteOptions;
        use lofty::id3::v2::Id3v2Tag;
        use lofty::tag::TagExt;

        let path = wav_temp();
        // ItemKey に対応しない TXXX フレームを持つ ID3v2 を用意する
        let mut id3 = Id3v2Tag::new();
        id3.insert_user_text("MY_CUSTOM_TAG".to_string(), "custom_value".to_string());
        id3.save_to_path(&path, WriteOptions::default()).unwrap();

        // アプリでタイトルだけを上書き
        let mut c = MetadataCandidate::empty("test");
        c.title = Some("New Title".to_string());
        write_track(&path, &c, WriteMode::Overwrite, false).expect("書き込み成功");

        // 管理対象外の TXXX フレームが残っていること（生バイトで根拠を確認）
        let bytes = std::fs::read(&path).unwrap();
        let contains = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
        assert!(
            contains(b"MY_CUSTOM_TAG") && contains(b"custom_value"),
            "管理対象外の既存フレームが書込で失われた"
        );
        // 書いたタイトルも反映されていること
        let md = crate::metadata::read::read_track(&path, None).unwrap();
        assert_eq!(md.tags.title.as_deref(), Some("New Title"));
    }

    /// インライン編集で空にした項目が、ファイルから実際に削除されることを保証する。
    #[test]
    fn clear_track_fields_removes_value() {
        let path = wav_temp();
        let mut c = MetadataCandidate::empty("test");
        c.title = Some("Keep".to_string());
        c.genre = Some("Rock".to_string());
        write_track(&path, &c, WriteMode::Overwrite, false).expect("書き込み成功");
        let before = crate::metadata::read::read_track(&path, None).unwrap();
        assert_eq!(before.tags.genre.as_deref(), Some("Rock"));

        // genre を削除（title は残す）
        clear_track_fields(&path, &["genre".to_string()], false).expect("削除成功");

        let after = crate::metadata::read::read_track(&path, None).unwrap();
        assert_eq!(after.tags.genre, None, "genre が削除されていない");
        assert_eq!(
            after.tags.title.as_deref(),
            Some("Keep"),
            "他項目まで消えている"
        );
    }

    /// トラック番号を空にしたとき "0/総数" が残らない（番号・総数とも消える）ことを保証する。
    /// ID3v2 は TRCK="番号/総数" で持つため、番号のみ削除すると総数が残って 0 になる回帰を防ぐ。
    #[test]
    fn clearing_track_number_does_not_leave_zero() {
        let path = wav_temp();
        let mut c = MetadataCandidate::empty("test");
        c.track_number = Some(3);
        c.track_total = Some(12);
        write_track(&path, &c, WriteMode::Overwrite, false).unwrap();

        clear_track_fields(&path, &["track_number".to_string()], false).unwrap();

        let md = crate::metadata::read::read_track(&path, None).unwrap();
        assert_eq!(md.tags.track_number, None, "0 が残ってはいけない");
        assert_eq!(md.tags.track_total, None, "番号を消したら総数も消える");
    }

    /// 総数だけの候補を書いても TRCK="0/総数" にならず、読み直しでトラック番号 0 が出ないことを保証する。
    #[test]
    fn track_total_only_does_not_emit_zero_number() {
        let path = wav_temp();
        let mut c = MetadataCandidate::empty("test");
        c.track_total = Some(12); // 番号は None
        write_track(&path, &c, WriteMode::Overwrite, false).unwrap();

        let md = crate::metadata::read::read_track(&path, None).unwrap();
        assert_eq!(md.tags.track_number, None, "番号 0 を出さない");
        assert_eq!(md.tags.track_total, None, "番号なしでは総数も書かない");
    }

    #[test]
    fn write_then_read_roundtrip() {
        let path = wav_temp();
        let mut candidate = MetadataCandidate::empty("test");
        candidate.title = Some("My Title".to_string());
        candidate.artist = Some("My Artist".to_string());
        candidate.album = Some("My Album".to_string());

        write_track(&path, &candidate, WriteMode::Overwrite, false).expect("書き込み成功");

        let md = crate::metadata::read::read_track(&path, None).expect("読み取り成功");
        assert_eq!(md.tags.title.as_deref(), Some("My Title"));
        assert_eq!(md.tags.artist.as_deref(), Some("My Artist"));
        assert_eq!(md.tags.album.as_deref(), Some("My Album"));
        // 年の往復は year_and_album_artist_roundtrip で検証（WAV の主タグは ID3v2）
    }

    #[test]
    fn skip_mode_preserves_existing() {
        let path = wav_temp();

        let mut first = MetadataCandidate::empty("test");
        first.title = Some("First".to_string());
        write_track(&path, &first, WriteMode::Overwrite, false).unwrap();

        let mut second = MetadataCandidate::empty("test");
        second.title = Some("Second".to_string());
        second.artist = Some("Artist2".to_string());
        write_track(&path, &second, WriteMode::SkipExisting, false).unwrap();

        let md = crate::metadata::read::read_track(&path, None).unwrap();
        // 既存の title は維持され、空だった artist は補完される
        assert_eq!(md.tags.title.as_deref(), Some("First"));
        assert_eq!(md.tags.artist.as_deref(), Some("Artist2"));
    }

    #[test]
    fn backup_creates_bak_file() {
        let path = wav_temp();
        let mut candidate = MetadataCandidate::empty("test");
        candidate.title = Some("X".to_string());

        write_track(&path, &candidate, WriteMode::Overwrite, true).unwrap();

        let bak = format!("{}.bak", path.to_string_lossy());
        assert!(Path::new(&bak).exists());
        let _ = fs::remove_file(&bak);
    }

    /// .bak は初回のみ作成し、2回目以降の書込で上書きしない（改変前の原本を温存する）ことを保証する。
    #[test]
    fn backup_preserves_original_across_repeated_writes() {
        let path = wav_temp();
        let original = fs::read(&path).unwrap();
        let bak = format!("{}.bak", path.to_string_lossy());

        // 1回目: title=V1 を backup=true で書く → .bak に改変前の原本が入る
        let mut c1 = MetadataCandidate::empty("test");
        c1.title = Some("V1".to_string());
        write_track(&path, &c1, WriteMode::Overwrite, true).unwrap();
        let bak_after_first = fs::read(&bak).unwrap();
        assert_eq!(
            bak_after_first, original,
            ".bak が改変前の原本になっていない"
        );

        // 2回目: title=V2 を backup=true で書く → .bak は初回の原本のまま（上書きされない）
        let mut c2 = MetadataCandidate::empty("test");
        c2.title = Some("V2".to_string());
        write_track(&path, &c2, WriteMode::Overwrite, true).unwrap();
        let bak_after_second = fs::read(&bak).unwrap();
        assert_eq!(
            bak_after_second, original,
            ".bak が2回目の書込で上書きされ、改変前の原本が失われた"
        );

        // 本体は最新(V2)に更新されていること
        let md = crate::metadata::read::read_track(&path, None).unwrap();
        assert_eq!(md.tags.title.as_deref(), Some("V2"));

        let _ = fs::remove_file(&bak);
    }

    #[test]
    fn write_lyrics_embeds_both_into_tag() {
        let path = wav_temp();
        write_lyrics(
            &path,
            Some("plain line"),
            Some("[00:01.00] synced line"),
            WriteMode::Overwrite,
            false,
        )
        .expect("歌詞書き込み成功");
        // WAV の主タグは ID3v2。非同期(USLT)が読めること（同期 SYLT の往復は read 側のテストで検証）
        let md = crate::metadata::read::read_track(&path, None).expect("読み取り成功");
        assert!(md.has_lyrics, "非同期歌詞がタグに埋め込まれているはず");
        // サイドカー .lrc は作らない方針（タグに直接埋め込む）
        assert!(!path.with_extension("lrc").exists(), "サイドカーは作らない");
    }

    /// 同期歌詞(SYLT)と非同期歌詞(USLT)が往復することを保証する（ID3v2/WAV）。
    #[test]
    fn synced_and_plain_lyrics_roundtrip_id3v2() {
        let path = wav_temp();
        write_lyrics(
            &path,
            Some("plain text"),
            Some("[00:01.00] line a\n[00:02.50] line b"),
            WriteMode::Overwrite,
            false,
        )
        .expect("歌詞書き込み成功");

        let emb = crate::metadata::read::read_embedded_lyrics(&path).expect("読み取り成功");
        assert_eq!(emb.plain.as_deref(), Some("plain text"));
        assert!(!emb.plain_has_timestamps, "非同期に時間混入なし");
        let synced = emb.synced.expect("同期歌詞が読めるはず");
        assert!(synced.contains("line a") && synced.contains("line b"));
        assert!(synced.contains("[00:01.00]"), "タイムタグが復元される");
    }

    /// skip では既存歌詞を保持し、overwrite で置換することを確認する（ID3v2）。
    #[test]
    fn lyrics_skip_and_overwrite_modes() {
        let path = wav_temp();
        write_lyrics(&path, Some("first"), None, WriteMode::Overwrite, false).unwrap();
        // skip: 既存があるので変わらない
        write_lyrics(&path, Some("second"), None, WriteMode::SkipExisting, false).unwrap();
        let emb = crate::metadata::read::read_embedded_lyrics(&path).unwrap();
        assert_eq!(emb.plain.as_deref(), Some("first"), "skip で既存維持");
        // overwrite: 置換
        write_lyrics(&path, Some("third"), None, WriteMode::Overwrite, false).unwrap();
        let emb = crate::metadata::read::read_embedded_lyrics(&path).unwrap();
        assert_eq!(emb.plain.as_deref(), Some("third"), "overwrite で置換");
    }

    /// タイムタグを含まない synced は同期歌詞(SYLT)として書かれない（空 SYLT による消失防止）。
    #[test]
    fn synced_without_timestamps_is_not_written() {
        let path = wav_temp();
        write_lyrics(
            &path,
            None,
            Some("just plain text without timestamps"),
            WriteMode::Overwrite,
            false,
        )
        .expect("書き込み成功");
        let emb = crate::metadata::read::read_embedded_lyrics(&path).unwrap();
        assert!(
            emb.synced.is_none(),
            "タイムタグ無しは同期歌詞として書かれない"
        );
    }

    /// メタデータ書込(write_track)が既存の同期歌詞(SYLT)を消さないことを保証する（ID3v2 回帰）。
    /// Vorbis系(FLAC/OGG/Opus)では汎用 Tag 経由で SYNCEDLYRICS が脱落するため
    /// safe_apply で退避・復元しているが、その回帰防止の足がかりとして ID3v2 でも検証する。
    #[test]
    fn write_track_preserves_existing_synced_lyrics() {
        let path = wav_temp();
        write_lyrics(
            &path,
            Some("plain"),
            Some("[00:01.00] a\n[00:02.00] b"),
            WriteMode::Overwrite,
            false,
        )
        .expect("歌詞書き込み成功");

        // 歌詞埋め込み後にメタデータ（タイトル）を書く
        let mut c = MetadataCandidate::empty("test");
        c.title = Some("New Title".to_string());
        write_track(&path, &c, WriteMode::Overwrite, false).expect("書き込み成功");

        // 同期・非同期とも保持されていること
        let emb = crate::metadata::read::read_embedded_lyrics(&path).expect("読み取り成功");
        assert_eq!(
            emb.plain.as_deref(),
            Some("plain"),
            "非同期歌詞が保持される"
        );
        assert!(
            emb.synced.is_some(),
            "同期歌詞が write_track で消えてはいけない"
        );
        let md = crate::metadata::read::read_track(&path, None).unwrap();
        assert_eq!(md.tags.title.as_deref(), Some("New Title"));
    }

    /// Vorbis の旧来 LYRICS キーが、歌詞適用で正規キーへ一本化／保護されることを検証する。
    /// apply_vorbis_lyrics を直接呼ぶ単体テスト（FLAC 実ファイル不要で Vorbis 経路を網羅）。
    #[test]
    fn vorbis_legacy_lyrics_normalized_and_protected() {
        use lofty::ogg::VorbisComments;

        // (1) LYRICS=タイムタグ無し(非同期相当) + 非同期書込(overwrite)
        //     → UNSYNCEDLYRICS へ一本化し、旧 LYRICS を除去する
        let mut vc = VorbisComments::new();
        vc.insert(LEGACY_LYRICS_KEY.to_string(), "plain legacy".to_string());
        apply_vorbis_lyrics(&mut vc, Some("new plain"), SyncedOp::Clear, true);
        assert_eq!(vc.get(UNSYNCED_LYRICS_KEY), Some("new plain"));
        assert_eq!(
            vc.get(LEGACY_LYRICS_KEY),
            None,
            "非同期相当の旧 LYRICS は除去される"
        );

        // (2) LYRICS=タイムタグ付き(同期相当) + 同期クリア(overwrite) → 旧 LYRICS を除去する
        let mut vc = VorbisComments::new();
        vc.insert(
            LEGACY_LYRICS_KEY.to_string(),
            "[00:01.00]synced legacy".to_string(),
        );
        apply_vorbis_lyrics(&mut vc, None, SyncedOp::Clear, true);
        assert_eq!(
            vc.get(LEGACY_LYRICS_KEY),
            None,
            "同期相当の旧 LYRICS は除去される"
        );

        // (3) LYRICS=タイムタグ付き + 同期 Keep(タイムタグ無しの無効入力) → 旧 LYRICS を保護する
        let mut vc = VorbisComments::new();
        vc.insert(
            LEGACY_LYRICS_KEY.to_string(),
            "[00:01.00]synced legacy".to_string(),
        );
        apply_vorbis_lyrics(&mut vc, None, SyncedOp::Keep, true);
        assert_eq!(
            vc.get(LEGACY_LYRICS_KEY),
            Some("[00:01.00]synced legacy"),
            "Keep 時は同期相当の旧 LYRICS を保護する"
        );

        // (4) skip(overwrite=false) → 旧 LYRICS は変更しない（既存尊重）
        let mut vc = VorbisComments::new();
        vc.insert(
            LEGACY_LYRICS_KEY.to_string(),
            "[00:01.00]synced legacy".to_string(),
        );
        apply_vorbis_lyrics(&mut vc, Some("x"), SyncedOp::Write("[00:02.00]y"), false);
        assert_eq!(
            vc.get(LEGACY_LYRICS_KEY),
            Some("[00:01.00]synced legacy"),
            "skip モードでは旧 LYRICS を変更しない"
        );
    }

    // ============================================================================
    // 実フィクスチャ（FLAC/OGG/OGA/Opus/MP3/M4A）を用いたラウンドトリップ回帰テスト群。
    // 直近で修正した複数のバグ（.oga 判定・Vorbis の番号/総数独立・同期歌詞の退避/再注入）が
    // これらの形式に関わるため、形式別の往復を実ファイルで担保する。
    // フィクスチャは ffmpeg で生成した極小無音ファイル（crate::metadata::test_support 参照）。
    // ============================================================================

    /// 【bug 6 .oga】.oga で read_track / write_track / artwork_data_url が成功することを保証する。
    ///
    /// lofty は `.oga` 拡張を知らないため、read.rs `read_tagged` と write.rs `safe_apply` に入れた
    /// `guess_file_type` フォールバックが効いていなければ、ここで UnknownFormat 等で失敗する。
    #[test]
    fn oga_read_write_and_artwork_succeed() {
        use crate::metadata::read::{artwork_data_url, read_track};
        use crate::metadata::test_support::{cover_png_temp, oga_temp};

        let path = oga_temp();

        // (1) 読み取り：拡張子で判定できない .oga を内容推定（guess_file_type）で読めること
        let md = read_track(&path, None).expect(".oga の read_track が成功するべき");
        assert_eq!(md.format, "oga");
        assert!(md.read_supported, ".oga は読み取り対応");

        // (2) 書き込み：safe_apply の guess_file_type フォールバックを通って往復すること
        let mut c = MetadataCandidate::empty("test");
        c.title = Some("Oga Title".to_string());
        c.artist = Some("Oga Artist".to_string());
        write_track(&path, &c, WriteMode::Overwrite, false)
            .expect(".oga の write_track が成功するべき");
        let md = read_track(&path, None).unwrap();
        assert_eq!(md.tags.title.as_deref(), Some("Oga Title"));
        assert_eq!(md.tags.artist.as_deref(), Some("Oga Artist"));

        // (3) アートワーク：set 後に Data URL（PNG）が取得できること
        let cover = cover_png_temp();
        set_track_artwork(&path, &cover, false).expect(".oga の set_track_artwork が成功するべき");
        let url = artwork_data_url(&path, 0, None)
            .expect(".oga の artwork_data_url が成功するべき")
            .expect(".oga にアートワークが埋め込まれているはず");
        assert!(
            url.starts_with("data:image/png;base64,"),
            ".oga: PNG の Data URL が返るべき"
        );
    }

    /// 【bug 7 Vorbis clear】FLAC(Vorbis) では track_number を消しても track_total が独立して残る。
    ///
    /// clear_field の is_vorbis_format 分岐の検証。Vorbis は TRACKNUMBER/TRACKTOTAL が独立キーのため、
    /// 番号削除で総数を巻き添えにしない。なお ID3v2(WAV) で両方消えることは
    /// 既存テスト clearing_track_number_does_not_leave_zero が担保する（従来どおりの挙動）。
    #[test]
    fn clearing_track_number_keeps_total_on_vorbis() {
        use crate::metadata::read::read_track;
        use crate::metadata::test_support::flac_temp;

        let path = flac_temp();
        let mut c = MetadataCandidate::empty("test");
        c.track_number = Some(3);
        c.track_total = Some(12);
        write_track(&path, &c, WriteMode::Overwrite, false).unwrap();
        let before = read_track(&path, None).unwrap();
        assert_eq!(before.tags.track_number, Some(3));
        assert_eq!(before.tags.track_total, Some(12));

        // 番号だけ消しても、Vorbis では総数(TRACKTOTAL)が残る
        clear_track_fields(&path, &["track_number".to_string()], false).unwrap();
        let after = read_track(&path, None).unwrap();
        assert_eq!(after.tags.track_number, None, "番号は削除される");
        assert_eq!(
            after.tags.track_total,
            Some(12),
            "Vorbis では総数(TRACKTOTAL)が独立して残る"
        );
    }

    /// read_comment は COMMENT が無いとき DESCRIPTION をコメントとして読む。その場合に
    /// comment をクリアしても DESCRIPTION が残って再読込で復活しないことを保証する
    /// （read のフォールバック対象と clear の削除対象を一致させた修正の回帰防止）。
    #[test]
    fn clearing_comment_also_removes_description_on_vorbis() {
        use crate::metadata::read::read_track;
        use crate::metadata::test_support::flac_temp;

        let path = flac_temp();

        // COMMENT を持たず DESCRIPTION のみを持つ FLAC を用意する
        let mut reader = std::fs::File::open(&path).unwrap();
        let mut f = FlacFile::read_from(&mut reader, ParseOptions::default()).unwrap();
        drop(reader);
        let mut vc = VorbisComments::new();
        vc.insert("DESCRIPTION".to_string(), "desc only".to_string());
        f.set_vorbis_comments(vc);
        f.save_to_path(&path, WriteOptions::default()).unwrap();

        // read では DESCRIPTION がコメントとして見える
        let before = read_track(&path, None).unwrap();
        assert_eq!(
            before.tags.comment.as_deref(),
            Some("desc only"),
            "DESCRIPTION がコメントとして読めるべき"
        );

        // comment をクリアすると DESCRIPTION も消え、再読込で復活しないこと
        clear_track_fields(&path, &["comment".to_string()], false).expect("クリア成功");
        let after = read_track(&path, None).unwrap();
        assert_eq!(
            after.tags.comment, None,
            "DESCRIPTION が残りコメントが復活している"
        );
    }

    /// SkipExisting で「COMMENT 無し・DESCRIPTION のみ」の Vorbis ファイルに別コメントを書いても、
    /// 既存コメント(DESCRIPTION 由来でユーザーに見えている値)を上書きしないことを保証する
    /// （read_comment のフォールバックと skip 判定を一致させた修正の回帰防止）。
    #[test]
    fn skip_mode_preserves_description_only_comment_on_vorbis() {
        use crate::metadata::read::read_track;
        use crate::metadata::test_support::flac_temp;

        let path = flac_temp();

        // COMMENT を持たず DESCRIPTION のみを持つ FLAC を用意する
        let mut reader = std::fs::File::open(&path).unwrap();
        let mut f = FlacFile::read_from(&mut reader, ParseOptions::default()).unwrap();
        drop(reader);
        let mut vc = VorbisComments::new();
        vc.insert("DESCRIPTION".to_string(), "orig desc".to_string());
        f.set_vorbis_comments(vc);
        f.save_to_path(&path, WriteOptions::default()).unwrap();

        // skip モードで別コメントを書いても、既存(DESCRIPTION 由来)コメントは温存される
        let mut c = MetadataCandidate::empty("test");
        c.comment = Some("new comment".to_string());
        write_track(&path, &c, WriteMode::SkipExisting, false).unwrap();

        let md = read_track(&path, None).unwrap();
        assert_eq!(
            md.tags.comment.as_deref(),
            Some("orig desc"),
            "skip モードで DESCRIPTION のみのコメントが上書きされた"
        );
    }

    /// detect_mime が WebP と判定する最小バイト列（RIFF....WEBP）。
    /// 実画像である必要はない（タグへの MIME 往復・MP4 ガードの検証用）。
    fn fake_webp_bytes() -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&[0, 0, 0, 0]);
        v.extend_from_slice(b"WEBP");
        v.extend_from_slice(b"VP8 test-bytes");
        v
    }

    fn webp_temp() -> tempfile::TempPath {
        let mut f = tempfile::Builder::new().suffix(".webp").tempfile().unwrap();
        f.write_all(&fake_webp_bytes()).unwrap();
        f.into_temp_path()
    }

    /// FLAC は WebP カバーを格納でき、image/webp の MIME がそのまま往復する。
    #[test]
    fn webp_artwork_roundtrips_on_flac() {
        use crate::metadata::read::artwork_data_url;
        use crate::metadata::test_support::flac_temp;

        let path = flac_temp();
        let webp = webp_temp();
        set_track_artwork(&path, &webp, false).expect("FLAC は WebP カバーを格納できる");

        let url = artwork_data_url(&path, 0, None)
            .expect("読み取り成功")
            .expect("data URL が得られる");
        assert!(
            url.starts_with("data:image/webp;base64,"),
            "WebP の MIME が往復していない: {url}"
        );
    }

    /// MP4(covr) は WebP 非対応のため、WebP カバー設定は明確な Artwork エラーになり、
    /// lofty の低レベルエラーをそのまま返さず原本も壊さないことを保証する。
    #[test]
    fn webp_artwork_rejected_on_mp4() {
        use crate::metadata::test_support::m4a_temp;

        let path = m4a_temp();
        let webp = webp_temp();
        let err = set_track_artwork(&path, &webp, false).expect_err("MP4+WebP は失敗するべき");
        assert!(
            matches!(err, WriteError::Artwork(_)),
            "MP4+WebP は明確な Artwork エラーになるべき: {err:?}"
        );
    }

    /// 【同期歌詞】FLAC/OGG/Opus で plain+synced を書いた後、write_track(タイトル変更)と
    /// set_track_artwork を通しても synced/plain が保持されることを保証する。
    ///
    /// Vorbis系の汎用 Tag 変換では非マップキー SYNCEDLYRICS が脱落するため、safe_apply で
    /// 退避→再注入している。その回帰防止（plain は ItemKey マップで保持、synced は退避経路で保持）。
    #[test]
    fn vorbis_synced_lyrics_preserved_through_write_track_and_artwork() {
        use crate::metadata::read::{read_embedded_lyrics, read_track};
        use crate::metadata::test_support::{cover_png_temp, flac_temp, ogg_temp, opus_temp};

        let cases = [
            ("flac", flac_temp()),
            ("ogg", ogg_temp()),
            ("opus", opus_temp()),
        ];
        for (label, path) in cases {
            // 同期(タイムタグ付き)+非同期を書き込む
            write_lyrics(
                &path,
                Some("plain body"),
                Some("[00:01.00] line a\n[00:02.50] line b"),
                WriteMode::Overwrite,
                false,
            )
            .unwrap_or_else(|e| panic!("{label}: 歌詞書込が失敗: {e}"));

            // メタデータ書込（タイトル変更）を通す → safe_apply の退避/再注入が働くはず
            let mut c = MetadataCandidate::empty("test");
            c.title = Some("New Title".to_string());
            write_track(&path, &c, WriteMode::Overwrite, false)
                .unwrap_or_else(|e| panic!("{label}: write_track が失敗: {e}"));

            // アートワーク設定も safe_apply 経由 → ここでも同期歌詞を失わないこと
            let cover = cover_png_temp();
            set_track_artwork(&path, &cover, false)
                .unwrap_or_else(|e| panic!("{label}: set_track_artwork が失敗: {e}"));

            let emb = read_embedded_lyrics(&path)
                .unwrap_or_else(|e| panic!("{label}: 歌詞読取が失敗: {e}"));
            assert_eq!(
                emb.plain.as_deref(),
                Some("plain body"),
                "{label}: 非同期歌詞が保持される"
            );
            let synced = emb
                .synced
                .unwrap_or_else(|| panic!("{label}: 同期歌詞が保持されるべき"));
            assert!(
                synced.contains("line a") && synced.contains("line b"),
                "{label}: 同期歌詞本文が保持される"
            );
            assert!(
                synced.contains("[00:01.00]"),
                "{label}: タイムタグが保持される"
            );

            // タイトル変更も反映されていること（歌詞退避が他項目の書込を妨げない）
            let md = read_track(&path, None).unwrap();
            assert_eq!(
                md.tags.title.as_deref(),
                Some("New Title"),
                "{label}: タイトル更新"
            );
        }
    }

    /// 全フィールド往復検証で使う共通候補（全項目を埋める）。
    fn full_candidate() -> MetadataCandidate {
        let mut c = MetadataCandidate::empty("test");
        c.title = Some("My Title".to_string());
        c.artist = Some("My Artist".to_string());
        c.album = Some("My Album".to_string());
        c.album_artist = Some("My Album Artist".to_string());
        c.track_number = Some(4);
        c.track_total = Some(10);
        c.disc_number = Some(1);
        c.disc_total = Some(2);
        c.genre = Some("My Genre".to_string());
        c.year = Some(2021);
        c.composer = Some("My Composer".to_string());
        c.comment = Some("My Comment".to_string());
        c
    }

    /// 1ファイルへ全フィールドを書いて読み戻し、全項目の往復を検証する。
    fn assert_full_roundtrip(path: &Path, label: &str) {
        let c = full_candidate();
        write_track(path, &c, WriteMode::Overwrite, false)
            .unwrap_or_else(|e| panic!("{label}: write_track が失敗: {e}"));
        let t = crate::metadata::read::read_track(path, None)
            .unwrap_or_else(|e| panic!("{label}: read_track が失敗: {e}"))
            .tags;
        assert_eq!(t.title.as_deref(), Some("My Title"), "{label}: title");
        assert_eq!(t.artist.as_deref(), Some("My Artist"), "{label}: artist");
        assert_eq!(t.album.as_deref(), Some("My Album"), "{label}: album");
        assert_eq!(
            t.album_artist.as_deref(),
            Some("My Album Artist"),
            "{label}: album_artist"
        );
        assert_eq!(t.track_number, Some(4), "{label}: track_number");
        assert_eq!(t.track_total, Some(10), "{label}: track_total");
        assert_eq!(t.disc_number, Some(1), "{label}: disc_number");
        assert_eq!(t.disc_total, Some(2), "{label}: disc_total");
        assert_eq!(t.genre.as_deref(), Some("My Genre"), "{label}: genre");
        assert_eq!(t.year, Some(2021), "{label}: year");
        assert_eq!(
            t.composer.as_deref(),
            Some("My Composer"),
            "{label}: composer"
        );
        assert_eq!(t.comment.as_deref(), Some("My Comment"), "{label}: comment");
    }

    /// 【全フィールド往復】各形式で全タグ項目が write→read で往復することを保証する。
    /// 特に Vorbis の track_total(TRACKTOTAL)、MP4 の trkn/disk、year(DATE/©day) の往復を確認する。
    /// WAV(ID3v2) の往復は既存の write_then_read_roundtrip / year_and_album_artist_roundtrip が担保する。
    #[test]
    fn full_field_roundtrip_all_formats() {
        use crate::metadata::test_support::{
            flac_temp, m4a_temp, mp3_temp, oga_temp, ogg_temp, opus_temp,
        };

        assert_full_roundtrip(&flac_temp(), "flac");
        assert_full_roundtrip(&ogg_temp(), "ogg");
        assert_full_roundtrip(&oga_temp(), "oga");
        assert_full_roundtrip(&opus_temp(), "opus");
        assert_full_roundtrip(&mp3_temp(), "mp3");
        assert_full_roundtrip(&m4a_temp(), "m4a");
    }

    /// 【アートワーク】FLAC/MP4 で set_track_artwork→has_artwork=true、remove で全削除されることを保証する。
    #[test]
    fn artwork_set_and_remove_flac_and_mp4() {
        use crate::metadata::read::{artwork_data_url, read_track};
        use crate::metadata::test_support::{cover_png_temp, flac_temp, m4a_temp};

        let cases = [("flac", flac_temp()), ("m4a", m4a_temp())];
        for (label, path) in cases {
            let cover = cover_png_temp();
            set_track_artwork(&path, &cover, false)
                .unwrap_or_else(|e| panic!("{label}: set_track_artwork が失敗: {e}"));

            let md = read_track(&path, None).unwrap();
            assert!(md.has_artwork, "{label}: set 後は has_artwork=true");
            assert_eq!(md.artwork_count, 1, "{label}: アートワークは1枚");
            let url = artwork_data_url(&path, 0, None).unwrap();
            assert!(url.is_some(), "{label}: Data URL が取得できる");

            remove_track_artwork(&path, false)
                .unwrap_or_else(|e| panic!("{label}: remove_track_artwork が失敗: {e}"));
            let md = read_track(&path, None).unwrap();
            assert!(!md.has_artwork, "{label}: remove 後は has_artwork=false");
            assert_eq!(md.artwork_count, 0, "{label}: 全アートワークが削除される");
        }
    }
}
