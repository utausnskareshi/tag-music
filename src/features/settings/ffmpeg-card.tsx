import { useEffect, useState } from "react";
import { CheckCircle2, Download, Loader2 } from "lucide-react";

import { ErrorMessage } from "@/components/error-message";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Progress } from "@/components/ui/progress";
import {
  downloadFfmpeg,
  ffmpegStatus,
  onFfmpegDownloadProgress,
} from "@/lib/api";
import { useTracksStore } from "@/lib/store";
import type { FfmpegStatus } from "@/lib/types";

/** ffmpeg（WebM 対応）の状態表示とダウンロードを行うカード。 */
export function FfmpegCard() {
  const [status, setStatus] = useState<FfmpegStatus | null>(null);
  const [downloading, setDownloading] = useState(false);
  const [progress, setProgress] = useState(0);
  // content-length 不明時に「○MB」表示するための受信済みバイト数
  const [downloadedBytes, setDownloadedBytes] = useState(0);
  const [stage, setStage] = useState("");
  const [error, setError] = useState<string | null>(null);
  const reloadUnsupported = useTracksStore((s) => s.reloadUnsupported);

  const refreshStatus = () => {
    ffmpegStatus()
      .then(setStatus)
      .catch((e) => console.warn("ffmpeg 状態の取得に失敗しました:", e));
  };

  useEffect(() => {
    refreshStatus();
  }, []);

  useEffect(() => {
    let cancelled = false;
    const unlistenPromise = onFfmpegDownloadProgress((p) => {
      if (cancelled) return;
      setStage(p.stage);
      if (p.stage === "downloading") {
        setDownloadedBytes(p.downloaded);
        // content-length 不明時は -1（%を出さず「ダウンロード中... ○MB」表示）。
        // 不正サーバが total 超のバイトを返しても 100% を超えないようクランプする。
        setProgress(
          p.total > 0
            ? Math.min(100, Math.round((p.downloaded / p.total) * 100))
            : -1,
        );
      } else if (p.stage === "extracting") {
        setProgress(100);
      } else if (p.stage === "done") {
        setDownloading(false);
        setError(null);
        refreshStatus();
        void reloadUnsupported();
      } else if (p.stage === "error") {
        setDownloading(false);
        setError(p.message ?? "ダウンロードに失敗しました");
      }
    });
    return () => {
      cancelled = true;
      void unlistenPromise.then((unlisten) => unlisten());
    };
  }, [reloadUnsupported]);

  const handleDownload = async () => {
    setError(null);
    setProgress(0);
    setDownloadedBytes(0);
    setStage("downloading");
    setDownloading(true);
    try {
      await downloadFfmpeg();
    } catch (e) {
      setDownloading(false);
      setError(String(e));
    }
  };

  return (
    <Card>
      <CardHeader>
        <CardTitle className="text-base">ffmpeg（WebM 対応）</CardTitle>
        <CardDescription>
          WebM は ffmpeg を使って読み取ります。未導入の場合はここからダウンロードできます。
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {status?.available ? (
          <div className="flex items-center gap-2 text-sm">
            <CheckCircle2 className="size-4 text-emerald-500" />
            <span>
              利用可能
              {status.source === "system" ? "（システム PATH）" : "（アプリ管理）"}
            </span>
            {status.version && (
              <Badge variant="outline" className="font-normal">
                {status.version}
              </Badge>
            )}
          </div>
        ) : (
          <div className="flex flex-wrap items-center gap-3">
            <span className="text-sm text-muted-foreground">未導入です。</span>
            <Button
              size="sm"
              onClick={handleDownload}
              disabled={downloading}
              title={downloading ? "ダウンロード中です" : undefined}
            >
              {downloading ? (
                <Loader2 className="size-4 animate-spin" />
              ) : (
                <Download className="size-4" />
              )}
              {downloading ? "ダウンロード中..." : "ffmpeg をダウンロード"}
            </Button>
          </div>
        )}

        {downloading && (
          <div className="flex flex-col gap-1">
            {/* サイズ不明時(progress<0)はバーを出さず、スピナーとテキストで進行を伝える */}
            {progress >= 0 && <Progress value={progress} />}
            <span className="text-xs text-muted-foreground">
              {stage === "extracting"
                ? "展開中..."
                : progress < 0
                  ? `ダウンロード中... ${(downloadedBytes / 1024 / 1024).toFixed(1)} MB`
                  : `ダウンロード中... ${progress}%`}
            </span>
          </div>
        )}

        {error && <ErrorMessage message={error} />}
      </CardContent>
    </Card>
  );
}
