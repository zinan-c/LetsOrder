//! Transport for CloudBase PostgreSQL functions. Business operations must use
//! named RPC functions so each multi-table operation remains one transaction.
use serde::{Serialize, de::DeserializeOwned};
use std::time::Duration;

#[derive(Clone)]
pub struct CloudbaseRpc {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
}

#[derive(Debug, thiserror::Error)]
pub enum RpcError {
    #[error("CloudBase request failed: {0}")]
    Transport(#[from] reqwest::Error),
    #[error("CloudBase returned HTTP {status}: {body}")]
    Response { status: u16, body: String },
    #[error("invalid RPC function name")]
    InvalidFunction,
}

impl CloudbaseRpc {
    #[cfg(test)]
    pub(crate) fn with_base_url(mut self, base_url: String) -> Self {
        self.base_url = base_url;
        self
    }

    pub fn from_env() -> anyhow::Result<Self> {
        let env_id = std::env::var("CLOUDBASE_ENV_ID")
            .map_err(|_| anyhow::anyhow!("CLOUDBASE_ENV_ID is required for CloudBase RPC"))?;
        let api_key = std::env::var("CLOUDBASE_API_KEY")
            .map_err(|_| anyhow::anyhow!("CLOUDBASE_API_KEY is required for CloudBase RPC"))?;
        if api_key.trim().is_empty() {
            anyhow::bail!("CLOUDBASE_API_KEY must not be empty");
        }
        Self::new(&env_id, api_key).map_err(Into::into)
    }

    pub fn new(env_id: &str, api_key: String) -> Result<Self, RpcError> {
        if env_id.is_empty()
            || !env_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(RpcError::InvalidFunction);
        }
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()?;
        Ok(Self {
            client,
            base_url: format!("https://{env_id}.api.tcloudbasegateway.com/v1/rdb/rest"),
            api_key,
        })
    }

    pub async fn call<I: Serialize + ?Sized, O: DeserializeOwned>(
        &self,
        function: &str,
        input: &I,
    ) -> Result<O, RpcError> {
        if function.is_empty()
            || !function
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_')
        {
            return Err(RpcError::InvalidFunction);
        }
        let response = self
            .client
            .post(format!("{}/rpc/{function}", self.base_url))
            .bearer_auth(&self.api_key)
            .json(input)
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(RpcError::Response {
                status: status.as_u16(),
                body: response.text().await?,
            });
        }
        Ok(response.json().await?)
    }
}

#[cfg(test)]
mod tests {
    use super::{CloudbaseRpc, RpcError};
    use axum::{Json, Router, http::HeaderMap, routing::post};
    use serde_json::{Value, json};

    async fn echo(headers: HeaderMap, Json(body): Json<Value>) -> Json<Value> {
        assert_eq!(headers.get("authorization").unwrap(), "Bearer test-key");
        Json(json!({ "received": body }))
    }

    #[tokio::test]
    async fn sends_authenticated_rpc_and_decodes_result() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = Router::new().route("/rpc/example_rpc", post(echo));
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut rpc = CloudbaseRpc::new("test-env", "test-key".into()).unwrap();
        rpc.base_url = format!("http://{address}");
        let result: Value = rpc
            .call("example_rpc", &json!({ "id": "one" }))
            .await
            .unwrap();
        assert_eq!(result, json!({ "received": { "id": "one" } }));
        assert!(matches!(
            rpc.call::<_, Value>("../other", &json!({})).await,
            Err(RpcError::InvalidFunction)
        ));
        server.abort();
    }
}
