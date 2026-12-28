use rust_ussd::prelude::*;

pub struct Invalid;

impl State for Invalid {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        Ok("That answer is not valid. Type any key to try again.".into())
    }

    fn routes(&self) -> Routes {
        Routes::new().back(anything())
    }
}
