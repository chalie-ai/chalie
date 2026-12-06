#[laravel::query]
pub struct MemorySearchQuery {
    pub q: Option<String>,
}
