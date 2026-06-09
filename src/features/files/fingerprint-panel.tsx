import { useEffect, useState } from "react";
import { Fingerprint, Loader2 } from "lucide-react";

import { ErrorMessage } from "@/components/error-message";
import { Button } from "@/components/ui/button";
import { fpcalcStatus } from "@/lib/api";
import { useTracksStore } from "@/lib/store";
import type { TrackMetadata } from "@/lib/types";

/**
 * 音響指紋（AcoustID）でトラックを特定し、最有力候補を適用候補に設定する。
 * 結果メッセージは store にトラック単位で保持するため、ポップオーバーを閉じても残る。
 */
export function FingerprintPanel({ track }: { track: TrackMetadata }) {
  const acoustidApiKey = useTracksStore((s) => s.acoustidApiKey);
  const runIdentify = useTracksStore((s) => s.runIdentify);
  const loading = useTracksStore((s) => s.fpBusy[track.path] ?? false);
  // 一括取得・書込中は候補が交錯するため特定を抑止する
  const fetching = useTracksStore((s) => s.fetching);
  const writing = useTracksStore((s) => s.writing);
  const message = useTracksStore((s) => s.fpMessage[track.path]);
  const error = useTracksStore((s) => s.fpError[track.path]);

  const noKey = acoustidApiKey.trim() === "";

  // 音響指紋の必須依存 fpcalc(Chromaprint)の導入状況（表示用・都度取得）。
  // 未導入なら押す前にボタンを無効化して不足を伝える（LyricsPanel の依存ガードと揃える）。
  // 既定 true で初期描画時の偽の「未導入」表示を避け、確認できた場合のみ false にする。
  const [fpcalcReady, setFpcalcReady] = useState(true);
  useEffect(() => {
    // パネルは開閉で再マウントされるため、未解決のまま閉じた場合に古い結果を捨てる
    let cancelled = false;
    fpcalcStatus()
      .then((s) => {
        if (!cancelled) setFpcalcReady(s.available);
      })
      .catch((e) => console.warn("fpcalc 状態の取得に失敗しました:", e));
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <div className="flex flex-col gap-2">
      <Button
        variant="outline"
        size="sm"
        onClick={() => void runIdentify(track.path, acoustidApiKey)}
        disabled={loading || fetching || writing || noKey || !fpcalcReady}
        title={
          fetching || writing
            ? "取得・書込中は操作できません"
            : noKey
              ? "設定で AcoustID API キーを入力してください"
              : !fpcalcReady
                ? "fpcalc が必要です（設定でダウンロード）"
                : undefined
        }
      >
        {loading ? (
          <Loader2 className="size-4 animate-spin" />
        ) : (
          <Fingerprint className="size-4" />
        )}
        音響指紋で特定
      </Button>
      {noKey && (
        <p className="text-xs text-muted-foreground">
          設定で AcoustID API キーを入力すると使えます。
        </p>
      )}
      {!fpcalcReady && (
        <p className="text-xs text-muted-foreground">
          fpcalc が未導入です。設定からダウンロードすると使えます。
        </p>
      )}
      {message && (
        <p className="break-words text-xs text-muted-foreground">{message}</p>
      )}
      {error && <ErrorMessage message={error} />}
    </div>
  );
}
