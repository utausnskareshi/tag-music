import { useEffect, useState } from "react";
import { Loader2, Save, Search, X } from "lucide-react";

import { ErrorMessage } from "@/components/error-message";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { hasPendingChange, sameCandidate } from "@/lib/pending";
import { useTracksStore } from "@/lib/store";
import type { MetadataCandidate, TrackMetadata } from "@/lib/types";
import { cn } from "@/lib/utils";

/** 再レンダー安定用の空配列。 */
const EMPTY_RESULTS: MetadataCandidate[] = [];

/** 既存タグ（無ければファイル名）から既定の検索クエリを作る。 */
function defaultQuery(track: TrackMetadata): string {
  const parts = [track.tags.artist, track.tags.title].filter(Boolean);
  if (parts.length > 0) return parts.join(" ");
  return track.file_name.replace(/\.[^.]+$/, "");
}

/** 候補の補足情報（アーティスト・アルバム・年）。 */
function summary(c: MetadataCandidate): string {
  return [c.artist, c.album, c.year?.toString()].filter(Boolean).join(" • ");
}

/**
 * トラックのオンライン取得（検索・候補選択）。検索結果やクエリは store にトラック単位で保持するため、
 * ポップオーバーを閉じて再度開いても消えない。
 */
export function MetadataSearch({ track }: { track: TrackMetadata }) {
  const activeProvider = useTracksStore((s) => s.activeProvider);
  const setProposal = useTracksStore((s) => s.setProposal);
  const clearProposal = useTracksStore((s) => s.clearProposal);
  const proposal = useTracksStore((s) => s.proposals[track.path]);
  const edits = useTracksStore((s) => s.edits[track.path]);
  const writeProposals = useTracksStore((s) => s.writeProposals);
  const writing = useTracksStore((s) => s.writing);
  // 一括取得中は候補が交錯するため、検索・候補選択を抑止する
  const fetching = useTracksStore((s) => s.fetching);
  const setSearchQuery = useTracksStore((s) => s.setSearchQuery);
  const runSearch = useTracksStore((s) => s.runSearch);

  const storedQuery = useTracksStore((s) => s.searchQuery[track.path]);
  const resultsRaw = useTracksStore((s) => s.searchResults[track.path]);
  const loading = useTracksStore((s) => s.searchBusy[track.path] ?? false);
  const error = useTracksStore((s) => s.searchError[track.path]);
  const searched = useTracksStore((s) => s.searchDone[track.path] ?? false);

  const query = storedQuery ?? defaultQuery(track);
  const results = resultsRaw ?? EMPTY_RESULTS;

  // 候補画像（外部URL）の読込失敗を index 単位で記録し、失敗時はプレースホルダへ。
  // 検索結果が差し替わったらリセットする（artwork-cell の扱いと揃える）。
  const [failedArtwork, setFailedArtwork] = useState<Set<number>>(new Set());
  useEffect(() => {
    setFailedArtwork(new Set());
  }, [resultsRaw]);

  const handleSearch = () => void runSearch(track.path, activeProvider, query);
  // この候補を書き込んだら実際に変わるか（現在値と異なる項目があるか）
  const willChange = hasPendingChange(track, edits, proposal);

  // WebM はタグ書込に非対応。検索しても書き込めず（writeProposals が ffmpeg を除外し
  // 何も起きないサイレント no-op になる）ため、LyricsPanel と同様に編集 UI を出さない。
  const isWebm = track.engine === "ffmpeg";
  if (isWebm) {
    return (
      <p className="text-sm text-muted-foreground">
        WebM はタグの書き込みに対応していません。
      </p>
    );
  }

  return (
    <div className="flex flex-col gap-3">
      <div className="flex gap-2">
        <Input
          value={query}
          onChange={(e) => setSearchQuery(track.path, e.target.value)}
          placeholder="アーティスト 曲名"
          disabled={loading}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !fetching) handleSearch();
          }}
        />
        <Button
          variant="outline"
          size="sm"
          onClick={handleSearch}
          disabled={loading || fetching || query.trim() === ""}
          title={
            fetching
              ? "一括取得中は操作できません"
              : query.trim() === ""
                ? "検索語を入力してください"
                : undefined
          }
        >
          {loading ? (
            <Loader2 className="size-4 animate-spin" />
          ) : (
            <Search className="size-4" />
          )}
          検索
        </Button>
      </div>

      {error && <ErrorMessage message={error} />}

      {proposal && (
        <div className="flex flex-col gap-2 rounded-md border border-amber-500/50 bg-amber-500/5 p-2 text-sm">
          <div className="flex items-center justify-between gap-2">
            <div className="min-w-0">
              <p className="truncate font-medium">
                適用候補: {proposal.title ?? "（タイトルなし）"}
              </p>
              <p className="truncate text-xs text-muted-foreground">
                {summary(proposal)}
              </p>
            </div>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="適用候補を解除"
              disabled={writing || fetching}
              onClick={() => clearProposal(track.path)}
            >
              <X className="size-4" />
            </Button>
          </div>
          <Button
            size="sm"
            className="w-full"
            disabled={writing || fetching || !willChange}
            title={
              fetching
                ? "一括取得中は操作できません"
                : !willChange
                  ? "現在値と同じため変更はありません"
                  : undefined
            }
            onClick={() => void writeProposals([track.path])}
          >
            {writing ? (
              <Loader2 className="size-4 animate-spin" />
            ) : (
              <Save className="size-4" />
            )}
            このトラックに書き込む
          </Button>
        </div>
      )}

      {searched && !loading && !error && results.length === 0 && (
        <p className="text-sm text-muted-foreground">
          候補が見つかりませんでした。
        </p>
      )}

      <ul className="flex max-h-72 flex-col gap-2 overflow-auto">
        {results.map((c, index) => {
          const chosen = sameCandidate(proposal, c);
          return (
            <li key={`${c.provider}-${index}`}>
              <button
                type="button"
                onClick={() => setProposal(track.path, c)}
                disabled={fetching || writing}
                title={
                  fetching
                    ? "一括取得中は操作できません"
                    : writing
                      ? "書き込み中は操作できません"
                      : undefined
                }
                className={cn(
                  "flex w-full items-center gap-3 rounded-md border p-2 text-left transition-colors hover:bg-muted/50",
                  "disabled:cursor-not-allowed disabled:opacity-50",
                  chosen && "ring-2 ring-primary",
                )}
              >
                {(c.artwork_url ?? c.artwork_url_large) &&
                !failedArtwork.has(index) ? (
                  <img
                    src={(c.artwork_url ?? c.artwork_url_large) ?? undefined}
                    alt=""
                    className="size-12 shrink-0 rounded object-cover"
                    onError={() =>
                      setFailedArtwork((prev) => new Set(prev).add(index))
                    }
                  />
                ) : (
                  <div className="size-12 shrink-0 rounded bg-muted" />
                )}
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium">
                    {c.title ?? "（タイトルなし）"}
                  </p>
                  <p className="truncate text-xs text-muted-foreground">
                    {summary(c)}
                  </p>
                </div>
              </button>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
