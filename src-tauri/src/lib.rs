//! TagMusic バックエンドのエントリポイント。
//!
//! フロントエンド（React）からは Tauri コマンド経由で各機能を呼び出す。
//! 機能はフェーズごとにモジュールへ分割している。

mod commands;
mod ffmpeg;
mod fingerprint;
mod lyrics;
mod metadata;
mod providers;
mod whisper;

/// アプリケーションを起動する。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::supported_formats,
            commands::read_tracks_metadata,
            commands::resolve_audio_files,
            commands::get_artwork_data_url,
            commands::ffmpeg_status,
            commands::download_ffmpeg,
            commands::list_providers,
            commands::search_metadata,
            commands::write_tracks,
            commands::clear_track_fields,
            commands::set_track_artwork,
            commands::remove_track_artwork,
            commands::fetch_lyrics,
            commands::read_embedded_lyrics,
            commands::write_lyrics,
            commands::fpcalc_status,
            commands::download_fpcalc,
            commands::identify_track,
            commands::whisper_status,
            commands::download_whisper_binary,
            commands::download_whisper_model,
            commands::generate_synced_lyrics,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
