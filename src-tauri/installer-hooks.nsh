; TagMusic NSIS インストーラフック
;
; インストール後にダウンロードした ffmpeg / fpcalc / Whisper モデル等は
; インストール先の data\ 配下に保存される。NSIS の標準アンインストールでは
; インストール時に追跡したファイルしか消えないため、ここで data\ を再帰削除して
; 完全にクリーンアップする。
!macro NSIS_HOOK_PREUNINSTALL
  ; ダウンロードした ffmpeg / fpcalc / Whisper 本体・モデル（インストーラの追跡対象外）を削除する。
  ; ただし更新インストール（$UpdateMode=1: 旧版を一旦アンインストールしてから新版を入れる）では
  ; 削除せず温存し、更新のたびに数百MB を再ダウンロードさせない。真のアンインストール時のみ消す。
  ; （$UpdateMode と LogicLib は Tauri の NSIS テンプレートが宣言・include 済み）
  ${If} $UpdateMode <> 1
    RMDir /r "$INSTDIR\data"
    ; WebView2 のユーザーデータ（EBWebView: キャッシュと localStorage に保存した
    ; AcoustID API キー・テーマ・モデル選択等の設定）は実行時に
    ; %LOCALAPPDATA%\<identifier> へ自動生成され、インストーラの追跡対象外のため
    ; 標準アンインストールでは残る。真のアンインストール時のみ削除して完全に消す。
    ; 更新インストール（$UpdateMode=1）では設定を温存するため残す。
    RMDir /r "$LOCALAPPDATA\com.tagmusic.desktop"
  ${EndIf}
  ; WebView2 未導入環境で作られる redist ブートストラッパの残骸は更新後も不要なので常に除去し
  ; $INSTDIR を空にする（Tauri は install/uninstall 後にこれを掃除しない。tauri-apps/tauri#7409）
  RMDir /r "$INSTDIR\redist"
!macroend
