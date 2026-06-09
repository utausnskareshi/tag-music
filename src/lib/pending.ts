/**
 * メタデータの「未保存の変更」を一元的に扱う共通ロジック。
 *
 * 変更の出どころは2つ:
 * - 取得候補(proposal): オンライン取得・音響指紋で得た候補。既存値と異なれば差分として示す。
 * - 手動編集(edits): ユーザーがセルで入力した値。空文字は「削除」を表す。常に明示的な変更。
 *
 * 取得候補は既存値の有無に関わらず、現在値と異なれば差分（橙）として表示する。
 * 反映するかはユーザーが「書き込む／取消」で選ぶ（アプリ仕様＝反映はユーザーの自由）。
 *
 * セル表示・差分判定・状態列・書き込みのすべてがこのモジュールを参照することで、
 * 画面間で挙動が一致する（＝仕様が一本化される）。
 */
import type { MetadataCandidate, TrackMetadata } from "./types";

/** インライン編集できるタグ項目（TagFields の編集対象キー）。 */
export type EditableField =
  | "title"
  | "artist"
  | "album"
  | "album_artist"
  | "track_number"
  | "track_total"
  | "disc_number"
  | "disc_total"
  | "genre"
  | "year"
  | "composer"
  | "comment";

/** 数値項目（書き込み時に Number へ変換する）。 */
const NUMERIC_FIELDS: EditableField[] = [
  "year",
  "track_number",
  "track_total",
  "disc_number",
  "disc_total",
];

/** 編集対象の全項目（順序は一覧の列順に合わせる）。 */
export const EDITABLE_FIELDS: EditableField[] = [
  "title",
  "artist",
  "album",
  "album_artist",
  "track_number",
  "track_total",
  "disc_number",
  "disc_total",
  "genre",
  "year",
  "composer",
  "comment",
];

/** 数値項目か判定する。 */
export function isNumericField(field: EditableField): boolean {
  return NUMERIC_FIELDS.includes(field);
}

/** 全項目 null の空候補（null＝変更しない）。 */
export function emptyCandidate(): MetadataCandidate {
  return {
    provider: "manual",
    title: null,
    artist: null,
    album: null,
    album_artist: null,
    track_number: null,
    track_total: null,
    disc_number: null,
    disc_total: null,
    year: null,
    genre: null,
    composer: null,
    comment: null,
    artwork_url: null,
    artwork_url_large: null,
  };
}

/**
 * 2つの取得候補が実質同じか（主要フィールドの一致で判定）。
 * MetadataCandidate に安定 ID が無いため、参照比較の代わりに内容で照合する
 * （再検索で結果配列が差し替わっても、選択中候補のハイライトを追従させるため）。
 */
export function sameCandidate(
  a: MetadataCandidate | undefined,
  b: MetadataCandidate | undefined,
): boolean {
  if (!a || !b) return false;
  return (
    a.provider === b.provider &&
    a.title === b.title &&
    a.artist === b.artist &&
    a.album === b.album &&
    a.year === b.year &&
    a.track_number === b.track_number &&
    a.disc_number === b.disc_number
  );
}

/** トラックの現在値（文字列）。 */
function currentStr(track: TrackMetadata, field: EditableField): string {
  const raw = track.tags[field];
  return raw == null ? "" : String(raw);
}

/** 取得候補の値（文字列）。 */
function proposalStr(
  proposal: MetadataCandidate | undefined,
  field: EditableField,
): string {
  if (!proposal) return "";
  const raw = proposal[field];
  return raw == null ? "" : String(raw);
}

/** 1項目の状態（表示値と、書き込みで実際に変わるか）。 */
export interface FieldState {
  /** セルに表示する値（未保存があればその値、無ければ現在値）。 */
  display: string;
  /** 現在値から変わる（＝書き込みで反映される）か。 */
  changed: boolean;
}

/**
 * ある項目の「未保存を反映した表示値」と「変更があるか」を返す。
 * 優先順位: 手動編集(edits) > 取得候補(proposal) > 現在値。
 * 取得候補は既存値の有無に関わらず、現在値と異なれば差分として示す。
 */
export function fieldState(
  track: TrackMetadata,
  field: EditableField,
  edits: Record<string, string> | undefined,
  proposal: MetadataCandidate | undefined,
): FieldState {
  const cur = currentStr(track, field);
  const edit = edits?.[field];
  if (edit !== undefined) {
    // 手動編集はユーザーの明示操作。現在値と異なれば変更（空文字＝削除も変更）。
    return { display: edit, changed: edit !== cur };
  }
  const prop = proposalStr(proposal, field);
  // 取得候補は値があり現在値と異なれば変更（既存値があっても差分として示す）。
  if (prop !== "" && prop !== cur) {
    return { display: prop, changed: true };
  }
  return { display: cur, changed: false };
}

/**
 * 取得候補のアートワークが書き込み候補か。
 * 画像は内容比較ができないため、既存アートワークが無い場合のみ取得候補で補完する
 * （既存画像を取得候補で勝手に上書きしない）。差し替えたい場合は各行の画像セルから手動で行う。
 */
export function artworkChanged(
  track: TrackMetadata,
  proposal: MetadataCandidate | undefined,
): boolean {
  const url = proposal?.artwork_url_large ?? proposal?.artwork_url;
  if (!url) return false;
  return !track.has_artwork;
}

/** 書き込みで実際に変わる項目数（テキスト項目＋アートワーク）。 */
export function changeCount(
  track: TrackMetadata,
  edits: Record<string, string> | undefined,
  proposal: MetadataCandidate | undefined,
): number {
  let n = EDITABLE_FIELDS.filter(
    (f) => fieldState(track, f, edits, proposal).changed,
  ).length;
  if (artworkChanged(track, proposal)) n += 1;
  return n;
}

/** トラックに未保存の変更（書き込みで反映される項目）があるか。 */
export function hasPendingChange(
  track: TrackMetadata,
  edits: Record<string, string> | undefined,
  proposal: MetadataCandidate | undefined,
): boolean {
  return changeCount(track, edits, proposal) > 0;
}

/** 書き込み用に「設定する候補」と「削除する項目」へ分解した結果。 */
export interface ResolvedWrite {
  /** 値を設定する候補（変更のある項目のみ非 null）。 */
  candidate: MetadataCandidate;
  /** 空にする（削除する）項目。 */
  clears: EditableField[];
  /** 設定する値が1つでもあるか（アートワーク含む）。 */
  hasSet: boolean;
}

/**
 * トラックの未保存の変更を、書き込み用の「設定」と「削除」に分解する。
 * 手動編集を優先し、取得候補で補完する（fieldState の優先順位に従う）。
 */
export function resolveWrite(
  track: TrackMetadata,
  edits: Record<string, string> | undefined,
  proposal: MetadataCandidate | undefined,
): ResolvedWrite {
  const candidate = emptyCandidate();
  const clears: EditableField[] = [];
  let hasSet = false;

  for (const field of EDITABLE_FIELDS) {
    const { display, changed } = fieldState(track, field, edits, proposal);
    if (!changed) continue;
    // field は EditableField（動的キー）。数値項目は number、その他は string を入れる。
    const slot = candidate as unknown as Record<string, string | number | null>;
    if (display === "") {
      clears.push(field);
    } else if (isNumericField(field)) {
      const n = Number(display);
      if (Number.isFinite(n)) {
        slot[field] = n;
        hasSet = true;
      }
    } else {
      slot[field] = display;
      hasSet = true;
    }
  }

  // アートワーク（取得候補のみ。手動設定は artwork-cell から別途即時実行）
  if (artworkChanged(track, proposal)) {
    candidate.artwork_url = proposal?.artwork_url ?? null;
    candidate.artwork_url_large = proposal?.artwork_url_large ?? null;
    hasSet = true;
  }

  return { candidate, clears, hasSet };
}
