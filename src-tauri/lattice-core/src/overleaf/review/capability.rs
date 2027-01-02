use super::*;
use crate::overleaf::api;

pub(super) fn is_auth_redirect(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if lower.contains("/session/new") || lower.contains("/sessions/new") {
        return true;
    }
    lower.split('/').any(|seg| {
        matches!(
            seg,
            "login"
                | "log-in"
                | "logon"
                | "signin"
                | "sign-in"
                | "sign_in"
                | "sso"
                | "auth"
                | "saml"
                | "oauth"
                | "oidc"
                | "openid"
                | "cas"
                | "idp"
                | "adfs"
                | "shibboleth"
                | "realms"
                | "federation"
        )
    })
}

fn same_origin(host: &str, url: &reqwest::Url) -> bool {
    reqwest::Url::parse(host).ok().is_some_and(|expected| {
        expected.scheme() == url.scheme()
            && expected.host_str() == url.host_str()
            && expected.port_or_known_default() == url.port_or_known_default()
    })
}

pub(super) fn classify_users_response(body: &Value) -> crate::overleaf_rt::TrackChangesCapability {
    use crate::overleaf_rt::TrackChangesCapability;
    match body {
        Value::Array(items) if !items.is_empty() && items.iter().all(Value::is_object) => {
            TrackChangesCapability::Supported
        }
        Value::Object(map)
            if !map.contains_key("error")
                && !map.contains_key("errors")
                && !map.contains_key("message")
                && map
                    .get("users")
                    .and_then(Value::as_array)
                    .is_some_and(|arr| !arr.is_empty() && arr.iter().all(Value::is_object)) =>
        {
            TrackChangesCapability::Supported
        }
        _ => TrackChangesCapability::Unknown,
    }
}

pub(super) fn verify_project_page_response(
    host: &str, project_id: &str, url: &reqwest::Url, status: StatusCode,
) -> Result<crate::overleaf_rt::TrackChangesCapability, String> {
    use crate::overleaf_rt::{TrackChangesCapability, SESSION_EXPIRED};
    if !same_origin(host, url) || is_auth_redirect(url.path()) || status == StatusCode::UNAUTHORIZED
    {
        return Err(SESSION_EXPIRED.to_string());
    }
    if status == StatusCode::FORBIDDEN || status == StatusCode::NOT_FOUND {
        return Err("This Overleaf account can no longer open the project.".to_string());
    }
    if status.is_success() {
        let expected_path = format!("/project/{project_id}");
        if url.path().trim_end_matches('/') != expected_path {
            return Ok(TrackChangesCapability::Unknown);
        }
        return Ok(TrackChangesCapability::Unsupported);
    }
    Err(format!("Overleaf returned HTTP {status} for the Track Changes check."))
}

pub(super) fn is_overleaf_project_html(
    content_type: Option<&str>, body: &str, _project_id: &str,
) -> bool {
    let is_html = content_type.is_some_and(|ct| ct.to_ascii_lowercase().contains("text/html"));
    if !is_html {
        return false;
    }
    let has_csrf =
        api::meta_content(body, "ol-csrfToken").is_some_and(|value| !value.trim().is_empty());
    if !has_csrf {
        return false;
    }
    let is_placeholder_user = |value: &str| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "anonymous-user" | "null" | "undefined" | "{}"
        )
    };
    let raw_user_id = api::meta_content(body, "ol-user_id");
    if raw_user_id.as_deref().is_some_and(is_placeholder_user) {
        return false;
    }
    let has_user_id = raw_user_id.is_some_and(|value| !value.trim().is_empty());
    let has_user_json = api::meta_content(body, "ol-user").is_some_and(|value| {
        serde_json::from_str::<Value>(value.trim())
            .ok()
            .and_then(|v| v.as_object().cloned())
            .is_some_and(|obj| {
                ["id", "_id", "email"].iter().any(|key| {
                    obj.get(*key).and_then(Value::as_str).is_some_and(|s| {
                        let trimmed = s.trim();
                        !trimmed.is_empty()
                            && !is_placeholder_user(trimmed)
                            && (*key != "email" || trimmed.contains('@'))
                    })
                })
            })
    });
    let has_user_email = api::meta_content(body, "ol-usersEmail").is_some_and(|value| {
        let trimmed = value.trim();
        !trimmed.is_empty() && !is_placeholder_user(trimmed) && trimmed.contains('@')
    });
    has_user_id || has_user_json || has_user_email
}

/// Non-mutating REST probe used by manual/auto Refresh when the realtime
/// channel cannot prove whether this project supports Track Changes.
///
/// Does not write `.research/overleaf-sync.json`; callers persist the result
/// under an exclusive project lease so concurrent syncs are never clobbered.
pub fn probe_track_changes_capability(
    config_dir: &Path, root: &Path,
) -> Result<crate::overleaf_rt::TrackChangesCapability, String> {
    probe_track_changes_capability_with_project(config_dir, root).map(|(_, cap)| cap)
}

/// Like [`probe_track_changes_capability`], also returning the exact
/// `project_id` that was probed so callers can prevent A→B→A relink races.
pub fn probe_track_changes_capability_with_project(
    config_dir: &Path, root: &Path,
) -> Result<(String, crate::overleaf_rt::TrackChangesCapability), String> {
    use crate::overleaf_rt::{TrackChangesCapability, SESSION_EXPIRED};
    let remote = Remote::open(config_dir, root)?;
    let response = remote.get_raw("/changes/users", 20)?;
    let status = response.status();
    if !same_origin(remote.host(), response.url())
        || is_auth_redirect(response.url().path())
        || status == StatusCode::UNAUTHORIZED
    {
        return Err(SESSION_EXPIRED.to_string());
    }
    let expected_path = format!("/project/{}/changes/users", remote.project_id());
    let on_expected_path = response.url().path().trim_end_matches('/') == expected_path;
    let capability = if status.is_success() {
        if !on_expected_path {
            TrackChangesCapability::Unknown
        } else {
            match response.json::<Value>() {
                Ok(body) => classify_users_response(&body),
                Err(_) => TrackChangesCapability::Unknown,
            }
        }
    } else if status == StatusCode::PAYMENT_REQUIRED {
        if on_expected_path {
            TrackChangesCapability::Unsupported
        } else {
            TrackChangesCapability::Unknown
        }
    } else if status == StatusCode::FORBIDDEN || status == StatusCode::NOT_FOUND {
        if !on_expected_path {
            TrackChangesCapability::Unknown
        } else {
            // Verify origin, session validity, exact project path, and Overleaf HTML
            // before treating 403/404 as "project plan does not include Track Changes".
            let project_resp = remote.get_html_raw("", 15)?;
            let project_status = project_resp.status();
            let project_url = project_resp.url().clone();
            match verify_project_page_response(
                remote.host(),
                remote.project_id(),
                &project_url,
                project_status,
            ) {
                Ok(TrackChangesCapability::Unsupported) => {
                    let ct = project_resp
                        .headers()
                        .get(reqwest::header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string);
                    let mut buf = Vec::new();
                    if std::io::Read::read_to_end(
                        &mut std::io::Read::take(project_resp, 256 * 1024),
                        &mut buf,
                    )
                    .is_err()
                    {
                        TrackChangesCapability::Unknown
                    } else {
                        let body = String::from_utf8_lossy(&buf);
                        if is_overleaf_project_html(ct.as_deref(), &body, remote.project_id()) {
                            TrackChangesCapability::Unsupported
                        } else {
                            TrackChangesCapability::Unknown
                        }
                    }
                }
                Ok(cap) => cap,
                Err(err) if err == SESSION_EXPIRED => return Err(err),
                Err(err)
                    if project_status.is_success()
                        || project_status == StatusCode::UNAUTHORIZED
                        || project_status == StatusCode::FORBIDDEN
                        || project_status == StatusCode::NOT_FOUND =>
                {
                    return Err(err);
                }
                Err(_) => {
                    return Err(
                        expect_success(project_resp, "for the Track Changes check").unwrap_err()
                    )
                }
            }
        }
    } else {
        let err_msg = expect_success(response, "for the Track Changes check").unwrap_err();
        return Err(err_msg);
    };
    Ok((remote.project_id().to_string(), capability))
}
