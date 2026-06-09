import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import path from "node:path";
import { fileURLToPath } from "node:url";

// ESM では __dirname が存在しないため import.meta.url から解決する
const projectRoot = path.dirname(fileURLToPath(import.meta.url));

const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(async () => ({
  plugins: [react(), tailwindcss()],

  // shadcn/ui の `@/` エイリアス
  resolve: {
    alias: {
      "@": path.resolve(projectRoot, "./src"),
    },
  },

  // 以下は Tauri 開発向け設定（`tauri dev` / `tauri build` 時のみ有効）
  //
  // 1. Vite が Rust のエラー表示を隠さないようにする
  clearScreen: false,
  // 2. Tauri は固定ポートを期待する。空いていなければ失敗させる
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. src-tauri は Vite の監視対象から除外する
      ignored: ["**/src-tauri/**"],
    },
  },
}));
