#[laravel::query]
pub struct BlockedQuery {
    #[default = 50]
    pub limit: u32,
}

impl BlockedQuery {
    pub const MAX_LIMIT: u32 = 500;

    pub fn per_page(&self) -> u32 {
        self.limit.clamp(1, Self::MAX_LIMIT)
    }
}
