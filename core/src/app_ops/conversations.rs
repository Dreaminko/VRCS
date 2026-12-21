use std::sync::Arc;

use crate::conversation_catalog::publish_catalog;
use crate::conversation_titles::{self, TitleServiceContext};
use crate::db::db_call;
use crate::runtime::ServiceContext;

pub(crate) fn title_service_context(state: &ServiceContext) -> TitleServiceContext {
    TitleServiceContext {
        config: Arc::clone(&state.config.config),
        db: Arc::clone(&state.content.db),
        conversation_catalog_tx: state.content.conversation_catalog_tx.clone(),
        conversation_title_slots: Arc::clone(&state.content.conversation_title_slots),
        local_llama_runtime: Arc::clone(&state.content.local_llama_runtime),
        http: state.integrations.http.clone(),
    }
}

pub(crate) async fn archive_active_conversation(
    state: ServiceContext,
) -> crate::error::AppResult<crate::db::conversations::ConversationCatalog> {
    let (auto_title, auto_summary) = {
        let config = state.config.config.read().expect("config lock");
        let configured = conversation_titles::configuration(&config).is_some();
        (
            configured && config.conversation_titles.auto_generate,
            configured && config.conversation_titles.auto_generate_summary,
        )
    };
    let conversation_catalog = state.content.conversation_catalog_tx.clone();
    let (catalog, title_job, summary_job) = db_call(Arc::clone(&state.content.db), move |db| {
        let (catalog, title_job, summary_job) =
            db.create_conversation_with_title(auto_title, auto_summary)?;
        publish_catalog(&conversation_catalog, &catalog);
        Ok((catalog, title_job, summary_job))
    })
    .await?;
    let title_ctx = title_service_context(&state);
    if let Some(job) = title_job {
        conversation_titles::spawn(title_ctx.clone(), job, true);
    }
    if let Some(job) = summary_job {
        conversation_titles::spawn_summary(title_ctx, job, true);
    }
    Ok(catalog)
}
