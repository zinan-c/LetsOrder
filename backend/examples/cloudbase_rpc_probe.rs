use letsorder_backend::db::cloudbase_rpc::CloudbaseRpc;
use serde_json::{Value, json};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let rpc = CloudbaseRpc::from_env()?;
    let result: Value = rpc.call("letsorder_rpc_probe", &json!({})).await?;
    anyhow::ensure!(
        result == json!({ "status": "ok" }),
        "unexpected probe response"
    );
    println!("CloudBase PostgreSQL RPC is reachable");
    Ok(())
}
