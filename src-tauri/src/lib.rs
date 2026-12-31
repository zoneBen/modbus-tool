mod ai;
mod automation;
mod commands;
mod event;
mod frames;
mod mcp_http;
mod mcp_stdio;
mod model;
mod network;
mod scan;
mod session;
mod state;
mod tools;
mod transport;

use std::sync::Arc;

use tauri::{Emitter, Manager};

use crate::event::{AppEvent, event_bus};
use crate::model::SessionFramesEventDto;
use crate::network::NetworkManager;
use crate::scan::ScanManager;
use crate::session::SessionManager;
use crate::state::AppState;

fn forward(app: &tauri::AppHandle, event: AppEvent) {
    match event {
        AppEvent::SessionStatus(payload) => {
            let _ = app.emit("session:status", payload);
        }
        AppEvent::SessionData(payload) => {
            let _ = app.emit("session:data", payload);
        }
        AppEvent::SessionFrames { session_id, frames } => {
            let _ = app.emit(
                "session:frames",
                SessionFramesEventDto { session_id, frames },
            );
        }
        AppEvent::DebugData(payload) => {
            let _ = app.emit("debug:data", payload);
        }
        AppEvent::DebugState(payload) => {
            let _ = app.emit("debug:state", payload);
        }
        AppEvent::Alert(payload) => {
            let _ = app.emit("alert:event", payload);
        }
        AppEvent::NetworkState(payload) => {
            let _ = app.emit("network:state", payload);
        }
        AppEvent::NetworkData(payload) => {
            let _ = app.emit("network:data", payload);
        }
        AppEvent::WorkspaceUpdated(payload) => {
            let _ = app.emit("workspace:updated", payload);
        }
        AppEvent::ScanProgress(payload) => {
            let _ = app.emit("scan:progress", payload);
        }
        AppEvent::ScanResult(payload) => {
            let _ = app.emit("scan:result", payload);
        }
        AppEvent::ScanDone(payload) => {
            let _ = app.emit("scan:done", payload);
        }
        AppEvent::Tool(payload) => {
            let _ = app.emit("tool:event", payload);
        }
        AppEvent::MqttState(payload) => {
            let _ = app.emit("mqtt:state", payload);
        }
        AppEvent::MqttMessage(payload) => {
            let _ = app.emit("mqtt:message", payload);
        }
        AppEvent::SshState(payload) => {
            let _ = app.emit("ssh:state", payload);
        }
        AppEvent::SshData(payload) => {
            let _ = app.emit("ssh:data", payload);
        }
        AppEvent::SshCwd(payload) => {
            let _ = app.emit("ssh:cwd", payload);
        }
        AppEvent::SshTransfer(payload) => {
            let _ = app.emit("ssh:transfer", payload);
        }
        AppEvent::AutomationLog(payload) => {
            let _ = app.emit("automation:log", payload);
        }
        AppEvent::AutomationState(payload) => {
            let _ = app.emit("automation:state", payload);
        }
        AppEvent::AutomationDone(payload) => {
            let _ = app.emit("automation:done", payload);
        }
        AppEvent::AutomationTasksChanged(payload) => {
            let _ = app.emit("automation:tasks_changed", payload);
        }
        AppEvent::AiDelta(payload) => {
            let _ = app.emit("ai:delta", payload);
        }
        AppEvent::AiReasoning(payload) => {
            let _ = app.emit("ai:reasoning", payload);
        }
        AppEvent::AiToolCall(payload) => {
            let _ = app.emit("ai:tool_call", payload);
        }
        AppEvent::AiToolResult(payload) => {
            let _ = app.emit("ai:tool_result", payload);
        }
        AppEvent::AiDone(payload) => {
            let _ = app.emit("ai:done", payload);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();

    let bus = event_bus();
    let manager = Arc::new(SessionManager::new(bus.clone()));
    let scans = Arc::new(ScanManager::new(bus.clone()));
    let network = Arc::new(NetworkManager::new(bus.clone()));
    let tools = Arc::new(tools::ToolsManager::new(bus.clone()));
    let fileserver = Arc::new(tools::FileServerManager::new());
    let mqtt = Arc::new(tools::MqttManager::new(bus.clone()));
    let ssh = Arc::new(tools::SshSessionManager::new(bus.clone()));
    let database = Arc::new(tools::DatabaseManager::new());
    let setup_bus = bus.clone();
    let state_manager = manager.clone();
    let state_scans = scans.clone();
    let state_network = network.clone();
    let state_tools = tools.clone();
    let state_fileserver = fileserver.clone();
    let state_mqtt = mqtt.clone();
    let state_ssh = ssh.clone();
    let state_database = database.clone();
    let shutdown_manager = manager.clone();
    let shutdown_network = network.clone();
    let shutdown_scans = scans.clone();
    let shutdown_tools = tools.clone();
    let shutdown_fileserver = fileserver.clone();
    let shutdown_mqtt = mqtt.clone();
    let shutdown_ssh = ssh.clone();
    let shutdown_database = database.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppState {
            manager: state_manager,
            scans: state_scans,
            network: state_network,
            tools: state_tools,
            fileserver: state_fileserver,
            mqtt: state_mqtt,
            ssh: state_ssh,
            database: state_database,
        })
        .on_window_event(move |window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                let automation = window
                    .app_handle()
                    .try_state::<Arc<automation::AutomationManager>>()
                    .map(|state| state.inner().clone());
                let ai = window
                    .app_handle()
                    .try_state::<Arc<ai::AiManager>>()
                    .map(|state| state.inner().clone());
                let manager = shutdown_manager.clone();
                let network = shutdown_network.clone();
                let scans = shutdown_scans.clone();
                let tools = shutdown_tools.clone();
                let fileserver = shutdown_fileserver.clone();
                let mqtt = shutdown_mqtt.clone();
                let ssh = shutdown_ssh.clone();
                let database = shutdown_database.clone();
                tauri::async_runtime::spawn(async move {
                    network.stop_all().await;
                    manager.shutdown_all().await;
                    scans.shutdown_all();
                    tools.shutdown();
                    mqtt.stop_all().await;
                    ssh.stop_all().await;
                    database.disconnect_all().await;
                    fileserver.shutdown().await;
                    if let Some(automation) = automation {
                        automation.stop_all();
                    }
                    if let Some(ai) = ai {
                        ai.stop_all();
                        ai.stop_mcp_http().await;
                    }
                });
            }
        })
        .setup(move |app| {
            let app_data_dir = app
                .path()
                .app_data_dir()
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            let automation_manager = Arc::new(
                automation::AutomationManager::new(&app_data_dir, setup_bus.clone())
                    .map_err(|error| std::io::Error::other(error.detail))?,
            );
            app.manage(automation_manager.clone());
            let state = app.state::<AppState>();
            let ai_store = ai::open_store(&app_data_dir).map_err(std::io::Error::other)?;
            let ai_runtime = ai::runtime::AiRuntime {
                sessions: state.manager.clone(),
                scans: state.scans.clone(),
                network: state.network.clone(),
                tools: state.tools.clone(),
                fileserver: state.fileserver.clone(),
                mqtt: state.mqtt.clone(),
                ssh: state.ssh.clone(),
                database: state.database.clone(),
                automation: automation_manager.clone(),
                bus: setup_bus.clone(),
                app_data_dir: app_data_dir.clone(),
                store: ai_store,
            };
            let ai_manager = Arc::new(ai::AiManager::new(ai_runtime));
            app.manage(ai_manager.clone());
            tauri::async_runtime::spawn(async move {
                ai_manager.sync_mcp_http().await;
            });
            let handle = app.handle().clone();
            let mut receiver = setup_bus.subscribe();
            tauri::async_runtime::spawn(async move {
                loop {
                    match receiver.recv().await {
                        Ok(event) => forward(&handle, event),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                            tracing::warn!(skipped, "event bus lagged");
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::save_text_file,
            commands::read_text_file,
            commands::save_base64_file,
            commands::read_file_base64,
            commands::write_file_base64,
            commands::workspace_get,
            commands::list_serial_ports,
            commands::session_create,
            commands::session_set_polling,
            commands::definition_read_once,
            commands::definition_set_enabled,
            commands::definition_create,
            commands::definition_update,
            commands::definition_delete,
            commands::write_register,
            commands::write_custom,
            commands::debug_start,
            commands::debug_stop,
            commands::debug_send,
            commands::session_connect,
            commands::session_disconnect,
            commands::session_update,
            commands::session_delete,
            commands::slave_write_value,
            commands::network_start,
            commands::network_stop,
            commands::network_send,
            commands::scan_slave_ids,
            commands::scan_addresses,
            commands::scan_baud_rates,
            commands::scan_network,
            commands::scan_cancel,
            tools::commands::tool_dns_query,
            tools::commands::tool_telnet_test,
            tools::commands::tool_http_request,
            tools::commands::tool_ping_start,
            tools::commands::tool_latency_start,
            tools::commands::tool_traceroute_start,
            tools::commands::tool_task_cancel,
            tools::commands::tool_arp_capabilities,
            tools::commands::tool_arp_scan,
            tools::commands::tool_hash_start,
            tools::commands::tool_search_start,
            tools::commands::tool_fileserver_start,
            tools::commands::tool_fileserver_stop,
            tools::commands::tool_fileserver_status,
            tools::commands::tool_mqtt_start,
            tools::commands::tool_mqtt_stop,
            tools::commands::tool_mqtt_publish,
            tools::commands::tool_mqtt_subscribe,
            tools::commands::tool_mqtt_unsubscribe,
            tools::commands::tool_public_ip,
            tools::commands::tool_ssh_execute,
            tools::commands::tool_lan_discovery,
            tools::commands::tool_speedtest_run,
            tools::commands::tool_ssl_cert,
            tools::commands::tool_snmp_query,
            tools::commands::tool_text_convert,
            tools::commands::tool_fs_list,
            tools::commands::tool_fs_rename,
            tools::commands::tool_port_list,
            tools::commands::tool_ssh_connect,
            tools::commands::tool_ssh_list,
            tools::commands::tool_ssh_write,
            tools::commands::tool_ssh_resize,
            tools::commands::tool_ssh_disconnect,
            tools::commands::tool_ssh_sftp_list,
            tools::commands::tool_ssh_sftp_mkdir,
            tools::commands::tool_ssh_sftp_remove,
            tools::commands::tool_ssh_sftp_rename,
            tools::commands::tool_ssh_sftp_read_file,
            tools::commands::tool_ssh_sftp_write_file,
            tools::commands::tool_ssh_upload,
            tools::commands::tool_ssh_download,
            tools::commands::tool_ssh_set_cwd_tracking,
            tools::commands::tool_ssh_read_output,
            tools::commands::tool_ssh_mcp_tools,
            tools::commands::tool_ssh_mcp_call,
            tools::commands::tool_db_connect,
            tools::commands::tool_db_list,
            tools::commands::tool_db_disconnect,
            tools::commands::tool_db_databases,
            tools::commands::tool_db_tables,
            tools::commands::tool_db_query,
            tools::commands::tool_db_table_data,
            tools::commands::tool_db_table_meta,
            tools::commands::tool_db_update_row,
            tools::commands::tool_db_insert_row,
            tools::commands::tool_db_delete_row,
            tools::commands::tool_db_create_database,
            tools::commands::tool_db_compare_structure,
            tools::commands::tool_db_compare_data,
            tools::commands::tool_db_export_sql,
            tools::commands::tool_db_import_sql,
            tools::commands::secret_save,
            tools::commands::secret_load,
            tools::commands::secret_delete,
            tools::commands::tool_md_pdf_preview,
            tools::commands::tool_md_pdf,
            tools::commands::tool_screenshot_capture,
            tools::commands::tool_screenshot_copy,
            tools::commands::tool_diff_compare,
            tools::commands::tool_diff_create_patch,
            tools::commands::tool_diff_apply_patch,
            automation::commands::automation_tasks_list,
            automation::commands::automation_task_download,
            automation::commands::automation_task_delete_local,
            automation::commands::automation_task_import_zip,
            automation::commands::automation_task_export_zip,
            automation::commands::automation_task_validate,
            automation::commands::automation_task_load_source,
            automation::commands::automation_task_save,
            automation::commands::automation_task_package_text,
            automation::commands::automation_announcements,
            automation::commands::automation_projects_list,
            automation::commands::automation_project_create,
            automation::commands::automation_project_update,
            automation::commands::automation_project_delete,
            automation::commands::automation_history_list,
            automation::commands::automation_history_detail,
            automation::commands::automation_history_delete,
            automation::commands::automation_history_host_logs,
            automation::commands::automation_history_export_package,
            automation::commands::automation_host_audit,
            automation::commands::automation_history_retry_upload,
            automation::commands::automation_run,
            automation::commands::automation_stop,
            automation::commands::automation_runs_list,
            ai::ai_config_get,
            ai::ai_config_save,
            ai::ai_inventory_sync,
            ai::ai_ollama_models,
            ai::ai_ollama_pull_model,
            ai::ai_mcp_http_status,
            ai::ai_test_connection,
            ai::ai_chat_send,
            ai::ai_chat_stop,
            ai::ai_chat_steer,
            ai::ai_approval_respond,
            ai::ai_conversations_list,
            ai::ai_conversation_get,
            ai::ai_conversation_delete,
            ai::ai_conversation_compact,
            ai::ai_audit_list,
            ai::ai_reports_list,
            ai::ai_report_get,
            ai::ai_report_delete,
            ai::ai_diagnostics_list,
            ai::ai_diagnostics_clear,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Run the SSH MCP server over stdio instead of launching the GUI.
pub fn run_mcp_stdio() -> Result<(), String> {
    mcp_stdio::run()
}
