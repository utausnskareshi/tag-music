import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";

/**
 * Tailwind のクラス名を安全に結合するユーティリティ。
 * clsx で条件付き結合し、tailwind-merge で競合するユーティリティを解決する。
 */
export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}
