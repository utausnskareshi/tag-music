import { useEffect, useState } from "react";
import { CheckCircle2, Download, Loader2 } from "lucide-react";

import { ErrorMessage } from "@/components/error-message";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Progress } from "@/components/ui/progress";
import {
  downloadFpcalc,
  fpcalcStatus,
  onFpcalcDownloadProgress,
} from "@/lib/api";
import { useTracksStore } from "@/lib/store";

/** 音響指紋（AcoustID）の設定: fpcalc ダウンロードと API キー入力。 */
export function FingerprintCard() {
  const acoustidApiKey = useTracksStore((s) => s.acoustidApiKey);
  const setAcoustidApiKey = useTracksStore((s) => s.setAcoustidApiKey);

  const [available, setAvailable] = useState(false);
  const [downloading, setDownloading] = useState(false);
  const [progress, setProgress] = useState(0);
  // content-length 不明時に「○MB」表示するための受信済みバイト数
  const [downloadedBytes, setDownloadedBytes] = useState(0);
  const [stage, setStage] = useState("");
  const [error, setError] = useState<string | null>(null);

  const refresh = () => {
    fpcalcStatus()
      .then((s) => setAvailable(s.available))
      .catch((e) => console.warn("fpcalc 状態の取得に失敗しました:", e));
  };

  useEffect(() => {
    refresh();
  }, []);

  useEffect(() => {
    let cancelled = false;
    const unlistenPromise = onFpcalcDownloadProgress((p) => {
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
        refresh();
      } else if (p.stage === "error") {
        setDownloading(false);
        setError(p.message ?? "ダウンロードに失敗しました");
      }
    });
    return () => {
      cancelled = true;
      void unlistenPromise.then((unlisten) => unlisten());
    };
  }, []);

  const handleDownload = async () => {
    setError(null);
    setProgress(0);
    setDownloadedBytes(0);
    setStage("downloading");
    setDownloading(true);
    try {
      await downloadFpcalc();
    } catch (e) {
      setDownloading(false);
      setError(String(e));
    }
  };

  return (
    <Card>
      <CardHeader>
        <CardTitle className="text-base">音響指紋（AcoustID）</CardTitle>
        <CardDescription>
          曲情報が無いファイルを音響指紋で特定します（オプション）。fpcalc と無料の AcoustID API キーが必要です。
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <div className="flex flex-col gap-2">
          {available ? (
            <div className="flex items-center gap-2 text-sm">
              <CheckCircle2 className="size-4 text-emerald-500" />
              <span>fpcalc 利用可能</span>
            </div>
          ) : (
            <div className="flex flex-wrap items-center gap-3">
              <span className="text-sm text-muted-foreground">
                fpcalc 未導入です。
              </span>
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
                {downloading ? "ダウンロード中..." : "fpcalc をダウンロード"}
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
        </div>

        <div className="flex flex-col gap-2">
          <Label htmlFor="acoustid-key">AcoustID API キー</Label>
          <Input
            id="acoustid-key"
            type="password"
            value={acoustidApiKey}
            placeholder="無料キーを入力"
            onChange={(e) => setAcoustidApiKey(e.target.value)}
          />
          <p className="text-xs text-muted-foreground">
            acoustid.org にログイン後、acoustid.org/new-application で「アプリケーション用
            API キー」を無料登録して入力します（acoustid.org/api-key
            のユーザー用キーは照合には使えません）。
          </p>
        </div>
      </CardContent>
    </Card>
  );
}
