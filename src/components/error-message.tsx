import { AlertCircle } from "lucide-react";

import { cn } from "@/lib/utils";

/**
 * エラーメッセージの共通表示。全画面で統一した見た目（赤の枠付き＋アイコン）にする。
 * 「赤＝エラー」の色ルールに沿う。
 */
export function ErrorMessage({
  message,
  className,
}: {
  message: string;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "flex items-start gap-2 rounded-md border border-destructive/30 bg-destructive/10 px-2 py-1.5 text-xs text-destructive",
        className,
      )}
    >
      <AlertCircle className="mt-px size-4 shrink-0" />
      <span className="break-all">{message}</span>
    </div>
  );
}
