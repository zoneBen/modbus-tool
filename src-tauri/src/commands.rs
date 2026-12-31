//! Tauri command boundary.

use serde::Serialize;
use tauri::State;

use crate::model::{
    AddressScanInput, BaudScanInput, CustomWriteInput, DefinitionDto, DefinitionInput,
    NetworkScanInput, NetworkStartInput, NetworkStateDto, NewSessionInput, RawSendInput,
    SerialPortInfoDto, SessionDto, SlaveIdScanInput, SlaveValueInput, UpdateSessionInput,
    WorkspaceSnapshotDto,
};
use crate::state::AppState;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub protocol: String,
    pub function_codes: Vec<u8>,
}

#[tauri::command]
pub fn save_text_file(path: String, contents: String) -> Result<(), String> {
    std::fs::write(&path, contents).map_err(|error| format!("写入文件失败：{error}"))
}

#[tauri::command]
pub fn read_text_file(path: String) -> Result<String, String> {
    std::fs::read_to_string(&path).map_err(|error| format!("读取文件失败：{error}"))
}

#[tauri::command]
pub fn save_base64_file(path: String, data: String) -> Result<(), String> {
    use base64::Engine;
    let payload = data
        .split_once(',')
        .map(|(_, value)| value)
        .unwrap_or(&data);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|error| format!("解码文件内容失败：{error}"))?;
    std::fs::write(&path, bytes).map_err(|error| format!("写入文件失败：{error}"))
}

const MAX_EDITABLE_LOCAL_FILE: u64 = 8 * 1024 * 1024;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalFileContentDto {
    pub path: String,
    pub size: u64,
    pub modified_ms: u64,
    /// Base64-encoded raw bytes so the editor can decode any text encoding.
    pub data: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalFileWriteResultDto {
    pub path: String,
    pub bytes: u64,
}

#[tauri::command]
pub fn read_file_base64(path: String) -> Result<LocalFileContentDto, String> {
    use base64::Engine;
    let metadata = std::fs::metadata(&path).map_err(|error| format!("读取文件失败：{error}"))?;
    if metadata.len() > MAX_EDITABLE_LOCAL_FILE {
        return Err("文件过大：文本编辑器最多支持 8 MB 的文件".to_owned());
    }
    let bytes = std::fs::read(&path).map_err(|error| format!("读取文件失败：{error}"))?;
    let modified_ms = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0);
    Ok(LocalFileContentDto {
        path,
        size: bytes.len() as u64,
        modified_ms,
        data: base64::engine::general_purpose::STANDARD.encode(&bytes),
    })
}

#[tauri::command]
pub fn write_file_base64(path: String, data: String) -> Result<LocalFileWriteResultDto, String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .map_err(|error| format!("解码文件内容失败：{error}"))?;
    if bytes.len() as u64 > MAX_EDITABLE_LOCAL_FILE {
        return Err("文件过大：文本编辑器最多支持 8 MB 的文件".to_owned());
    }
    std::fs::write(&path, &bytes).map_err(|error| format!("写入文件失败：{error}"))?;
    Ok(LocalFileWriteResultDto {
        path,
        bytes: bytes.len() as u64,
    })
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        name: "Modbus Tool".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        protocol: modbus_core::PROTOCOL_SUMMARY.to_owned(),
        function_codes: modbus_core::SUPPORTED_FUNCTION_CODES.to_vec(),
    }
}

#[tauri::command]
pub async fn workspace_get(state: State<'_, AppState>) -> Result<WorkspaceSnapshotDto, String> {
    Ok(state.manager.workspace().await)
}

#[tauri::command]
pub fn list_serial_ports() -> Result<Vec<SerialPortInfoDto>, String> {
    serialport::available_ports()
        .map(|ports| {
            ports
                .into_iter()
                .map(|port| {
                    let manufacturer = match &port.port_type {
                        serialport::SerialPortType::UsbPort(usb) => usb.manufacturer.clone(),
                        _ => None,
                    };
                    SerialPortInfoDto {
                        label: label_for_port(&port),
                        path: port.port_name,
                        manufacturer,
                    }
                })
                .collect()
        })
        .map_err(|error| {
            tracing::warn!(%error, "failed to enumerate serial ports");
            error.to_string()
        })
}

#[tauri::command]
pub async fn session_create(
    input: NewSessionInput,
    state: State<'_, AppState>,
) -> Result<SessionDto, String> {
    state.manager.create_session(input).await
}

#[tauri::command]
pub async fn session_set_polling(
    session_id: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.manager.set_polling(&session_id, enabled).await
}

#[tauri::command]
pub async fn definition_read_once(
    session_id: String,
    definition_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.manager.read_once(&session_id, &definition_id).await
}

#[tauri::command]
pub async fn definition_set_enabled(
    session_id: String,
    definition_id: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state
        .manager
        .set_definition_enabled(&session_id, &definition_id, enabled)
        .await
}

#[tauri::command]
pub async fn definition_create(
    session_id: String,
    input: DefinitionInput,
    state: State<'_, AppState>,
) -> Result<DefinitionDto, String> {
    state.manager.create_definition(&session_id, input).await
}

#[tauri::command]
pub async fn definition_update(
    session_id: String,
    definition_id: String,
    input: DefinitionInput,
    state: State<'_, AppState>,
) -> Result<DefinitionDto, String> {
    state
        .manager
        .update_definition(&session_id, &definition_id, input)
        .await
}

#[tauri::command]
pub async fn definition_delete(
    session_id: String,
    definition_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state
        .manager
        .delete_definition(&session_id, &definition_id)
        .await
}

#[tauri::command]
pub async fn write_register(
    session_id: String,
    definition_id: String,
    address: u16,
    value: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state
        .manager
        .write_register(&session_id, &definition_id, address, &value)
        .await
}

#[tauri::command]
pub async fn session_delete(session_id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.manager.delete_session(&session_id).await
}

#[tauri::command]
pub async fn write_custom(
    session_id: String,
    definition_id: Option<String>,
    input: CustomWriteInput,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state
        .manager
        .write_custom(&session_id, definition_id.as_deref(), input)
        .await
}

#[tauri::command]
pub async fn session_connect(session_id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.manager.connect(&session_id).await
}

#[tauri::command]
pub async fn session_disconnect(
    session_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.manager.disconnect(&session_id).await
}

#[tauri::command]
pub async fn session_update(
    session_id: String,
    input: UpdateSessionInput,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.manager.update_session(&session_id, input).await
}

#[tauri::command]
pub async fn slave_write_value(
    session_id: String,
    input: SlaveValueInput,
    state: State<'_, AppState>,
) -> Result<u16, String> {
    state.manager.slave_write_value(&session_id, input).await
}

#[tauri::command]
pub async fn debug_start(session_id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.manager.debug_start(&session_id).await
}

#[tauri::command]
pub async fn debug_stop(session_id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.manager.debug_stop(&session_id).await
}

#[tauri::command]
pub async fn debug_send(
    session_id: String,
    input: RawSendInput,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    state.manager.debug_send(&session_id, input).await
}

#[tauri::command]
pub async fn network_start(
    session_id: String,
    input: NetworkStartInput,
    state: State<'_, AppState>,
) -> Result<NetworkStateDto, String> {
    state.network.start(session_id, input).await
}

#[tauri::command]
pub async fn network_stop(session_id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.network.stop(&session_id).await
}

#[tauri::command]
pub async fn network_send(
    session_id: String,
    input: RawSendInput,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    state.network.send(&session_id, input).await
}

#[tauri::command]
pub fn scan_slave_ids(input: SlaveIdScanInput, state: State<'_, AppState>) -> String {
    state.scans.start_slave_scan(input)
}

#[tauri::command]
pub fn scan_addresses(input: AddressScanInput, state: State<'_, AppState>) -> String {
    state.scans.start_address_scan(input)
}

#[tauri::command]
pub fn scan_baud_rates(input: BaudScanInput, state: State<'_, AppState>) -> String {
    state.scans.start_baud_scan(input)
}

#[tauri::command]
pub fn scan_network(input: NetworkScanInput, state: State<'_, AppState>) -> String {
    state.scans.start_network_scan(input)
}

#[tauri::command]
pub fn scan_cancel(scan_id: String, state: State<'_, AppState>) -> bool {
    state.scans.cancel(&scan_id)
}

fn label_for_port(port: &serialport::SerialPortInfo) -> String {
    match &port.port_type {
        serialport::SerialPortType::UsbPort(usb) => {
            let product = usb
                .product
                .clone()
                .unwrap_or_else(|| "USB Serial".to_owned());
            format!("{product} ({})", port.port_name)
        }
        serialport::SerialPortType::PciPort => {
            format!("PCI Serial ({})", port.port_name)
        }
        serialport::SerialPortType::BluetoothPort => {
            format!("Bluetooth Serial ({})", port.port_name)
        }
        serialport::SerialPortType::Unknown => port.port_name.clone(),
    }
}
