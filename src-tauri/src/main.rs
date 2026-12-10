mod commands;
mod menu;

use raw_importer_core::session::{ImportSession, SessionPaths};
use raw_importer_core::settings::{Language, ThemeMode};
use tauri::Manager;

fn main() {
    #[cfg(feature = "e2e")]
    let e2e_data = commands::e2e_data_dir().unwrap_or_else(|error| panic!("{error}"));
    #[cfg(feature = "e2e")]
    let app_data_override = e2e_data.clone();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init());
    #[cfg(all(feature = "e2e-webdriver", target_os = "macos"))]
    let builder = builder.plugin(tauri_plugin_wdio_webdriver::init());

    builder
        .setup(move |app| {
            #[cfg(feature = "e2e")]
            let data = e2e_data;
            #[cfg(not(feature = "e2e"))]
            let data = app.path().app_data_dir()?;
            let paths = SessionPaths {
                history_db: data.join("history.sqlite"),
                journal: data.join("recovery-journal.jsonl"),
            };
            ImportSession::reconcile_startup(&paths)?;
            app.manage(ImportSession::new(paths));
            // Default labels until the UI has loaded the saved language.
            let handle = app.handle().clone();
            handle.set_menu(menu::build(&handle, Language::English, ThemeMode::System)?)?;
            Ok(())
        })
        .on_menu_event(menu::handle_event)
        .invoke_handler(tauri::generate_handler![
            commands::validate_paths,
            commands::format_registry,
            commands::load_settings,
            commands::save_settings,
            commands::apply_ui,
            commands::check_for_updates,
            commands::scan,
            commands::start_import,
            commands::session_state,
            commands::pause_import,
            commands::resume_import,
            commands::cancel_session,
            commands::reset_session
        ])
        .run({
            let mut context = tauri::generate_context!();
            #[cfg(feature = "e2e")]
            {
                context.config_mut().app.app_directories_override = Some(
                    tauri::utils::config::AppDirectoriesOverride::Root(app_data_override),
                );
            }
            context
        })
        .expect("failed to run RAW Importer");
}
