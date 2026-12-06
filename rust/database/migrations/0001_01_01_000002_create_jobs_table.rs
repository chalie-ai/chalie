//! Laravel's `database` queue driver: `jobs`, `failed_jobs`, `job_batches`, `job_batch_jobs`.
//!
//! Decision 38 replaces v1's `backend/cron/` (8 files / 591 lines) and its
//! asyncio/threading timers with framework jobs, a scheduler entry and
//! `queue:work`. `database` is the default `QUEUE_CONNECTION`, so these four
//! tables are a prerequisite for dispatching anything durable — and the batch
//! tables come with it because `queue::tables!()` ships all four.
//!
//! Permanently failed jobs land in `failed_jobs` regardless of driver, so
//! `queue:failed` / `queue:retry` work without any Chalie-owned code.

laravel::queue::tables!();
