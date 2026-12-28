use rust_ussd::prelude::*;

use super::{Amount, Bundles, Invalid};

pub struct Welcome;

impl State for Welcome {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        Ok(Menu::new().line("Welcome to MyApp").list(["Buy airtime", "Buy data"]))
    }

    fn routes(&self) -> Routes {
        Routes::new().on("1", Amount).on("2", Bundles).otherwise(Invalid)
    }
}
