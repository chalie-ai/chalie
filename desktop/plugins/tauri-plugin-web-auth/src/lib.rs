use tauri::{
    plugin::{Builder, TauriPlugin},
    Manager, Runtime,
};

#[cfg(desktop)]
mod desktop;
#[cfg(mobile)]
mod mobile;

mod error;

pub use error::{Error, Result};

#[cfg(desktop)]
pub use desktop::WebAuth;
#[cfg(mobile)]
pub use mobile::WebAuth;

pub trait WebAuthExt<R: Runtime> {
    fn web_auth(&self) -> &WebAuth<R>;
}

impl<R: Runtime, T: Manager<R>> crate::WebAuthExt<R> for T {
    fn web_auth(&self) -> &WebAuth<R> {
        self.state::<WebAuth<R>>().inner()
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("web-auth")
        .setup(|app, api| {
            #[cfg(mobile)]
            let web_auth = mobile::init(app, api)?;
            #[cfg(desktop)]
            let web_auth = desktop::init(app, api)?;
            app.manage(web_auth);
            Ok(())
        })
        .build()
}
