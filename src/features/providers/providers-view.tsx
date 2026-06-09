import { useEffect, useState } from "react";
import { Check } from "lucide-react";

import { ErrorMessage } from "@/components/error-message";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { listProviders } from "@/lib/api";
import { useTracksStore } from "@/lib/store";
import type { ProviderInfo } from "@/lib/types";

/** 取得元画面（切替方式：同時取得はしない）。選択は永続化される。 */
export function ProvidersView() {
  const [providers, setProviders] = useState<ProviderInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const activeProvider = useTracksStore((s) => s.activeProvider);
  const setActiveProvider = useTracksStore((s) => s.setActiveProvider);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    listProviders()
      .then((list) => {
        if (cancelled) return;
        setProviders(list);
        // localStorage 由来の選択が現在の一覧に無ければ先頭（既定）へ補正する。
        // これにより不正/廃止IDでも「無選択かつ取得失敗」という食い違いを防ぐ。
        if (list.length > 0 && !list.some((p) => p.id === activeProvider)) {
          setActiveProvider(list[0].id);
        }
      })
      .catch((e) => {
        console.warn("プロバイダ一覧の取得に失敗しました:", e);
        if (!cancelled)
          setError(`取得元一覧の読み込みに失敗しました: ${String(e)}`);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
    // マウント時に一覧取得＋選択の整合補正を1回行う（activeProvider はその時点の値で判定）
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [setActiveProvider]);

  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-muted-foreground">
        メタデータの取得元を選択します（切替方式・同時取得はしません）。ファイル画面の各行の検索（オンライン取得）で使用されます。
      </p>

      {error && <ErrorMessage message={error} />}

      <div className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
        {providers.map((p) => {
          const active = p.id === activeProvider;
          return (
            <Card
              key={p.id}
              className={active ? "ring-2 ring-primary" : undefined}
            >
              <CardHeader>
                <div className="flex items-center justify-between gap-2">
                  <CardTitle className="text-base">{p.name}</CardTitle>
                  {active && (
                    <Badge>
                      <Check className="size-3" />
                      選択中
                    </Badge>
                  )}
                </div>
                <CardDescription>{p.description}</CardDescription>
              </CardHeader>
              <CardContent>
                <Button
                  variant={active ? "secondary" : "outline"}
                  className="w-full"
                  disabled={active}
                  title={active ? "既にこの取得元を使用中です" : undefined}
                  aria-label={
                    active ? `${p.name} は使用中です` : `${p.name} を取得元にする`
                  }
                  onClick={() => setActiveProvider(p.id)}
                >
                  {active ? "使用中" : "この取得元を使う"}
                </Button>
              </CardContent>
            </Card>
          );
        })}

        {providers.length === 0 && (
          <p className="text-sm text-muted-foreground">
            {loading ? "読み込み中..." : "取得元が見つかりません。"}
          </p>
        )}
      </div>
    </div>
  );
}
