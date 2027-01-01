use sheprd_demo::github::{DemoGitHub, Reply};
use sheprd_github::{Transport, TransportMethod, TransportRequest, TransportResponse};

pub(super) struct GitHubAdapter(pub(super) DemoGitHub);

impl Transport for GitHubAdapter {
    fn send(&self, request: TransportRequest<'_>) -> sheprd_github::Result<TransportResponse> {
        let method = match request.method {
            TransportMethod::Get => "GET",
            TransportMethod::Post => "POST",
            TransportMethod::Put => "PUT",
        };
        Ok(match self.0.handle(method, request.path, request.body) {
            Reply::Json(status, value) => TransportResponse::json(status, &value),
            Reply::Text(status, text) => TransportResponse::text(status, text),
        })
    }
}
