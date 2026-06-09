//! LRC（同期歌詞）テキストの解析・変換ユーティリティ。
//!
//! 歌詞には2種類ある:
//! - 非同期歌詞: 時間情報を持たないプレーンテキスト（USLT / ©lyr / UNSYNCEDLYRICS）
//! - 同期歌詞(LRC): `[mm:ss.xx]歌詞` 形式で各行に時間が付く（SYLT / SYNCEDLYRICS）
//!
//! このモジュールは両者の相互変換と判定を担う:
//! - `lrc_to_plain`: 同期歌詞 → 非同期歌詞（タイムタグを除去）
//! - `parse_lrc`: 同期歌詞 → (ミリ秒, テキスト) の並び（SYLT 等への埋め込み用）
//! - `format_lrc`: (ミリ秒, テキスト) の並び → 同期歌詞文字列（SYLT 読み取りの表示用）
//! - `has_timestamps`: テキストがタイムタグを含むか（非同期欄への混入検知・同期判定）

/// 1行の先頭にある連続したタイムタグ `[mm:ss.xx]`（複数可）を解析し、
/// `(各タイムタグのミリ秒, タグを除いた本文)` を返す。
///
/// - 複数タイムタグ（`[00:01.00][00:05.00]歌詞`）に対応する。
/// - 先頭がタイムタグでない行（本文のみ、ID タグ行など）は `None`。
fn parse_line(line: &str) -> Option<(Vec<u32>, String)> {
    let mut rest = line.trim();
    let mut stamps = Vec::new();
    // 先頭の連続するタイムタグをすべて取り出す
    while rest.starts_with('[') {
        let Some(close) = rest.find(']') else { break };
        match parse_timestamp(&rest[1..close]) {
            Some(ms) => {
                stamps.push(ms);
                rest = rest[close + 1..].trim_start();
            }
            // 数字でない（ID タグ等）ならタイムタグではないので打ち切る
            None => break,
        }
    }
    if stamps.is_empty() {
        None
    } else {
        Some((stamps, rest.to_string()))
    }
}

/// `"mm:ss.xx"` / `"mm:ss"` / `"mm:ss.xxx"` をミリ秒へ変換する。
/// `by` `ar` `length` など数字以外を含むタグは `None`（ID タグとして扱える）。
fn parse_timestamp(s: &str) -> Option<u32> {
    let (min_part, rest) = s.split_once(':')?;
    let minutes: u32 = min_part.trim().parse().ok()?;
    let (sec_part, frac_part) = match rest.split_once('.') {
        Some((sec, frac)) => (sec, Some(frac)),
        None => (rest, None),
    };
    let seconds: u32 = sec_part.parse().ok()?;
    if seconds >= 60 {
        return None; // 秒が 60 以上は不正なタイムタグ
    }
    let millis = match frac_part {
        Some(frac) => {
            // `.x`=100ms / `.xx`=10ms / `.xxx`=1ms 単位。先頭3桁を採り右0埋めで ms 化する。
            let digits: String = frac.chars().take(3).collect();
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            format!("{digits:0<3}").parse().ok()?
        }
        None => 0,
    };
    // 分が極端に大きい不正タグ(外部ファイル由来)での u32 乗算オーバーフローを防ぐ
    // (debug ビルドのパニック・release ビルドの静かなラップの両方を回避)。
    minutes
        .checked_mul(60_000)
        .and_then(|ms| ms.checked_add(seconds * 1_000 + millis))
}

/// `[xxx:...]` の `xxx` が LRC 標準の ID タグキーなら ID タグ行（`[by:...]` `[ti:...]` 等）。
/// 歌詞中の `[Verse: 1]` `[Chorus: repeat]` のような見出しを誤除去しないよう、既知キーに限定する。
fn is_id_tag(line: &str) -> bool {
    line.trim()
        .strip_prefix('[')
        .and_then(|r| r.find(':').map(|i| &r[..i]))
        .map(|tag| {
            matches!(
                tag.trim().to_ascii_lowercase().as_str(),
                "ti" | "ar" | "al" | "au" | "by" | "offset" | "length" | "re" | "ve" | "lang" | "#"
            )
        })
        .unwrap_or(false)
}

/// 同期歌詞(LRC)を非同期歌詞（時間情報なしのプレーンテキスト）へ変換する。
/// タイムタグ・ID タグを除去し、本文だけを改行で連結する。
pub fn lrc_to_plain(lrc: &str) -> String {
    lrc.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            match parse_line(trimmed) {
                // タイムタグ付き行 → 本文のみ採用（空本文は捨てる）
                Some((_, text)) => (!text.is_empty()).then_some(text),
                // タイムタグ無し行 → ID タグは捨て、本文はそのまま残す
                None => (!is_id_tag(trimmed)).then(|| trimmed.to_string()),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 同期歌詞(LRC)を `(ミリ秒, テキスト)` の昇順リストへ解析する（SYLT 等への埋め込み用）。
/// タイムタグの無い行・ID タグ行は除外する。
pub fn parse_lrc(lrc: &str) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    for line in lrc.lines() {
        if let Some((stamps, text)) = parse_line(line.trim()) {
            for ms in stamps {
                out.push((ms, text.clone()));
            }
        }
    }
    out.sort_by_key(|(ms, _)| *ms);
    out
}

/// `(ミリ秒, テキスト)` の並びを LRC 文字列へ整形する（SYLT 読み取り結果の表示用）。
pub fn format_lrc(lines: &[(u32, String)]) -> String {
    lines
        .iter()
        .map(|(ms, text)| {
            // 本文が空の行はタイムタグのみ出力する（末尾スペースを付けない。whisper の format_lrc_line と統一）
            if text.is_empty() {
                format_timestamp(*ms)
            } else {
                format!("{} {text}", format_timestamp(*ms))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// ミリ秒を `[mm:ss.xx]`（センチ秒）へ整形する。
fn format_timestamp(ms: u32) -> String {
    let total_cs = ms / 10; // センチ秒（端数は切り捨て）
    let cs = total_cs % 100;
    let total_sec = total_cs / 100;
    let sec = total_sec % 60;
    let min = total_sec / 60;
    format!("[{min:02}:{sec:02}.{cs:02}]")
}

/// テキストが LRC タイムタグ `[mm:ss(.xx)]` を含むか。
/// 非同期欄への時間情報の混入検知や、取得歌詞が同期形式かの判定に使う。
pub fn has_timestamps(text: &str) -> bool {
    text.lines().any(|line| parse_line(line.trim()).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_timestamp_variants() {
        assert_eq!(parse_timestamp("00:20.00"), Some(20_000));
        assert_eq!(parse_timestamp("01:05.5"), Some(65_500)); // .5 = 500ms
        assert_eq!(parse_timestamp("00:20"), Some(20_000));
        assert_eq!(parse_timestamp("00:09.99"), Some(9_990));
        assert_eq!(parse_timestamp("01:02.345"), Some(62_345));
        // ID タグや不正値
        assert_eq!(parse_timestamp("by"), None);
        assert_eq!(parse_timestamp("length:03:21"), None);
        assert_eq!(parse_timestamp("00:99"), None);
    }

    #[test]
    fn lrc_to_plain_strips_timestamps_and_id_tags() {
        let lrc = "[by:whisper.cpp]\n[00:00.00] タイトル\n[00:20.00]歌詞です\n素の行\n\n[00:30.00]";
        let plain = lrc_to_plain(lrc);
        assert_eq!(plain, "タイトル\n歌詞です\n素の行");
        // 時間情報は残らない
        assert!(!has_timestamps(&plain));
    }

    #[test]
    fn parse_lrc_sorts_and_expands_multi_tags() {
        let lrc = "[00:02.50]b\n[00:01.00]a\n[00:03.00][00:04.00]c";
        let parsed = parse_lrc(lrc);
        assert_eq!(
            parsed,
            vec![
                (1_000, "a".to_string()),
                (2_500, "b".to_string()),
                (3_000, "c".to_string()),
                (4_000, "c".to_string()),
            ]
        );
    }

    #[test]
    fn format_lrc_roundtrips_through_parse() {
        let lines = vec![(1_000u32, "a".to_string()), (62_340, "b".to_string())];
        let lrc = format_lrc(&lines);
        assert_eq!(lrc, "[00:01.00] a\n[01:02.34] b");
        // 整形 → 再解析で時刻が一致する
        assert_eq!(parse_lrc(&lrc), lines);
    }

    #[test]
    fn has_timestamps_detects_sync_lines() {
        assert!(has_timestamps("[00:01.00]a"));
        assert!(has_timestamps("普通の行\n[00:01.00]a"));
        assert!(!has_timestamps("ただの歌詞\n2行目"));
        assert!(!has_timestamps("[by:whisper.cpp]")); // ID タグのみは同期ではない
    }

    #[test]
    fn parse_timestamp_rejects_overflowing_minutes() {
        // 分が極端に大きい不正タグは u32 オーバーフローせず None（パニックしない）
        assert_eq!(parse_timestamp("71583:00.00"), None);
        assert_eq!(parse_timestamp("999999:00"), None);
    }

    #[test]
    fn format_lrc_omits_trailing_space_for_empty_body() {
        // 本文ゼロの行は末尾スペースを付けずタイムタグのみ
        assert_eq!(format_lrc(&[(30_000, String::new())]), "[00:30.00]");
        assert_eq!(
            format_lrc(&[(1_000, "hello".to_string())]),
            "[00:01.00] hello"
        );
    }

    #[test]
    fn lrc_to_plain_keeps_section_headers_with_colon() {
        // [Verse: 1] 等の見出しは ID タグ誤判定で消さない（既知キーのみ除去）
        let lrc = "[by:whisper.cpp]\n[Verse: 1]\n[00:05.00]歌詞";
        let plain = lrc_to_plain(lrc);
        assert!(plain.contains("[Verse: 1]"), "歌詞見出しは残す");
        assert!(!plain.contains("by:"), "標準 ID タグは除去");
        assert!(plain.contains("歌詞"));
    }
}
