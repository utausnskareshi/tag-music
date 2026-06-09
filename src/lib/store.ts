import { create } from "zustand";

import {
  clearTrackFields,
  fetchLyrics,
  generateSyncedLyrics,
  identifyTrack,
  readTracksMetadata,
  removeTrackArtwork,
  resolveAudioFiles,
  searchMetadata,
  readEmbeddedLyrics,
  setTrackArtwork,
  writeLyrics,
  writeTracks,
} from "./api";
import type {
  EmbeddedLyrics,
  MetadataCandidate,
  TrackMetadata,
  TrackResult,
} from "./types";
import {
  hasPendingChange,
  resolveWrite,
  type EditableField,
} from "./pending";

/** 取得元プロバイダの永続化キー。 */
const PROVIDER_KEY = "tagmusic-provider";
/** バックアップ設定の永続化キー。 */
const BACKUP_KEY = "tagmusic-backup";
/** AcoustID API キーの永続化キー。 */
const ACOUSTID_KEY = "tagmusic-acoustid-key";
/** Whisper モデルの永続化キー。 */
const WHISPER_MODEL_KEY = "tagmusic-whisper-model";
/** Whisper 言語の永続化キー。 */
const WHISPER_LANG_KEY = "tagmusic-whisper-lang";

function initialProvider(): string {
  // 不正値・廃止IDが localStorage に残っていても既定へフォールバックする
  // （whisper モデル/言語と同じ防御方針。一覧との突合は providers-view でも行う）
  const v = localStorage.getItem(PROVIDER_KEY);
  return v === "itunes" || v === "deezer" || v === "musicbrainz" ? v : "itunes";
}

function initialBackup(): boolean {
  return localStorage.getItem(BACKUP_KEY) === "true";
}

function initialAcoustidKey(): string {
  return localStorage.getItem(ACOUSTID_KEY) ?? "";
}

function initialWhisperModel(): string {
  // localStorage が不正値でも既定にフォールバックする（許可値のみ採用）
  const v = localStorage.getItem(WHISPER_MODEL_KEY);
  return v === "tiny" || v === "base" || v === "small" ? v : "base";
}

function initialWhisperLang(): string {
  const v = localStorage.getItem(WHISPER_LANG_KEY);
  return v === "auto" || v === "ja" || v === "en" ? v : "auto";
}

/** 読み込み失敗の記録。 */
interface LoadError {
  path: string;
  error: string;
}

interface TracksState {
  /** 読み込み済みトラック */
  tracks: TrackMetadata[];
  /** 読み込み失敗一覧 */
  errors: LoadError[];
  /** 読み込み処理中か（進行中の addPaths が1件以上あるか） */
  loading: boolean;
  /** 進行中の addPaths 数（内部用・loading の算出に使用） */
  pending: number;
  /** 書き込み処理中か */
  writing: boolean;
  /** フォルダ走査でサブフォルダを含めるか */
  recursive: boolean;
  /** 選択中の取得元プロバイダ ID */
  activeProvider: string;
  /** 書き込み前に .bak バックアップを作るか */
  createBackup: boolean;
  /** AcoustID API キー（音響指紋用） */
  acoustidApiKey: string;
  /** Whisper の使用モデルID（同期歌詞生成用） */
  whisperModel: string;
  /** Whisper の言語（"auto"/"ja"/"en" 等。既定の英語固定を避ける） */
  whisperLang: string;
  /** トラックごとの適用候補（path → 候補）。オンライン取得・音響指紋の結果。 */
  proposals: Record<string, MetadataCandidate>;
  /** トラックごとの手動編集（path → {項目: 値}）。空文字は削除。いずれも未保存の変更。 */
  edits: Record<string, Record<string, string>>;
  /** 一覧でチェックされたトラックのパス集合 */
  selected: Set<string>;
  /** 一括取得の実行中か */
  fetching: boolean;
  /** 一括取得の進捗（done/total） */
  fetchProgress: { done: number; total: number };
  /** 一括取得で候補が得られなかった/失敗したトラック（path → 状況） */
  fetchResult: Record<string, "notfound" | "error">;
  /** 一括取得失敗時のエラーメッセージ（path → 文言。状態列のツールチップで表示） */
  fetchError: Record<string, string>;
  /** トラックごとの埋め込み済み歌詞（path → 歌詞）。差分比較の基準。 */
  embeddedLyrics: Record<string, EmbeddedLyrics>;
  /** トラックごとの編集中の歌詞欄（path → {非同期, 同期}）。ポップオーバーを閉じても保持する。 */
  lyricsDraft: Record<string, { plain: string; synced: string }>;
  /** 歌詞の取得/生成の進行状況（path → 種別）。 */
  lyricsBusy: Record<string, "fetch" | "generate">;
  /** 歌詞の取得/生成のエラー（path → メッセージ。赤で表示）。 */
  lyricsError: Record<string, string>;
  /** 歌詞の取得/生成の補足メッセージ（path → メッセージ。「見つからない」等の非エラー結果。グレーで表示）。 */
  lyricsMessage: Record<string, string>;
  /** 手動検索のクエリ（path → 入力文字列）。ポップオーバーを閉じても保持する。 */
  searchQuery: Record<string, string>;
  /** 手動検索の結果（path → 候補一覧）。 */
  searchResults: Record<string, MetadataCandidate[]>;
  /** 手動検索を実行したか（path → 実行済み。「候補なし」表示用）。 */
  searchDone: Record<string, boolean>;
  /** 手動検索の実行中（path → 真偽）。 */
  searchBusy: Record<string, boolean>;
  /** 手動検索のエラー（path → メッセージ）。 */
  searchError: Record<string, string>;
  /** 音響指紋のメッセージ（path → 結果文）。ポップオーバーを閉じても保持する。 */
  fpMessage: Record<string, string>;
  /** 音響指紋の実行中（path → 真偽）。 */
  fpBusy: Record<string, boolean>;
  /** 音響指紋のエラー（path → メッセージ）。 */
  fpError: Record<string, string>;
  /** アートワークの版数（path → 連番）。画像差替時にサムネイル再取得を促すため増やす。 */
  artworkVersion: Record<string, number>;
  setRecursive: (value: boolean) => void;
  clear: () => void;
  clearErrors: () => void;
  setActiveProvider: (id: string) => void;
  setCreateBackup: (value: boolean) => void;
  setAcoustidApiKey: (key: string) => void;
  setWhisperModel: (model: string) => void;
  setWhisperLang: (lang: string) => void;
  setProposal: (path: string, candidate: MetadataCandidate) => void;
  clearProposal: (path: string) => void;
  /** 指定パス群の適用候補（と取得結果）をまとめて取消す。 */
  clearProposals: (paths: string[]) => void;
  /** ローカル画像をアートワークとして埋め込む。書込後に再読込する。 */
  setArtwork: (path: string, imagePath: string) => Promise<void>;
  /** アートワークを削除する。書込後に再読込する。 */
  removeArtwork: (path: string) => Promise<void>;
  /** チェック状態を1件トグルする。 */
  toggleSelected: (path: string) => void;
  /** 指定パス群のチェックを一括で付与/解除する（全選択・全解除用）。 */
  setAllSelected: (paths: string[], checked: boolean) => void;
  /** チェックをすべて解除する。 */
  clearSelection: () => void;
  /**
   * 選択トラックのメタデータを取得元から一括取得し、最有力候補を適用候補に設定する。
   * WebM（書込不可）は対象外。候補が無い/失敗したものは fetchResult に記録する。
   */
  bulkFetch: (paths: string[]) => Promise<void>;
  /**
   * ファイル/フォルダ混在のパス群を解決して読み込み、一覧へ追加する。
   * 既に読み込み済みのパスは除外する。
   */
  addPaths: (rawPaths: string[]) => Promise<void>;
  /**
   * 読み取り未対応だったトラック（ffmpeg 未導入時の WebM）を再読み込みして置き換える。
   */
  reloadUnsupported: () => Promise<void>;
  /**
   * 未保存の変更（手動編集＋取得候補）を実ファイルへ書き込む。paths 省略時は全対象。
   * 成功分は再読込してタグ表示を更新し、その曲の未保存変更を消す。
   */
  writeProposals: (paths?: string[]) => Promise<void>;
  /** セルの手動編集を未保存の変更として記録する（空文字＝削除予定）。即保存はしない。 */
  setEdit: (path: string, field: EditableField, value: string) => void;
  /**
   * LRCLIB から歌詞を取得し、トラックの歌詞結果として store に保持する。
   * ポップオーバーを閉じても結果が残るよう、状態はコンポーネントでなく store で持つ。
   */
  fetchTrackLyrics: (
    path: string,
    artist: string | null,
    title: string | null,
    album: string | null,
  ) => Promise<void>;
  /** Whisper で同期歌詞を生成し、トラックの歌詞結果として store に保持する。 */
  generateTrackLyrics: (
    path: string,
    model: string,
    language: string,
  ) => Promise<void>;
  /** 手動検索のクエリを更新する。 */
  setSearchQuery: (path: string, query: string) => void;
  /** プロバイダで手動検索し、結果を store に保持する（ポップオーバーを閉じても残る）。 */
  runSearch: (path: string, provider: string, query: string) => Promise<void>;
  /** 音響指紋で特定し、最有力候補を適用候補に設定。結果は store に保持する。 */
  runIdentify: (path: string, apiKey: string) => Promise<void>;
  /** 既存の埋め込み歌詞を読み込み、編集欄(draft)を未設定なら初期化する。 */
  loadEmbeddedLyrics: (path: string) => Promise<void>;
  /** 歌詞編集欄(draft)の片方（非同期/同期）を更新する。 */
  setLyricsDraft: (
    path: string,
    field: "plain" | "synced",
    value: string,
  ) => void;
  /** 編集欄(draft)の歌詞をタグへ書き込む（常に上書き）。書込後に再読込・draft 同期する。 */
  applyLyrics: (path: string) => Promise<void>;
}

export const useTracksStore = create<TracksState>((set, get) => ({
  tracks: [],
  errors: [],
  loading: false,
  pending: 0,
  writing: false,
  recursive: true,
  activeProvider: initialProvider(),
  createBackup: initialBackup(),
  acoustidApiKey: initialAcoustidKey(),
  whisperModel: initialWhisperModel(),
  whisperLang: initialWhisperLang(),
  proposals: {},
  edits: {},
  selected: new Set(),
  fetching: false,
  fetchProgress: { done: 0, total: 0 },
  fetchResult: {},
  fetchError: {},
  embeddedLyrics: {},
  lyricsDraft: {},
  lyricsBusy: {},
  lyricsError: {},
  lyricsMessage: {},
  searchQuery: {},
  searchResults: {},
  searchDone: {},
  searchBusy: {},
  searchError: {},
  fpMessage: {},
  fpBusy: {},
  fpError: {},
  artworkVersion: {},

  setRecursive: (value) => set({ recursive: value }),
  clear: () =>
    set({
      tracks: [],
      errors: [],
      proposals: {},
      edits: {},
      selected: new Set(),
      fetchResult: {},
      fetchError: {},
      embeddedLyrics: {},
      lyricsDraft: {},
      lyricsBusy: {},
      lyricsError: {},
      lyricsMessage: {},
      searchQuery: {},
      searchResults: {},
      searchDone: {},
      searchBusy: {},
      searchError: {},
      fpMessage: {},
      fpBusy: {},
      fpError: {},
      artworkVersion: {},
    }),
  clearErrors: () => set({ errors: [] }),

  setActiveProvider: (id) => {
    localStorage.setItem(PROVIDER_KEY, id);
    set({ activeProvider: id });
  },
  setCreateBackup: (value) => {
    localStorage.setItem(BACKUP_KEY, String(value));
    set({ createBackup: value });
  },
  setAcoustidApiKey: (key) => {
    // コピペで混入しがちな前後空白を除いて保存・保持する（送信値と一致させ、誤った認証失敗を防ぐ）
    const v = key.trim();
    localStorage.setItem(ACOUSTID_KEY, v);
    set({ acoustidApiKey: v });
  },
  setWhisperModel: (model) => {
    localStorage.setItem(WHISPER_MODEL_KEY, model);
    set({ whisperModel: model });
  },
  setWhisperLang: (lang) => {
    localStorage.setItem(WHISPER_LANG_KEY, lang);
    set({ whisperLang: lang });
  },
  setProposal: (path, candidate) =>
    set((s) => ({ proposals: { ...s.proposals, [path]: candidate } })),
  setEdit: (path, field, value) =>
    set((s) => {
      const cur = s.edits[path] ?? {};
      return { edits: { ...s.edits, [path]: { ...cur, [field]: value } } };
    }),
  clearProposal: (path) =>
    set((s) => {
      const next = { ...s.proposals };
      delete next[path];
      return { proposals: next };
    }),
  clearProposals: (paths) =>
    set((s) => {
      const props = { ...s.proposals };
      const fr = { ...s.fetchResult };
      const fe = { ...s.fetchError };
      const ed = { ...s.edits };
      for (const p of paths) {
        delete props[p];
        delete fr[p];
        delete fe[p];
        delete ed[p];
      }
      return { proposals: props, fetchResult: fr, fetchError: fe, edits: ed };
    }),

  toggleSelected: (path) =>
    set((s) => {
      const next = new Set(s.selected);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return { selected: next };
    }),
  setAllSelected: (paths, checked) =>
    set((s) => {
      const next = new Set(s.selected);
      if (checked) for (const p of paths) next.add(p);
      else for (const p of paths) next.delete(p);
      return { selected: next };
    }),
  clearSelection: () => set({ selected: new Set() }),

  bulkFetch: async (paths) => {
    if (get().fetching || get().writing) return;
    const provider = get().activeProvider;
    const byPath = new Map(get().tracks.map((t) => [t.path, t] as const));
    // WebM（タグ書込不可）は一括取得の対象外
    const targets = paths.filter((p) => {
      const t = byPath.get(p);
      return t !== undefined && t.engine !== "ffmpeg";
    });
    if (targets.length === 0) return;

    // 旧「取得失敗」結果だけクリアして開始する。取得候補(proposals)はここでは消さず、
    // 新しい結果が得られた曲だけ後で置換する（手動検索・音響指紋で確定済みの候補や、
    // 再取得が notfound だった場合の旧候補を、勝手に失わないため）。
    set((s) => {
      const fr = { ...s.fetchResult };
      const fe = { ...s.fetchError };
      for (const p of targets) {
        delete fr[p];
        delete fe[p];
      }
      return {
        fetching: true,
        fetchProgress: { done: 0, total: targets.length },
        fetchResult: fr,
        fetchError: fe,
      };
    });

    try {
      for (const path of targets) {
        const track = byPath.get(path);
        if (track) {
          // クエリ: アーティスト＋タイトル、無ければファイル名（拡張子除く）
          const query =
            [track.tags.artist, track.tags.title].filter(Boolean).join(" ") ||
            track.file_name.replace(/\.[^.]+$/, "");
          try {
            const results = await searchMetadata(provider, query, 1);
            if (results.length > 0) {
              set((s) => ({
                proposals: { ...s.proposals, [path]: results[0] },
              }));
            } else {
              set((s) => ({
                fetchResult: { ...s.fetchResult, [path]: "notfound" },
              }));
            }
          } catch (e) {
            console.warn("一括取得に失敗しました:", path, e);
            // error は状態列に「取得失敗」として行レベルで示す（statusInfo が変更ありと併記する）。
            // errors バナーには積まない（再試行で成功しても消えず陳腐化するため）。
            set((s) => ({
              fetchResult: { ...s.fetchResult, [path]: "error" },
              // エラー文言（レート制限の再試行案内等）を保持し状態列のツールチップで示す
              fetchError: { ...s.fetchError, [path]: String(e) },
            }));
          }
        }
        set((s) => ({
          fetchProgress: {
            done: s.fetchProgress.done + 1,
            total: s.fetchProgress.total,
          },
        }));
      }
    } finally {
      set({ fetching: false });
    }
  },

  addPaths: async (rawPaths) => {
    if (rawPaths.length === 0) return;
    set((s) => ({ pending: s.pending + 1, loading: true }));
    try {
      const resolved = await resolveAudioFiles(rawPaths, get().recursive);
      const existing = new Set(get().tracks.map((t) => t.path));
      const toRead = resolved.filter((p) => !existing.has(p));
      if (toRead.length === 0) return;

      const results = await readTracksMetadata(toRead);
      const newTracks: TrackMetadata[] = [];
      const newErrors: LoadError[] = [];
      for (const r of results) {
        if (r.metadata) {
          newTracks.push(r.metadata);
        } else if (r.error) {
          newErrors.push({ path: r.path, error: r.error });
        }
      }
      // 並行追加・重複ドロップに備え、追加時点でも既存パスと突き合わせて重複を除外する
      set((s) => {
        const have = new Set(s.tracks.map((t) => t.path));
        const deduped = newTracks.filter((t) => !have.has(t.path));
        return {
          tracks: [...s.tracks, ...deduped],
          errors: [...s.errors, ...newErrors],
        };
      });
    } catch (e) {
      // 解決・読み取りコマンド自体の失敗（権限・Tauri 外実行など）
      console.error("ファイルの読み込みに失敗しました:", e);
    } finally {
      // 並行実行に対応：進行中が無くなったときだけ loading を解除する
      set((s) => {
        const pending = s.pending - 1;
        return { pending, loading: pending > 0 };
      });
    }
  },

  reloadUnsupported: async () => {
    const targets = get()
      .tracks.filter((t) => !t.read_supported)
      .map((t) => t.path);
    if (targets.length === 0) return;
    set((s) => ({ pending: s.pending + 1, loading: true }));
    try {
      const results = await readTracksMetadata(targets);
      set((s) => {
        const byPath = new Map(s.tracks.map((t) => [t.path, t] as const));
        for (const r of results) {
          if (r.metadata) byPath.set(r.metadata.path, r.metadata);
        }
        return { tracks: Array.from(byPath.values()) };
      });
    } catch (e) {
      console.error("WebM の再読み込みに失敗しました:", e);
    } finally {
      set((s) => {
        const pending = s.pending - 1;
        return { pending, loading: pending > 0 };
      });
    }
  },

  writeProposals: async (paths) => {
    // 多重実行（連打）と一括取得(fetching)との競合を防止
    if (get().writing || get().fetching) return;
    const { tracks, edits, proposals, createBackup } = get();
    const byPath = new Map(tracks.map((t) => [t.path, t] as const));
    // 対象: 変更がある曲（paths 省略時は未保存の変更がある全 path）
    const candidatePaths =
      paths ??
      Array.from(new Set([...Object.keys(edits), ...Object.keys(proposals)]));
    const targets = candidatePaths.filter((p) => {
      const t = byPath.get(p);
      return (
        t !== undefined &&
        t.engine !== "ffmpeg" &&
        hasPendingChange(t, edits[p], proposals[p])
      );
    });
    if (targets.length === 0) return;

    set({ writing: true });
    try {
      // 完全成功 / 部分成功(設定は反映・削除に失敗) / 失敗 を区別する
      const fully: string[] = [];
      const partial: { path: string; error: string }[] = [];
      const failed: { path: string; error: string }[] = [];
      for (const path of targets) {
        const track = byPath.get(path);
        if (!track) continue;
        // 手動編集＋取得候補を「設定する候補」と「削除する項目」に分解（手動優先）
        const { candidate, clears, hasSet } = resolveWrite(
          track,
          edits[path],
          proposals[path],
        );
        try {
          // 解決済みの確定値なので overwrite で書く
          if (hasSet) {
            const r = await writeTracks(
              [{ path, candidate }],
              "overwrite",
              createBackup,
            );
            if (!r[0]?.ok) {
              failed.push({
                path,
                error: r[0]?.error ?? "書き込みに失敗しました",
              });
              continue;
            }
          }
          // ここまでで設定は反映済み。削除(clear)が失敗しても「設定だけ反映」の中途半端を
          // 表示へ正しく伝えるため partial として扱い、再読込対象には含める。
          if (clears.length > 0) {
            try {
              await clearTrackFields(path, clears, createBackup);
            } catch (e) {
              partial.push({
                path,
                error: `一部のタグ削除に失敗しました（設定は保存済み）: ${String(e)}`,
              });
              continue;
            }
          }
          fully.push(path);
        } catch (e) {
          failed.push({ path, error: String(e) });
        }
      }

      // ディスクが変わった曲（完全成功＋部分成功）は必ず再読込して一覧を実体へ追従させる
      const rereadPaths = [...fully, ...partial.map((p) => p.path)];
      let reread: TrackResult[] = [];
      try {
        reread =
          rereadPaths.length > 0 ? await readTracksMetadata(rereadPaths) : [];
      } catch (e) {
        // 再読込はバッチ一括呼び出しのため失敗時は全対象が未更新。対象ファイル名を一部添えて通知する。
        const names = rereadPaths
          .slice(0, 3)
          .map((p) => byPath.get(p)?.file_name ?? p);
        const more = rereadPaths.length > 3 ? " ほか" : "";
        failed.push({
          path: "",
          error: `再読込に失敗しました（タグは保存済み・一覧を再読み込みして表示を更新してください）: ${names.join(", ")}${more}（${String(e)}）`,
        });
      }
      set((s) => {
        const next = new Map(s.tracks.map((t) => [t.path, t] as const));
        // 実際に再読込できた path の集合。これに含まれる曲だけ未保存状態をクリアする
        // （再読込に失敗した曲は、書込済みでも差分を残して再表示/再書込できるようにする）。
        const rereadOk = new Set<string>();
        for (const r of reread) {
          if (r.metadata) {
            next.set(r.metadata.path, r.metadata);
            rereadOk.add(r.metadata.path);
          }
        }
        const newProposals = { ...s.proposals };
        const newEdits = { ...s.edits };
        const newFr = { ...s.fetchResult };
        const newFe = { ...s.fetchError };
        // 完全成功かつ再読込できた曲のみ未保存状態をクリアする。ただし書込中(await の間)に
        // コミットされた新しい編集/候補は参照が変わるため保持する（in-flight の編集消失を防ぐ）。
        for (const p of fully) {
          if (!rereadOk.has(p)) continue;
          if (s.edits[p] === edits[p]) delete newEdits[p];
          if (s.proposals[p] === proposals[p]) delete newProposals[p];
          delete newFr[p];
          delete newFe[p];
        }
        // 部分成功でも古い取得結果(notfound/error)は書込後は無関係なので消す（edits/proposals は残す）
        for (const { path: p } of partial) {
          delete newFr[p];
          delete newFe[p];
        }
        // 部分成功は edits/proposals を残す：設定済み項目は再読込で現在値と一致して変更なし、
        // 未削除項目は橙の未保存変更として残り、再度「書き込む」で削除を再試行できる。
        const newErrors = [...partial, ...failed].map((f) => ({
          path: f.path,
          error: f.error,
        }));
        return {
          tracks: Array.from(next.values()),
          proposals: newProposals,
          edits: newEdits,
          fetchResult: newFr,
          fetchError: newFe,
          errors: [...s.errors, ...newErrors],
        };
      });
    } finally {
      set({ writing: false });
    }
  },

  setArtwork: async (path, imagePath) => {
    // 多重実行と一括取得(fetching)中の即時書込を防止（UI でも disabled だが防御）。
    // ダイアログ表示中に在線処理が走り得るので、無言破棄せずログを残す。
    if (get().writing || get().fetching) {
      console.warn("書込/取得中のためアートワーク設定をスキップしました:", path);
      return;
    }
    set({ writing: true });
    try {
      await setTrackArtwork(path, imagePath, get().createBackup);
      const reread = await readTracksMetadata([path]);
      set((s) => {
        const byPath = new Map(s.tracks.map((t) => [t.path, t] as const));
        for (const r of reread) {
          if (r.metadata) byPath.set(r.metadata.path, r.metadata);
        }
        // 同じ path・同じ枚数で画像だけ差し替えてもサムネイルを再取得させるため版数を上げる
        return {
          tracks: Array.from(byPath.values()),
          artworkVersion: {
            ...s.artworkVersion,
            [path]: (s.artworkVersion[path] ?? 0) + 1,
          },
        };
      });
    } catch (e) {
      console.error("アートワークの設定に失敗しました:", e);
      set((s) => ({ errors: [...s.errors, { path, error: String(e) }] }));
    } finally {
      set({ writing: false });
    }
  },

  removeArtwork: async (path) => {
    // 多重実行と一括取得(fetching)中の即時書込を防止（UI でも disabled だが防御）
    if (get().writing || get().fetching) {
      console.warn("書込/取得中のためアートワーク削除をスキップしました:", path);
      return;
    }
    set({ writing: true });
    try {
      await removeTrackArtwork(path, get().createBackup);
      const reread = await readTracksMetadata([path]);
      set((s) => {
        const byPath = new Map(s.tracks.map((t) => [t.path, t] as const));
        for (const r of reread) {
          if (r.metadata) byPath.set(r.metadata.path, r.metadata);
        }
        // 画像を消した状態を確実に反映させるため版数を上げる
        return {
          tracks: Array.from(byPath.values()),
          artworkVersion: {
            ...s.artworkVersion,
            [path]: (s.artworkVersion[path] ?? 0) + 1,
          },
        };
      });
    } catch (e) {
      console.error("アートワークの削除に失敗しました:", e);
      set((s) => ({ errors: [...s.errors, { path, error: String(e) }] }));
    } finally {
      set({ writing: false });
    }
  },

  fetchTrackLyrics: async (path, artist, title, album) => {
    // 書込中・同一トラックの取得/生成中は二重実行を防止
    if (get().writing || get().lyricsBusy[path]) return;
    set((s) => {
      const err = { ...s.lyricsError };
      const msg = { ...s.lyricsMessage };
      delete err[path];
      delete msg[path];
      return {
        lyricsBusy: { ...s.lyricsBusy, [path]: "fetch" },
        lyricsError: err,
        lyricsMessage: msg,
      };
    });
    try {
      const r = await fetchLyrics(artist, title, album);
      if (r.plain == null && r.synced == null) {
        // 見つからなかった場合は編集欄を変更しない
        set((s) => ({
          lyricsMessage: {
            ...s.lyricsMessage,
            [path]: "歌詞が見つかりませんでした。",
          },
        }));
      } else {
        // 取得結果を編集欄(draft)へ反映。埋め込み済みとの差分は UI が強調する。
        set((s) => ({
          lyricsDraft: {
            ...s.lyricsDraft,
            [path]: { plain: r.plain ?? "", synced: r.synced ?? "" },
          },
        }));
      }
    } catch (e) {
      set((s) => ({ lyricsError: { ...s.lyricsError, [path]: String(e) } }));
    } finally {
      set((s) => {
        const b = { ...s.lyricsBusy };
        delete b[path];
        return { lyricsBusy: b };
      });
    }
  },

  generateTrackLyrics: async (path, model, language) => {
    // 書込中・同一トラックの取得/生成中は二重実行を防止
    if (get().writing || get().lyricsBusy[path]) return;
    set((s) => {
      const err = { ...s.lyricsError };
      const msg = { ...s.lyricsMessage };
      delete err[path];
      delete msg[path];
      return {
        lyricsBusy: { ...s.lyricsBusy, [path]: "generate" },
        lyricsError: err,
        lyricsMessage: msg,
      };
    });
    try {
      // Whisper は同期歌詞を返し、非同期(時間除去版)も補完済み
      const r = await generateSyncedLyrics(path, model, language);
      if (r.plain == null && r.synced == null) {
        set((s) => ({
          lyricsMessage: {
            ...s.lyricsMessage,
            [path]: "歌詞を生成できませんでした（無音・演奏のみの可能性）。",
          },
        }));
      } else {
        set((s) => ({
          lyricsDraft: {
            ...s.lyricsDraft,
            [path]: { plain: r.plain ?? "", synced: r.synced ?? "" },
          },
        }));
      }
    } catch (e) {
      set((s) => ({ lyricsError: { ...s.lyricsError, [path]: String(e) } }));
    } finally {
      set((s) => {
        const b = { ...s.lyricsBusy };
        delete b[path];
        return { lyricsBusy: b };
      });
    }
  },

  setSearchQuery: (path, query) =>
    set((s) => ({ searchQuery: { ...s.searchQuery, [path]: query } })),

  runSearch: async (path, provider, query) => {
    // 一括取得中は候補が交錯し、MusicBrainz では throttle を奪い合うため抑止する
    if (query.trim() === "" || get().searchBusy[path] || get().fetching) return;
    set((s) => {
      const err = { ...s.searchError };
      delete err[path];
      return {
        searchQuery: { ...s.searchQuery, [path]: query },
        searchBusy: { ...s.searchBusy, [path]: true },
        searchError: err,
      };
    });
    try {
      const results = await searchMetadata(provider, query);
      set((s) => ({
        searchResults: { ...s.searchResults, [path]: results },
        searchDone: { ...s.searchDone, [path]: true },
      }));
    } catch (e) {
      set((s) => ({ searchError: { ...s.searchError, [path]: String(e) } }));
    } finally {
      set((s) => {
        const b = { ...s.searchBusy };
        delete b[path];
        return { searchBusy: b };
      });
    }
  },

  runIdentify: async (path, apiKey) => {
    // proposals を書き換えるため、書込中・一括取得中・同一トラック実行中は抑止
    if (get().writing || get().fetching || get().fpBusy[path]) return;
    set((s) => {
      const err = { ...s.fpError };
      const msg = { ...s.fpMessage };
      delete err[path];
      delete msg[path];
      return { fpBusy: { ...s.fpBusy, [path]: true }, fpError: err, fpMessage: msg };
    });
    try {
      const results = await identifyTrack(path, apiKey);
      if (results.length === 0) {
        set((s) => ({
          fpMessage: {
            ...s.fpMessage,
            [path]: "一致する曲が見つかりませんでした。",
          },
        }));
      } else {
        const top = results[0];
        const artist = top.artist ? ` / ${top.artist}` : "";
        set((s) => ({
          proposals: { ...s.proposals, [path]: top },
          fpMessage: {
            ...s.fpMessage,
            [path]: `特定しました: ${top.title ?? "（タイトル不明）"}${artist}（適用候補に設定）`,
          },
        }));
      }
    } catch (e) {
      set((s) => ({ fpError: { ...s.fpError, [path]: String(e) } }));
    } finally {
      set((s) => {
        const b = { ...s.fpBusy };
        delete b[path];
        return { fpBusy: b };
      });
    }
  },

  loadEmbeddedLyrics: async (path) => {
    // 既に読込済みなら再フェッチ不要（applyLyrics が書込後に更新するためキャッシュは整合する）。
    // パネルは開閉のたびにマウントされるため、ここで毎回 IPC を往復しないよう抑止する。
    if (get().embeddedLyrics[path]) return;
    try {
      const emb = await readEmbeddedLyrics(path);
      set((s) => {
        // 編集中(draft)が未設定のときだけ埋め込み値で初期化する（編集内容は保護）
        const draft = s.lyricsDraft[path] ?? {
          plain: emb.plain ?? "",
          synced: emb.synced ?? "",
        };
        // 読込に成功したので、過去の読込失敗エラーが残っていれば消す
        const err = { ...s.lyricsError };
        delete err[path];
        return {
          embeddedLyrics: { ...s.embeddedLyrics, [path]: emb },
          lyricsDraft: { ...s.lyricsDraft, [path]: draft },
          lyricsError: err,
        };
      });
    } catch (e) {
      set((s) => ({ lyricsError: { ...s.lyricsError, [path]: String(e) } }));
    }
  },

  setLyricsDraft: (path, field, value) =>
    set((s) => {
      const cur = s.lyricsDraft[path] ?? { plain: "", synced: "" };
      return {
        lyricsDraft: { ...s.lyricsDraft, [path]: { ...cur, [field]: value } },
      };
    }),

  applyLyrics: async (path) => {
    // 多重実行と、取得/生成(lyricsBusy)中の適用による内容食い違いを防止する
    if (get().writing || get().lyricsBusy[path]) {
      console.warn("書込/取得・生成中のため歌詞適用をスキップしました:", path);
      return;
    }
    const track = get().tracks.find((t) => t.path === path);
    // WebM（ffmpeg エンジン）は歌詞タグ書込に非対応
    if (track && track.engine === "ffmpeg") return;
    const draft = get().lyricsDraft[path] ?? { plain: "", synced: "" };
    set({ writing: true });
    try {
      // 手動適用はユーザーの明示指定のため常に上書き。空欄は null（=該当歌詞を削除）。
      await writeLyrics(
        path,
        draft.plain.trim() === "" ? null : draft.plain,
        draft.synced.trim() === "" ? null : draft.synced,
        "overwrite",
        get().createBackup,
      );
      // 埋め込み済みを再取得し、一覧の has_lyrics 更新のためトラックも再読込。draft も同期。
      const emb = await readEmbeddedLyrics(path);
      const reread = await readTracksMetadata([path]);
      set((s) => {
        const byPath = new Map(s.tracks.map((t) => [t.path, t] as const));
        for (const r of reread) {
          if (r.metadata) byPath.set(r.metadata.path, r.metadata);
        }
        // 書込成功で過去の「見つからない」(message)・エラー(error)は陳腐化するため消す
        const err = { ...s.lyricsError };
        const msg = { ...s.lyricsMessage };
        delete err[path];
        delete msg[path];
        return {
          tracks: Array.from(byPath.values()),
          embeddedLyrics: { ...s.embeddedLyrics, [path]: emb },
          lyricsDraft: {
            ...s.lyricsDraft,
            [path]: { plain: emb.plain ?? "", synced: emb.synced ?? "" },
          },
          lyricsError: err,
          lyricsMessage: msg,
        };
      });
    } catch (e) {
      console.error("歌詞の書き込みに失敗しました:", e);
      set((s) => ({ errors: [...s.errors, { path, error: String(e) }] }));
    } finally {
      set({ writing: false });
    }
  },
}));
