use rust_ussd::prelude::*;

use super::{Confirm, Invalid};

pub struct Amount;

impl State for Amount {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        Ok(Menu::new().line("Enter an amount from 1 to 100").text("0. Back"))
    }

    fn routes(&self) -> Routes {
        Routes::new().back("0").on_with(between(1, 100), Confirm, save_airtime).otherwise(Invalid)
    }
}

async fn save_airtime(ctx: Context) -> Result<()> {
    ctx.record().set("order", format!("GHS {} airtime", ctx.input())).await
}
