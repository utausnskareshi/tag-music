import { useMemo, useState } from "react";
import { ChevronDown, ChevronsUpDown, ChevronUp } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import {
  formatBitrate,
  formatChannels,
  formatDuration,
  formatSampleRate,
} from "@/lib/format";
import { useTracksStore } from "@/lib/store";
import { changeCount } from "@/lib/pending";
import type { MetadataCandidate, TrackMetadata } from "@/lib/types";
import { cn } from "@/lib/utils";

import { ArtworkCell } from "./artwork-cell";
import { EditableCell } from "./editable-cell";
import { TrackActions } from "./track-actions";

interface TrackTableProps {
  tracks: TrackMetadata[];
}

/** ソート対象の列キー。 */
type SortKey =
  | "format"
  | "title"
  | "artist"
  | "album"
  | "album_artist"
  | "track"
  | "disc"
  | "genre"
  | "year"
  | "duration";

const NUMERIC_SORT: SortKey[] = ["track", "disc", "year", "duration"];

function numVal(t: TrackMetadata, key: SortKey): number | null {
  switch (key) {
    case "track":
      return t.tags.track_number;
    case "disc":
      return t.tags.disc_number;
    case "year":
      return t.tags.year;
    case "duration":
      return t.read_supported ? t.properties.duration_secs : null;
    default:
      return null;
  }
}

function strVal(t: TrackMetadata, key: SortKey): string {
  switch (key) {
    case "format":
      return t.format_label;
    case "title":
      return t.tags.title ?? t.file_name;
    case "artist":
      return t.tags.artist ?? "";
    case "album":
      return t.tags.album ?? "";
    case "album_artist":
      return t.tags.album_artist ?? "";
    case "genre":
      return t.tags.genre ?? "";
    default:
      return "";
  }
}

/** 2トラックを指定キーで比較する（空・未設定は末尾へ）。 */
function compareTracks(a: TrackMetadata, b: TrackMetadata, key: SortKey): number {
  if (NUMERIC_SORT.includes(key)) {
    const an = numVal(a, key) ?? Number.POSITIVE_INFINITY;
    const bn = numVal(b, key) ?? Number.POSITIVE_INFINITY;
    return an - bn;
  }
  const as = strVal(a, key);
  const bs = strVal(b, key);
  if (as === bs) return 0;
  if (as === "") return 1;
  if (bs === "") return -1;
  return as.localeCompare(bs, "ja");
}

/** トラックの状態（取得・書込可否）を表す表示情報。 */
function statusInfo(
  track: TrackMetadata,
  edits: Record<string, string> | undefined,
  proposal: MetadataCandidate | undefined,
  fetchResult: "notfound" | "error" | undefined,
): { label: string; className: string; note?: string } {
  if (track.engine === "ffmpeg") {
    return { label: "書込不可", className: "text-muted-foreground" };
  }
  // 書き込みで実際に変わる項目数（手動編集＋取得候補）。0 なら「変更あり」とはしない。
  const count = changeCount(track, edits, proposal);
  if (count > 0) {
    return {
      label: `変更あり (${count})`,
      className: "text-amber-700 dark:text-amber-400 font-medium",
      // 旧候補が残って「変更あり」が優先される場合でも、再取得の失敗は赤注記で併記する
      note: fetchResult === "error" ? "取得失敗" : undefined,
    };
  }
  if (fetchResult === "notfound") {
    return { label: "候補なし", className: "text-muted-foreground" };
  }
  if (fetchResult === "error") {
    return { label: "取得失敗", className: "text-destructive" };
  }
  return { label: "—", className: "text-muted-foreground" };
}

/** 読み取り専用プロパティのセル。 */
function ReadonlyCell({ value }: { value: string }) {
  return (
    <span className="whitespace-nowrap text-xs text-muted-foreground">
      {value}
    </span>
  );
}

/**
 * 全情報を1行に表示する一覧。タグはセルを直接クリックでインライン編集（非対応形式は入力不可）。
 * 列ヘッダのクリックでソート、アートワークはクリックで拡大/設定、各種操作は行末ボタンから。横スクロール対応。
 */
export function TrackTable({ tracks }: TrackTableProps) {
  const selected = useTracksStore((s) => s.selected);
  const proposals = useTracksStore((s) => s.proposals);
  const edits = useTracksStore((s) => s.edits);
  const fetchResult = useTracksStore((s) => s.fetchResult);
  const fetchError = useTracksStore((s) => s.fetchError);
  const toggleSelected = useTracksStore((s) => s.toggleSelected);
  const setAllSelected = useTracksStore((s) => s.setAllSelected);

  const [sortKey, setSortKey] = useState<SortKey | null>(null);
  const [sortDir, setSortDir] = useState<"asc" | "desc">("asc");

  const toggleSort = (key: SortKey) => {
    if (sortKey === key) {
      setSortDir((d) => (d === "asc" ? "desc" : "asc"));
    } else {
      setSortKey(key);
      setSortDir("asc");
    }
  };

  const sortedTracks = useMemo(() => {
    if (!sortKey) return tracks;
    const arr = [...tracks];
    const sign = sortDir === "asc" ? 1 : -1;
    arr.sort((a, b) => sign * compareTracks(a, b, sortKey));
    return arr;
  }, [tracks, sortKey, sortDir]);

  const allPaths = tracks.map((t) => t.path);
  const allChecked = tracks.length > 0 && allPaths.every((p) => selected.has(p));

  /** ソート可能な見出しセル。 */
  const sortHead = (key: SortKey, label: string, className?: string) => (
    <TableHead className={className}>
      <button
        type="button"
        className="flex items-center gap-1 hover:text-foreground"
        onClick={() => toggleSort(key)}
      >
        {label}
        {sortKey === key ? (
          sortDir === "asc" ? (
            <ChevronUp className="size-3" />
          ) : (
            <ChevronDown className="size-3" />
          )
        ) : (
          <ChevronsUpDown className="size-3 opacity-40" />
        )}
      </button>
    </TableHead>
  );

  return (
    <div className="w-full overflow-x-auto rounded-md border">
      <Table className="min-w-[1900px]">
        <TableHeader>
          <TableRow className="[&>th]:whitespace-nowrap">
            <TableHead className="w-10">
              <Checkbox
                checked={allChecked}
                onCheckedChange={() => setAllSelected(allPaths, !allChecked)}
                aria-label="すべて選択"
              />
            </TableHead>
            {sortHead("format", "形式", "w-16")}
            <TableHead className="w-14">画像</TableHead>
            {sortHead("title", "タイトル", "w-52")}
            {sortHead("artist", "アーティスト", "w-40")}
            {sortHead("album", "アルバム", "w-40")}
            {sortHead("album_artist", "アルバムアーティスト", "w-40")}
            {sortHead("track", "トラック#", "w-16")}
            <TableHead className="w-16">トラック数</TableHead>
            {sortHead("disc", "ディスク#", "w-16")}
            <TableHead className="w-16">ディスク数</TableHead>
            {sortHead("genre", "ジャンル", "w-28")}
            {sortHead("year", "年", "w-16")}
            <TableHead className="w-32">作曲者</TableHead>
            <TableHead className="w-40">コメント</TableHead>
            {sortHead("duration", "長さ", "w-16")}
            <TableHead className="w-20">ビットレート</TableHead>
            <TableHead className="w-24">サンプルレート</TableHead>
            <TableHead className="w-20">チャンネル</TableHead>
            <TableHead className="w-20">歌詞</TableHead>
            <TableHead className="w-20">状態</TableHead>
            <TableHead className="w-28 text-center">操作</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {sortedTracks.map((track) => {
            const checked = selected.has(track.path);
            const status = statusInfo(
              track,
              edits[track.path],
              proposals[track.path],
              fetchResult[track.path],
            );
            return (
              <TableRow
                key={track.path}
                data-state={checked ? "selected" : undefined}
              >
                <TableCell>
                  <Checkbox
                    checked={checked}
                    onCheckedChange={() => toggleSelected(track.path)}
                    aria-label={`${track.tags.title ?? track.file_name} を選択`}
                  />
                </TableCell>
                <TableCell>
                  <Badge variant="secondary">{track.format_label}</Badge>
                </TableCell>
                <TableCell>
                  <ArtworkCell track={track} />
                </TableCell>
                <TableCell>
                  <EditableCell track={track} field="title" />
                </TableCell>
                <TableCell>
                  <EditableCell track={track} field="artist" />
                </TableCell>
                <TableCell>
                  <EditableCell track={track} field="album" />
                </TableCell>
                <TableCell>
                  <EditableCell track={track} field="album_artist" />
                </TableCell>
                <TableCell>
                  <EditableCell track={track} field="track_number" />
                </TableCell>
                <TableCell>
                  <EditableCell track={track} field="track_total" />
                </TableCell>
                <TableCell>
                  <EditableCell track={track} field="disc_number" />
                </TableCell>
                <TableCell>
                  <EditableCell track={track} field="disc_total" />
                </TableCell>
                <TableCell>
                  <EditableCell track={track} field="genre" />
                </TableCell>
                <TableCell>
                  <EditableCell track={track} field="year" />
                </TableCell>
                <TableCell>
                  <EditableCell track={track} field="composer" />
                </TableCell>
                <TableCell>
                  <EditableCell track={track} field="comment" />
                </TableCell>
                <TableCell>
                  <ReadonlyCell
                    value={
                      track.read_supported
                        ? formatDuration(track.properties.duration_secs)
                        : "—"
                    }
                  />
                </TableCell>
                <TableCell>
                  <ReadonlyCell
                    value={formatBitrate(track.properties.bitrate_kbps)}
                  />
                </TableCell>
                <TableCell>
                  <ReadonlyCell
                    value={formatSampleRate(track.properties.sample_rate_hz)}
                  />
                </TableCell>
                <TableCell>
                  <ReadonlyCell
                    value={formatChannels(track.properties.channels)}
                  />
                </TableCell>
                <TableCell>
                  <div className="flex flex-col gap-0.5 text-xs">
                    {track.has_lyrics && (
                      <span
                        className="text-emerald-600 dark:text-emerald-400"
                        title="非同期歌詞が埋め込まれています"
                      >
                        非同期
                      </span>
                    )}
                    {track.has_synced_lyrics && (
                      <span
                        className="text-emerald-600 dark:text-emerald-400"
                        title="同期歌詞(LRC)が埋め込まれています"
                      >
                        同期
                      </span>
                    )}
                    {!track.has_lyrics && !track.has_synced_lyrics && (
                      <span className="text-muted-foreground">—</span>
                    )}
                  </div>
                </TableCell>
                <TableCell>
                  <div
                    className="flex flex-col gap-0.5"
                    title={fetchError[track.path]}
                  >
                    <span
                      className={cn(
                        "whitespace-nowrap text-xs",
                        status.className,
                      )}
                    >
                      {status.label}
                    </span>
                    {status.note && (
                      <span className="whitespace-nowrap text-xs text-destructive">
                        {status.note}
                      </span>
                    )}
                  </div>
                </TableCell>
                <TableCell>
                  <TrackActions track={track} />
                </TableCell>
              </TableRow>
            );
          })}
        </TableBody>
      </Table>
    </div>
  );
}
