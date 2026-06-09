import { defineConfig } from "vitest/config";

// フロントエンドのユニットテスト設定（純粋関数中心のため node 環境）。
export default defineConfig({
  test: {
    environment: "node",
    include: ["src/**/*.test.ts"],
  },
});
