#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct CapabilitySetupRequest {}
