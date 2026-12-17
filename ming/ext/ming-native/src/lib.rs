#[cfg(target_os = "android")]
mod android;
mod console;
#[cfg(feature = "gui")]
mod desktop;
pub mod engine;
#[cfg(feature = "gui")]
mod files;
#[cfg(any(target_os = "ios", all(test, not(feature = "gui"))))]
mod ios;
pub mod link;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(feature = "gui")]
mod menu;
pub mod snapshot;
pub mod update;
#[cfg(feature = "gui")]
mod vault;

#[cfg(feature = "gui")]
mod gui {
    use super::{engine, link};
    use nsh_core::prelude::*;
    use serde_json::{Value, json};
    use std::sync::LazyLock;
    use tokio::sync::Mutex;
    use uuid::Uuid;

    #[native_module("ming-native")]
    fn native(registry: &mut Registry) {
        super::update::install_transport();
        registry.module::<Ming>();
    }

    static STATE: LazyLock<Mutex<engine::State>> = LazyLock::new(Default::default);

    #[module]
    /// Network commands and setup link validation.
    pub struct Ming;

    #[module]
    impl Ming {
        /// Create an installation identifier.
        pub fn machine() -> String {
            Uuid::new_v4().to_string()
        }
        /// Get the server without disclosing the token or making a request.
        pub fn preview(input: String) -> String {
            link::parse(&input).map(|p| p.0).unwrap_or_default()
        }
        /// Decode exactly one setup code from a camera image.
        pub async fn scan(bytes: Vec<u8>) -> String {
            blocking(move || link::decode(bytes).unwrap_or_default())
                .await
                .unwrap_or_default()
        }
        /// Choose a file and hash it incrementally before offering it for transfer.
        pub async fn pick_transfer(limit: f64) -> String {
            use nsh_core::{element::pick_paths, file_dialog::OpenDialog};
            let path = match pick_paths(OpenDialog::files()).await {
                Ok(Some(paths)) => paths.into_iter().next(),
                Ok(None) => return "null".into(),
                Err(_) => return json!({"error":"failed"}).to_string(),
            };
            let Some(path) = path else {
                return "null".into();
            };
            blocking(move || {
                let source = if cfg!(any(target_os = "ios", target_os = "android")) {
                    super::files::Source::AppCopy
                } else {
                    super::files::Source::Local
                };
                match super::files::stage(&path, source, limit as u64) {
                    Ok(value) => value.to_string(),
                    Err(error) if error.to_string() == "fileSize" => {
                        json!({"error":"fileSize"}).to_string()
                    }
                    Err(_) => json!({"error":"failed"}).to_string(),
                }
            })
            .await
            .unwrap_or_else(|_| json!({"error":"failed"}).to_string())
        }
        /// Execute one serialized client operation and return JSON.
        pub async fn command(action: String, params: String) -> String {
            background(async move {
                if action == "updateMode" {
                    return json!({ "mode": blocking(super::update::install_mode).await.unwrap_or("manual") })
                        .to_string();
                }
                if action == "updates" {
                    return super::update::check()
                        .await
                        .unwrap_or_else(|_| json!({"error":"updateFailed"}))
                        .to_string();
                }
                let input: Value = serde_json::from_str(&params).unwrap_or_default();
                match STATE.lock().await.dispatch(&action, &input).await {
                    Ok(v) => v.to_string(),
                    Err(e) => {
                        let key = match e.to_string().as_str() {
                            "vault" => "vault",
                            "vpn" => "vpn",
                            "tunDenied" => "tunDenied",
                            "serviceFailed" => "serviceFailed",
                            "fileSize" => "fileSize",
                            "fileCapacity" => "fileCapacity",
                            "badCidr" => "badCidr",
                            "conflict" => "conflict",
                            "expired" => "expired",
                            "denied" => "denied",
                            "pending" => "pending",
                            "invalid" => "invalid",
                            "missingDevice" => "missingDevice",
                            "login" | "sessionExpired" => "loginRequired",
                            _ => "failed",
                        };
                        json!({"error":key}).to_string()
                    }
                }
            })
            .await
            .unwrap_or_else(|_| r#"{"error":"failed"}"#.into())
        }
    }
}
#[cfg(feature = "gui")]
pub use gui::*;

#[cfg(test)]
mod tests;
