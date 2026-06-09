import { useEffect, useState } from "react";

import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { getAppInfo, getSupportedFormats } from "@/lib/api";
import { useTracksStore } from "@/lib/store";
import type { AppInfo, FormatInfo, TagSupport } from "@/lib/types";

import { FfmpegCard } from "./ffmpeg-card";
import { FingerprintCard } from "./fingerprint-card";
import { WhisperCard } from "./whisper-card";

/** 対応レベルの記号表示。 */
const SUPPORT_LABEL: Record<TagSupport, string> = {
  full: "◎",
  partial: "△",
  unsupported: "×",
};

/** 設定画面。書き込みモード・対応フォーマット表・アプリ情報。 */
export function SettingsView() {
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);
  const [formats, setFormats] = useState<FormatInfo[]>([]);
  const createBackup = useTracksStore((s) => s.createBackup);
  const setCreateBackup = useTracksStore((s) => s.setCreateBackup);

  useEffect(() => {
    // アンマウント後の setState を防ぐためのキャンセルフラグ
    let cancelled = false;
    // Tauri 実行時のみ成功する（ブラウザの vite dev では失敗する）
    getAppInfo()
      .then((info) => {
        if (!cancelled) setAppInfo(info);
      })
      .catch((e) =>
        console.warn(
          "アプリ情報の取得に失敗しました（Tauri 外での実行時は想定内）:",
          e,
        ),
      );
    getSupportedFormats()
      .then((list) => {
        if (!cancelled) setFormats(list);
      })
      .catch((e) =>
        console.warn("対応フォーマット一覧の取得に失敗しました:", e),
      );
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <div className="flex max-w-3xl flex-col gap-6">
      <Card>
        <CardHeader>
          <CardTitle className="text-base">書き込み設定</CardTitle>
          <CardDescription>
            取得候補は既存値と異なれば一覧で差分（橙）表示されます。書き込むかは「選択曲を書き込む」「変更を取消」で選べます。
          </CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <div className="flex items-center gap-4">
            <Label htmlFor="backup" className="w-40">
              バックアップ
            </Label>
            <div className="flex items-center gap-2">
              <Switch
                id="backup"
                checked={createBackup}
                onCheckedChange={setCreateBackup}
              />
              <span className="text-sm text-muted-foreground">
                書き込み前に .bak を作成する
              </span>
            </div>
          </div>
        </CardContent>
      </Card>

      <FfmpegCard />

      <FingerprintCard />

      <WhisperCard />

      <Card>
        <CardHeader>
          <CardTitle className="text-base">対応フォーマット</CardTitle>
          <CardDescription>
            ◎ = 対応 / △ = 限定対応 / × = 非対応（バックエンドの定義に基づく）
          </CardDescription>
        </CardHeader>
        <CardContent>
          <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead>
                <tr className="text-left text-muted-foreground">
                  <th className="py-1 pr-4 font-medium">形式</th>
                  <th className="py-1 pr-4 font-medium">エンジン</th>
                  <th className="py-1 pr-4 font-medium">メタデータ</th>
                  <th className="py-1 pr-4 font-medium">アートワーク</th>
                  <th className="py-1 pr-4 font-medium">歌詞(非同期)</th>
                  <th className="py-1 pr-4 font-medium">歌詞(同期)</th>
                </tr>
              </thead>
              <tbody>
                {formats.map((f) => (
                  <tr key={f.id} className="border-t">
                    <td className="py-1 pr-4 font-medium">{f.label}</td>
                    <td className="py-1 pr-4 text-muted-foreground">
                      {f.engine}
                    </td>
                    <td className="py-1 pr-4">
                      {SUPPORT_LABEL[f.capabilities.metadata]}
                    </td>
                    <td className="py-1 pr-4">
                      {SUPPORT_LABEL[f.capabilities.artwork]}
                    </td>
                    <td className="py-1 pr-4">
                      {SUPPORT_LABEL[f.capabilities.unsynced_lyrics]}
                    </td>
                    <td className="py-1 pr-4">
                      {SUPPORT_LABEL[f.capabilities.synced_lyrics]}
                    </td>
                  </tr>
                ))}
                {formats.length === 0 && (
                  <tr>
                    <td colSpan={6} className="py-3 text-muted-foreground">
                      （Tauri 実行時に表示されます）
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">アプリ情報</CardTitle>
        </CardHeader>
        <CardContent className="text-sm text-muted-foreground">
          <p>{appInfo ? `${appInfo.name} v${appInfo.version}` : "TagMusic"}</p>
        </CardContent>
      </Card>
    </div>
  );
}
