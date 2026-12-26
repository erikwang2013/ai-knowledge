//! LLM 用量记账：`usage_log` 明细 + `usage_daily` 日汇总，同一事务写入。

use bee_orm::Value;
use bee_orm::pool::mysql::Pool;

/// 记一次用量：插 `usage_log` + upsert `usage_daily`；任一失败整体回滚。
#[allow(clippy::too_many_arguments)]
pub async fn record_usage(
    pool: &Pool,
    org_id: i64,
    user_id: i64,
    model_id: i64,
    kind: &str,
    prompt_tokens: i64,
    completion_tokens: i64,
    ref_id: i64,
) -> Result<(), String> {
    let log_id = crate::snowflake::next_id()?;
    let daily_id = crate::snowflake::next_id()?;
    let now = chrono::Local::now().naive_local();
    let stat_date = now.date().format("%Y-%m-%d").to_string();

    let mut conn = pool
        .get()
        .await
        .map_err(|e| format!("获取数据库连接失败: {e}"))?;
    conn.begin()
        .await
        .map_err(|e| format!("开启事务失败: {e}"))?;
    let result: Result<(), bee_orm::OrmError> = async {
        conn.execute(
            "INSERT INTO erik_usage_log (id, org_id, user_id, model_id, kind, prompt_tokens, \
             completion_tokens, ref_id, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            &[
                Value::from(log_id),
                Value::from(org_id),
                Value::from(user_id),
                Value::from(model_id),
                Value::from(kind),
                Value::from(prompt_tokens),
                Value::from(completion_tokens),
                Value::from(ref_id),
                Value::from(now),
            ],
        )
        .await?;
        conn.execute(
            "INSERT INTO erik_usage_daily (id, org_id, stat_date, model_id, kind, requests, \
             prompt_tokens, completion_tokens) VALUES (?, ?, ?, ?, ?, 1, ?, ?) \
             ON DUPLICATE KEY UPDATE requests = requests + 1, \
             prompt_tokens = prompt_tokens + VALUES(prompt_tokens), \
             completion_tokens = completion_tokens + VALUES(completion_tokens)",
            &[
                Value::from(daily_id),
                Value::from(org_id),
                Value::from(stat_date.as_str()),
                Value::from(model_id),
                Value::from(kind),
                Value::from(prompt_tokens),
                Value::from(completion_tokens),
            ],
        )
        .await?;
        Ok(())
    }
    .await;
    match result {
        Ok(()) => conn
            .commit()
            .await
            .map_err(|e| format!("提交事务失败: {e}")),
        Err(e) => {
            let _ = conn.rollback().await;
            Err(format!("记录用量失败: {e}"))
        }
    }
}
