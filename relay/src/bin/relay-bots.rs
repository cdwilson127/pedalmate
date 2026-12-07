//! Simulated riders: see `relay/README.md` ("Fill a ride with 100 or 1,000
//! riders for testing").

#[tokio::main]
async fn main() {
    relay::bots::main().await;
}
