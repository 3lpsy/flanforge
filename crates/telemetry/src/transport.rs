use std::{fmt, sync::Arc};

use crate::worker::EXPORT_TIMEOUT;
use http::HeaderMap;
use opentelemetry_proto::{
    tonic::collector::trace::v1::{ExportTraceServiceRequest, ExportTraceServiceResponse},
    transform::{
        common::tonic::ResourceAttributesWithSchema,
        trace::tonic::group_spans_by_resource_and_scope,
    },
};
use opentelemetry_sdk::{
    Resource,
    error::{OTelSdkError, OTelSdkResult},
    trace::{SpanData, SpanExporter},
};
use prost::Message;

pub(crate) struct ExportClient {
    endpoint: String,
    client: reqwest::Client,
    headers: HeaderMap,
    resource: ResourceAttributesWithSchema,
}

impl fmt::Debug for ExportClient {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("ExportClient([private configuration])")
    }
}

// Why a batch was lost, in words an operator can act on. Never the endpoint or a header.
fn failure(reason: &str) -> OTelSdkError {
    OTelSdkError::InternalFailure(reason.to_owned())
}

// Without its URL: the endpoint's path may name a tenant, and the host is logged apart.
fn unsent(error: reqwest::Error) -> OTelSdkError {
    if error.is_timeout() {
        return failure("no answer within two seconds");
    }
    let chain = error_chain(&error.without_url());
    failure(&format!("the collector could not be reached: {chain}"))
}

impl ExportClient {
    pub(crate) fn new(endpoint: &str, headers: HeaderMap) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .dns_resolver(Arc::new(crate::dns::Resolver::default()))
            .timeout(EXPORT_TIMEOUT)
            .connect_timeout(EXPORT_TIMEOUT)
            .build()
            .map_err(|_| "telemetry HTTPS client could not initialize")?;
        Ok(Self {
            endpoint: endpoint.into(),
            client,
            headers,
            resource: ResourceAttributesWithSchema::default(),
        })
    }
}

impl SpanExporter for ExportClient {
    async fn export(&self, batch: Vec<SpanData>) -> OTelSdkResult {
        let request = ExportTraceServiceRequest {
            resource_spans: group_spans_by_resource_and_scope(batch, &self.resource),
        };
        let body = request.encode_to_vec();
        if body.len() > 1024 * 1024 {
            return Err(failure("the batch is larger than 1 MiB"));
        }
        let mut response = self
            .client
            .post(&self.endpoint)
            .headers(self.headers.clone())
            .header("content-type", "application/x-protobuf")
            .body(body)
            .send()
            .await
            .map_err(unsent)?;
        let status = response.status().as_u16();
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(unsent)? {
            if chunk.len() > 65536 - bytes.len() {
                bytes.fill(0);
                return Err(failure("the collector's answer is larger than 64 KiB"));
            }
            bytes.extend_from_slice(&chunk);
        }
        let result = if (200..300).contains(&status) {
            let parsed = ExportTraceServiceResponse::decode(bytes.as_slice())
                .map_err(|_| failure("the collector's answer is not an OTLP response"))?;
            if parsed
                .partial_success
                .is_some_and(|value| value.rejected_spans > 0 || !value.error_message.is_empty())
            {
                Err(failure("the collector rejected spans of the batch"))
            } else {
                Ok(())
            }
        } else {
            Err(failure(&format!("the collector answered {status}")))
        };
        bytes.fill(0);
        result
    }

    fn set_resource(&mut self, resource: &Resource) {
        self.resource = resource.into();
    }
}

/// An error and its causes on one line, each said once; at most four causes deep.
fn error_chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    for _ in 0..4 {
        let Some(current) = cause else { break };
        let line = current.to_string();
        if !text.ends_with(&line) {
            text.push_str(": ");
            text.push_str(&line);
        }
        cause = current.source();
    }
    text
}
