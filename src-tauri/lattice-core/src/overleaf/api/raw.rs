use super::*;

impl Remote {
    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn project_id(&self) -> &str {
        &self.state.project_id
    }

    /// GET without converting HTTP 401/403 into `SESSION_EXPIRED`, so callers
    /// that distinguish feature-unavailable 403 from dead cookies can inspect status.
    pub fn get_raw(&self, path: &str, timeout_secs: u64) -> Result<Response, String> {
        send_with_retries(self.request(&http_client(timeout_secs)?, Method::GET, path, None))
            .map_err(|e| {
                let e = error_chain(&e);
                format!("Could not reach Overleaf: {e}")
            })
    }

    /// GET an HTML page without forcing `Accept: application/json` or converting
    /// 401/403 into `SESSION_EXPIRED`.
    pub fn get_html_raw(&self, path: &str, timeout_secs: u64) -> Result<Response, String> {
        let req = self
            .request(&http_client(timeout_secs)?, Method::GET, path, None)
            .header(ACCEPT, "text/html,application/xhtml+xml,*/*;q=0.8");
        send_with_retries(req).map_err(|e| {
            let e = error_chain(&e);
            format!("Could not reach Overleaf: {e}")
        })
    }
}
