#[laravel::query]
pub struct BlockedQuery {
    #[default = 50]
    #[validate(min_value(1), max_value(500))]
    pub limit: u32,
}
