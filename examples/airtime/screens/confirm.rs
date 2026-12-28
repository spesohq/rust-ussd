use rust_ussd::prelude::*;

use super::{Invalid, Pay};

pub struct Confirm;

impl State for Confirm {
    async fn render(&self, ctx: Context) -> Result<Menu> {
        let order: String = ctx.record().require("order").await?;

        Ok(Menu::new().line(format!("Buy {order} for {}?", ctx.phone())).options([("1", "Yes"), ("0", "Back")]))
    }

    fn routes(&self) -> Routes {
        Routes::new().back("0").on("1", Pay).otherwise(Invalid)
    }
}
