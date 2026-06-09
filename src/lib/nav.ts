import {
  Database,
  HelpCircle,
  Music,
  Settings,
  type LucideIcon,
} from "lucide-react";

/** 画面の識別キー。 */
export type NavKey = "files" | "providers" | "settings" | "help";

/** サイドバーのナビゲーション項目の型。 */
export interface NavItem {
  key: NavKey;
  label: string;
  description: string;
  icon: LucideIcon;
}

/** サイドバーのナビゲーション項目。 */
export const NAV_ITEMS: NavItem[] = [
  {
    key: "files",
    label: "ファイル",
    description: "音楽ファイルの読み込みとタグ編集",
    icon: Music,
  },
  {
    key: "providers",
    label: "取得元",
    description: "メタデータ取得プロバイダの選択（切替方式）",
    icon: Database,
  },
  {
    key: "settings",
    label: "設定",
    description: "バックアップ・外部ツール・対応状況",
    icon: Settings,
  },
  {
    key: "help",
    label: "ヘルプ",
    description: "使い方・トラブル対応・注意事項",
    icon: HelpCircle,
  },
];
