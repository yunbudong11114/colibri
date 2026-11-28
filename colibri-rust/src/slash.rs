//! Shared recognition: adapters may handle device commands, never steer them.
#[derive(Debug, PartialEq, Eq)]
pub enum Voice {
    Status,
    Install,
    Uninstall,
    Record,
    Help,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Mcp<'a> {
    List,
    Tools(&'a str),
    Reconnect(&'a str),
}
#[derive(Debug, PartialEq, Eq)]
pub enum Command<'a> {
    Help,
    Time,
    Stop,
    Compact,
    Clear,
    New,
    Quit,
    Set(&'a str),
    Mcp(Mcp<'a>),
    Voice(Voice),
    Invalid(&'static str),
}
pub fn parse(text: &str) -> Option<Command<'_>> {
    let text = text.trim();
    let mut words = text.split_whitespace();
    let head = words.next()?;
    if !head.starts_with('/') || head[1..].contains('/') {
        return None;
    }
    let args: Vec<_> = words.collect();
    Some(match (head,args.as_slice()) {
        ("/help",[]) => Command::Help,
        ("/time",[]) => Command::Time,
        ("/stop",[]) => Command::Stop,
        ("/compact",[]) => Command::Compact,
        ("/clear",[]) => Command::Clear,
        ("/new",[]) => Command::New,
        ("/quit"|"/exit",[]) => Command::Quit,
        ("/set",[_,_,..]) => Command::Set(text[head.len()..].trim()),
        ("/mcp",[]) => Command::Mcp(Mcp::List),
        ("/mcp",["tools",name]) => Command::Mcp(Mcp::Tools(name)),
        ("/mcp",["reconnect",name]) => Command::Mcp(Mcp::Reconnect(name)),
        ("/mcp",_) => Command::Invalid("用法：/mcp | /mcp tools 服务名 | /mcp reconnect 服务名"),
        ("/voice",[]|["status"]) => Command::Voice(Voice::Status),
        ("/voice",["install"]) => Command::Voice(Voice::Install),
        ("/voice",["uninstall"]) => Command::Voice(Voice::Uninstall),
        ("/voice",["record"]) => Command::Voice(Voice::Record),
        ("/voice",["help"]) => Command::Voice(Voice::Help),
        ("/voice",_) => Command::Invalid("用法：/voice [status|install|uninstall|record|help]"),
        ("/help"|"/time"|"/stop"|"/compact"|"/clear"|"/new"|"/quit"|"/exit",_) => Command::Invalid("此命令不接受参数。"),
        ("/set",_) => Command::Invalid("用法：/set KEY VALUE"),
        _ => Command::Invalid("未知斜杠命令。输入 /help 查看命令；可用 /time、/stop、/compact、/mcp、/voice；/clear 仅限 App，/new、/set、/quit、/exit 仅限终端。"),
    })
}
pub fn chat_notice(command: &Command<'_>) -> Option<&'static str> {
    match command {
        Command::Help => Some(help()),
        Command::Invalid(message) => Some(message),
        Command::Clear => Some("/clear 仅用于 App 清理显示，不会清空模型上下文。"),
        Command::New | Command::Set(_) | Command::Quit => {
            Some("此命令仅由支持它的本地终端入口处理：/new、/set 目前仅限掌机 REPL；App 请通过菜单退出，微信不执行退出程序。")
        }
        Command::Voice(Voice::Record) => {
            Some("请在本地 App 或支持录音的 REPL 使用 /voice record；微信端不支持远程启动录音。")
        }
        _ => None,
    }
}
pub fn help() -> &'static str {
    "斜杠命令\n\n/help 查看命令说明\n/time 查看系统日期和时间\n/compact 压缩模型上下文（执行中排队）\n/stop 中断任务并返回阶段性结论\n\nMCP\n/mcp 查看服务和连接状态\n/mcp tools 服务名 查看工具\n/mcp reconnect 服务名 重连并刷新目录\n\n语音\n/voice 或 /voice status 查看状态\n/voice install 安装离线模型\n/voice uninstall 卸载个人模型\n/voice record 本地录音（App 或有兼容引擎的 REPL）\n/voice help 查看语音命令说明\n微信端不支持远程启动录音。\n\n入口专属\n/clear 仅 App：清理显示，保留日志和模型上下文\n/new 仅掌机 REPL：新会话\n/set KEY VALUE 仅掌机 REPL：修改配置\n/quit /exit 退出终端 REPL\n/cancel 仅终端录音或草稿确认环节：取消"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_and_arguments_have_one_meaning() {
        assert_eq!(parse("/help"), Some(Command::Help));
        assert_eq!(parse(" /voice "), Some(Command::Voice(Voice::Status)));
        assert_eq!(parse("/voice record"), Some(Command::Voice(Voice::Record)));
        assert_eq!(
            parse("/mcp tools test"),
            Some(Command::Mcp(Mcp::Tools("test")))
        );
        for text in [
            "/mcp test list_tools",
            "/mcp test call_tool name {}",
            "/time extra",
            "/voice other",
            "/unknown",
            "/set only_key",
        ] {
            assert!(matches!(parse(text), Some(Command::Invalid(_))));
        }
        for text in ["普通消息", "/home/user/file.txt", "https://example.com"] {
            assert!(parse(text).is_none());
        }
    }
}
