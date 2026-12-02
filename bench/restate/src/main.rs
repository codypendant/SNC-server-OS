// B2 baseline (docs/DIRECTION_COMPARISON_PLAN.md 4.3): one Virtual Object per
// account. xfer debits the caller's object and sends credit to the target's
// one-way, so the credit settles after the reply, as in SNC and the outbox.
// Usage: snc-restate ADDR (serves the endpoint until killed)
use restate_sdk::prelude::*;

const BAL: &str = "bal";

struct Acct;

#[restate_sdk::object]
impl Acct {
    #[handler]
    async fn create(&self, ctx: ObjectContext<'_>, start: i64) -> HandlerResult<()> {
        ctx.set(BAL, start);
        Ok(())
    }

    #[handler]
    async fn dep(&self, ctx: ObjectContext<'_>, amt: i64) -> HandlerResult<i64> {
        let bal = ctx.get::<i64>(BAL).await?.ok_or_else(|| TerminalError::new_with_code(404, "NOACCOUNT"))? + amt;
        ctx.set(BAL, bal);
        Ok(bal)
    }

    #[handler]
    async fn xfer(&self, ctx: ObjectContext<'_>, Json((to, amt)): Json<(String, i64)>) -> HandlerResult<String> {
        let bal = ctx.get::<i64>(BAL).await?.ok_or_else(|| TerminalError::new_with_code(404, "NOACCOUNT"))?;
        if bal < amt {
            return Ok("NOFUNDS".into());
        }
        ctx.set(BAL, bal - amt);
        ctx.object_client::<AcctClient>(to).credit(amt).send();
        Ok("OK".into())
    }

    #[handler]
    async fn credit(&self, ctx: ObjectContext<'_>, amt: i64) -> HandlerResult<()> {
        let bal = ctx.get::<i64>(BAL).await?.unwrap_or(0);
        ctx.set(BAL, bal + amt);
        Ok(())
    }

    #[handler]
    async fn get(&self, ctx: SharedObjectContext<'_>) -> HandlerResult<Json<Option<i64>>> {
        Ok(Json(ctx.get::<i64>(BAL).await?))
    }
}

#[tokio::main]
async fn main() {
    let addr = std::env::args().nth(1).expect("usage: snc-restate ADDR");
    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind");
    HttpServer::new(Endpoint::builder().bind(Acct).build()).serve(listener).await;
}
