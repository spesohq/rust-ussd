use rust_ussd::prelude::*;

use super::{AlreadyPaid, Done};

/// Starts the payment, and chooses the next screen from the result.
pub struct Pay;

impl Action for Pay {
    fn opens(&self) -> Opens {
        Opens::new().or(Done).or(AlreadyPaid)
    }

    async fn execute(&self, ctx: Context) -> Result<Next> {
        // Counting first means an answer that arrives twice is only charged once.
        if ctx.record().increment("payments", 1).await? > 1 {
            return Ok(go(AlreadyPaid));
        }

        // Hand the payment to a background task here, so the customer gets a quick reply.
        Ok(go(Done))
    }
}
