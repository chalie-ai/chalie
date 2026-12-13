use tauri::{command, AppHandle, Runtime};

use crate::{LocationExt, Position, Result};

#[command]
pub(crate) async fn current<R: Runtime>(app: AppHandle<R>) -> Result<Position> {
    app.location().current().await
}
