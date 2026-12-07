use std::sync::atomic::{AtomicBool, Ordering};

use laravel::db;

static UNLOCKED: AtomicBool = AtomicBool::new(true);

#[must_use]
pub fn unlocked() -> bool {
    UNLOCKED.load(Ordering::Acquire)
}

pub fn set_unlocked(unlocked: bool) {
    UNLOCKED.store(unlocked, Ordering::Release);
}

#[must_use]
pub fn sealed() -> bool {
    !unlocked()
}

pub async fn state() -> laravel::Result<String> {
    if unlocked() {
        return Ok("unlocked".to_owned());
    }

    let configured = db::table("vault_config").count().await? > 0;

    Ok(if configured {
        "locked"
    } else {
        "uninitialized"
    }
    .to_owned())
}
