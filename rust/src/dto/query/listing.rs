#[laravel::query]
pub struct Listing {
    #[default = 1]
    pub page: u32,
    #[default = 20]
    pub limit: u32,
}
