/** 表示用の整形ユーティリティ。 */

/** 秒数を mm:ss（1時間以上は h:mm:ss）に整形する。 */
export function formatDuration(totalSecs: number): string {
  if (!Number.isFinite(totalSecs) || totalSecs < 0) return "--:--";
  const s = Math.floor(totalSecs % 60);
  const m = Math.floor((totalSecs / 60) % 60);
  const h = Math.floor(totalSecs / 3600);
  const pad = (n: number) => n.toString().padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}

/** ビットレートを "320 kbps" の形式に整形する。 */
export function formatBitrate(kbps: number | null): string {
  return kbps != null ? `${kbps} kbps` : "—";
}

/** サンプルレートを "44.1 kHz" の形式に整形する。 */
export function formatSampleRate(hz: number | null): string {
  return hz != null ? `${(hz / 1000).toFixed(1)} kHz` : "—";
}

/** チャンネル数を日本語表記に整形する。 */
export function formatChannels(ch: number | null): string {
  if (ch == null) return "—";
  if (ch === 1) return "モノラル";
  if (ch === 2) return "ステレオ";
  return `${ch}ch`;
}

/** トラック/ディスク番号を "3 / 12" の形式に整形する。両方 null なら null。 */
export function formatNumberPair(
  n: number | null,
  total: number | null,
): string | null {
  if (n == null && total == null) return null;
  if (n != null && total != null) return `${n} / ${total}`;
  return (n ?? total)?.toString() ?? null;
}
