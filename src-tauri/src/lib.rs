mod ai;
mod backup;
mod characters;
mod commands;
mod config;
mod db;
mod delta;
mod media;
mod models;
mod runs;
mod services;
mod state;
mod status;
mod store;
mod version;

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{Emitter, Manager};

/// Coordinates the async quit handshake with the frontend so pending editor
/// changes can be flushed before the process exits.
#[derive(Default)]
struct QuitState {
    /// Set once the frontend has flushed and called `quit_app`.
    allowed: AtomicBool,
    /// Set on the first quit request; a second request while the frontend is
    /// still saving is allowed through so the user can never get stuck.
    requested: AtomicBool,
}

#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    app.state::<QuitState>()
        .allowed
        .store(true, Ordering::SeqCst);
    app.exit(0);
}

#[tauri::command]
fn cancel_quit(app: tauri::AppHandle) {
    app.state::<QuitState>()
        .requested
        .store(false, Ordering::SeqCst);
}

/// Returns true when the exit/close should be prevented so the frontend can
/// flush pending edits first.
fn should_prevent_quit(app: &tauri::AppHandle) -> bool {
    let state = app.state::<QuitState>();
    if state.allowed.load(Ordering::SeqCst) {
        return false;
    }
    if state.requested.swap(true, Ordering::SeqCst) {
        // Second request while saving: let it through so the user is not stuck.
        return false;
    }
    if app.emit("quit-requested", ()).is_err() {
        state.requested.store(false, Ordering::SeqCst);
        return false;
    }
    true
}

fn media_response(state: &state::AppState, uri_path: &str) -> tauri::http::Response<Vec<u8>> {
    use tauri::http::{Response, StatusCode, header};
    let id: i64 = uri_path
        .trim_start_matches('/')
        .split('/')
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let conn = state.db.lock().unwrap();
    let media = commands::media::load_media(&conn, id).ok().flatten();
    drop(conn);
    let Some(media) = media else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(b"not found".to_vec())
            .unwrap();
    };
    match std::fs::read(media::media_path(&state.paths.media_dir, &media.filename)) {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, media.content_type)
            .header(
                header::CACHE_CONTROL,
                "private, max-age=31536000, immutable",
            )
            .body(bytes)
            .unwrap(),
        Err(_) => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(b"not found".to_vec())
            .unwrap(),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(QuitState::default())
        .on_window_event(|window, event| {
            let tauri::WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            if should_prevent_quit(window.app_handle()) {
                api.prevent_close();
            }
        })
        .register_uri_scheme_protocol("writer-media", |ctx, request| {
            let state = ctx.app_handle().state::<state::AppState>();
            media_response(&state, request.uri().path())
        })
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let paths =
                config::Paths::resolve(data_dir).map_err(Box::<dyn std::error::Error>::from)?;
            let settings = config::load_settings(&paths.config_path);
            let mut conn = db::open(&paths.db_path, &paths.media_dir)
                .map_err(|err| Box::<dyn std::error::Error>::from(err.to_string()))?;
            if let Err(err) = services::media::collect_garbage(&mut conn, &paths.media_dir) {
                eprintln!("media cleanup skipped: {err}");
            }
            let runs = runs::RunRegistry::new(app.handle().clone());
            app.manage(state::AppState::new(conn, settings, paths, runs));
            #[cfg(target_os = "macos")]
            setup_about_menu(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::stories::get_home,
            commands::stories::create_story,
            commands::stories::rename_story,
            commands::stories::trash_story,
            commands::stories::restore_story,
            commands::stories::delete_story_forever,
            commands::stories::empty_story_trash,
            commands::scenes::get_story_editor,
            commands::scenes::get_scene,
            commands::scenes::create_scene,
            commands::scenes::reorder_scenes,
            commands::scenes::save_scene,
            commands::scenes::save_scenes,
            commands::scenes::trash_scene,
            commands::scenes::restore_scene,
            commands::scenes::delete_scene_forever,
            commands::scenes::empty_trash,
            commands::media::upload_scene_image,
            commands::media::upload_scene_image_data,
            commands::snapshots::list_snapshots,
            commands::snapshots::create_snapshot,
            commands::snapshots::restore_snapshot,
            commands::snapshots::delete_snapshot,
            commands::settings::get_bootstrap,
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::settings::reveal_data_folder,
            commands::data::export_data,
            commands::data::import_data,
            commands::ai::get_characters_page,
            commands::ai::get_plot_page,
            commands::ai::get_whatsnext_page,
            commands::ai::start_characters_run,
            commands::ai::start_plot_run,
            commands::ai::start_whatsnext_run,
            commands::ai::get_run,
            commands::chat::get_chat_page,
            commands::chat::get_chat_transcript,
            commands::chat::create_chat,
            commands::chat::delete_chat,
            commands::chat::send_chat_message,
            commands::chat::edit_chat_message,
            quit_app,
            cancel_quit,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        let tauri::RunEvent::ExitRequested { api, .. } = event else {
            return;
        };
        if should_prevent_quit(app_handle) {
            api.prevent_exit();
        }
    });
}

#[cfg(target_os = "macos")]
fn setup_about_menu(app: &tauri::AppHandle) -> tauri::Result<()> {
    use tauri::menu::{AboutMetadata, Menu, MenuItemKind, PredefinedMenuItem};

    let menu = Menu::default(app)?;
    // Replace the default About entry so it reports the build's version and git SHA.
    if let Some(MenuItemKind::Submenu(app_menu)) = menu.items()?.into_iter().next() {
        app_menu.remove_at(0)?;
        let about = PredefinedMenuItem::about(
            app,
            Some("About Writer"),
            Some(AboutMetadata {
                name: Some("Writer".into()),
                version: Some(version::VERSION.into()),
                short_version: version::git_sha().map(str::to_string),
                copyright: Some(version::copyright()),
                ..Default::default()
            }),
        )?;
        app_menu.insert(&about, 0)?;
    }
    app.set_menu(menu)?;
    Ok(())
}
