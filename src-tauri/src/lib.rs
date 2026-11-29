mod cleanup_cmd;
mod commands;
mod find_cmd;
mod organize_cmd;
mod programs_cmd;
mod startup_cmd;
mod tune_cmd;
#[cfg(feature = "lab")]
mod lab;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Started to make changes with administrator rights: no window.
    if let Some(code) = startup_cmd::acted_as_helper() {
        std::process::exit(code);
    }
    #[cfg(feature = "lab")]
    if lab::acted_as_uninstaller() {
        return;
    }
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(commands::AppState::default())
        .manage(cleanup_cmd::CleanupState::default())
        .manage(find_cmd::FindState::default())
        .manage(organize_cmd::OrganizeState::default())
        .manage(startup_cmd::StartupState::default())
        .manage(programs_cmd::ProgramsState::default())
        .manage(tune_cmd::TuneState::default());
    #[cfg(not(feature = "lab"))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        commands::drives,
        commands::scan_start,
        commands::scan_cancel,
        commands::results,
        commands::overview,
        commands::cleanable,
        commands::treemap,
        commands::children,
        commands::node,
        cleanup_cmd::cleanup_scan,
        cleanup_cmd::cleanup_files,
        cleanup_cmd::cleanup_run,
        cleanup_cmd::cleanup_cancel,
        cleanup_cmd::history,
        find_cmd::large_files,
        find_cmd::dupes_start,
        find_cmd::dupes_cancel,
        find_cmd::dupes_result,
        find_cmd::files_remove,
        find_cmd::dupes_remove,
        organize_cmd::org_places,
        organize_cmd::org_list,
        organize_cmd::org_move,
        organize_cmd::org_rename,
        organize_cmd::org_new_folder,
        organize_cmd::org_undo,
        organize_cmd::org_summary,
        organize_cmd::org_open,
        programs_cmd::programs_list,
        programs_cmd::programs_uninstall,
        programs_cmd::programs_gone,
        startup_cmd::startup_list,
        startup_cmd::startup_set,
        startup_cmd::startup_undo,
        tune_cmd::tune_list,
        tune_cmd::tune_set,
        tune_cmd::tune_undo,
        tune_cmd::tune_open,
    ]);
    #[cfg(feature = "lab")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        commands::drives,
        commands::scan_start,
        commands::scan_cancel,
        commands::results,
        commands::overview,
        commands::cleanable,
        commands::treemap,
        commands::children,
        commands::node,
        cleanup_cmd::cleanup_scan,
        cleanup_cmd::cleanup_files,
        cleanup_cmd::cleanup_run,
        cleanup_cmd::cleanup_cancel,
        cleanup_cmd::history,
        find_cmd::large_files,
        find_cmd::dupes_start,
        find_cmd::dupes_cancel,
        find_cmd::dupes_result,
        find_cmd::files_remove,
        find_cmd::dupes_remove,
        organize_cmd::org_places,
        organize_cmd::org_list,
        organize_cmd::org_move,
        organize_cmd::org_rename,
        organize_cmd::org_new_folder,
        organize_cmd::org_undo,
        organize_cmd::org_summary,
        organize_cmd::org_open,
        programs_cmd::programs_list,
        programs_cmd::programs_uninstall,
        programs_cmd::programs_gone,
        startup_cmd::startup_list,
        startup_cmd::startup_set,
        startup_cmd::startup_undo,
        tune_cmd::tune_list,
        tune_cmd::tune_set,
        tune_cmd::tune_undo,
        tune_cmd::tune_open,
        lab::lab_drag_out,
        lab::selftest_config,
        lab::selftest_done,
        lab::selftest_ui,
        lab::selftest_clean,
        lab::selftest_sandbox,
        lab::lab_restore,
        lab::lab_startup_seed,
        lab::lab_startup_clear,
        lab::lab_programs_seed,
        lab::lab_programs_change,
        lab::lab_programs_clear,
        lab::selftest_beat,
    ]);
    builder
        .setup(|app| {
            // The window is created hidden and shown here, so that the
            // automated self-test of laboratory builds can run without ever
            // appearing on screen.
            #[cfg(feature = "lab")]
            let hidden = lab::start_selftest_watchdog();
            #[cfg(not(feature = "lab"))]
            let hidden = false;
            if !hidden && let Some(window) = tauri::Manager::get_webview_window(app, "main") {
                let _ = window.show();
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
