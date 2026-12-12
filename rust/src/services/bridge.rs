//! The sync->async jump, in one place.
//!
//! v1 is synchronous end to end: `requests.get` blocks the thread that called it, and a
//! capability handler is an ordinary function. v2 runs on a tokio runtime, so the seams the
//! capability layer is written against -- [`crate::capabilities::ports::HttpFetch`], and the
//! store seams behind it -- are declared `fn`, not `async fn`. They have to be: the layer holds
//! them as `Arc<dyn Trait>`, and an `async fn` in a trait is not dyn-compatible, so an async
//! seam would mean boxed futures in six files that were written to be plain calls.
//!
//! That leaves one jump to make, and this module is where it lives.
//!
//! # Why not `block_on` on the calling thread
//!
//! `Runtime::block_on` refuses to run when the calling thread is already driving a runtime. The
//! guard is a thread-local *entered* flag, checked before the future is polled, and it panics
//! with "Cannot start a runtime from within a runtime" when it is set. That is precisely the
//! position a capability seam is in: the seam is called from a sync helper, and that helper is
//! called from an `async fn` request handler, on a worker thread of the application runtime.
//! Reaching for `Handle::current().block_on(..)` there is a panic, not a slowdown -- and it
//! would surface as a dropped connection on the first capability call rather than as a compile
//! error.
//!
//! The framework does not close the gap either. `laravel::task` exports `spawn`, `join`,
//! `timeout` and `spawn_blocking` -- all of which *start* work and hand back a handle to await,
//! the async->sync direction -- and no `block_on` is exported from any crate in the dependency
//! graph (`laravel-rust-core-0.2.0/src/task.rs:30`). The framework's own console binary builds a
//! private `Runtime::new()` rather than reusing a shared one (`laravel-rust-0.2.0/src/foundation/
//! console.rs:76`), so there is no handle to borrow either. The seam bridge is ours to write.
//!
//! # What this does instead
//!
//! One runtime of our own, on threads nobody else polls, created on first use. A caller hands
//! over a future and waits on a channel. The waiting happens on the caller's thread, so the
//! caller's runtime is never entered a second time, and the future is driven by threads that
//! belong to no runtime anyone else can see. The panic condition above is not avoided by luck:
//! it cannot occur here, because this module never calls `block_on` on a thread that could
//! already be inside a runtime.
//!
//! Blocking the calling thread is still a real cost -- a capability fetch parks one application
//! worker for its whole duration. That is v1's behaviour, since its requests blocked a worker
//! the same way, and it is why the seams' own timeouts are load-bearing rather than decorative:
//! CalDAV's worst case is a per-call budget of `timeout x requests`, measured at 130s for one
//! calendar update against a nine-calendar account. Making the seams async is the eventual fix
//! and is a wave of its own. Until then, a request that would have blocked a Flask thread
//! blocks an axum one, and no more.
//!
//! # Context
//!
//! The framework's helpers -- the HTTP client included -- panic outside an application context,
//! and that context is thread-local (`laravel-rust-client-0.2.0/src/http/client/service.rs:344`).
//! So [`call`] captures [`laravel::context::Context::current`] on the caller's thread and
//! re-enters it on the worker via `Context::scope` before polling. This is also what carries the
//! database transaction frame and the per-request defaults, which is why the same [`call`] serves
//! the store seams and not only HTTP. It is captured per call rather than once at construction,
//! because a long-lived seam outlives the request that first used it.

use std::future::Future;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use laravel::context::Context;

/// How many threads this runtime gets.
///
/// Two, not one: the seams are reached from several application workers at once, and a
/// single-threaded runtime would serialise every outbound fetch in the process behind one queue,
/// turning an unrelated capability call into head-of-line blocking. Two is deliberately small.
/// Nothing here wants throughput; it wants a bounded number of parked threads.
const WORKERS: usize = 2;

/// The name the runtime gives its worker threads, so a backtrace says what it is.
const THREAD_NAME: &str = "chalie-bridge";

/// The runtime every bridged future runs on, built the first time anything needs it.
///
/// A `LazyLock` would be the modern spelling, but its initialiser would panic if the runtime
/// failed to build, and a process that cannot start two threads has worse problems than this
/// one. `OnceLock` lets [`call`] hand the failure back as an error value instead.
static RUNTIME: OnceLock<Result<tokio::runtime::Runtime, String>> = OnceLock::new();

fn runtime() -> Result<&'static tokio::runtime::Runtime, String> {
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(WORKERS)
                .thread_name(THREAD_NAME)
                .enable_all()
                .build()
                .map_err(|error| format!("could not start the sync-bridge runtime: {error}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Why a bridged call did not produce a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeError {
    /// The future ran and said no. Its text is the answer the caller turns into a user-facing
    /// line, so this is a result, not a failure of the bridge.
    Failed(String),
    /// No result arrived within the budget. The task is left running, because a fetch that
    /// outlives its caller cannot be cancelled through a sync seam and killing it would discard
    /// a response that may still land. Counted, not hidden: see [`calls_in_flight`].
    TimedOut(Duration),
    /// The task died without answering. A dropped sender is the only way that happens, so the
    /// message says that rather than inventing a cause.
    Aborted,
    /// The bridge could not start at all.
    Unavailable(String),
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed(text) => write!(f, "{text}"),
            Self::TimedOut(budget) => write!(f, "no answer within {}s", budget.as_secs_f64()),
            Self::Aborted => write!(f, "the bridged task ended without an answer"),
            Self::Unavailable(text) => write!(f, "{text}"),
        }
    }
}

impl std::error::Error for BridgeError {}

/// So a runtime that will not start reaches a caller as [`BridgeError::Unavailable`] through `?`
/// rather than as a `String` no seam can classify.
impl From<String> for BridgeError {
    fn from(text: String) -> Self {
        Self::Unavailable(text)
    }
}

/// Tasks handed over that have not reported back.
///
/// A [`BridgeError::TimedOut`] leaves its task running, so a wedged upstream becomes a slow leak
/// rather than an error the caller can act on. This makes that visible instead of theoretical:
/// incremented before the spawn, decremented when the task finishes, so a gap that grows across
/// calls is a seam that is not coming back.
static IN_FLIGHT: AtomicI64 = AtomicI64::new(0);

#[must_use]
pub fn calls_in_flight() -> i64 {
    IN_FLIGHT.load(Ordering::Relaxed)
}

/// Run `future` to completion, or as far as `budget` allows, from synchronous code.
///
/// `budget` is a wall-clock guard around the whole handover -- queue, poll, and the channel back
/// -- so it has to be at least as long as any timeout the future carries itself. A shorter one
/// wins the race against the future's own timer and reports [`BridgeError::TimedOut`] where the
/// future would have named its own reason.
///
/// # Errors
///
/// Only failures *of the bridge*: no runtime, no answer in time, a task that died. A future whose
/// own output is a `Result` keeps both halves -- the return type is `Result<F::Output, _>`, so an
/// `Err` arrives as the `Ok` value, untouched. That is deliberate: every seam needs its failure as
/// data, because a `TransportError`'s kind decides which sentence a user reads, and flattening it
/// to a string one layer too early would lose that. Use [`call_result`] when the future's own
/// error really is only worth its text.
pub fn call<T, F>(future: F, budget: Duration) -> Result<T, BridgeError>
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    let runtime = runtime()?;

    // Captured here, not on the worker: the context is thread-local, so by the time the closure
    // runs it is on a thread that has never had one.
    let context = Context::current();
    let (reply_to, answer) = channel();

    IN_FLIGHT.fetch_add(1, Ordering::Relaxed);
    let handed_over = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime.spawn(async move {
            let outcome = match context {
                Some(context) => context.scope(future).await,
                None => future.await,
            };
            // A caller that gave up is not an error: a failed `send` only means nobody is
            // listening any more, which is exactly what the budget is for.
            let _ = reply_to.send(outcome);
            IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
        });
    }));
    if handed_over.is_err() {
        IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
        return Err(BridgeError::Aborted);
    }

    answer.recv_timeout(budget).map_err(|error| match error {
        RecvTimeoutError::Timeout => BridgeError::TimedOut(budget),
        RecvTimeoutError::Disconnected => BridgeError::Aborted,
    })
}

/// [`call`] for the futures that end in a `Result` and whose error is only ever worth its text.
///
/// The bridge's own failure wins over the future's, because a timeout means the future never got
/// far enough to have an opinion.
pub fn call_result<R, E, F>(future: F, budget: Duration) -> Result<R, BridgeError>
where
    R: Send + 'static,
    E: std::fmt::Display + Send + 'static,
    F: Future<Output = Result<R, E>> + Send + 'static,
{
    call(future, budget)?.map_err(|error| BridgeError::Failed(error.to_string()))
}

/// The `Err` half of [`call_result`], spelled once so every seam reports alike.
pub fn failed(error: impl std::fmt::Display) -> BridgeError {
    BridgeError::Failed(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bridged_future_answers_on_a_sync_thread() {
        assert_eq!(call(async { 6 * 7 }, Duration::from_secs(5)), Ok(42));
    }

    /// The regression this whole module exists for.
    ///
    /// Every other test here runs on a plain thread, so a naive `RUNTIME.block_on` inside
    /// [`call`] would pass them all and then panic in production, where the seam is reached from
    /// an async handler. This one supplies the condition that makes the naive version blow up: it
    /// runs on a thread that is already driving a runtime.
    #[test]
    fn bridging_from_inside_another_runtime_does_not_panic() {
        let outer = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a test runtime to stand in for the application's");

        // `block_on` marks this thread as driving `outer`, which is the exact state a request
        // handler is in. A bridge built on `RUNTIME.block_on` would panic right here, and every
        // other test in this module would pass.
        let answer = outer.block_on(async { call(async { "answered" }, Duration::from_secs(5)) });

        assert_eq!(answer, Ok("answered"));
    }

    /// Nothing in this module sleeps for seconds: the in-flight counter is process-wide, so a task
    /// left running for 30s would hold it non-zero across the whole test binary and make
    /// [`a_timeout_leaves_the_task_counted_until_it_finally_finishes`] unrunnable.
    #[test]
    fn a_budget_that_expires_reports_a_timeout_and_not_a_hang() {
        let started = std::time::Instant::now();
        let answer: Result<(), BridgeError> = call(
            async {
                tokio::time::sleep(Duration::from_millis(300)).await;
            },
            Duration::from_millis(60),
        );

        assert!(matches!(answer, Err(BridgeError::TimedOut(_))));
        assert!(started.elapsed() < Duration::from_secs(5));

        // Drain before the lock is released, or the next test inherits this task and reads a
        // counter it cannot explain.
    }

    /// A task that outlived its caller is counted, and then retired.
    ///
    /// Asserted as a *change*, never as an exact number: `IN_FLIGHT` is process-wide and cargo runs
    /// this binary with a thread per test, so a sibling's task is legitimately in there, and on a
    /// busy machine even a 120ms task can be scheduled later than a short poll expects. What is
    /// provable under load is that the count rises when a caller gives up and falls back when the
    /// task finishes -- which is the leak this counter exists to detect.
    #[test]
    fn a_timeout_leaves_the_task_counted_until_it_finally_finishes() {
        let before = calls_in_flight();

        let wedged: Result<(), BridgeError> = call(
            async {
                tokio::time::sleep(Duration::from_millis(120)).await;
            },
            Duration::from_millis(15),
        );
        assert!(matches!(wedged, Err(BridgeError::TimedOut(_))));

        let peak = calls_in_flight();
        assert!(
            peak > before,
            "a caller who gave up must still account for the task it left behind"
        );

        // The same bridge carries on for everybody else while that task is still running.
        assert_eq!(call(async { true }, Duration::from_secs(5)), Ok(true));

        for _ in 0..600 {
            if calls_in_flight() < peak {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            calls_in_flight() < peak,
            "a task that answers after its caller left still has to retire from the count"
        );
    }

    /// The distinction [`call`] exists to preserve. Written as a test because the first version of
    /// this module documented the opposite, and the prose had never been compiled against.
    #[test]
    fn call_keeps_a_futures_own_result_whole_and_call_result_folds_it() {
        let whole: Result<Result<(), &str>, BridgeError> = call(
            async { Err::<(), &str>("certificate verify failed") },
            Duration::from_secs(5),
        );
        assert_eq!(whole, Ok(Err("certificate verify failed")));

        let folded = call_result(
            async { Err::<(), &str>("certificate verify failed") },
            Duration::from_secs(5),
        );
        assert_eq!(
            folded,
            Err(BridgeError::Failed("certificate verify failed".into()))
        );
    }

    #[test]
    fn a_timeout_wins_over_a_future_that_never_answered() {
        let folded = call_result(
            async {
                tokio::time::sleep(Duration::from_millis(200)).await;
                Ok::<(), &str>(())
            },
            Duration::from_millis(20),
        );
        assert!(
            matches!(folded, Err(BridgeError::TimedOut(_))),
            "a bridge that gave up must not report its own silence as the future's answer"
        );
    }

    #[test]
    fn the_error_text_is_the_futures_alone_without_the_bridge_named_in_it() {
        // v1 splices the exception's own message into its user-facing lines, so anything this
        // module adds of its own would reach a user as noise.
        assert_eq!(
            BridgeError::TimedOut(Duration::from_millis(1_500)).to_string(),
            "no answer within 1.5s"
        );
        assert_eq!(
            BridgeError::Unavailable("no threads".into()).to_string(),
            "no threads"
        );
    }
}
