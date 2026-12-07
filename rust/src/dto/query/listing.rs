#[laravel::query]
pub struct Listing {
    #[default = 1]
    pub page: u32,
    #[default = 20]
    pub limit: u32,
}

impl Listing {
    pub const MAX_LIMIT: u32 = 100;

    pub fn per_page(&self) -> u32 {
        self.limit.clamp(1, Self::MAX_LIMIT)
    }

    pub fn page_num(&self) -> u32 {
        self.page.max(1)
    }

    pub fn offset(&self) -> u32 {
        (self.page_num() - 1) * self.per_page()
    }
}
