import { useEffect, useState } from "react";
import { AlertCircle, CheckCircle2, Download, Loader2 } from "lucide-react";

import { ErrorMessage } from "@/components/error-message";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Label } from "@/components/ui/label";
import { Progress } from "@/components/ui/progress";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  downloadWhisperBinary,
  downloadWhisperModel,
  ffmpegStatus,
  onFfmpegDownloadProgress,
  onWhisperBinaryProgress,
  onWhisperModelProgress,
  whisperStatus,
} from "@/lib/api";
import { useTracksStore } from "@/lib/store";
import type { WhisperStatus } from "@/lib/types";

/** ダウンロード進捗の表示テキスト（progress<0 は content-length 不明＝%の代わりに受信MBを出す）。 */
function progressLabel(
  stage: string,
  progress: number,
  downloadedBytes: number,
): string {
  if (stage === "extracting") return "展開中...";
  if (progress < 0)
    return `ダウンロード中... ${(downloadedBytes / 1024 / 1024).toFixed(1)} MB`;
  return `ダウンロード中... ${progress}%`;
}

/** 同期歌詞の自動生成（Whisper）の設定: 本体・モデルのダウンロードとモデル選択。 */
export function WhisperCard() {
  const whisperModel = useTracksStore((s) => s.whisperModel);
  const setWhisperModel = useTracksStore((s) => s.setWhisperModel);
  const whisperLang = useTracksStore((s) => s.whisperLang);
  const setWhisperLang = useTracksStore((s) => s.setWhisperLang);

  const [status, setStatus] = useState<WhisperStatus | null>(null);
  const [ffmpegReady, setFfmpegReady] = useState(false);
  const [binaryDownloading, setBinaryDownloading] = useState(false);
  // progress は 0〜100。content-length 不明時は -1（%を出さず「ダウンロード中...」表示）
  const [binaryProgress, setBinaryProgress] = useState(0);
  // content-length 不明時に「○MB」表示するための受信済みバイト数（本体・モデル別）
  const [binaryDownloadedBytes, setBinaryDownloadedBytes] = useState(0);
  const [binaryStage, setBinaryStage] = useState("");
  const [modelDownloading, setModelDownloading] = useState(false);
  const [modelProgress, setModelProgress] = useState(0);
  const [modelDownloadedBytes, setModelDownloadedBytes] = useState(0);
  // エラーは本体とモデルで別管理（共有すると一方の done が他方のエラー表示を消してしまう）
  const [binaryError, setBinaryError] = useState<string | null>(null);
  const [modelError, setModelError] = useState<string | null>(null);

  const refresh = () => {
    whisperStatus()
      .then(setStatus)
      .catch((e) => console.warn("Whisper 状態の取得に失敗しました:", e));
    ffmpegStatus()
      .then((s) => setFfmpegReady(s.available))
      .catch((e) => console.warn("ffmpeg 状態の取得に失敗しました:", e));
  };

  useEffect(() => {
    refresh();
  }, []);

  useEffect(() => {
    let cancelled = false;
    const binaryPromise = onWhisperBinaryProgress((p) => {
      if (cancelled) return;
      setBinaryStage(p.stage);
      if (p.stage === "downloading") {
        setBinaryDownloadedBytes(p.downloaded);
        // total 超のバイトを返す不正サーバでも 100% を超えないようクランプ
        setBinaryProgress(
          p.total > 0
            ? Math.min(100, Math.round((p.downloaded / p.total) * 100))
            : -1,
        );
      } else if (p.stage === "extracting") {
        setBinaryProgress(100);
      } else if (p.stage === "done") {
        setBinaryDownloading(false);
        setBinaryError(null);
        refresh();
      } else if (p.stage === "error") {
        setBinaryDownloading(false);
        setBinaryError(p.message ?? "本体のダウンロードに失敗しました");
      }
    });
    const modelPromise = onWhisperModelProgress((p) => {
      if (cancelled) return;
      if (p.stage === "downloading") {
        setModelDownloadedBytes(p.downloaded);
        // total 超のバイトを返す不正サーバでも 100% を超えないようクランプ
        setModelProgress(
          p.total > 0
            ? Math.min(100, Math.round((p.downloaded / p.total) * 100))
            : -1,
        );
      } else if (p.stage === "done") {
        setModelDownloading(false);
        setModelError(null);
        refresh();
      } else if (p.stage === "error") {
        setModelDownloading(false);
        setModelError(p.message ?? "モデルのダウンロードに失敗しました");
      }
    });
    return () => {
      cancelled = true;
      void binaryPromise.then((u) => u());
      void modelPromise.then((u) => u());
    };
  }, []);

  // 別カード(FfmpegCard)で ffmpeg のダウンロードが完了しても、設定画面を開いたままだと
  // 本カードの ffmpegReady は更新されない。完了イベントを購読して状態を取り直し、
  // 「ffmpeg 未導入」の誤表示が残らないようにする。
  useEffect(() => {
    let cancelled = false;
    const promise = onFfmpegDownloadProgress((p) => {
      if (cancelled || p.stage !== "done") return;
      ffmpegStatus()
        .then((s) => {
          if (!cancelled) setFfmpegReady(s.available);
        })
        .catch((e) => console.warn("ffmpeg 状態の取得に失敗しました:", e));
    });
    return () => {
      cancelled = true;
      void promise.then((u) => u());
    };
  }, []);

  const busy = binaryDownloading || modelDownloading;
  const binaryAvailable = status?.binary_available ?? false;
  const selectedDownloaded =
    status?.models.find((m) => m.id === whisperModel)?.downloaded ?? false;

  const handleBinary = async () => {
    setBinaryError(null);
    setBinaryProgress(0);
    setBinaryDownloadedBytes(0);
    setBinaryStage("downloading");
    setBinaryDownloading(true);
    try {
      await downloadWhisperBinary();
    } catch (e) {
      setBinaryDownloading(false);
      setBinaryError(String(e));
    }
  };

  const handleModel = async () => {
    setModelError(null);
    setModelProgress(0);
    setModelDownloadedBytes(0);
    setModelDownloading(true);
    try {
      await downloadWhisperModel(whisperModel);
    } catch (e) {
      setModelDownloading(false);
      setModelError(String(e));
    }
  };

  return (
    <Card>
      <CardHeader>
        <CardTitle className="text-base">同期歌詞の自動生成（Whisper）</CardTitle>
        <CardDescription>
          音声からローカルで同期歌詞(LRC)を生成します（オプション・処理は低速）。本体とモデル、ffmpeg が必要です。
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {/* ffmpeg（生成に必須。導入は上の「ffmpeg」設定で行う） */}
        <div className="flex items-center gap-2 text-sm">
          {ffmpegReady ? (
            <>
              <CheckCircle2 className="size-4 text-emerald-500" />
              <span>ffmpeg 利用可能</span>
            </>
          ) : (
            <>
              <AlertCircle className="size-4 shrink-0 text-destructive" />
              <span className="text-destructive">
                ffmpeg 未導入です。上の「ffmpeg」からダウンロードしてください（生成に必須）。
              </span>
            </>
          )}
        </div>

        {/* 本体 */}
        <div className="flex flex-col gap-2">
          {binaryAvailable ? (
            <div className="flex items-center gap-2 text-sm">
              <CheckCircle2 className="size-4 text-emerald-500" />
              <span>本体 利用可能</span>
            </div>
          ) : (
            <div className="flex flex-wrap items-center gap-3">
              <span className="text-sm text-muted-foreground">本体 未導入です。</span>
              <Button
                size="sm"
                onClick={handleBinary}
                disabled={busy}
                title={
                  modelDownloading
                    ? "モデルのダウンロード中です"
                    : binaryDownloading
                      ? "ダウンロード中です"
                      : undefined
                }
              >
                {binaryDownloading ? (
                  <Loader2 className="size-4 animate-spin" />
                ) : (
                  <Download className="size-4" />
                )}
                {binaryDownloading ? "ダウンロード中..." : "本体をダウンロード"}
              </Button>
            </div>
          )}
          {binaryDownloading && (
            <div className="flex flex-col gap-1">
              {/* サイズ不明時(progress<0)はバーを出さず、スピナーとテキストで進行を伝える */}
              {binaryProgress >= 0 && <Progress value={binaryProgress} />}
              <span className="text-xs text-muted-foreground">
                {progressLabel(binaryStage, binaryProgress, binaryDownloadedBytes)}
              </span>
            </div>
          )}
          {binaryError && <ErrorMessage message={binaryError} />}
        </div>

        {/* モデル */}
        <div className="flex flex-col gap-2">
          <Label htmlFor="whisper-model">モデル</Label>
          <div className="flex flex-wrap items-center gap-2">
            <Select
              value={whisperModel}
              onValueChange={setWhisperModel}
              disabled={busy}
            >
              <SelectTrigger
                id="whisper-model"
                className="w-72"
                title={busy ? "ダウンロード中は変更できません" : undefined}
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {status?.models.map((m) => (
                  <SelectItem key={m.id} value={m.id}>
                    {m.label}
                    {m.downloaded ? "（取得済み）" : ""}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            {selectedDownloaded ? (
              <span className="flex items-center gap-1 text-sm text-emerald-500">
                <CheckCircle2 className="size-4" />
                取得済み
              </span>
            ) : (
              <Button
                size="sm"
                onClick={handleModel}
                disabled={busy}
                title={
                  binaryDownloading
                    ? "本体のダウンロード中です"
                    : modelDownloading
                      ? "ダウンロード中です"
                      : undefined
                }
              >
                {modelDownloading ? (
                  <Loader2 className="size-4 animate-spin" />
                ) : (
                  <Download className="size-4" />
                )}
                取得
              </Button>
            )}
          </div>
          {modelDownloading && (
            <div className="flex flex-col gap-1">
              {/* サイズ不明時(progress<0)はバーを出さず、スピナーとテキストで進行を伝える */}
              {modelProgress >= 0 && <Progress value={modelProgress} />}
              <span className="text-xs text-muted-foreground">
                {progressLabel("", modelProgress, modelDownloadedBytes)}
              </span>
            </div>
          )}
          {modelError && <ErrorMessage message={modelError} />}
        </div>

        {/* 言語 */}
        <div className="flex flex-col gap-2">
          <Label htmlFor="whisper-lang">言語</Label>
          <Select value={whisperLang} onValueChange={setWhisperLang}>
            <SelectTrigger id="whisper-lang" className="w-72">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="auto">自動判定</SelectItem>
              <SelectItem value="ja">日本語</SelectItem>
              <SelectItem value="en">英語</SelectItem>
            </SelectContent>
          </Select>
          <p className="text-xs text-muted-foreground">
            日本語曲は「日本語」または「自動判定」を選ぶと精度が上がります（英語固定だと歌詞が
            [Music] になりがちです）。
          </p>
        </div>
      </CardContent>
    </Card>
  );
}
