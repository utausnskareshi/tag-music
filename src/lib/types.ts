/** バックエンド（commands.rs）と型を対応させる共有型定義。 */

export interface AppInfo {
  name: string;
  version: string;
}

/** タグ機能の対応レベル（Rust の TagSupport と対応）。 */
export type TagSupport = "full" | "partial" | "unsupported";

export interface FormatCapabilities {
  metadata: TagSupport;
  artwork: TagSupport;
  unsynced_lyrics: TagSupport;
  synced_lyrics: TagSupport;
}

export interface FormatInfo {
  id: string;
  label: string;
  extension: string;
  engine: string;
  capabilities: FormatCapabilities;
}

/** 音声プロパティ（Rust の AudioProperties と対応）。 */
export interface AudioProperties {
  duration_secs: number;
  bitrate_kbps: number | null;
  sample_rate_hz: number | null;
  channels: number | null;
}

/** 共通タグ項目（Rust の TagFields と対応）。未設定は null。 */
export interface TagFields {
  title: string | null;
  artist: string | null;
  album: string | null;
  album_artist: string | null;
  track_number: number | null;
  track_total: number | null;
  disc_number: number | null;
  disc_total: number | null;
  genre: string | null;
  year: number | null;
  composer: string | null;
  comment: string | null;
}

/** 1ファイル分の読み取り結果（Rust の TrackMetadata と対応）。 */
export interface TrackMetadata {
  path: string;
  file_name: string;
  format: string;
  format_label: string;
  engine: string;
  read_supported: boolean;
  tags: TagFields;
  properties: AudioProperties;
  has_artwork: boolean;
  artwork_count: number;
  has_lyrics: boolean;
  has_synced_lyrics: boolean;
}

/** バッチ読み取りの各要素（Rust の TrackResult と対応）。 */
export interface TrackResult {
  path: string;
  metadata: TrackMetadata | null;
  error: string | null;
}

/** ffmpeg の取得元。 */
export type FfmpegSource = "bundled" | "system";

/** ffmpeg の検出状況（Rust の FfmpegStatus と対応）。 */
export interface FfmpegStatus {
  available: boolean;
  source: FfmpegSource | null;
  version: string | null;
}

/** ffmpeg ダウンロードの進捗イベント（Rust の DownloadProgress と対応）。 */
export interface FfmpegDownloadProgress {
  stage: "downloading" | "extracting" | "done" | "error";
  downloaded: number;
  total: number;
  message: string | null;
}

/** メタデータ取得プロバイダ情報（Rust の ProviderInfo と対応）。 */
export interface ProviderInfo {
  id: string;
  name: string;
  description: string;
}

/** 取得した候補メタデータ（Rust の MetadataCandidate と対応）。 */
export interface MetadataCandidate {
  provider: string;
  title: string | null;
  artist: string | null;
  album: string | null;
  album_artist: string | null;
  track_number: number | null;
  track_total: number | null;
  disc_number: number | null;
  disc_total: number | null;
  year: number | null;
  genre: string | null;
  composer: string | null;
  comment: string | null;
  artwork_url: string | null;
  artwork_url_large: string | null;
}

/** 書き込み結果（Rust の WriteResult と対応）。 */
export interface WriteResult {
  path: string;
  ok: boolean;
  error: string | null;
}

/** 取得した歌詞（Rust の LyricsResult と対応）。plain=非同期、synced=同期(LRC)。 */
export interface LyricsResult {
  plain: string | null;
  synced: string | null;
}

/** 埋め込み済み歌詞（Rust の EmbeddedLyrics と対応）。 */
export interface EmbeddedLyrics {
  /** 非同期歌詞（時間情報なし） */
  plain: string | null;
  /** 同期歌詞 LRC（時間情報あり） */
  synced: string | null;
  /** 非同期歌詞に時間タグが混入しているか（警告表示用） */
  plain_has_timestamps: boolean;
}

/** fpcalc（音響指紋ツール）の検出状況（Rust の FpcalcStatus と対応）。 */
export interface FpcalcStatus {
  available: boolean;
}

/** Whisper モデルの情報（Rust の ModelInfo と対応）。 */
export interface WhisperModelInfo {
  id: string;
  label: string;
  downloaded: boolean;
}

/** Whisper の状況（Rust の WhisperStatus と対応）。 */
export interface WhisperStatus {
  binary_available: boolean;
  models: WhisperModelInfo[];
}
