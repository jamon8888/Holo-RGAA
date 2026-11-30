//! HTTP backend shared by the rig clients ([`crate::agent`], the RAG verifier).
//!
//! Mistral Large 4 always reasons, and its chat API then returns
//! `choices[].message.content` as a *list* of blocks
//! (`[{"type":"thinking",…},{"type":"text","text":…}]`) instead of a string.
//! rig 0.42's OpenAI completions decoder only reads a string, so every call
//! failed with `ProviderResponseError: status 200 OK` (strategy note B.3,
//! `docs/strategy/p0-et-mistral-large-4.md`). This backend rewrites such a
//! body to the plain-string shape before rig decodes it: only `text` blocks
//! are kept, so reasoning is never read as a verdict — the same rule as
//! `rgaa-holo`'s transport.

use std::future::Future;

use bytes::Bytes;
use rig_core::http_client::{
    self, HttpClientExt, LazyBody, MultipartForm, Request, ReqwestClient, Response,
    StreamingResponse,
};
use rig_core::wasm_compat::WasmCompatSend;
use serde_json::Value;

/// rig's own `reqwest` client (0.13, not the workspace's 0.12) that normalises
/// list-shaped `message.content`.
#[derive(Clone, Debug, Default)]
pub struct LlmHttpClient(ReqwestClient);

impl LlmHttpClient {
    #[must_use]
    pub fn new(inner: ReqwestClient) -> Self {
        Self(inner)
    }
}

impl HttpClientExt for LlmHttpClient {
    fn send<T, U>(
        &self,
        req: Request<T>,
    ) -> impl Future<Output = http_client::Result<Response<LazyBody<U>>>> + WasmCompatSend + 'static
    where
        T: Into<Bytes> + WasmCompatSend,
        U: From<Bytes> + WasmCompatSend + 'static,
    {
        let response = self.0.send::<T, Bytes>(req);
        async move {
            let (parts, body) = response.await?.into_parts();
            let body: LazyBody<U> =
                Box::pin(async move { Ok(U::from(flatten_content(body.await?))) });
            Ok(Response::from_parts(parts, body))
        }
    }

    fn send_multipart<U>(
        &self,
        req: Request<MultipartForm>,
    ) -> impl Future<Output = http_client::Result<Response<LazyBody<U>>>> + WasmCompatSend + 'static
    where
        U: From<Bytes> + WasmCompatSend + 'static,
    {
        self.0.send_multipart(req)
    }

    // shortcut: streamed chunks are passed through unchanged; the audit paths
    // never stream. Normalise SSE deltas too if a streaming caller appears.
    fn send_streaming<T>(
        &self,
        req: Request<T>,
    ) -> impl Future<Output = http_client::Result<StreamingResponse>> + WasmCompatSend
    where
        T: Into<Bytes> + WasmCompatSend,
    {
        self.0.send_streaming(req)
    }
}

/// Rewrites every list-shaped `choices[].message.content` to the
/// concatenation of its `text` blocks. Any other body is returned untouched.
fn flatten_content(body: Bytes) -> Bytes {
    let Ok(mut json) = serde_json::from_slice::<Value>(&body) else {
        return body;
    };
    let mut changed = false;
    if let Some(choices) = json.get_mut("choices").and_then(Value::as_array_mut) {
        for choice in choices {
            let Some(content) = choice.pointer_mut("/message/content") else {
                continue;
            };
            if let Value::Array(blocks) = content {
                let text: String = blocks
                    .iter()
                    .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|b| b.get("text").and_then(Value::as_str))
                    .collect();
                *content = Value::String(text);
                changed = true;
            }
        }
    }
    if !changed {
        return body;
    }
    serde_json::to_vec(&json).map_or(body, Bytes::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn content_of(body: Bytes) -> Value {
        serde_json::from_slice::<Value>(&body).unwrap()["choices"][0]["message"]["content"].clone()
    }

    #[test]
    fn list_content_keeps_only_text_blocks() {
        let body = json!({"choices":[{"message":{"role":"assistant","content":[
            {"type":"thinking","thinking":[{"type":"text","text":"{\"verdict\":\"pass\"}"}]},
            {"type":"text","text":"[{\"criterion_id\":\"1.1\","},
            {"type":"text","text":"\"verdict\":\"fail\"}]"}
        ]}}]});
        let out = flatten_content(Bytes::from(body.to_string()));
        assert_eq!(
            content_of(out),
            json!("[{\"criterion_id\":\"1.1\",\"verdict\":\"fail\"}]")
        );
    }

    #[test]
    fn thinking_only_content_becomes_empty_never_a_verdict() {
        let body = json!({"choices":[{"message":{"content":[
            {"type":"thinking","thinking":[{"type":"text","text":"{\"verdict\":\"pass\"}"}]}
        ]}}]});
        assert_eq!(
            content_of(flatten_content(Bytes::from(body.to_string()))),
            json!("")
        );
    }

    #[test]
    fn string_content_and_non_json_bodies_are_untouched() {
        let body = Bytes::from(json!({"choices":[{"message":{"content":"ok"}}]}).to_string());
        assert_eq!(flatten_content(body.clone()), body);
        let raw = Bytes::from_static(b"not json");
        assert_eq!(flatten_content(raw.clone()), raw);
    }

    #[test]
    fn tool_call_responses_with_null_content_are_untouched() {
        let body = Bytes::from(
            json!({"choices":[{"message":{"content":null,"tool_calls":[{"id":"1"}]}}]}).to_string(),
        );
        assert_eq!(flatten_content(body.clone()), body);
    }
}
