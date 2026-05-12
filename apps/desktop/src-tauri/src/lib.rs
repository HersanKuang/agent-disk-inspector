mod commands;
mod state;

use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_app_overview,
            commands::start_scan,
            commands::cancel_scan,
            commands::get_scan_status,
            commands::get_scan_report,
            commands::plan_cleanup,
            commands::execute_cleanup,
            commands::get_cleanup_history,
            commands::get_scan_trends,
            commands::reveal_scan_node,
            commands::reveal_retained_node,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Agent Disk Inspector");
}
