//! 知识库文档分片上传（aetherupload-rust 内核接入）：预检 / 分片。
//!
//! 只复用插件内核，不挂它自带的公开路由；两条路由都要求平台登录 + KB 所属组织成员，
//! 且表单里的 `kb_id` 每次都要重新校验（预检与分片各一次，客户端两处都带）。
//! 上传只把文件落到 `{storage_dir}/kb/...`，不落库、不入队 —— 文档登记由
//! `POST /api/v1/app/kbs/{kb_id}/documents`（`source_type=file`）完成。
//!
//! 落盘位置：`{storage_dir}/{group_dir}/{按月子目录}/{md5}.{ext}`；插件返回的
//! `saved_path` 是 `kb_<子目录>_<文件名>`，提交文档时再换算成对象存储键
//! `kb/<子目录>/<文件名>`（见 `kb_submit`）。

use crate::app_auth::{AppAuth, AppUser};
use crate::config::AppConfig;
use crate::error::{ApiError, AppMultipart, ok};
use crate::hid;
use crate::state::AppState;
use aetherupload::json::{save_chunk_ok_to_json, upload_ok_to_json};
use aetherupload::util::extension_of;
use aetherupload::{
    ChunkBody, Config as UploadConfig, FormData, GroupConfig, MemoryInstantStore, Runtime,
    UploadController,
};
use axum::Json;
use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

use super::kb_shared as shared;

/// 上传分组名。**不能含下划线**：`saved_path` 是 `group_subdir_name` 三段式。
pub(crate) const KB_GROUP: &str = "kb";

/// 单文件上限 50 MiB；分片 1 MiB。
const KB_MAX_BYTES: u64 = 50 * 1024 * 1024;
const KB_CHUNK_BYTES: u64 = 1024 * 1024;

/// 允许的文档扩展名（小写）：处理器层白名单，插件分组白名单同源。
pub(crate) const KB_EXTS: [&str; 10] = [
    "pdf", "docx", "xlsx", "pptx", "md", "markdown", "txt", "html", "htm", "csv",
];

/// 按 `[storage] dir` 装配知识库上传运行时（与头像运行时同构，根目录不同）。
pub fn build_kb_runtime(cfg: &AppConfig) -> Result<Arc<Runtime>, String> {
    // docx/xlsx/pptx 是 zip 容器：插件按魔数反查扩展名得到 "zip"，分组白名单必须放行 zip
    // 否则末片 415；客户端侧的扩展名闸门只看 KB_EXTS（preprocess/chunk 各有一次），zip 进不来。
    let mut exts: Vec<String> = KB_EXTS.iter().map(|e| e.to_string()).collect();
    exts.push("zip".to_string());
    let config = UploadConfig {
        root_dir: cfg.storage_dir().to_string(),
        instant_completion: true,
        chunk_size: KB_CHUNK_BYTES,
        // 默认黑名单含 html/htm；KB 白名单明确要它们，故清空黑名单、由白名单把关。
        forbidden_extensions: Vec::new(),
        groups: BTreeMap::from([(
            KB_GROUP.to_string(),
            GroupConfig {
                group_dir: KB_GROUP.to_string(),
                resource_maxsize: KB_MAX_BYTES,
                resource_extensions: exts,
                event_before_upload_complete: false,
                event_upload_complete: false,
            },
        )]),
        ..UploadConfig::default()
    };
    let runtime = Runtime::new(config, "").map_err(|e| {
        format!(
            "初始化知识库上传运行时失败（[storage] dir = {}）: {e}",
            cfg.storage_dir()
        )
    })?;
    for dir in [
        runtime.upload_root().join(KB_GROUP),
        runtime.upload_root().join("_header"),
    ] {
        std::fs::create_dir_all(&dir).map_err(|e| {
            format!(
                "创建上传目录 {} 失败（[storage] dir = {}）: {e}",
                dir.display(),
                cfg.storage_dir()
            )
        })?;
    }
    Ok(Arc::new(
        runtime.with_instant(Arc::new(MemoryInstantStore::new())),
    ))
}

/// `POST /api/v1/app/kb-upload/preprocess` —— 校验参数、判秒传、建临时文件。
pub async fn preprocess(
    State(state): State<AppState>,
    auth: AppAuth,
    AppMultipart(mut multipart): AppMultipart,
) -> Result<Json<Value>, ApiError> {
    crate::feature::ensure(
        state.cfg.features.platform_file_upload_enabled,
        "platform_file_upload_enabled",
    )?;
    state.app_rates.check_upload(auth.user_id).await?;
    let form = read_form(&mut multipart).await?;
    authorize(&state, &auth.0, &form).await?;

    let ext = extension_of(form.text("resource_name").unwrap_or(""));
    if !KB_EXTS.contains(&ext.as_str()) {
        return Err(shared::unsupported_type());
    }
    let request = form.to_preprocess_request();
    let result = run_kernel(&state, move |runtime| {
        UploadController::new(runtime).preprocess(&request)
    })
    .await?;
    match result {
        Ok(parsed) => Ok(ok(plugin_json(&upload_ok_to_json(&parsed))?)),
        Err(problem) => Err(crate::api::v1::avatar::problem_to_api_error(problem)),
    }
}

/// `POST /api/v1/app/kb-upload/chunk` —— 逐片追加；末片组装完成返回 `saved_path`。
pub async fn chunk(
    State(state): State<AppState>,
    auth: AppAuth,
    AppMultipart(mut multipart): AppMultipart,
) -> Result<Json<Value>, ApiError> {
    crate::feature::ensure(
        state.cfg.features.platform_file_upload_enabled,
        "platform_file_upload_enabled",
    )?;
    state.app_rates.check_upload(auth.user_id).await?;
    let form = read_form(&mut multipart).await?;
    authorize(&state, &auth.0, &form).await?;

    if let Some(ext) = form.text("resource_ext") {
        let ext = ext.trim().to_ascii_lowercase();
        if !ext.is_empty() && !KB_EXTS.contains(&ext.as_str()) {
            return Err(shared::unsupported_type());
        }
    }
    let request = form.to_save_chunk_request();
    let result = run_kernel(&state, move |runtime| {
        UploadController::new(runtime).save_chunk(&request)
    })
    .await?;
    match result {
        Ok(parsed) => Ok(ok(plugin_json(&save_chunk_ok_to_json(&parsed))?)),
        Err(problem) => Err(crate::api::v1::avatar::problem_to_api_error(problem)),
    }
}

/// 每次请求都校验 `kb_id`：解码 → KB 存在 → 当前用户是 KB 所属组织成员（否则 404）。
async fn authorize(state: &AppState, user: &AppUser, form: &FormData) -> Result<(), ApiError> {
    let raw = form.text("kb_id").map(str::trim).unwrap_or("");
    if raw.is_empty() {
        return Err(ApiError::BadRequest("缺少 kb_id".into()));
    }
    let kb_id = hid::dec(raw)?;
    let kb_row = shared::load_kb(state, kb_id).await?;
    let org_id = shared::row_i64(&kb_row, "org_id");
    super::require_member(state, user, org_id).await?;
    Ok(())
}

async fn run_kernel<T, F>(state: &AppState, job: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(Arc<Runtime>) -> T + Send + 'static,
{
    let runtime = state.kb_aether.clone();
    tokio::task::spawn_blocking(move || job(runtime))
        .await
        .map_err(|e| ApiError::internal(format!("上传任务执行失败: {e}")))
}

fn plugin_json(raw: &str) -> Result<Value, ApiError> {
    serde_json::from_str(raw)
        .map_err(|e| ApiError::internal(format!("解析上传响应失败: {e}（原文 {raw}）")))
}

/// multipart 表单 → 插件 `FormData`；`group` 服务端钉死为 `kb`。
async fn read_form(multipart: &mut Multipart) -> Result<FormData, ApiError> {
    let mut form = FormData::new();
    while let Some(field) = multipart.next_field().await.map_err(form_error)? {
        let Some(name) = field.name().map(str::to_string) else {
            continue;
        };
        if name == "resource_chunk" {
            let bytes = field.bytes().await.map_err(form_error)?;
            // 单片不可能超过 chunk_size（插件也会再查一遍）；先拦住避免把超大块读进内存。
            if bytes.len() as u64 > KB_CHUNK_BYTES {
                return Err(shared::coded(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "payload_too_large",
                    "错误：上传数据超过大小限制",
                ));
            }
            form.push_file(name, ChunkBody::Bytes(bytes.to_vec()));
        } else {
            let text = field.text().await.map_err(form_error)?;
            if name == "resource_size"
                && let Ok(n) = text.trim().parse::<u64>()
                && n > KB_MAX_BYTES
            {
                return Err(ApiError::BadRequest("文件不能超过 50 MB".into()));
            }
            form.push_text(name, text);
        }
    }
    form.push_text("group", KB_GROUP);
    Ok(form)
}

fn form_error(e: axum::extract::multipart::MultipartError) -> ApiError {
    ApiError::BadRequest(format!("上传表单解析失败: {e}"))
}
