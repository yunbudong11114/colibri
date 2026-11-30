//! Context snapshots, bounded recovery checkpoints, usage budgets and compaction.
use super::{AgentSession, CompactError};
use crate::context::{
    append_summary, compact_prompt_message, estimate_model_input_tokens, format_model_summary,
    summarize_messages, COMPACT_SYSTEM_PROMPT,
};
use crate::messages::{Message, ModelLimits};
use crate::model_history::MAX_SNAPSHOT_HISTORY_BYTES;
use crate::model_history::{ContextUpdate, ModelHistory};

impl AgentSession {
    pub(super) fn sync_runtime_context(
        &mut self,
        memory: &str,
        skills: &str,
        before_message: usize,
    ) {
        let mut text = crate::model_history::runtime_context(memory, skills);
        let cwd = self
            .working_directory
            .clone()
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        text += &format!("\n\nRuntime facts: os={}, arch={}, cwd={}. Shell is non-interactive. Tool availability is defined by the current schemas.", std::env::consts::OS, std::env::consts::ARCH, cwd.display());
        #[cfg(unix)]
        {
            text += &format!(" uid={}", unsafe { libc::geteuid() });
            let context = crate::tools::ToolContext::new(self.config.clone(), cwd)
                .with_runtime_home(self.runtime_home.clone())
                .with_scope(
                    self.transcript_metadata
                        .get("session_key")
                        .cloned()
                        .unwrap_or_else(|| "local".into()),
                );
            text += &format!("\n{}", crate::tasks::summary(&context));
            for job in crate::jobs::list(&context).iter().take(3) {
                text += &format!(
                    "\nBackground job {}: {}. Use shell.poll before reporting its outcome.",
                    job.job_id, job.status
                );
            }
        }
        crate::secrets::redact_tool_output(&self.config, &mut text);
        if self
            .context_updates
            .last()
            .is_some_and(|update| update.text == text)
        {
            return;
        }
        let update = ContextUpdate {
            before_message,
            text,
        };
        self.write_transcript("runtime_context", serde_json::json!({"update": &update}));
        self.context_updates.push(update);
    }

    pub(super) fn history_snapshot(&self) -> ModelHistory {
        ModelHistory {
            last_usage: self.usage_anchor.clone(),
            messages: self.messages.clone(),
            summary: self.summary.clone(),
            context_updates: self.context_updates.clone(),
        }
    }

    pub(super) fn write_model_checkpoint(&mut self, name: &str, mut payload: serde_json::Value) {
        if self.transcript.is_none() {
            return;
        }
        payload["history"] = serde_json::to_value(self.history_snapshot()).unwrap_or_default();
        self.write_transcript(name, payload);
    }

    pub(super) fn restore_history_once(&mut self) {
        if self.history_loaded {
            return;
        }
        self.history_loaded = true;
        if let Some(loader) = self.history_loader.take() {
            let history = loader();
            self.usage_anchor = history
                .last_usage
                .filter(|u| u.model_key == self.usage_model_key());
            let offset = self.messages.len();
            self.messages.extend(history.messages);
            if self.summary.is_empty() {
                self.summary = history.summary;
            }
            self.context_updates
                .extend(history.context_updates.into_iter().map(|mut update| {
                    update.before_message += offset;
                    update
                }));
        }
        self.notify_context_meter();
        self.write_model_checkpoint("model_seed", serde_json::json!({}));
    }

    pub(super) fn model_messages(&self) -> Vec<Message> {
        crate::model_history::assemble(&self.messages, &self.summary, &self.context_updates)
    }

    pub(super) fn compact_for_completion_if_needed(&mut self, _tools: &[serde_json::Value]) {
        if crate::model_history::context_bytes(&self.context_updates) > MAX_SNAPSHOT_HISTORY_BYTES {
            if let Some(mut latest) = self.context_updates.pop() {
                latest.before_message = 0;
                self.context_updates.clear();
                self.context_updates.push(latest);
                self.usage_anchor = None;
                self.write_transcript(
                    "runtime_context_rebased",
                    serde_json::json!({"updates": &self.context_updates}),
                );
                self.write_transcript("context_usage", serde_json::json!({"usage":null}));
                self.notify_context_meter();
            }
        }
        let threshold = self.compaction_token_threshold();
        if self.usage_anchor.as_ref().is_some_and(|usage| {
            usage.model_key == self.usage_model_key() && usage.total_tokens >= threshold
        }) && !self.messages.is_empty()
        {
            self.compact_now("threshold");
        }
    }

    pub(super) fn compact_now(&mut self, reason: &str) -> bool {
        let latest_user = self
            .messages
            .iter()
            .rposition(|m| m.role == "user")
            .unwrap_or(0);
        if latest_user == 0 {
            return false;
        }
        self.notify_activity("compacting");
        let threshold = self.compaction_token_threshold();
        let target = if reason == "manual" || reason == "overflow" {
            0
        } else {
            (threshold / 3).min(8192)
        };
        let mut start = latest_user;
        if target > 0 {
            for index in (0..latest_user).rev() {
                if self.messages[index].role == "user" {
                    if estimate_model_input_tokens(&self.messages[index..]) > target {
                        break;
                    }
                    start = index;
                }
            }
        }
        if start == 0 {
            start = latest_user;
        }
        let mut old = std::mem::take(&mut self.messages);
        self.messages = old.split_off(start);
        let removed_bytes = old.iter().map(|m| m.content.len()).sum::<usize>();
        let (addition, mode) = self.compact_messages(&old);
        self.summary = if mode == "model" {
            addition.chars().take(12000).collect()
        } else {
            append_summary(&self.summary, &addition, 12000)
        };
        drop(old);
        if let Some(mut latest) = self.context_updates.pop() {
            latest.before_message = 0;
            self.context_updates.clear();
            self.context_updates.push(latest);
        }
        self.usage_anchor = None;
        self.notify_context_meter();
        self.write_model_checkpoint(
            "context_compact",
            serde_json::json!({
                "removed_messages": start,
                "compacted_messages": start,
                "kept_messages": self.messages.len(),
                "removed_bytes": removed_bytes,
                "mode": mode,
                "reason": reason,
                "summary_chars": self.summary.chars().count(),
                "summary": &self.summary
            }),
        );
        if reason != "manual" {
            self.notify_activity("thinking");
        }
        true
    }

    pub(super) fn compaction_token_threshold(&self) -> usize {
        let budget = if self.config.session.input_context_tokens > 0 {
            self.config.session.input_context_tokens
        } else {
            self.request_capabilities.context_window
        };
        let threshold = (budget.saturating_mul(4) / 5).max(1);
        if self.request_capabilities.source == "fallback" {
            threshold
        } else {
            threshold.min(self.request_capabilities.compaction_threshold())
        }
    }

    pub(super) fn usage_model_key(&self) -> String {
        crate::context_meter::model_key(&self.config.model)
    }

    pub(super) fn update_usage_anchor(
        &mut self,
        response: &crate::messages::ModelResponse,
        _tools: &[serde_json::Value],
    ) {
        let Some(usage) = &response.usage else {
            self.usage_anchor = None;
            self.write_transcript("context_usage", serde_json::json!({"usage":null}));
            self.notify_context_meter();
            return;
        };
        let total = usage
            .input_tokens
            .saturating_add(usage.cache_read_tokens)
            .saturating_add(usage.cache_write_tokens)
            .saturating_add(usage.output_tokens);
        if total == 0 {
            self.usage_anchor = None;
            self.write_transcript("context_usage", serde_json::json!({"usage":null}));
            self.notify_context_meter();
            return;
        }
        self.usage_anchor = Some(crate::model_history::ContextUsage {
            total_tokens: total,
            model_key: self.usage_model_key(),
        });
        self.write_transcript(
            "context_usage",
            serde_json::json!({"usage":self.usage_anchor}),
        );
        self.notify_context_meter();
    }

    pub(super) fn compact_messages(&mut self, messages: &[Message]) -> (String, String) {
        if self.should_model_compact() {
            match self.try_model_compact(messages) {
                Ok(addition) => return (addition, "model".to_string()),
                Err(error) => {
                    self.write_transcript(
                        "context_compact_error",
                        serde_json::json!({
                            "error_type": error.error_type,
                            "message": error.message,
                            "fallback": true,
                        }),
                    );
                }
            }
        }
        (summarize_messages(messages, 160), "fallback".to_string())
    }

    pub(super) fn should_model_compact(&self) -> bool {
        self.config.model.provider != "fake"
    }

    pub(super) fn try_model_compact(
        &mut self,
        messages: &[Message],
    ) -> Result<String, CompactError> {
        let prompt = compact_prompt_message(&self.summary, messages);
        let mut model = self
            .model
            .lock()
            .map_err(|_| CompactError::new("PoisonError", "model lock poisoned"))?;
        let response = model
            .complete(
                &[prompt],
                &[],
                COMPACT_SYSTEM_PROMPT,
                &ModelLimits {
                    timeout_seconds: self.config.model.timeout_seconds,
                    max_output_tokens: self.request_capabilities.max_output_tokens.min(2048),
                },
            )
            .map_err(|error| CompactError::new("RuntimeError", error))?;
        if !response.tool_calls.is_empty() {
            return Err(CompactError::new(
                "RuntimeError",
                "compact response included tool calls",
            ));
        }
        let addition = format_model_summary(&response.text);
        if addition.is_empty() {
            return Err(CompactError::new(
                "RuntimeError",
                "compact response was empty",
            ));
        }
        Ok(addition)
    }
}
