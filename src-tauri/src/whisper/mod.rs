//! Whisper（whisper.cpp）による音声からの同期歌詞(LRC)自動生成。
//!
//! 要件④: ローカルLLMで音楽ファイルから歌詞のタイミングを取得し同期歌詞を作成する。
//! whisper-cli バイナリと GGML モデルを {install}/data 配下にダウンロードして使用する。
//! 音声は ffmpeg で 16kHz mono にデコードしてから whisper にかける（whisper-cli -olrc）。

pub mod download;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use thiserror::Error;

use std::time::Duration;

use crate::ffmpeg::locate::{bin_dir, models_dir};
use crate::ffmpeg::{exe_name, output_with_timeout};

/// 作業用一時名のための連番（プロセスIDと併用して衝突を避ける）。
static WORK_COUNTER: AtomicU64 = AtomicU64::new(0);

/// 作業ディレクトリを Drop 時に削除する RAII ガード。
/// 成功・失敗・パニックのいずれでも一時ファイルを残さない。
struct WorkDir(PathBuf);

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 利用可能な Whisper モデル定義。
pub struct ModelDef {
    pub id: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    pub label: &'static str,
}

/// 提供するモデル一覧（小さいほど高速・低精度）。
pub const MODELS: &[ModelDef] = &[
    ModelDef {
        id: "tiny",
        file: "ggml-tiny.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin",
        label: "Tiny（最速・低精度・約78MB）",
    },
    ModelDef {
        id: "base",
        file: "ggml-base.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin",
        label: "Base（標準・約148MB）",
    },
    ModelDef {
        id: "small",
        file: "ggml-small.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin",
        label: "Small（高精度・低速・約488MB）",
    },
];

/// ID からモデル定義を引く。
pub fn model_def(id: &str) -> Option<&'static ModelDef> {
    MODELS.iter().find(|m| m.id == id)
}

/// Whisper 処理のエラー。
#[derive(Debug, Error)]
pub enum WhisperError {
    #[error("whisper 本体が見つかりません。設定からダウンロードしてください。")]
    BinaryMissing,
    #[error("モデルが見つかりません。設定からダウンロードしてください。")]
    ModelMissing,
    #[error("ffmpeg が必要です。設定からダウンロードしてください。")]
    FfmpegMissing,
    #[error("音声のデコードに失敗しました: {0}")]
    Decode(String),
    #[error("whisper の実行に失敗しました: {0}")]
    Run(String),
    #[error("入出力エラー: {0}")]
    Io(String),
}

impl From<std::io::Error> for WhisperError {
    fn from(e: std::io::Error) -> Self {
        WhisperError::Io(e.to_string())
    }
}

/// whisper-cli 実行ファイルを検出する（新旧の名前に対応）。
pub fn locate_binary(app: &tauri::AppHandle) -> Option<PathBuf> {
    let bin = bin_dir(app)?;
    for name in ["whisper-cli", "main"] {
        let candidate = bin.join(exe_name(name));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// モデルファイルのパス（存在する場合のみ Some）。
pub fn model_path(app: &tauri::AppHandle, model_id: &str) -> Option<PathBuf> {
    let def = model_def(model_id)?;
    let path = models_dir(app)?.join(def.file);
    path.is_file().then_some(path)
}

/// モデルの表示情報（フロント向け）。
#[derive(Debug, Serialize)]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
    pub downloaded: bool,
}

/// Whisper の状況（本体の有無・モデル一覧と取得状況）。
#[derive(Debug, Serialize)]
pub struct WhisperStatus {
    pub binary_available: bool,
    pub models: Vec<ModelInfo>,
}

/// 現在の Whisper 利用状況を返す。
pub fn status(app: &tauri::AppHandle) -> WhisperStatus {
    let models = MODELS
        .iter()
        .map(|m| ModelInfo {
            id: m.id.to_string(),
            label: m.label.to_string(),
            downloaded: model_path(app, m.id).is_some(),
        })
        .collect();
    WhisperStatus {
        binary_available: locate_binary(app).is_some(),
        models,
    }
}

/// 歌詞生成の作業ディレクトリの親。`{install}/data/tmp` を優先し、アンインストール時の
/// `RMDir /r data` で確実に消える場所に置く（デコードした音声=元曲の復号コピーを残さない）。
/// アプリデータディレクトリを取得できない場合のみ OS の一時領域へフォールバックする。
fn work_root(app: &tauri::AppHandle) -> PathBuf {
    crate::ffmpeg::locate::data_dir(app)
        .map(|d| d.join("tmp"))
        .unwrap_or_else(std::env::temp_dir)
}

/// クラッシュ・強制終了などで Drop が走らず残った孤児作業ディレクトリを掃除する。
/// 自プロセスが使用中のもの(`tagmusic-whisper-<pid>-`)は除外し、失敗は無視する(best-effort)。
/// アプリの多重起動時に「別インスタンスが現在使用中の作業ディレクトリ」を
/// 別 PID の掃除処理が消してしまわないよう、更新から十分に時間が経った(=明らかに孤児の)
/// ものだけを削除対象にする。
fn cleanup_stale_work_dirs(app: &tauri::AppHandle) {
    let Ok(entries) = std::fs::read_dir(work_root(app)) else {
        return;
    };
    let self_prefix = format!("tagmusic-whisper-{}-", std::process::id());
    // 1回の生成は whisper のタイムアウト(1800秒)で必ず打ち切られるため、
    // それを上回る 1 時間を孤児判定のしきい値にすれば使用中ディレクトリは消さない。
    let stale_after = Duration::from_secs(60 * 60);
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("tagmusic-whisper-") || name.starts_with(&self_prefix) {
            continue;
        }
        // 更新時刻を取得できない・未来時刻(クロックずれ)のものは安全側に倒して残す
        let is_stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|mtime| now.duration_since(mtime).ok())
            .map(|age| age >= stale_after)
            .unwrap_or(false);
        if is_stale {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// 音声から同期歌詞(LRC)を生成する。
///
/// ffmpeg で 16kHz mono WAV にデコード → whisper-cli で LRC 出力 → その内容を返す。
pub fn generate_synced_lyrics(
    app: &tauri::AppHandle,
    audio: &Path,
    model_id: &str,
    language: &str,
) -> Result<String, WhisperError> {
    let whisper = locate_binary(app).ok_or(WhisperError::BinaryMissing)?;
    let model = model_path(app, model_id).ok_or(WhisperError::ModelMissing)?;
    let tools = crate::ffmpeg::find(app).ok_or(WhisperError::FfmpegMissing)?;

    // 前回クラッシュ等で Drop が走らず残った孤児作業ディレクトリをここで掃除する
    cleanup_stale_work_dirs(app);

    // 衝突しない作業ディレクトリを {install}/data/tmp 配下に作る（アンインストールで確実に消える）
    let unique = format!(
        "{}-{}",
        std::process::id(),
        WORK_COUNTER.fetch_add(1, Ordering::SeqCst)
    );
    let root = work_root(app);
    std::fs::create_dir_all(&root)?;
    let work = root.join(format!("tagmusic-whisper-{unique}"));
    std::fs::create_dir_all(&work)?;
    // 成功・失敗・パニックのいずれでも作業ディレクトリを確実に削除する
    let _work_guard = WorkDir(work.clone());

    run_pipeline(&tools.ffmpeg, &whisper, &model, audio, &work, language)
}

fn run_pipeline(
    ffmpeg: &Path,
    whisper: &Path,
    model: &Path,
    audio: &Path,
    work: &Path,
    language: &str,
) -> Result<String, WhisperError> {
    let wav = work.join("input.wav");
    let out_prefix = work.join("out");
    let lrc = work.join("out.lrc");

    // 1. ffmpeg で 16kHz mono WAV にデコード（ハング検知のためタイムアウト付き）
    let mut decode = Command::new(ffmpeg);
    decode.args(["-v", "error", "-y", "-i"]);
    decode.arg(audio);
    decode.args(["-ar", "16000", "-ac", "1", "-f", "wav"]);
    decode.arg(&wav);
    let output = output_with_timeout(&mut decode, Duration::from_secs(600))
        .map_err(|e| WhisperError::Decode(e.to_string()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim();
        return Err(WhisperError::Decode(if detail.is_empty() {
            "ffmpeg が音声をデコードできませんでした".to_string()
        } else {
            format!("ffmpeg が音声をデコードできませんでした: {detail}")
        }));
    }

    // 2. whisper-cli で LRC を生成
    //    -np: 余計な出力を抑制 / -l: 言語（既定の英語固定を避ける）
    //    -t: スレッド数（既定は4に制限されるため、利用可能コア数を渡して高速化）
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let mut wcmd = Command::new(whisper);
    wcmd.arg("-m").arg(model);
    wcmd.arg("-f").arg(&wav);
    wcmd.args(["-olrc", "-np"]);
    wcmd.arg("-l").arg(language);
    wcmd.arg("-t").arg(threads.to_string());
    wcmd.arg("-of").arg(&out_prefix);
    // whisper-cli も他の外部プロセスと同様にタイムアウト付きで起動する。
    // 破損・無音・極端に長い音声でハングしても呼び出しスレッドを永久固定させず、
    // 確実に kill して WorkDir ガードで作業ディレクトリを解放する。
    // small モデル＋長尺音声の正当な処理を誤って打ち切らないよう上限は十分長く取る。
    let output = output_with_timeout(&mut wcmd, Duration::from_secs(1800))
        .map_err(|e| WhisperError::Run(e.to_string()))?;
    if !output.status.success() {
        // 失敗時は whisper の stderr 末尾を添えて原因を分かりやすくする
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        let suffix = if detail.is_empty() {
            String::new()
        } else {
            format!(": {detail}")
        };
        return Err(WhisperError::Run(format!(
            "whisper-cli がエラーを返しました{suffix}"
        )));
    }

    // 3. 生成された .lrc を読み取り、整形して返す
    // 無歌詞・無音だと whisper が .lrc を作らないことがあるため、不在は「歌詞なし」(空)として扱う
    match std::fs::read_to_string(&lrc) {
        Ok(text) => Ok(clean_lrc(&text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(WhisperError::Io(format!("LRC 読み取り: {e}"))),
    }
}

/// whisper が出力した LRC を整形する。
/// - `[by:...]` 等の ID タグ行を除去する（`[mm:ss]` のタイムタグは残す）
/// - 冒頭 `[00:00.00] "` のダブルクォーテーションのみの誤検出行を除去する
/// - タイムタグ `[mm:ss.xx]` の直後に半角スペースを1つ入れて歌詞と分離する
fn clean_lrc(raw: &str) -> String {
    raw.lines()
        .filter(|l| !l.trim().is_empty())
        .filter(|l| !is_id_tag_line(l))
        .filter(|l| !is_leading_quote_artifact(l))
        .map(format_lrc_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// `[xx:...]` で xx が英字のみ（by, ar, ti, al, length 等）なら LRC の ID タグ行。
/// タイムタグ（`[00:20.00]` など、先頭が数字）は ID タグではない。
///
/// 注: `lyrics::text::is_id_tag` は LRC 標準キーに限定するが、本関数は whisper-cli `-olrc` の
/// 出力整形専用で、入力は必ずタイムタグ行か `[by:...]` ヘッダのみ（`[Verse: 1]` 等の見出しは
/// ASR 出力に現れない）。そのため英字のみ判定で安全であり、基準が異なるのは意図的。
/// 別経路の LRC（人手作成・LRCLIB 等）に流用する場合は text::is_id_tag に揃えること。
fn is_id_tag_line(line: &str) -> bool {
    line.trim()
        .strip_prefix('[')
        .and_then(|rest| rest.find(':').map(|i| &rest[..i]))
        .map(|tag| !tag.is_empty() && tag.chars().all(|c| c.is_ascii_alphabetic()))
        .unwrap_or(false)
}

/// 冒頭 `[00:00.00]` にダブルクォーテーションのみが付いた誤検出行か。
/// whisper は曲頭の無音・イントロを `[00:00.00] "` のように出力することがある。
/// 歌詞中の引用符は保持したいので、タイムスタンプが 00:00.00 かつテキストが
/// ダブルクォーテーション1文字のみ、という特定パターンに限って除去する。
fn is_leading_quote_artifact(line: &str) -> bool {
    match line.trim().strip_prefix("[00:00.00]") {
        Some(rest) => {
            let text = rest.trim();
            // 半角・全角いずれかのダブルクォーテーション1文字のみ
            text == "\"" || text == "\u{201C}" || text == "\u{201D}"
        }
        None => false,
    }
}

/// タイムタグ `[...]` の直後に半角スペースを1つだけ入れる（既存の空白は正規化）。
fn format_lrc_line(line: &str) -> String {
    let line = line.trim_end();
    match line.find(']') {
        Some(close) => {
            let (ts, rest) = line.split_at(close + 1);
            let rest = rest.trim_start();
            if rest.is_empty() {
                ts.to_string()
            } else {
                format!("{ts} {rest}")
            }
        }
        None => line.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_tag_vs_timestamp() {
        // 英字タグは ID タグ（除去対象）
        assert!(is_id_tag_line("[by:whisper.cpp]"));
        assert!(is_id_tag_line("[length:03:21]"));
        // 数字始まりのタイムタグは ID タグではない（残す）
        assert!(!is_id_tag_line("[00:20.00]歌詞"));
        assert!(!is_id_tag_line("歌詞のみ"));
    }

    #[test]
    fn clean_lrc_strips_tags_and_normalizes_space() {
        let raw = "[by:whisper.cpp]\n[00:00.00]タイトル\n[00:20.00]歌詞です\n[00:25.00] 既にスペース\n\n[00:30.00]";
        let out = clean_lrc(raw);
        // ID タグ行は除去
        assert!(!out.contains("[by:"));
        // タイムタグ直後に半角スペース1つ
        assert!(out.contains("[00:20.00] 歌詞です"));
        assert!(out.contains("[00:00.00] タイトル"));
        // 既存スペースは重複させない
        assert!(out.contains("[00:25.00] 既にスペース"));
        assert!(!out.contains("[00:25.00]  "));
        // 歌詞なしのタイムタグのみ行はそのまま（末尾スペースを付けない）
        assert!(out.lines().any(|l| l == "[00:30.00]"));
        // 空行は除去
        assert!(!out.contains("\n\n"));
    }

    #[test]
    fn clean_lrc_removes_leading_quote_artifact() {
        // 冒頭 [00:00.00] のダブルクォーテーションのみの行は除去し、歌詞中の引用符は残す
        let raw =
            "[00:00.00] \"\n[00:05.00]本当の歌詞\n[00:10.00] \"愛してる\"と言った";
        let out = clean_lrc(raw);
        // 冒頭のダブルクォーテーションのみの誤検出行は消える
        assert!(!out.lines().any(|l| l == "[00:00.00] \""));
        // 通常の歌詞は残す
        assert!(out.contains("[00:05.00] 本当の歌詞"));
        // 歌詞中のダブルクォーテーションは保持する
        assert!(out.contains("[00:10.00] \"愛してる\"と言った"));
    }

    #[test]
    fn clean_lrc_keeps_quoted_lyric_at_zero() {
        // [00:00.00] でも引用符のみでなく歌詞があれば残す
        let raw = "[00:00.00] \"始まりの歌\"";
        let out = clean_lrc(raw);
        assert!(out.contains("[00:00.00] \"始まりの歌\""));
    }
}
