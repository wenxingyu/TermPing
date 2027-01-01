use super::{antigravity, deepseek, grok, herdr, opencode, process_argv, safe_dirs};
use crate::adapter::{owned_argv, split_command};
use crate::{adapter, config, Error, InstallContext, Result, SourceId, Transport};
use serde_json::Value;

/// A managed entry can be incomplete or point to an executable that was moved.
/// Unlike hook_status, maintenance must still find those entries. Only recover
/// arguments from commands that pass the same ownership checks as installation.
pub fn managed_hook_context(
    id: SourceId,
    ctx: &InstallContext,
    updating: bool,
) -> Result<Option<InstallContext>> {
    let path = adapter(id).settings_path(ctx);
    let argv = match id {
        SourceId::Herdr => herdr::managed_argv(ctx)?,
        SourceId::Deepseek => deepseek::managed_argv(ctx)?,
        SourceId::Opencode => {
            config::read(&path)?.and_then(|bytes| opencode::managed_argv(&bytes, ctx))
        }
        SourceId::Grok | SourceId::Antigravity => {
            safe_dirs(&path, 2)?;
            let Some(root) = config::read_json(&path)? else {
                return Ok(None);
            };
            if id == SourceId::Grok {
                if !grok::owned(&root, ctx) {
                    return Ok(None);
                }
                process_argv(&root["hooks"]["Stop"][0]["hooks"][0])
            } else {
                let hook = &root[antigravity::NAME];
                if !antigravity::owned(hook, ctx) || (updating && hook["enabled"] == false) {
                    return Ok(None);
                }
                hook["Stop"][0]["command"].as_str().and_then(split_command)
            }
        }
        SourceId::Claude | SourceId::Gemini | SourceId::Codex | SourceId::Zcode => {
            let Some(root) = config::read_json(&path)? else {
                return Ok(None);
            };
            return block_context(&root["hooks"], id, ctx, updating);
        }
    };
    let saved = argv.map(|args| recover(ctx, &args));
    // DeepSeek's bundle lives in the selected data directory. Never redirect
    // a bundle edit to another profile based on its embedded launch arguments.
    if id == SourceId::Deepseek && saved.as_ref().is_some_and(|s| s.data_dir != ctx.data_dir) {
        return Err(Error::Conflict(
            "DeepSeek bundle belongs to a different profile".into(),
        ));
    }
    Ok(saved)
}

fn recover(ctx: &InstallContext, argv: &[String]) -> InstallContext {
    let mut result = ctx.clone();
    for pair in argv.windows(2) {
        match pair[0].as_str() {
            "--data-dir" => result.data_dir = pair[1].clone().into(),
            "--daemon-endpoint" => result.transport = Transport::Daemon(pair[1].clone().into()),
            _ => {}
        }
    }
    result
}

fn block_context(
    hooks: &Value,
    id: SourceId,
    ctx: &InstallContext,
    updating: bool,
) -> Result<Option<InstallContext>> {
    let mut result: Option<InstallContext> = None;
    let mut inspect = |entry: &Value| -> Result<()> {
        let argv = if id == SourceId::Zcode && entry["type"] == "process" {
            process_argv(entry)
        } else {
            entry["command"].as_str().and_then(split_command)
        };
        if let Some(argv) = argv.filter(|args| owned_argv(args, id, ctx)) {
            let existing = recover(ctx, &argv);
            if updating
                && result.as_ref().is_some_and(|old| {
                    old.data_dir != existing.data_dir || old.transport != existing.transport
                })
            {
                return Err(Error::Conflict(format!("conflicting {id} hook arguments")));
            }
            result = Some(existing);
        }
        Ok(())
    };
    if let Some(legacy) = hooks.as_array() {
        for entry in legacy {
            if id == SourceId::Claude || (id == SourceId::Gemini && entry["event"] == "AfterAgent")
            {
                inspect(entry)?;
            }
        }
    } else {
        let events = if id == SourceId::Zcode {
            if updating && hooks["enabled"] == false {
                return Ok(None);
            }
            &hooks["events"]
        } else {
            hooks
        };
        let names: &[&str] = match id {
            SourceId::Claude => &["Stop", "Notification"],
            SourceId::Gemini => &["AfterAgent"],
            SourceId::Codex => &super::codex::NAMES,
            _ => &["UserPromptSubmit", "Stop"],
        };
        for name in names {
            let Some(blocks) = events[*name].as_array() else {
                continue;
            };
            for block in blocks {
                if let Some(handlers) = block["hooks"].as_array() {
                    for handler in handlers {
                        inspect(handler)?;
                    }
                } else if block.get("hooks").is_none() {
                    inspect(block)?;
                }
            }
        }
    }
    Ok(result)
}
