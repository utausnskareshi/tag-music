import { Fingerprint, Music2, Search } from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import type { TrackMetadata } from "@/lib/types";

import { FingerprintPanel } from "./fingerprint-panel";
import { LyricsPanel } from "./lyrics-panel";
import { MetadataSearch } from "./metadata-search";

/**
 * 行内のアクション（オンライン検索・音響指紋・歌詞）をポップオーバーで提供する。
 * データはセルに表示し、これら“操作”だけをここに集約する（詳細画面は廃止）。
 */
export function TrackActions({ track }: { track: TrackMetadata }) {
  return (
    <div className="flex items-center justify-center gap-0.5">
      <Popover>
        <PopoverTrigger asChild>
          <Button variant="ghost" size="icon-sm" aria-label="オンライン検索">
            <Search className="size-4" />
          </Button>
        </PopoverTrigger>
        <PopoverContent align="end" className="max-h-[80vh] w-96 overflow-y-auto">
          <h3 className="mb-2 text-sm font-medium">オンライン取得</h3>
          <MetadataSearch track={track} />
        </PopoverContent>
      </Popover>

      <Popover>
        <PopoverTrigger asChild>
          <Button variant="ghost" size="icon-sm" aria-label="音響指紋で特定">
            <Fingerprint className="size-4" />
          </Button>
        </PopoverTrigger>
        <PopoverContent align="end" className="max-h-[80vh] w-80 overflow-y-auto">
          <h3 className="mb-2 text-sm font-medium">音響指紋で特定（AcoustID）</h3>
          <FingerprintPanel track={track} />
        </PopoverContent>
      </Popover>

      <Popover>
        <PopoverTrigger asChild>
          <Button variant="ghost" size="icon-sm" aria-label="歌詞">
            <Music2 className="size-4" />
          </Button>
        </PopoverTrigger>
        <PopoverContent align="end" className="max-h-[80vh] w-96 overflow-y-auto">
          <h3 className="mb-2 text-sm font-medium">歌詞（LRCLIB / Whisper）</h3>
          <LyricsPanel track={track} />
        </PopoverContent>
      </Popover>
    </div>
  );
}
