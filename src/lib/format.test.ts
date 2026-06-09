import { describe, expect, it } from "vitest";

import {
  formatBitrate,
  formatChannels,
  formatDuration,
  formatNumberPair,
  formatSampleRate,
} from "./format";

describe("formatDuration", () => {
  it("mm:ss 形式で整形する", () => {
    expect(formatDuration(0)).toBe("0:00");
    expect(formatDuration(5)).toBe("0:05");
    expect(formatDuration(65)).toBe("1:05");
    expect(formatDuration(600)).toBe("10:00");
  });

  it("1時間以上は h:mm:ss 形式にする", () => {
    expect(formatDuration(3661)).toBe("1:01:01");
  });

  it("不正な入力は --:-- を返す", () => {
    expect(formatDuration(-1)).toBe("--:--");
    expect(formatDuration(Number.NaN)).toBe("--:--");
  });
});

describe("formatBitrate / formatSampleRate / formatChannels", () => {
  it("ビットレートを整形する", () => {
    expect(formatBitrate(320)).toBe("320 kbps");
    expect(formatBitrate(null)).toBe("—");
  });

  it("サンプルレートを kHz で整形する", () => {
    expect(formatSampleRate(44100)).toBe("44.1 kHz");
    expect(formatSampleRate(48000)).toBe("48.0 kHz");
    expect(formatSampleRate(null)).toBe("—");
  });

  it("チャンネル数を日本語表記にする", () => {
    expect(formatChannels(1)).toBe("モノラル");
    expect(formatChannels(2)).toBe("ステレオ");
    expect(formatChannels(6)).toBe("6ch");
    expect(formatChannels(null)).toBe("—");
  });
});

describe("formatNumberPair", () => {
  it("番号/総数・片方のみ・両方なし を整形する", () => {
    expect(formatNumberPair(3, 12)).toBe("3 / 12");
    expect(formatNumberPair(3, null)).toBe("3");
    expect(formatNumberPair(null, 12)).toBe("12");
    expect(formatNumberPair(null, null)).toBeNull();
  });

  it("0 を falsy として捨てず保持する（?? を || に変えると壊れる境界）", () => {
    expect(formatNumberPair(0, null)).toBe("0");
    expect(formatNumberPair(null, 0)).toBe("0");
    expect(formatNumberPair(0, 0)).toBe("0 / 0");
  });
});
