//! Runs operations as jobs. Each job gets its own worker thread so CPU-heavy
//! work never blocks the UI or the async runtime. Events travel back over a
//! Tokio channel, which the Tauri shell forwards to React.

use anybento_core::{
    CancelToken, JobContext, OpError, OperationDescriptor, OperationRequest, Progress, ProgressFn,
};
use anybento_tool_registry::Registry;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use tokio::sync::mpsc::UnboundedSender;

pub type JobId = u64;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum JobEvent {
    Started {
        job_id: JobId,
        operation: String,
    },
    Progress {
        job_id: JobId,
        #[serde(flatten)]
        progress: Progress,
    },
    Finished {
        job_id: JobId,
        outputs: Vec<PathBuf>,
    },
    Failed {
        job_id: JobId,
        error: String,
    },
    Cancelled {
        job_id: JobId,
    },
}

#[derive(Clone)]
pub struct JobManager {
    registry: Arc<Registry>,
    next_id: Arc<AtomicU64>,
    running: Arc<Mutex<HashMap<JobId, CancelToken>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl JobManager {
    pub fn new(registry: Registry) -> Self {
        Self {
            registry: Arc::new(registry),
            next_id: Arc::new(AtomicU64::new(0)),
            running: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn descriptors(&self) -> Vec<OperationDescriptor> {
        self.registry.descriptors()
    }

    /// Starts a job on a dedicated thread and returns its id straight away.
    /// Events for the job are sent to `events`; the last one is always
    /// `Finished`, `Failed` or `Cancelled`.
    pub fn start(
        &self,
        operation_id: &str,
        request: OperationRequest,
        events: UnboundedSender<JobEvent>,
    ) -> anyhow::Result<JobId> {
        let operation = self
            .registry
            .get(operation_id)
            .ok_or_else(|| anyhow::anyhow!("unknown operation: {operation_id}"))?;
        let job_id = self.next_id.fetch_add(1, Ordering::SeqCst) + 1;
        let cancel = CancelToken::new();
        lock(&self.running).insert(job_id, cancel.clone());

        let progress_events = events.clone();
        let reporter: ProgressFn = Arc::new(move |progress| {
            let _ = progress_events.send(JobEvent::Progress { job_id, progress });
        });
        let ctx = JobContext::new(cancel, reporter);
        let running = Arc::clone(&self.running);
        let name = operation_id.to_owned();

        let spawned = thread::Builder::new()
            .name(format!("job-{job_id}"))
            .spawn(move || {
                let _ = events.send(JobEvent::Started {
                    job_id,
                    operation: name,
                });
                let result = operation.run(&request, &ctx);
                lock(&running).remove(&job_id);
                let event = match result {
                    Ok(outputs) => JobEvent::Finished { job_id, outputs },
                    Err(OpError::Cancelled) => JobEvent::Cancelled { job_id },
                    Err(error) => JobEvent::Failed {
                        job_id,
                        error: error.to_string(),
                    },
                };
                let _ = events.send(event);
            });
        if let Err(error) = spawned {
            lock(&self.running).remove(&job_id);
            return Err(anyhow::Error::new(error).context("could not start a worker thread"));
        }
        Ok(job_id)
    }

    /// Asks a running job to stop. Returns false if it already finished.
    pub fn cancel(&self, job_id: JobId) -> bool {
        match lock(&self.running).get(&job_id) {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        }
    }

    pub fn running_count(&self) -> usize {
        lock(&self.running).len()
    }
}
