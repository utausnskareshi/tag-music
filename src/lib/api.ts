import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";

import type {
  AppInfo,
  EmbeddedLyrics,
  FfmpegDownloadProgress,
  FfmpegStatus,
  FormatInfo,
  FpcalcStatus,
  LyricsResult,
  MetadataCandidate,
  ProviderInfo,
  TrackResult,
  WhisperStatus,
  WriteResult,
} from "./types";

/** アプリ名とバージョンを取得する。 */
export function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("app_info");
}

/** 対応フォーマットと機能対応状況の一覧を取得する。 */
export function getSupportedFormats(): Promise<FormatInfo[]> {
  return invoke<FormatInfo[]>("supported_formats");
}

/** 対応音楽ファイルの拡張子（選択ダイアログのフィルタ用）。 */
export const AUDIO_EXTENSIONS = [
  "mp3",
  "m4a",
  "m4b",
  "aac",
  "mp4",
  "flac",
  "ogg",
  "oga",
  "opus",
  "wav",
  "webm",
];

/** ファイル選択ダイアログを開き、選択されたパス一覧を返す。 */
export async function pickAudioFiles(): Promise<string[]> {
  const result = await open({
    multiple: true,
    directory: false,
    filters: [{ name: "音楽ファイル", extensions: AUDIO_EXTENSIONS }],
  });
  if (result == null) return [];
  return Array.isArray(result) ? result : [result];
}

/** フォルダ選択ダイアログを開き、選択されたフォルダパスを返す。 */
export async function pickFolder(): Promise<string[]> {
  const result = await open({ directory: true, multiple: false });
  if (result == null) return [];
  return Array.isArray(result) ? result : [result];
}

/** 画像ファイル選択ダイアログを開き、選択されたパスを返す（未選択は null）。 */
export async function pickImageFile(): Promise<string | null> {
  const result = await open({
    multiple: false,
    directory: false,
    filters: [{ name: "画像", extensions: ["jpg", "jpeg", "png"] }],
  });
  if (result == null) return null;
  return Array.isArray(result) ? (result[0] ?? null) : result;
}

/** ファイル/フォルダ混在のパス群を、対応音楽ファイルのパスへ解決する。 */
export function resolveAudioFiles(
  paths: string[],
  recursive: boolean,
): Promise<string[]> {
  return invoke<string[]>("resolve_audio_files", { paths, recursive });
}

/** 複数ファイルのメタデータを読み取る。 */
export function readTracksMetadata(paths: string[]): Promise<TrackResult[]> {
  return invoke<TrackResult[]>("read_tracks_metadata", { paths });
}

/** アートワークを Data URL（data:image/...;base64,...）で取得する。無ければ null。 */
export function getArtworkDataUrl(
  path: string,
  index = 0,
): Promise<string | null> {
  return invoke<string | null>("get_artwork_data_url", { path, index });
}

/** ドラッグ&ドロップのイベントハンドラ。 */
export interface DragDropHandlers {
  onEnter?: () => void;
  onLeave?: () => void;
  onDrop?: (paths: string[]) => void;
}

/** Tauri のウィンドウ単位ドラッグ&ドロップを購読する。戻り値の関数で解除する。 */
export function listenDragDrop(handlers: DragDropHandlers): Promise<UnlistenFn> {
  return getCurrentWebview().onDragDropEvent((event) => {
    const payload = event.payload;
    if (payload.type === "enter") {
      handlers.onEnter?.();
    } else if (payload.type === "leave") {
      handlers.onLeave?.();
    } else if (payload.type === "drop") {
      handlers.onLeave?.();
      handlers.onDrop?.(payload.paths);
    }
  });
}

/** ffmpeg の検出状況を取得する。 */
export function ffmpegStatus(): Promise<FfmpegStatus> {
  return invoke<FfmpegStatus>("ffmpeg_status");
}

/** ffmpeg のダウンロードを開始する（進捗は onFfmpegDownloadProgress で受信）。 */
export function downloadFfmpeg(): Promise<void> {
  return invoke<void>("download_ffmpeg");
}

/** ffmpeg ダウンロードの進捗を購読する。戻り値の関数で解除する。 */
export function onFfmpegDownloadProgress(
  handler: (progress: FfmpegDownloadProgress) => void,
): Promise<UnlistenFn> {
  return listen<FfmpegDownloadProgress>("ffmpeg-download-progress", (event) =>
    handler(event.payload),
  );
}

/** メタデータ取得プロバイダの一覧を取得する。 */
export function listProviders(): Promise<ProviderInfo[]> {
  return invoke<ProviderInfo[]>("list_providers");
}

/** 指定プロバイダでメタデータを検索する。 */
export function searchMetadata(
  provider: string,
  query: string,
  limit?: number,
): Promise<MetadataCandidate[]> {
  return invoke<MetadataCandidate[]>("search_metadata", {
    provider,
    query,
    limit,
  });
}

/** 適用候補を実ファイルへ書き込む。mode は既存タグの扱い（"overwrite"=上書き / "skip"=空欄のみ補完。現状フロントは常に "overwrite" を渡す）。 */
export function writeTracks(
  items: { path: string; candidate: MetadataCandidate }[],
  mode: "skip" | "overwrite",
  backup: boolean,
): Promise<WriteResult[]> {
  return invoke<WriteResult[]>("write_tracks", { items, mode, backup });
}

/** 指定タグ項目をファイルから削除する（インライン編集で空にした場合）。 */
export function clearTrackFields(
  path: string,
  fields: string[],
  backup: boolean,
): Promise<void> {
  return invoke<void>("clear_track_fields", { path, fields, backup });
}

/** ローカル画像ファイルをアートワークとして埋め込む。 */
export function setTrackArtwork(
  path: string,
  imagePath: string,
  backup: boolean,
): Promise<void> {
  return invoke<void>("set_track_artwork", { path, imagePath, backup });
}

/** アートワークを削除する。 */
export function removeTrackArtwork(
  path: string,
  backup: boolean,
): Promise<void> {
  return invoke<void>("remove_track_artwork", { path, backup });
}

/** LRCLIB から歌詞を取得する。 */
export function fetchLyrics(
  artist: string | null,
  track: string | null,
  album: string | null,
): Promise<LyricsResult> {
  return invoke<LyricsResult>("fetch_lyrics", { artist, track, album });
}

/** 既存ファイルに埋め込まれた歌詞（非同期・同期）を読み取る。 */
export function readEmbeddedLyrics(path: string): Promise<EmbeddedLyrics> {
  return invoke<EmbeddedLyrics>("read_embedded_lyrics", { path });
}

/** 歌詞をファイルのタグへ書き込む（非同期・同期を形式別タグに格納）。 */
export function writeLyrics(
  path: string,
  plain: string | null,
  synced: string | null,
  mode: "skip" | "overwrite",
  backup: boolean,
): Promise<void> {
  return invoke<void>("write_lyrics", { path, plain, synced, mode, backup });
}

/** fpcalc（音響指紋ツール）の検出状況を取得する。 */
export function fpcalcStatus(): Promise<FpcalcStatus> {
  return invoke<FpcalcStatus>("fpcalc_status");
}

/** fpcalc のダウンロードを開始する（進捗は onFpcalcDownloadProgress で受信）。 */
export function downloadFpcalc(): Promise<void> {
  return invoke<void>("download_fpcalc");
}

/** fpcalc ダウンロードの進捗を購読する（ペイロード形式は ffmpeg と共通）。 */
export function onFpcalcDownloadProgress(
  handler: (progress: FfmpegDownloadProgress) => void,
): Promise<UnlistenFn> {
  return listen<FfmpegDownloadProgress>("fpcalc-download-progress", (event) =>
    handler(event.payload),
  );
}

/** 音響指紋でファイルを特定し、候補メタデータを返す。 */
export function identifyTrack(
  path: string,
  apiKey: string,
): Promise<MetadataCandidate[]> {
  return invoke<MetadataCandidate[]>("identify_track", { path, apiKey });
}

/** Whisper（本体・モデル）の状況を取得する。 */
export function whisperStatus(): Promise<WhisperStatus> {
  return invoke<WhisperStatus>("whisper_status");
}

/** Whisper 本体のダウンロードを開始する（進捗は onWhisperBinaryProgress）。 */
export function downloadWhisperBinary(): Promise<void> {
  return invoke<void>("download_whisper_binary");
}

/** Whisper モデルのダウンロードを開始する（進捗は onWhisperModelProgress）。 */
export function downloadWhisperModel(model: string): Promise<void> {
  return invoke<void>("download_whisper_model", { model });
}

/** Whisper 本体ダウンロードの進捗を購読する。 */
export function onWhisperBinaryProgress(
  handler: (progress: FfmpegDownloadProgress) => void,
): Promise<UnlistenFn> {
  return listen<FfmpegDownloadProgress>("whisper-binary-progress", (event) =>
    handler(event.payload),
  );
}

/** Whisper モデルダウンロードの進捗を購読する。 */
export function onWhisperModelProgress(
  handler: (progress: FfmpegDownloadProgress) => void,
): Promise<UnlistenFn> {
  return listen<FfmpegDownloadProgress>("whisper-model-progress", (event) =>
    handler(event.payload),
  );
}

/** 音声から同期歌詞を生成する（時間がかかる）。非同期(時間除去版)も補完して返す。language は "auto"/"ja"/"en" 等。 */
export function generateSyncedLyrics(
  path: string,
  model: string,
  language: string,
): Promise<LyricsResult> {
  return invoke<LyricsResult>("generate_synced_lyrics", { path, model, language });
}
