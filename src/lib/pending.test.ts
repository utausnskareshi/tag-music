import { describe, expect, it } from "vitest";

import { changeCount, fieldState, resolveWrite, sameCandidate } from "./pending";
import type { MetadataCandidate, TagFields, TrackMetadata } from "./types";

/** テスト用トラック（指定タグ以外は未設定）。 */
function mkTrack(tags: Partial<TagFields>): TrackMetadata {
  return {
    path: "x.mp3",
    file_name: "x.mp3",
    format: "mp3",
    format_label: "MP3",
    engine: "Lofty",
    read_supported: true,
    tags: {
      title: null,
      artist: null,
      album: null,
      album_artist: null,
      track_number: null,
      track_total: null,
      disc_number: null,
      disc_total: null,
      genre: null,
      year: null,
      composer: null,
      comment: null,
      ...tags,
    },
    properties: {
      duration_secs: 0,
      bitrate_kbps: null,
      sample_rate_hz: null,
      channels: null,
    },
    has_artwork: false,
    artwork_count: 0,
    has_lyrics: false,
    has_synced_lyrics: false,
  };
}

/** テスト用候補（指定以外は null）。 */
function mkCandidate(c: Partial<MetadataCandidate>): MetadataCandidate {
  return {
    provider: "test",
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
    ...c,
  };
}

describe("fieldState", () => {
  it("手動編集が最優先される", () => {
    const t = mkTrack({ title: "A" });
    const s = fieldState(t, "title", { title: "X" }, undefined);
    expect(s).toEqual({ display: "X", changed: true });
  });

  it("取得候補が既存値と異なれば差分として示す（既存値があっても）", () => {
    // 反映はユーザーの自由。既存値があっても候補が異なれば橙で差分表示する。
    const t = mkTrack({ title: "オムライス", genre: "アニメ" });
    const prop = mkCandidate({ title: "omelette rice", genre: "Anime" });
    expect(fieldState(t, "title", undefined, prop)).toEqual({
      display: "omelette rice",
      changed: true,
    });
    expect(fieldState(t, "genre", undefined, prop)).toEqual({
      display: "Anime",
      changed: true,
    });
  });

  it("空欄は取得候補で補完する", () => {
    const t = mkTrack({ artist: "Foo" }); // album_artist は空
    const prop = mkCandidate({ album_artist: "Foo" });
    expect(fieldState(t, "album_artist", undefined, prop)).toEqual({
      display: "Foo",
      changed: true,
    });
  });

  it("取得候補が現在値と異なれば変更", () => {
    const t = mkTrack({ title: "A" });
    const prop = mkCandidate({ title: "B" });
    expect(fieldState(t, "title", undefined, prop)).toEqual({
      display: "B",
      changed: true,
    });
  });

  it("同じ値の取得候補は変更にならない", () => {
    const t = mkTrack({ title: "A" });
    const prop = mkCandidate({ title: "A" });
    expect(fieldState(t, "title", undefined, prop)).toEqual({
      display: "A",
      changed: false,
    });
  });

  it("空文字の手動編集は削除（変更）として扱う", () => {
    const t = mkTrack({ comment: "abc" });
    expect(fieldState(t, "comment", { comment: "" }, undefined)).toEqual({
      display: "",
      changed: true,
    });
  });

  it("数値項目も文字列として扱える", () => {
    const t = mkTrack({ track_number: 3 });
    expect(fieldState(t, "track_number", undefined, undefined)).toEqual({
      display: "3",
      changed: false,
    });
    expect(
      fieldState(t, "track_number", { track_number: "5" }, undefined),
    ).toEqual({ display: "5", changed: true });
  });
});

describe("changeCount", () => {
  it("取得候補が既存値と異なる項目をカウントする", () => {
    const t = mkTrack({ title: "オムライス", genre: "アニメ" });
    const prop = mkCandidate({ title: "omelette rice", genre: "Anime" });
    // title と genre の2項目が差分
    expect(changeCount(t, undefined, prop)).toBe(2);
  });

  it("取得候補が既存値と同じならカウントしない", () => {
    const t = mkTrack({ title: "A", genre: "Pop" });
    const prop = mkCandidate({ title: "A", genre: "Pop" });
    expect(changeCount(t, undefined, prop)).toBe(0);
  });

  it("空欄補完と手動編集をカウントする", () => {
    const t = mkTrack({ title: "A" }); // album_artist 空
    const prop = mkCandidate({ album_artist: "AA" });
    // album_artist 補完(1) + 手動 comment(1)
    expect(changeCount(t, { comment: "hi" }, prop)).toBe(2);
  });

  it("既存アートワークが無ければ候補アートワークを数える", () => {
    const t = mkTrack({}); // has_artwork: false
    const prop = mkCandidate({ artwork_url: "x.jpg" });
    expect(changeCount(t, undefined, prop)).toBe(1);
  });

  it("既存アートワークがあれば候補アートワークは数えない（上書きしない）", () => {
    const t = { ...mkTrack({}), has_artwork: true };
    const prop = mkCandidate({ artwork_url: "x.jpg" });
    expect(changeCount(t, undefined, prop)).toBe(0);
  });
});

describe("resolveWrite", () => {
  it("設定と削除に正しく分解する", () => {
    const t = mkTrack({ title: "A", comment: "old" });
    // title を手動で B に、comment を空（削除）に、album_artist を候補で補完
    const edits = { title: "B", comment: "" };
    const prop = mkCandidate({ album_artist: "AA" });
    const { candidate, clears, hasSet } = resolveWrite(t, edits, prop);
    expect(candidate.title).toBe("B");
    expect(candidate.album_artist).toBe("AA");
    expect(clears).toContain("comment");
    expect(hasSet).toBe(true);
  });

  it("数値項目は number に変換される", () => {
    const t = mkTrack({});
    const { candidate } = resolveWrite(t, { track_number: "7" }, undefined);
    expect(candidate.track_number).toBe(7);
  });
});

describe("sameCandidate", () => {
  it("主要フィールドが一致すれば true（参照が異なっても内容で一致）", () => {
    const a = mkCandidate({
      provider: "itunes",
      title: "A",
      artist: "X",
      album: "Y",
      year: 2020,
    });
    const b = mkCandidate({
      provider: "itunes",
      title: "A",
      artist: "X",
      album: "Y",
      year: 2020,
    });
    expect(a).not.toBe(b); // 参照は別物
    expect(sameCandidate(a, b)).toBe(true);
  });

  it("タイトルが異なれば false", () => {
    expect(
      sameCandidate(mkCandidate({ title: "A" }), mkCandidate({ title: "B" })),
    ).toBe(false);
  });

  it("どちらかが undefined なら false", () => {
    expect(sameCandidate(undefined, mkCandidate({ title: "A" }))).toBe(false);
    expect(sameCandidate(mkCandidate({ title: "A" }), undefined)).toBe(false);
  });
});
