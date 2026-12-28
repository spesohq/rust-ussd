use rust_ussd::prelude::*;

pub struct AskToResume;

impl State for AskToResume {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        Ok(Menu::new().line("Carry on where you stopped?").options([("1", "Yes"), ("2", "Start again")]))
    }
}
