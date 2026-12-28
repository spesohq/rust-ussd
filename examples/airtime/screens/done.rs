use rust_ussd::prelude::*;

pub struct Done;

impl State for Done {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        Ok("Thank you. Approve the payment on your phone.".into())
    }

    fn routes(&self) -> Routes {
        Routes::end()
    }
}
