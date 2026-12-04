use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::rpc::Call;
use crate::types::{CoreInfo, Display, Extra, Labels, Machine, MachineView, Terminal, is_false};

fn is_zero(n: &u64) -> bool {
    *n == 0
}

macro_rules! call {
    ($params:ty, $method:literal, $result:ty) => {
        impl Call for $params {
            const METHOD: &'static str = $method;
            type Result = $result;
        }
    };
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerStatus {
    #[serde(flatten)]
    pub extra: Extra,
}
call!(ServerStatus, "server.status", ServerStatusResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerStatusResult {
    pub version: String,
    pub core: CoreInfo,
    pub pid: u32,
    pub uptime_ms: u64,
    pub live: u64,
    pub finished: u64,
    pub holders: Vec<HolderInfo>,
    pub holder: Option<HolderInfo>,
    pub installed_by: Option<String>,
    pub keeps_running_after_logout: Option<bool>,
    pub logout_linger_user: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HolderInfo {
    pub instance: String,
    pub pid: u32,
    pub current: bool,
    pub terminals: u64,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RpcDiscover {
    #[serde(flatten)]
    pub extra: Extra,
}
call!(RpcDiscover, "rpc.discover", Value);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitialSize {
    pub cols: u16,
    pub rows: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalRun {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub argv: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: Labels,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub keep: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<InitialSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<Display>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub no_parent: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub no_notify: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub outlive_parent: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub rm: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub wait: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalRun, "terminal.run", RunResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RunResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<WaitResult>,
    #[serde(flatten)]
    pub terminal: Terminal,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TemplatesList {
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TemplatesList, "templates.list", TemplatesResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TemplatesResult {
    pub templates: Vec<TemplateInfo>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TemplateInfo {
    pub name: String,
    pub description: String,
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalList {
    #[serde(skip_serializing_if = "is_false")]
    pub all: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: Labels,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalList, "terminal.list", ListResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListResult {
    pub terminals: Vec<Terminal>,
    pub machines: Vec<MachineView>,
    pub hidden_finished: u64,
    #[serde(flatten)]
    pub extra: Extra,
}

macro_rules! terminal_ref {
    ($(#[$meta:meta])* $name:ident, $method:literal, $result:ty) => {
        $(#[$meta])*
        #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct $name {
            pub terminal: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub caller: Option<String>,
            #[serde(flatten)]
            pub extra: Extra,
        }
        call!($name, $method, $result);
    };
}

terminal_ref!(TerminalGet, "terminal.get", Terminal);
terminal_ref!(TerminalKill, "terminal.kill", Terminal);
terminal_ref!(TerminalRm, "terminal.rm", RemoveResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoveResult {
    pub removed: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalKeep {
    pub terminal: String,
    pub keep: bool,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalKeep, "terminal.keep", Terminal);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalLabel {
    pub terminal: String,
    pub labels: Labels,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalLabel, "terminal.label", Terminal);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalRead {
    pub terminal: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub lines: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalRead, "terminal.read", ReadResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadResult {
    pub text: String,
    pub complete: bool,
    pub how: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalAttach {
    pub terminal: String,
    pub cols: u16,
    pub rows: u16,
    #[serde(skip_serializing_if = "is_zero")]
    pub history: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<Display>,
    #[serde(skip_serializing_if = "is_false")]
    pub observe: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub resize_notifications: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub resumed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalAttach, "terminal.attach", AttachResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AttachResult {
    pub channel: u32,
    pub terminal: Terminal,
    pub resize_notifications: bool,
    pub automatic_input: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalPut {
    pub terminal: String,
    pub name: String,
    pub data: String,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalPut, "terminal.put", PutResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PutResult {
    pub path: String,
    pub bytes: u64,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalPutBegin {
    pub terminal: String,
    pub name: String,
    pub bytes: u64,
    pub transfer: String,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalPutBegin, "terminal.put_begin", PutBeginResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PutBeginResult {
    pub transfer: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalPutChunk {
    pub transfer: String,
    pub offset: u64,
    pub data: String,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalPutChunk, "terminal.put_chunk", PutPieceResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PutPieceResult {
    pub bytes: u64,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalPutFinish {
    pub transfer: String,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalPutFinish, "terminal.put_finish", PutResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalPutAbort {
    pub transfer: String,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalPutAbort, "terminal.put_abort", Value);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IdleOrWorking {
    Idle,
    Working,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalSend {
    pub terminal: String,
    pub text: String,
    #[serde(skip_serializing_if = "is_false")]
    pub force: bool,
    #[serde(rename = "if", skip_serializing_if = "Option::is_none")]
    pub only_if: Option<IdleOrWorking>,
    #[serde(skip_serializing_if = "is_false")]
    pub wait: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalSend, "terminal.send", SendResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SendResult {
    pub turn: u64,
    pub started: Option<bool>,
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<WaitResult>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalKeys {
    pub terminal: String,
    pub keys: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalKeys, "terminal.keys", KeysResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeysResult {
    pub turn: u64,
    pub status: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalInterrupt {
    pub terminal: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<f64>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalInterrupt, "terminal.interrupt", InterruptResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InterruptResult {
    pub key: String,
    pub outcome: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Children {
    Any,
    All,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalWait {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Children>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(TerminalWait, "terminal.wait", WaitResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WaitResult {
    pub terminal: String,
    pub ended: bool,
    pub reason: String,
    pub status: Option<String>,
    pub turn: u64,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub children: Vec<WaitResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineList {
    #[serde(flatten)]
    pub extra: Extra,
}
call!(MachineList, "machine.list", MachineListResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineListResult {
    pub machines: Vec<MachineView>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineAdd {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub temporary: bool,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(MachineAdd, "machine.add", Machine);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineConnect {
    pub machine: String,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(MachineConnect, "machine.connect", MachineView);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineRename {
    pub machine: String,
    pub new_name: String,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(MachineRename, "machine.rename", Machine);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineRm {
    pub machine: String,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(MachineRm, "machine.rm", RemoveResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineExec {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub argv: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<f64>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(MachineExec, "machine.exec", ExecResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExecResult {
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub ms: u64,
    pub timed_out: bool,
    pub truncated: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl ExecResult {
    pub fn stdout_text(&self) -> String {
        text(&self.stdout)
    }

    pub fn stderr_text(&self) -> String {
        text(&self.stderr)
    }

    pub fn succeeded(&self) -> bool {
        self.code == Some(0) && !self.timed_out
    }
}

fn text(encoded: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(encoded.as_bytes())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileRead {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(FileRead, "file.read", FileReadResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileReadResult {
    pub text: String,
    pub first: u64,
    pub last: u64,
    pub lines: u64,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileWrite {
    pub path: String,
    pub data: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(FileWrite, "file.write", FileResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub old: String,
    pub new: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileEdit {
    pub path: String,
    pub edits: Vec<Edit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(FileEdit, "file.edit", FileResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileResult {
    pub path: String,
    pub bytes: u64,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocGet {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(DocGet, "doc.get", DocGetResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocGetResult {
    pub value: Value,
    pub version: u64,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocSet {
    pub name: String,
    pub value: Value,
    pub version: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(DocSet, "doc.set", DocSetResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocSetResult {
    pub version: u64,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventsSubscribe {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children_of: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: Labels,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub docs: Vec<String>,
    #[serde(flatten)]
    pub extra: Extra,
}
call!(EventsSubscribe, "events.subscribe", SubscribeResult);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubscribeResult {
    pub seq: u64,
    pub terminals: Vec<Terminal>,
    pub channel: Option<u32>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exec_output_reads_as_text() {
        let r: ExecResult =
            serde_json::from_value(json!({"code": 0, "stdout": "L2EKL2IK"})).unwrap();
        assert_eq!(r.stdout_text(), "/a\n/b\n");
        assert_eq!(r.stderr_text(), "");
        assert!(r.succeeded());
        let bad = ExecResult {
            stdout: "not base64!".into(),
            code: Some(1),
            ..Default::default()
        };
        assert_eq!(bad.stdout_text(), "");
        assert!(!bad.succeeded());
    }

    #[test]
    fn defaults_are_not_sent() {
        let run = TerminalRun {
            argv: vec!["sh".into()],
            keep: true,
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&run).unwrap(),
            json!({"argv": ["sh"], "keep": true})
        );
        assert_eq!(
            serde_json::to_value(EventsSubscribe::default()).unwrap(),
            json!({})
        );
        assert_eq!(
            serde_json::to_value(ServerStatus::default()).unwrap(),
            json!({})
        );
        let attach = TerminalAttach {
            terminal: "t1".into(),
            cols: 80,
            rows: 24,
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&attach).unwrap(),
            json!({"terminal": "t1", "cols": 80, "rows": 24})
        );
    }

    #[test]
    fn required_params_are_always_sent() {
        let keep = TerminalKeep {
            terminal: "t1".into(),
            keep: false,
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&keep).unwrap(),
            json!({"terminal": "t1", "keep": false})
        );
        let delete = DocSet {
            name: "herdr-frontend".into(),
            value: Value::Null,
            version: 3,
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&delete).unwrap(),
            json!({"name": "herdr-frontend", "value": null, "version": 3})
        );
    }

    #[test]
    fn renamed_and_extra_params_go_out_as_named() {
        let mut send = TerminalSend {
            terminal: "t1".into(),
            text: "hi".into(),
            only_if: Some(IdleOrWorking::Idle),
            ..Default::default()
        };
        send.extra.insert("newer".into(), json!(true));
        assert_eq!(
            serde_json::to_value(&send).unwrap(),
            json!({"terminal": "t1", "text": "hi", "if": "idle", "newer": true})
        );
        let wait = TerminalWait {
            children: Some(Children::All),
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&wait).unwrap(),
            json!({"children": "all"})
        );
    }

    #[test]
    fn method_names_match_the_schema() {
        assert_eq!(<TerminalRun as Call>::METHOD, "terminal.run");
        assert_eq!(<TerminalRm as Call>::METHOD, "terminal.rm");
        assert_eq!(<MachineRename as Call>::METHOD, "machine.rename");
        assert_eq!(<EventsSubscribe as Call>::METHOD, "events.subscribe");
        assert_eq!(<RpcDiscover as Call>::METHOD, "rpc.discover");
    }

    #[test]
    fn run_results_flatten_the_terminal() {
        let raw = json!({"address": "t4", "argv": ["echo", "hi"], "output": "hi", "later": 1});
        let run: RunResult = serde_json::from_value(raw).unwrap();
        assert_eq!(run.output.as_deref(), Some("hi"));
        assert_eq!(run.terminal.address, "t4");
        assert_eq!(run.terminal.extra["later"], 1);
        assert!(!run.terminal.extra.contains_key("output"));
    }
}
