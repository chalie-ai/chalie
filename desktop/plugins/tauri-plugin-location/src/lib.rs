use tauri::{
    plugin::{Builder, TauriPlugin},
    Manager, Runtime,
};

#[cfg(desktop)]
mod desktop;
#[cfg(mobile)]
mod mobile;

mod commands;
mod error;
mod models;

pub use error::{Error, Result};
pub use models::*;

#[cfg(desktop)]
pub use desktop::Location;
#[cfg(mobile)]
pub use mobile::Location;

pub trait LocationExt<R: Runtime> {
    fn location(&self) -> &Location<R>;
}

impl<R: Runtime, T: Manager<R>> crate::LocationExt<R> for T {
    fn location(&self) -> &Location<R> {
        self.state::<Location<R>>().inner()
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("location")
        .invoke_handler(tauri::generate_handler![commands::current])
        .setup(|app, api| {
            #[cfg(mobile)]
            let location = mobile::init(app, api)?;
            #[cfg(desktop)]
            let location = desktop::init(app, api)?;
            app.manage(location);
            Ok(())
        })
        .build()
}
