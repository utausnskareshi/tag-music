import { useState } from "react";

import { Input } from "@/components/ui/input";
import { type EditableField, fieldState, isNumericField } from "@/lib/pending";
import { useTracksStore } from "@/lib/store";
import type { TrackMetadata } from "@/lib/types";
import { cn } from "@/lib/utils";

export type { EditableField };

/** 編集中 Input の aria-label 用に、項目キーを日本語名へ対応付ける（列ヘッダー表記と整合）。 */
const FIELD_LABELS: Record<EditableField, string> = {
  title: "タイトル",
  artist: "アーティスト",
  album: "アルバム",
  album_artist: "アルバムアーティスト",
  track_number: "トラック番号",
  track_total: "トラック数",
  disc_number: "ディスク番号",
  disc_total: "ディスク数",
  genre: "ジャンル",
  year: "年",
  composer: "作曲者",
  comment: "コメント",
};

/**
 * 一覧セルのインライン編集。
 * クリックで入力に切替→Enter/フォーカス外で「未保存の変更(edits)」に記録する（即ファイル保存はしない）。
 * 保存は一括の「選択曲を書き込む」で行う。空欄にして確定すると削除予定（書込時に該当タグを削除）。
 * 取得候補・手動編集とも、現在値から変わる項目は橙で示す。WebM（書込不可）は読み取り専用。
 */
export function EditableCell({
  track,
  field,
}: {
  track: TrackMetadata;
  field: EditableField;
}) {
  const setEdit = useTracksStore((s) => s.setEdit);
  const edits = useTracksStore((s) => s.edits[track.path]);
  const proposal = useTracksStore((s) => s.proposals[track.path]);
  const busy = useTracksStore((s) => s.writing || s.fetching);
  const canEdit = track.read_supported && track.engine !== "ffmpeg";
  const numeric = isNumericField(field);

  // 表示値（未保存を反映）と、現在値から変わるか
  const { display, changed } = fieldState(track, field, edits, proposal);

  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState("");

  const begin = () => {
    if (!canEdit || busy) return;
    // 表示値（未保存を反映した値）から編集を開始する（セル表示と入力初期値を一致させる）
    setDraft(display);
    setEditing(true);
  };

  const commit = () => {
    const trimmed = numeric ? draft.replace(/[^\d]/g, "") : draft.trim();
    // 表示値も同じ正規化で比較し、前後空白などによる偽の変更記録を防ぐ
    const normalized = numeric
      ? display.replace(/[^\d]/g, "")
      : display.trim();
    if (trimmed !== normalized) {
      setEdit(track.path, field, trimmed);
    }
    setEditing(false);
  };

  if (editing) {
    return (
      <Input
        autoFocus
        aria-label={`${FIELD_LABELS[field]}を編集`}
        value={draft}
        inputMode={numeric ? "numeric" : undefined}
        maxLength={numeric ? (field === "year" ? 4 : 5) : undefined}
        onFocus={(e) => e.currentTarget.select()}
        onChange={(e) =>
          setDraft(
            numeric ? e.target.value.replace(/[^\d]/g, "") : e.target.value,
          )
        }
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            commit();
          } else if (e.key === "Escape") {
            e.preventDefault();
            setEditing(false);
          }
        }}
        className="h-7 px-2 py-0 text-sm"
      />
    );
  }

  return (
    <button
      type="button"
      disabled={!canEdit}
      onClick={begin}
      title={
        !canEdit
          ? "この形式は編集（書込）に対応していません"
          : changed
            ? "未保存の変更（『選択曲を書き込む』で保存）。クリックで再編集"
            : "クリックして編集"
      }
      className={cn(
        "block w-full truncate rounded px-1.5 py-1 text-left text-sm",
        canEdit
          ? "hover:bg-muted/60 focus-visible:bg-muted/60 focus-visible:outline-none"
          : "cursor-default",
        changed &&
          "bg-amber-500/15 font-medium text-amber-700 dark:text-amber-400",
        !changed && display === "" && "text-muted-foreground",
      )}
    >
      {display === "" ? "—" : display}
    </button>
  );
}
