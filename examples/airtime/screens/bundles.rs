use rust_ussd::prelude::*;

use super::{Confirm, Invalid};

const BUNDLES: [&str; 7] =
    ["1GB Daily", "2GB Daily", "5GB Weekly", "10GB Weekly", "20GB Monthly", "50GB Monthly", "100GB Monthly"];

pub struct Bundles;

impl State for Bundles {
    async fn render(&self, ctx: Context) -> Result<Menu> {
        let page = ctx.page(&BUNDLES, 3);

        Ok(Menu::new()
            .line("Choose a bundle")
            .page(&page)
            .when(page.has_next(), |menu| menu.line("#. More"))
            .text("0. Back"))
    }

    fn routes(&self) -> Routes {
        Routes::new()
            .paginate("#", "*")
            .back("0")
            .on_with(choice(BUNDLES.len()), Confirm, save_bundle)
            .otherwise(Invalid)
    }
}

async fn save_bundle(ctx: Context) -> Result<()> {
    let bundle = ctx.choice(&BUNDLES).ok_or("the bundle does not exist")?;

    ctx.record().set("order", bundle).await
}
