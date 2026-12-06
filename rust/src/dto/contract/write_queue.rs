//! v1: `backend/api/dto/write_queue.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct WriteQueueStats {
    pub queue_size: i64,
    pub processed: i64,
    pub errors: i64,
}
