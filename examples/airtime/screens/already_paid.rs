use rust_ussd::prelude::*;

pub struct AlreadyPaid;

impl State for AlreadyPaid {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        Ok("We already have your order.".into())
    }

    fn routes(&self) -> Routes {
        Routes::end()
    }
}
