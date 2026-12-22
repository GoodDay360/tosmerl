#[tokio::main]
async fn main() {
    std::process::exit(tosmerl_server::run().await);
}
