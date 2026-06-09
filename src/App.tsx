import { useEffect, useState } from "react";
import { Disc3 } from "lucide-react";

import { ModeToggle } from "@/components/mode-toggle";
import { Button } from "@/components/ui/button";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Separator } from "@/components/ui/separator";
import { FilesView } from "@/features/files/files-view";
import { HelpView } from "@/features/help/help-view";
import { ProvidersView } from "@/features/providers/providers-view";
import { SettingsView } from "@/features/settings/settings-view";
import { getAppInfo } from "@/lib/api";
import { NAV_ITEMS, type NavKey } from "@/lib/nav";
import { cn } from "@/lib/utils";

function App() {
  const [active, setActive] = useState<NavKey>("files");
  const [version, setVersion] = useState("");

  const activeItem = NAV_ITEMS.find((item) => item.key === active)!;

  useEffect(() => {
    // アンマウント後の setState を防ぐためのキャンセルフラグ（StrictMode 二重実行対策も兼ねる）
    let cancelled = false;
    getAppInfo()
      .then((info) => {
        if (!cancelled) setVersion(info.version);
      })
      .catch((e) =>
        console.warn(
          "アプリ情報の取得に失敗しました（Tauri 外での実行時は想定内）:",
          e,
        ),
      );
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-background text-foreground">
      {/* 左サイドバー */}
      <aside className="flex w-60 flex-col border-r bg-sidebar text-sidebar-foreground">
        <div className="flex h-14 items-center gap-2 px-4">
          <Disc3 className="size-6 text-primary" />
          <span className="text-lg font-semibold tracking-tight">TagMusic</span>
        </div>
        <Separator />
        <ScrollArea className="flex-1 px-2 py-3">
          <nav className="flex flex-col gap-1">
            {NAV_ITEMS.map((item) => {
              const Icon = item.icon;
              const selected = item.key === active;
              return (
                <Button
                  key={item.key}
                  variant={selected ? "secondary" : "ghost"}
                  className={cn("h-10 justify-start gap-3", selected && "font-medium")}
                  aria-current={selected ? "page" : undefined}
                  onClick={() => setActive(item.key)}
                >
                  <Icon className="size-4" />
                  {item.label}
                </Button>
              );
            })}
          </nav>
        </ScrollArea>
        <div className="px-4 py-3 text-xs text-muted-foreground">
          TagMusic{version ? ` v${version}` : ""}
        </div>
      </aside>

      {/* メイン領域 */}
      <div className="flex flex-1 flex-col overflow-hidden">
        <header className="flex h-14 items-center justify-between border-b px-6">
          <div>
            <h1 className="text-base font-semibold leading-none">
              {activeItem.label}
            </h1>
            <p className="mt-1 text-xs text-muted-foreground">
              {activeItem.description}
            </p>
          </div>
          <ModeToggle />
        </header>
        <main className="flex-1 overflow-auto p-6">
          {active === "files" && <FilesView />}
          {active === "providers" && <ProvidersView />}
          {active === "settings" && <SettingsView />}
          {active === "help" && <HelpView />}
        </main>
      </div>
    </div>
  );
}

export default App;
