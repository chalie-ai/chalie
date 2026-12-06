use std::sync::Once;

static REGISTER: Once = Once::new();

type VecInit = unsafe extern "C" fn(
    *mut libsqlite3_sys::sqlite3,
    *mut *mut std::os::raw::c_char,
    *const libsqlite3_sys::sqlite3_api_routines,
) -> std::os::raw::c_int;

pub fn register() {
    REGISTER.call_once(|| unsafe {
        libsqlite3_sys::sqlite3_auto_extension(Some(std::mem::transmute::<*const (), VecInit>(
            sqlite_vec::sqlite3_vec_init as *const (),
        )));
    });
}

pub async fn modules() -> laravel::Result<Vec<String>> {
    use laravel::db;

    let rows = db::query!("PRAGMA module_list").select().await?;

    let mut names = Vec::with_capacity(rows.len());

    for row in &rows {
        let name: String = row.try_get(0)?;
        names.push(name);
    }

    Ok(names)
}

pub async fn vec_version() -> laravel::Result<String> {
    use laravel::db;

    let version = db::query!("SELECT vec_version()")
        .scalar::<String>()
        .await?
        .unwrap_or_default();

    Ok(version)
}
