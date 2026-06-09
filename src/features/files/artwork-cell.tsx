import { useEffect, useState } from "react";
import { ImageOff, Loader2, Trash2, Upload } from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import { getArtworkDataUrl, pickImageFile } from "@/lib/api";
import { useTracksStore } from "@/lib/store";
import type { TrackMetadata } from "@/lib/types";
import { cn } from "@/lib/utils";

/**
 * アートワークのセル。サムネイルを表示し、クリックで拡大・設定（ローカル画像）・削除を行う。
 * 既存画像が無く取得候補がある場合は、橙枠＋候補プレビューで「書き込みで反映される」ことを示す。
 * 候補URL（外部）の読み込みに失敗した場合はプレースホルダへフォールバックする。
 * WebM など書込不可の形式は表示のみ。
 */
export function ArtworkCell({ track }: { track: TrackMetadata }) {
  const setArtwork = useTracksStore((s) => s.setArtwork);
  const removeArtwork = useTracksStore((s) => s.removeArtwork);
  const proposal = useTracksStore((s) => s.proposals[track.path]);
  // 画像差替時（has_artwork/枚数は不変でも）にサムネイル再取得を促す版数
  const artworkVersion = useTracksStore(
    (s) => s.artworkVersion[track.path] ?? 0,
  );
  const busy = useTracksStore((s) => s.writing || s.fetching);
  const canWrite = track.read_supported && track.engine !== "ffmpeg";

  const [url, setUrl] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  // 取得候補（外部URL）の画像読み込みに失敗したか
  const [candidateError, setCandidateError] = useState(false);

  // 既存アートワークのサムネイルを読み直す（実体＝有無/枚数が変わったときのみ。
  // 無関係なタグ編集の再読込で余計に再取得しないよう、依存は path/has_artwork/枚数に絞る）
  useEffect(() => {
    let cancelled = false;
    if (!track.has_artwork) {
      setUrl(null);
      // 読込中(loading=true)にアートワーク削除等で has_artwork が false になった場合、
      // 旧 Promise の finally は cancelled により setLoading(false) をスキップする。
      // ここでも明示的に loading を落とさないと空セルにスピナーが残り続ける。
      setLoading(false);
      return;
    }
    setLoading(true);
    getArtworkDataUrl(track.path)
      .then((u) => {
        if (!cancelled) setUrl(u);
      })
      .catch((e) => {
        console.warn("アートワークの取得に失敗しました:", e);
        if (!cancelled) setUrl(null);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [track.path, track.has_artwork, track.artwork_count, artworkVersion]);

  // 取得候補のアートワーク（既存画像が無い曲のみ補完対象。一覧の「書き込む」で反映される）
  const candidateUrl =
    proposal?.artwork_url_large ?? proposal?.artwork_url ?? null;
  // 候補URLが変わったら読み込み失敗フラグをリセットする
  useEffect(() => {
    setCandidateError(false);
  }, [candidateUrl]);
  // 候補URLの読み込みに失敗したら補完対象から外し、橙枠・案内も出さない
  const willSetArtwork =
    canWrite && !track.has_artwork && !!candidateUrl && !candidateError;

  const handlePick = async () => {
    try {
      const img = await pickImageFile();
      if (img) await setArtwork(track.path, img);
    } catch (e) {
      console.error("画像の選択に失敗しました:", e);
    }
  };

  return (
    <Popover>
      <PopoverTrigger asChild>
        <button
          type="button"
          aria-label="アートワーク"
          title={
            willSetArtwork
              ? "取得候補のアートワークがあります（書き込みで反映）"
              : "クリックで表示・設定"
          }
          className={cn(
            "flex size-8 items-center justify-center overflow-hidden rounded border bg-muted hover:ring-2 hover:ring-primary/40",
            willSetArtwork && "ring-2 ring-amber-500",
          )}
        >
          {url ? (
            <img src={url} alt="" className="size-full object-cover" />
          ) : willSetArtwork ? (
            <img
              src={candidateUrl ?? undefined}
              alt=""
              className="size-full object-cover"
              onError={() => setCandidateError(true)}
            />
          ) : loading ? (
            <Loader2 className="size-3.5 animate-spin text-muted-foreground" />
          ) : (
            <ImageOff className="size-4 text-muted-foreground" />
          )}
        </button>
      </PopoverTrigger>
      <PopoverContent className="w-64">
        <div className="flex flex-col gap-3">
          <div className="flex aspect-square w-full items-center justify-center overflow-hidden rounded bg-muted">
            {url ? (
              <img
                src={url}
                alt="アートワーク"
                className="size-full object-contain"
              />
            ) : willSetArtwork ? (
              <img
                src={candidateUrl ?? undefined}
                alt="取得候補のアートワーク"
                className="size-full object-contain"
                onError={() => setCandidateError(true)}
              />
            ) : (
              <div className="flex flex-col items-center gap-1 text-muted-foreground">
                <ImageOff className="size-8" />
                <span className="text-xs">アートワークなし</span>
              </div>
            )}
          </div>
          {willSetArtwork && (
            <p className="text-xs text-amber-700 dark:text-amber-400">
              取得候補のアートワークがあります。「選択曲を書き込む」で反映されます。
            </p>
          )}
          {canWrite ? (
            <>
              <div className="flex gap-2">
                <Button
                  size="sm"
                  className="flex-1"
                  disabled={busy}
                  onClick={() => void handlePick()}
                >
                  <Upload className="size-4" />
                  {track.has_artwork ? "変更" : "設定"}
                </Button>
                <Button
                  size="sm"
                  variant="destructive"
                  disabled={busy || !track.has_artwork}
                  title={
                    !track.has_artwork ? "アートワークがありません" : undefined
                  }
                  onClick={() => void removeArtwork(track.path)}
                >
                  <Trash2 className="size-4" />
                  削除
                </Button>
              </div>
              <p className="text-xs text-muted-foreground">
                画像は選択・削除した時点で保存されます（取得候補は「書き込む」で反映）。
              </p>
            </>
          ) : (
            <p className="text-xs text-muted-foreground">
              この形式は画像の書き込みに対応していません。
            </p>
          )}
        </div>
      </PopoverContent>
    </Popover>
  );
}
