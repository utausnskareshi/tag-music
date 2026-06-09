import { useEffect, useState } from "react";
import { Download, Loader2, Save, Sparkles } from "lucide-react";

import { ErrorMessage } from "@/components/error-message";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ffmpegStatus, whisperStatus } from "@/lib/api";
import { useTracksStore } from "@/lib/store";
import type { TrackMetadata, WhisperStatus } from "@/lib/types";
import { cn } from "@/lib/utils";

/**
 * トラックの歌詞編集パネル。
 * 非同期歌詞と同期歌詞(LRC)の2欄を持ち、いずれもユーザーが自由に編集できる。
 * 既存の埋め込み歌詞を初期表示し、LRCLIB 取得 / Whisper 生成で欄を更新できる。
 * 埋め込み済みとの差分は「変更あり」として強調する。WebM は書込不可のため非活性。
 * 状態は store にトラック単位で保持するため、ポップオーバーを閉じても消えない。
 */
export function LyricsPanel({ track }: { track: TrackMetadata }) {
  const path = track.path;
  const embedded = useTracksStore((s) => s.embeddedLyrics[path]);
  const draft = useTracksStore((s) => s.lyricsDraft[path]);
  const busy = useTracksStore((s) => s.lyricsBusy[path]);
  const error = useTracksStore((s) => s.lyricsError[path]);
  const message = useTracksStore((s) => s.lyricsMessage[path]);
  const writing = useTracksStore((s) => s.writing);
  const whisperModel = useTracksStore((s) => s.whisperModel);
  const whisperLang = useTracksStore((s) => s.whisperLang);
  const loadEmbeddedLyrics = useTracksStore((s) => s.loadEmbeddedLyrics);
  const setLyricsDraft = useTracksStore((s) => s.setLyricsDraft);
  const fetchTrackLyrics = useTracksStore((s) => s.fetchTrackLyrics);
  const generateTrackLyrics = useTracksStore((s) => s.generateTrackLyrics);
  const applyLyrics = useTracksStore((s) => s.applyLyrics);

  const loading = busy === "fetch";
  const generating = busy === "generate";
  const isWebm = track.engine === "ffmpeg"; // WebM は歌詞タグ非対応

  // パネル表示時に既存の埋め込み歌詞を読み込む（WebM は対象外）
  useEffect(() => {
    if (!isWebm) void loadEmbeddedLyrics(path);
  }, [path, isWebm, loadEmbeddedLyrics]);

  // 生成に必要な依存（Whisper 本体・モデル・ffmpeg）の準備状況（表示用・都度取得）
  const [whisper, setWhisper] = useState<WhisperStatus | null>(null);
  const [ffmpegReady, setFfmpegReady] = useState(false);
  useEffect(() => {
    // パネルは開閉で再マウントされるため、未解決のまま閉じた場合に古い結果を捨てる
    let cancelled = false;
    whisperStatus()
      .then((s) => {
        if (!cancelled) setWhisper(s);
      })
      .catch((e) => console.warn("Whisper 状態の取得に失敗しました:", e));
    ffmpegStatus()
      .then((s) => {
        if (!cancelled) setFfmpegReady(s.available);
      })
      .catch((e) => console.warn("ffmpeg 状態の取得に失敗しました:", e));
    return () => {
      cancelled = true;
    };
  }, []);

  const binaryReady = whisper?.binary_available ?? false;
  const modelReady =
    whisper?.models.find((m) => m.id === whisperModel)?.downloaded ?? false;
  const whisperReady = binaryReady && modelReady && ffmpegReady;

  // WebM はタグ書込に非対応のため、編集 UI を出さない
  if (isWebm) {
    return (
      <p className="text-sm text-muted-foreground">
        WebM は歌詞タグの書き込みに対応していません。
      </p>
    );
  }

  const draftPlain = draft?.plain ?? "";
  const draftSynced = draft?.synced ?? "";
  const embPlain = embedded?.plain ?? "";
  const embSynced = embedded?.synced ?? "";
  const plainChanged = draftPlain !== embPlain;
  const syncedChanged = draftSynced !== embSynced;
  const dirty = plainChanged || syncedChanged;
  const hasEmbedded = embPlain !== "" || embSynced !== "";
  // 同期歌詞欄に時間タグ [mm:ss.xx] が無い場合、適用しても同期歌詞は書き込まれない（既存は保持）。
  // バックエンド(write_lyrics)の has_timestamps=parse_line と判定を揃える:
  // 「行頭(trim 後)に [分:秒(.小数)] があり秒<60」の行が1つ以上あるか。
  // 行中のみのタグや秒>=60 を誤って「タイムタグあり」と扱わないようにする。
  const syncedHasTimestamps = draftSynced
    .split(/\r?\n/)
    .some((line) => /^\[\d+:[0-5]?\d(\.\d+)?\]/.test(line.trim()));
  const syncedMissingTimestamps =
    draftSynced.trim() !== "" && !syncedHasTimestamps;
  // 取得・生成・書込のいずれの処理中も編集と各操作を止める
  const editingDisabled = loading || generating || writing;

  const handleFetch = () =>
    void fetchTrackLyrics(
      path,
      track.tags.artist,
      track.tags.title,
      track.tags.album,
    );
  const handleGenerate = () =>
    void generateTrackLyrics(path, whisperModel, whisperLang);

  return (
    <div className="flex flex-col gap-3">
      {/* 取得・生成 */}
      <div className="flex flex-wrap gap-2">
        <Button
          variant="outline"
          size="sm"
          onClick={handleFetch}
          disabled={editingDisabled}
        >
          {loading ? (
            <Loader2 className="size-4 animate-spin" />
          ) : (
            <Download className="size-4" />
          )}
          LRCLIB から取得
        </Button>
        <Button
          variant="outline"
          size="sm"
          onClick={handleGenerate}
          disabled={editingDisabled || !whisperReady}
          title={
            !whisperReady
              ? "Whisper 本体・モデルと ffmpeg が必要です（設定でダウンロード）"
              : undefined
          }
        >
          {generating ? (
            <Loader2 className="size-4 animate-spin" />
          ) : (
            <Sparkles className="size-4" />
          )}
          Whisper で生成
        </Button>
      </div>

      {/* 生成に必要な依存が揃っていない場合の案内（赤＝不足・要対応） */}
      {!whisperReady && (
        <p className="text-xs text-destructive">
          生成には Whisper 本体・モデルと ffmpeg が必要です（設定でダウンロード）。
          {whisper && (
            <>
              {" "}
              本体: {binaryReady ? "○" : "未導入"} ／ モデル({whisperModel}):{" "}
              {modelReady ? "○" : "未取得"} ／ ffmpeg:{" "}
              {ffmpegReady ? "○" : "未導入"}
            </>
          )}
        </p>
      )}
      {generating && (
        <p className="text-xs text-muted-foreground">
          音声を解析中です（曲の長さにより数分かかることがあります）。閉じても処理は継続します。
        </p>
      )}
      {error && <ErrorMessage message={error} />}
      {message && <p className="text-xs text-muted-foreground">{message}</p>}
      {embedded?.plain_has_timestamps && (
        <p className="text-xs text-destructive">
          注意:
          非同期歌詞に時間タグが含まれています。同期歌詞欄へ移すことを検討してください。
        </p>
      )}

      {/* 非同期歌詞 */}
      <LyricsField
        label="非同期歌詞"
        hint="時間情報なし（USLT / ©lyr / UNSYNCEDLYRICS）"
        value={draftPlain}
        changed={plainChanged}
        disabled={editingDisabled}
        placeholder="（非同期歌詞なし）"
        onChange={(v) => setLyricsDraft(path, "plain", v)}
        onRevert={() => setLyricsDraft(path, "plain", embPlain)}
      />

      {/* 同期歌詞 */}
      <LyricsField
        label="同期歌詞 (LRC)"
        hint="[mm:ss.xx] 形式（SYLT / SYNCEDLYRICS）"
        value={draftSynced}
        changed={syncedChanged}
        disabled={editingDisabled}
        placeholder="（同期歌詞なし）"
        mono
        onChange={(v) => setLyricsDraft(path, "synced", v)}
        onRevert={() => setLyricsDraft(path, "synced", embSynced)}
      />

      {/* 同期欄にタイムタグが無い場合の注意（非同期の時間タグ警告と対の逆方向） */}
      {syncedMissingTimestamps && (
        <p className="text-xs text-destructive">
          注意: 同期歌詞欄に時間タグ [mm:ss.xx]
          がありません。このまま適用しても同期歌詞は書き込まれません（既存の同期歌詞は保持されます）。
        </p>
      )}

      {/* 適用（両欄を一括で書き込む。取消は各欄のボタンで行う） */}
      <Button
        className="w-full"
        onClick={() => void applyLyrics(path)}
        disabled={editingDisabled || !dirty}
        title={
          editingDisabled
            ? "取得・生成・書込の処理中です"
            : !dirty
              ? "変更はありません"
              : "空欄の欄は該当する歌詞タグを削除します"
        }
      >
        {writing ? (
          <Loader2 className="size-4 animate-spin" />
        ) : (
          <Save className="size-4" />
        )}
        歌詞を適用（タグに書き込む）
      </Button>
      {!dirty && hasEmbedded && (
        <p className="text-center text-xs text-muted-foreground">
          埋め込み済みと同じ内容です。
        </p>
      )}
    </div>
  );
}

/** 歌詞の1欄（ラベル・変更バッジ・編集可能テキストエリア）。 */
function LyricsField({
  label,
  hint,
  value,
  changed,
  disabled,
  placeholder,
  mono,
  onChange,
  onRevert,
}: {
  label: string;
  hint: string;
  value: string;
  changed: boolean;
  disabled: boolean;
  placeholder: string;
  mono?: boolean;
  onChange: (value: string) => void;
  onRevert: () => void;
}) {
  return (
    <div className="flex flex-col gap-1">
      <div className="flex items-center gap-2">
        <span className="text-xs font-medium">{label}</span>
        {changed && (
          <Badge
            variant="outline"
            className="border-amber-500/50 text-amber-700 dark:text-amber-400"
          >
            変更あり
          </Badge>
        )}
        {changed && (
          <Button
            variant="ghost"
            size="sm"
            className="ml-auto h-6 px-2 text-xs"
            onClick={onRevert}
            disabled={disabled}
            title="この欄の変更を取り消す"
          >
            変更を取消
          </Button>
        )}
      </div>
      <textarea
        value={value}
        disabled={disabled}
        placeholder={placeholder}
        spellCheck={false}
        onChange={(e) => onChange(e.target.value)}
        className={cn(
          "max-h-48 min-h-20 w-full resize-y rounded-md border bg-transparent px-2 py-1.5 text-xs leading-relaxed",
          "focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring",
          "disabled:cursor-not-allowed disabled:opacity-50",
          mono && "font-mono",
          changed && "border-amber-500/50 bg-amber-500/5",
        )}
      />
      <span className="text-[10px] text-muted-foreground">{hint}</span>
    </div>
  );
}
