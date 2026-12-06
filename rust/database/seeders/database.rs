use laravel::db::seeder;

#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    let settings = super::settings::apply().await?;
    let policy = super::policy::apply().await?;

    let _ = (settings, policy);

    Ok(())
}
