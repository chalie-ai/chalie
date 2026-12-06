#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ProviderRef {
    #[validate(required)]
    pub provider_id: i64,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct NullableProviderRef {
    pub provider_id: Option<i64>,
}
