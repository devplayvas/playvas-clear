mod cleanup_cmd;
mod commands;
mod data;
mod find_cmd;
mod health_cmd;
mod organize_cmd;
mod programs_cmd;
mod protected_cmd;
mod revert_cmd;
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
    data::record_panics();
    // Two of them could remove files at the same time, and each would take
    // the other's ledger for one that was cut off.
    let own = data::own();
    let mut claim = None;
    if let Some(dir) = &own {
        // The one that runs may be about to end, or not have a window yet.
        for _ in 0..25 {
            claim = playvas_clear_core::instance::claim(dir);
            if claim.is_some() || playvas_clear_core::window::raise(data::WINDOW_CLASS) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        match &claim {
            None => return,
            // Only then is a ledger certain to be nobody's.
            Some(claim) if claim.is_held() => {
                playvas_clear_core::history::recover(dir);
            }
            Some(_) => {}
        }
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
        data::about,
        data::error_report,
        data::error_open,
        data::export_csv,
        data::update_check,
        data::update_open,
        data::zoom_set,
        data::site_open,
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
        revert_cmd::revert_plan,
        revert_cmd::revert_run,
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
        organize_cmd::org_steps,
        organize_cmd::org_recycle_plan,
        organize_cmd::org_recycle,
        organize_cmd::org_open,
        organize_cmd::org_open_folder,
        organize_cmd::org_drag_out,
        organize_cmd::org_measure,
        organize_cmd::org_carry,
        organize_cmd::org_cancel,
        organize_cmd::org_thumb,
        programs_cmd::programs_list,
        programs_cmd::programs_uninstall,
        programs_cmd::programs_gone,
        protected_cmd::protected_list,
        protected_cmd::protected_add,
        protected_cmd::protected_remove,
        protected_cmd::protected_pick,
        protected_cmd::files_protected,
        startup_cmd::startup_list,
        startup_cmd::startup_set,
        startup_cmd::startup_undo,
        startup_cmd::startup_on_many,
        startup_cmd::startup_off_many,
        tune_cmd::tune_list,
        tune_cmd::tune_set,
        tune_cmd::tune_undo,
        tune_cmd::tune_open,
        health_cmd::tune_scan,
        health_cmd::tune_optimize,
        health_cmd::file_facts,
        health_cmd::programs_catalog,
    ]);
    #[cfg(feature = "lab")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        data::about,
        data::error_report,
        data::error_open,
        data::export_csv,
        data::update_check,
        data::update_open,
        data::zoom_set,
        data::site_open,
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
        revert_cmd::revert_plan,
        revert_cmd::revert_run,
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
        organize_cmd::org_steps,
        organize_cmd::org_recycle_plan,
        organize_cmd::org_recycle,
        organize_cmd::org_open,
        organize_cmd::org_open_folder,
        organize_cmd::org_drag_out,
        organize_cmd::org_measure,
        organize_cmd::org_carry,
        organize_cmd::org_cancel,
        organize_cmd::org_thumb,
        programs_cmd::programs_list,
        programs_cmd::programs_uninstall,
        programs_cmd::programs_gone,
        protected_cmd::protected_list,
        protected_cmd::protected_add,
        protected_cmd::protected_remove,
        protected_cmd::protected_pick,
        protected_cmd::files_protected,
        startup_cmd::startup_list,
        startup_cmd::startup_set,
        startup_cmd::startup_undo,
        startup_cmd::startup_on_many,
        startup_cmd::startup_off_many,
        tune_cmd::tune_list,
        tune_cmd::tune_set,
        tune_cmd::tune_undo,
        tune_cmd::tune_open,
        health_cmd::tune_scan,
        health_cmd::tune_optimize,
        health_cmd::file_facts,
        health_cmd::programs_catalog,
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
            if let Some(window) = tauri::Manager::get_webview_window(app, "main") {
                // Everything a tenth smaller than laid out, the self-test included.
                data::apply_zoom(&window, data::zoom());
            }
            if !hidden && let Some(window) = tauri::Manager::get_webview_window(app, "main") {
                data::restore_window(&window);
                // Again on the screen the window was put back on.
                data::apply_zoom(&window, data::zoom());
                let _ = window.show();
                let shown = window.clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { .. } = event {
                        data::save_window(&shown);
                    }
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
    drop(claim);
}
