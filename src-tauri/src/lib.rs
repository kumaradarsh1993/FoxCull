mod auto;
mod away;
mod beats;
mod cameras;
mod cast;
mod catalog;
mod clipboard;
mod clips;
mod color;
mod commands;
mod config;
mod develop;
mod develop_cmds;
mod developed;
mod edit_screens;
mod exif_write;
mod frame;
mod exports;
pub mod faces;
mod drives;
mod film_drops;
mod film_photos;
mod film_cuts;
mod film_sound;
mod films;
mod folders;
mod icc;
mod jobs;
mod library;
mod library_db;
mod relink;
mod removed;
mod respell;
mod log;
mod looks;
mod media;
mod moves;
mod photo;
mod photo_export;
mod place;
mod procs;
mod raw;
mod raw_decode;
mod second_screen;
mod shapes;
mod thumbs;
mod tool_windows;
mod trash_can;
mod updates;
mod video;
mod window_state;

use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use parking_lot::Mutex;
use tauri::{Emitter, Manager};

use crate::catalog::Catalog;
use crate::commands::AppState;

/// Resolve the app-data root. If a folder named `foxcull-data` sits next to the
/// executable, run **portable** — keep the catalog, cache and config there so the
/// whole app + its data can live on a USB stick / SSD. Otherwise use the OS
/// app-data dir.
fn resolve_data_root(app: &tauri::App) -> std::io::Result<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let portable = dir.join("foxcull-data");
            if portable.is_dir() {
                return Ok(portable);
            }
        }
    }
    let p = app
        .path()
        .app_data_dir()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?;
    Ok(p)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // WebView2 (Chromium) native-window-occlusion detection can decide the
    // window is hidden and STOP presenting frames entirely — the process stays
    // alive and responsive, resources stay flat, but the view is frozen until
    // relaunch. Measured on this project's Windows machine as the "stuck on
    // launch / while idle" freeze (normal handles/memory, GPU idle, dead paint).
    // Disabling the feature is the standard remedy and is safe for a
    // single-window desktop app. Must be set before the webview is created.
    #[cfg(target_os = "windows")]
    {
        const KEY: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";
        const FLAG: &str = "--disable-features=CalculateNativeWinOcclusion";
        match std::env::var(KEY) {
            Ok(v) if v.contains("CalculateNativeWinOcclusion") => {}
            Ok(v) => std::env::set_var(KEY, format!("{v} {FLAG}")),
            Err(_) => std::env::set_var(KEY, FLAG),
        }
    }

    let mut builder = tauri::Builder::default();

    // Keep a single FoxCull window per machine; focus the existing one if the
    // user launches again.
    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }));
    }

    let built = builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .setup(|app| {
            // Data root holds the catalog DB, thumbnail cache and config — in
            // app-data normally (never the user's SSD, so rating works on a
            // read-only mount), or beside the exe in portable mode.
            let data_dir = resolve_data_root(app)?;
            std::fs::create_dir_all(&data_dir)?;

            log::init(data_dir.join("foxcull.log"));
            procs::sweep_leftovers(data_dir.clone());

            // Startup catalog: honor a legacy relocated catalog if it still
            // EXISTS (used as the migration seed), else the app-data default.
            // The real per-drive library is activated on the first folder open
            // (set_library_root), which swaps the catalog/cache/recycle.
            let cfg = config::load(&data_dir);
            let default_catalog = data_dir.join("catalog.sqlite");
            let catalog_path = cfg
                .catalog_path
                .as_ref()
                .map(PathBuf::from)
                .filter(|p| p.is_file())
                .unwrap_or_else(|| default_catalog.clone());

            // Cache + recycle live beside the catalog (a `_FoxCull` library
            // folder once a drive is active; app-data before that).
            let cache_dir = commands::cache_dir_for(&catalog_path);
            std::fs::create_dir_all(&cache_dir)?;
            let lib_dir = catalog_path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| data_dir.clone());
            let recycle_dir = lib_dir.join("recycle");

            let catalog = Catalog::open(&catalog_path)
                .map_err(|e| format!("failed to open catalog: {e}"))?;
            catalog.lead();
            app.manage(catalog);

            // Serve cached thumbnails/previews to the webview via the asset
            // protocol. The library root is added later in set_library_root.
            let _ = app.asset_protocol_scope().allow_directory(&cache_dir, true);

            faces::cmds::init(app.handle(), &data_dir, video::ffmpeg_path());
            app.manage(AppState {
                root: Mutex::new(None),
                cache_dir: Mutex::new(cache_dir),
                data_root: data_dir,
                catalog_path: Mutex::new(catalog_path),
                lib_dir: Mutex::new(lib_dir),
                recycle_dir: Mutex::new(recycle_dir),
                ffmpeg: video::ffmpeg_path(),
                warm_gen: Arc::new(AtomicU64::new(0)),
                scan_gen: Arc::new(AtomicU64::new(0)),
            });

            // Chromecast backend state: the media server + active cast
            // connection are created lazily on first cast, so this just holds
            // the empty slots.
            app.manage(cast::CastState::default());

            // Keep the native title bar product-first. Exact build details live
            // in package metadata and Settings, not in the primary identity.
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_title("FoxCull");
            }
            window_state::restore(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            faces::cmds::faces_status,
            faces::cmds::faces_turn_on,
            faces::cmds::faces_set,
            faces::cmds::faces_learn,
            faces::cmds::faces_import,
            faces::cmds::faces_delete_all,
            faces::cmds::faces_people,
            faces::cmds::faces_view,
            faces::cmds::faces_in_file,
            faces::cmds::faces_questions,
            faces::cmds::faces_say,
            faces::cmds::faces_deny,
            faces::cmds::faces_unsay,
            faces::cmds::faces_not_person,
            faces::cmds::faces_name,
            faces::cmds::faces_join,
            faces::cmds::faces_cover,
            faces::cmds::faces_of,
            faces::cmds::faces_where,
            faces::cmds::faces_pictures,
            updates::update_status,
            updates::download_and_install,
            updates::install_update,
            commands::set_library_root,
            commands::merge_again,
            jobs::work_running,
            jobs::out_of_the_way,
            jobs::look_at_me,
            jobs::pause_job,
            jobs::drive_state,
            away::catalog_trouble,
            away::bring_marks_home,
            commands::list_drives,
            commands::list_tree,
            commands::set_scan_excludes,
            commands::is_system_root,
            commands::suggested_folders,
            commands::video_durations,
            commands::media_shapes,
            commands::merge_probe,
            commands::merge_videos,
            commands::disk_free,
            commands::folder_counts,
            commands::clear_folder_counts,
            commands::list_folder_media,
            commands::probe_media_info,
            commands::thumbnail,
            commands::warm_thumbnails,
            commands::cancel_warm,
            commands::loupe_src,
            commands::video_poster,
            commands::video_poster_hires,
            commands::video_filmstrip,
            commands::video_scrubstrip,
            commands::video_scrubstrip_cached,
            commands::video_filmstrip_cached,
            commands::cancel_sprite,
            commands::cancel_all_sprites,
            commands::capture_dates,
            library::media_cameras,
            library::google_sidecars,
            library::set_apart,
            library::removed_count,
            library::save_removed_list,
            commands::set_rating,
            commands::set_label,
            commands::set_flag,
            commands::set_rating_many,
            commands::set_label_many,
            commands::set_flag_many,
            commands::add_tag,
            commands::remove_tag,
            commands::list_tags,
            commands::video_proxy,
            commands::video_proxy_cached,
            commands::move_media_files,
            commands::create_folder,
            commands::catalog_scan,
            commands::list_missing,
            commands::relink_missing,
            commands::relink_folder,
            commands::forget_missing,
            commands::list_events,
            commands::create_event,
            commands::rename_event,
            commands::delete_event,
            commands::add_to_event,
            commands::remove_from_event,
            commands::set_event_cover,
            commands::get_trim,
            commands::set_trim,
            commands::clear_trim,
            develop_cmds::develop_get,
            develop_cmds::develop_set,
            develop_cmds::develop_auto,
            develop_cmds::develop_open,
            develop_cmds::develop_preview,
            develop_cmds::looks_list,
            develop_cmds::look_strip,
            develop_cmds::look_lut,
            develop_cmds::look_cube,
            photo_export::export_photos,
            photo_export::export_photos_estimate,
            commands::get_video_segments,
            commands::set_video_segments,
            commands::video_ranges,
            commands::analyze_beats,
            commands::reel_export,
            commands::video_range_strip,
            clips::export_clips,
            clips::clip_items,
            commands::edit_export,
            exports::exports_now,
            exports::export_stop,
            commands::cancel_job,
            commands::merge_status,
            commands::merge_pause,
            commands::merge_dismiss,
            tool_windows::open_tool_window,
            tool_windows::take_tool_inbox,
            tool_windows::tile_windows,
            tool_windows::show_in_library,
            tool_windows::quit_app,
            tool_windows::unsaved,
            tool_windows::stash_set,
            tool_windows::stash_get,
            clipboard::copied_files,
            film_cuts::copy_starts,
            film_sound::clip_wave,
            films::films_list,
            films::film_now,
            films::film_set_open,
            films::film_load,
            films::film_save,
            films::film_before,
            films::film_rename,
            films::film_delete,
            films::film_undelete,
            films::film_picture,
            films::film_files,
            films::film_find,
            second_screen::viewer_open,
            second_screen::viewer_close,
            second_screen::viewer_swap,
            second_screen::viewer_fullscreen,
            second_screen::viewer_check,
            commands::path_exists,
            commands::edit_snapshot,
            commands::list_rejected,
            commands::dispose_rejected,
            commands::list_trash,
            commands::restore_trash,
            commands::purge_trash,
            commands::library_info,
            commands::cache_usage,
            commands::reveal,
            commands::open_external,
            commands::folder_writable,
            commands::log_event,
            commands::read_file_range,
            commands::scrub_probe_report,
            commands::log_note,
            cast::cast_discover,
            cast::cast_start,
            cast::cast_stop,
            cast::cast_status,
            cast::cast_play,
            cast::cast_pause,
            cast::cast_seek,
            cast::cast_toggle,
            cast::cast_seek_by,
            raw::raw_embedded_probe,
        ])
        .build(tauri::generate_context!());

    let app = match built {
        Ok(app) => app,
        Err(e) => {
            eprintln!("error while running tauri application: {e}");
            return;
        }
    };
    app.run(|app, event| match event {
        // Quitting (⌘Q, the last window closing) with a merge, export or copy
        // running: ask first, in the library window. The answer comes back as
        // `quit_app`, which stops the work and removes half-written files.
        tauri::RunEvent::ExitRequested { api, code, .. } => {
            if code.is_none() && tool_windows::work_in_progress() {
                api.prevent_exit();
                ask_before_quitting(app);
            } else if code.is_none() && app.get_webview_window("main").is_some() && tool_windows::hold_for_saves() {
                api.prevent_exit();
                let _ = app.emit_to("main", "save-first", ());
            }
        }
        tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::CloseRequested { api, .. }, .. }
            if label == "main" =>
        {
            if tool_windows::work_in_progress() {
                api.prevent_close();
                ask_before_quitting(app);
            } else if tool_windows::hold_for_saves() {
                api.prevent_close();
                let _ = app.emit_to("main", "save-first", ());
            } else {
                // The library is the app: closing it closes Edit and Merge too.
                for (l, w) in app.webview_windows() {
                    if l != "main" {
                        let _ = w.close();
                    }
                }
            }
        }
        tauri::RunEvent::WindowEvent { label, event, .. } => match (label.as_str(), event) {
            ("main", tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)) => {
                if !second_screen::moved_the_library() && !edit_screens::made_room(app) {
                    window_state::note(app);
                }
            }
            // You switched to another program, perhaps to back this drive up:
            // fold the write-ahead log in now, so the catalog file on its own
            // is complete (see `Exit` below).
            ("main", tauri::WindowEvent::Focused(false)) => {
                let app = app.clone();
                std::thread::spawn(move || app.state::<Catalog>().checkpoint());
            }
            (second_screen::LABEL, tauri::WindowEvent::Destroyed) => second_screen::ended(app),
            (edit_screens::LABEL, tauri::WindowEvent::Focused(false) | tauri::WindowEvent::CloseRequested { .. }) => edit_screens::note(app),
            (edit_screens::LABEL, tauri::WindowEvent::Destroyed) => edit_screens::ended(app),
            // Back from Alt+Tab, perhaps after its screen was unplugged.
            ("main" | edit_screens::LABEL, tauri::WindowEvent::Focused(true)) => {
                if let Some(w) = app.get_webview_window(&label) {
                    edit_screens::rescue(&w);
                }
            }
            _ => {}
        },
        tauri::RunEvent::Exit => {
            // However the app ends, no ffmpeg is left writing behind it.
            procs::kill_all_and_clean();
            faces::cmds::quit();
            window_state::save(app);
            // Tauri ends the process without dropping the connection, so
            // SQLite never got its closing checkpoint: the last ~1 MB of marks
            // stayed in `catalog.sqlite-wal`, and a backup that copied only
            // `catalog.sqlite` saved an almost empty file (seen on P:).
            app.state::<Catalog>().checkpoint();
        }
        _ => {}
    });
}

fn ask_before_quitting(app: &tauri::AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.unminimize();
        let _ = main.show();
        let _ = main.set_focus();
    }
    let _ = app.emit_to("main", "confirm-quit", ());
}
