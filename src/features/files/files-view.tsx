import { useEffect, useState } from "react";
import {
  Download,
  FolderOpen,
  Loader2,
  Music,
  Save,
  Trash2,
  Upload,
  X,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { listenDragDrop, pickAudioFiles, pickFolder } from "@/lib/api";
import { hasPendingChange } from "@/lib/pending";
import { useTracksStore } from "@/lib/store";
import { cn } from "@/lib/utils";

import { TrackTable } from "./track-table";

/** ファイル画面。読み込み・一覧（チェック選択／インライン編集／行内操作）・一括取得/書込を担う。 */
export function FilesView() {
  const tracks = useTracksStore((s) => s.tracks);
  const errors = useTracksStore((s) => s.errors);
  const loading = useTracksStore((s) => s.loading);
  const recursive = useTracksStore((s) => s.recursive);
  const setRecursive = useTracksStore((s) => s.setRecursive);
  const addPaths = useTracksStore((s) => s.addPaths);
  const clear = useTracksStore((s) => s.clear);
  const clearErrors = useTracksStore((s) => s.clearErrors);
  const proposals = useTracksStore((s) => s.proposals);
  const edits = useTracksStore((s) => s.edits);
  const writeProposals = useTracksStore((s) => s.writeProposals);
  const writing = useTracksStore((s) => s.writing);
  const selected = useTracksStore((s) => s.selected);
  const fetching = useTracksStore((s) => s.fetching);
  const fetchProgress = useTracksStore((s) => s.fetchProgress);
  const bulkFetch = useTracksStore((s) => s.bulkFetch);
  const clearProposals = useTracksStore((s) => s.clearProposals);

  const [dragging, setDragging] = useState(false);

  // Tauri のウィンドウ単位ドラッグ&ドロップを購読する
  useEffect(() => {
    const unlistenPromise = listenDragDrop({
      onEnter: () => setDragging(true),
      onLeave: () => setDragging(false),
      onDrop: (paths) => {
        setDragging(false);
        void addPaths(paths);
      },
    });
    return () => {
      void unlistenPromise.then((unlisten) => unlisten());
    };
  }, [addPaths]);

  const byPath = new Map(tracks.map((t) => [t.path, t] as const));
  const selectedPaths = [...selected].filter((p) => byPath.has(p));
  const selectedCount = selectedPaths.length;
  // 未保存の変更（手動編集＋取得候補）があり、書込可能（WebM 以外）な選択曲。
  // 書き込み対象と取消対象はどちらも「変更がある曲」で一致させる。
  const changedPaths = selectedPaths.filter((p) => {
    const t = byPath.get(p);
    return (
      t !== undefined &&
      t.engine !== "ffmpeg" &&
      hasPendingChange(t, edits[p], proposals[p])
    );
  });
  const writablePaths = changedPaths;
  const proposedPaths = changedPaths;

  const busy = loading || writing || fetching;

  const handlePickFiles = async () => {
    try {
      await addPaths(await pickAudioFiles());
    } catch (e) {
      console.error("ファイル選択に失敗しました:", e);
    }
  };

  const handlePickFolder = async () => {
    try {
      await addPaths(await pickFolder());
    } catch (e) {
      console.error("フォルダ選択に失敗しました:", e);
    }
  };

  return (
    <div className="flex h-full flex-col gap-3">
      {/* ツールバー: 読み込み */}
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="outline" onClick={handlePickFiles} disabled={loading}>
          <Upload className="size-4" />
          ファイルを追加
        </Button>
        <Button variant="outline" onClick={handlePickFolder} disabled={loading}>
          <FolderOpen className="size-4" />
          フォルダを選択
        </Button>
        <div className="flex items-center gap-2 pl-2">
          <Switch
            id="recursive"
            checked={recursive}
            onCheckedChange={setRecursive}
          />
          <Label htmlFor="recursive" className="text-sm text-muted-foreground">
            サブフォルダも含める
          </Label>
        </div>

        <div className="ml-auto flex items-center gap-3">
          {loading && (
            <span className="flex items-center gap-1 text-sm text-muted-foreground">
              <Loader2 className="size-4 animate-spin" />
              読み込み中...
            </span>
          )}
          {tracks.length > 0 && (
            <>
              <span className="text-sm text-muted-foreground">
                {tracks.length} 件
              </span>
              <Button
                variant="destructive"
                size="sm"
                onClick={clear}
                disabled={busy}
              >
                <Trash2 className="size-4" />
                クリア
              </Button>
            </>
          )}
        </div>
      </div>

      {/* ツールバー: 一括操作（チェックした曲が対象） */}
      {tracks.length > 0 && (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-md border bg-muted/30 px-3 py-2">
          <span className="text-sm font-medium">{selectedCount} 件選択</span>

          <Button
            size="sm"
            variant="outline"
            onClick={() => void bulkFetch(selectedPaths)}
            disabled={selectedCount === 0 || busy}
            title={selectedCount === 0 ? "曲をチェックしてください" : undefined}
          >
            {fetching ? (
              <Loader2 className="size-4 animate-spin" />
            ) : (
              <Download className="size-4" />
            )}
            選択曲のメタデータを取得
          </Button>
          {fetching && (
            <span className="text-xs text-muted-foreground">
              取得中... {fetchProgress.done}/{fetchProgress.total}
            </span>
          )}

          <Button
            size="sm"
            onClick={() => void writeProposals(writablePaths)}
            disabled={writablePaths.length === 0 || busy}
            title={
              writablePaths.length === 0
                ? "未保存の変更がある曲を選択してください"
                : undefined
            }
          >
            {writing ? (
              <Loader2 className="size-4 animate-spin" />
            ) : (
              <Save className="size-4" />
            )}
            選択曲を書き込む（{writablePaths.length}件）
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => clearProposals(proposedPaths)}
            disabled={proposedPaths.length === 0 || busy}
            title={
              proposedPaths.length === 0 ? "取り消す変更がありません" : undefined
            }
          >
            <X className="size-4" />
            変更を取消（{proposedPaths.length}件）
          </Button>

          <span className="ml-auto text-xs text-muted-foreground">
            ※ 橙色＝未保存の変更（取得候補・手動編集）。取得候補は既存値と異なれば差分表示されます。セルを直接クリックで編集し、「選択曲を書き込む」で保存（不要なら「変更を取消」）。音響指紋・同期歌詞・WebM 書込は各行の操作ボタンから。
          </span>
        </div>
      )}

      {/* エラー通知（読み込み・書き込み共通） */}
      {errors.length > 0 && (
        <div className="flex items-center justify-between gap-3 rounded-md border border-destructive/30 bg-destructive/10 px-3 py-2 text-sm text-destructive">
          <span className="truncate">
            {errors.length} 件でエラーが発生しました（先頭: {errors[0].error}）
          </span>
          <Button
            variant="ghost"
            size="icon-sm"
            className="shrink-0 text-destructive hover:text-destructive"
            onClick={clearErrors}
            aria-label="エラー通知を閉じる"
          >
            <X className="size-4" />
          </Button>
        </div>
      )}

      {/* 本体: 一覧 または 空状態 */}
      <div className="relative min-h-0 flex-1 overflow-auto">
        {tracks.length === 0 ? (
          <Card
            className={cn(
              "flex h-full items-center justify-center border-dashed transition-colors",
              dragging && "border-primary bg-primary/5",
            )}
          >
            <div className="flex flex-col items-center gap-4 py-16 text-center">
              <div className="rounded-full bg-muted p-4">
                <Music className="size-8 text-muted-foreground" />
              </div>
              <div>
                <p className="text-sm font-medium">
                  音楽ファイルをここにドラッグ＆ドロップ
                </p>
                <p className="mt-1 text-xs text-muted-foreground">
                  または上のボタンから追加（対応 11 形式）
                </p>
              </div>
            </div>
          </Card>
        ) : (
          <TrackTable tracks={tracks} />
        )}

        {/* 一覧表示中のドロップオーバーレイ */}
        {dragging && tracks.length > 0 && (
          <div className="pointer-events-none absolute inset-0 flex items-center justify-center rounded-md border-2 border-dashed border-primary bg-background/80 text-sm font-medium">
            ドロップして追加
          </div>
        )}
      </div>
    </div>
  );
}
