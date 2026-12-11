#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Tauri shell. Exposes only application-level commands to React:
//! list operations, pick files and folders, start and cancel jobs.
//! Job events are forwarded to the frontend as `job-event`.

use anybento_core::{OperationDescriptor, OperationRequest};
use anybento_job_manager::{JobEvent, JobId, JobManager};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::{mpsc, oneshot};

struct AppState {
    jobs: JobManager,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartRequest {
    operation_id: String,
    inputs: Vec<PathBuf>,
    output_dir: Option<PathBuf>,
    #[serde(default)]
    params: Map<String, Value>,
}

#[tauri::command]
fn list_operations(state: State<'_, AppState>) -> Vec<OperationDescriptor> {
    state.jobs.descriptors()
}

#[tauri::command]
fn start_job(
    app: AppHandle,
    state: State<'_, AppState>,
    request: StartRequest,
) -> Result<JobId, String> {
    let (tx, mut rx) = mpsc::unbounded_channel::<JobEvent>();
    let job_request = OperationRequest {
        inputs: request.inputs,
        output_dir: request.output_dir,
        params: request.params,
    };
    let job_id = state
        .jobs
        .start(&request.operation_id, job_request, tx)
        .map_err(|e| format!("{e:#}"))?;
    // The forwarder ends when the worker drops its sender, after the final event.
    tauri::async_runtime::spawn(async move {
        while let Some(event) = rx.recv().await {
            let _ = app.emit("job-event", event);
        }
    });
    Ok(job_id)
}

/// Peak levels of an audio file for the trim selector. Decoding runs off the UI thread.
#[tauri::command]
async fn audio_waveform(
    path: PathBuf,
    bins: usize,
) -> Result<anybento_engine_audio::Waveform, String> {
    tauri::async_runtime::spawn_blocking(move || {
        anybento_engine_audio::waveform(&path, bins.clamp(16, 4000))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel_job(state: State<'_, AppState>, job_id: JobId) -> bool {
    state.jobs.cancel(job_id)
}

/// Opens the native file dialog. Returns `None` when the user cancels.
#[tauri::command]
async fn pick_inputs(
    app: AppHandle,
    label: String,
    extensions: Vec<String>,
    multiple: bool,
) -> Option<Vec<PathBuf>> {
    let (tx, rx) = oneshot::channel();
    let mut dialog = app.dialog().file();
    if !extensions.is_empty() {
        let refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
        dialog = dialog.add_filter(label, &refs);
    }
    dialog.pick_files(move |picked| {
        let _ = tx.send(picked);
    });
    let mut paths: Vec<PathBuf> = rx
        .await
        .ok()??
        .into_iter()
        .filter_map(|p| p.into_path().ok())
        .collect();
    if !multiple {
        paths.truncate(1);
    }
    Some(paths)
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Option<PathBuf> {
    let (tx, rx) = oneshot::channel();
    app.dialog().file().pick_folder(move |picked| {
        let _ = tx.send(picked);
    });
    rx.await.ok()??.into_path().ok()
}

fn main() {
    let state = AppState {
        jobs: JobManager::new(anybento_tool_registry::default_registry()),
    };
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            list_operations,
            start_job,
            cancel_job,
            audio_waveform,
            pick_inputs,
            pick_folder
        ])
        .run(tauri::generate_context!())
        .expect("error while running ANYBENTO");
}
