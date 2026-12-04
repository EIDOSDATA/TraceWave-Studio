//! @brief 별도 공개 stdio 프로세스에 한 프레임씩 전송한다.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub struct Client
{
    child: Child,
    sender: ChildStdin,
    reader: BufReader<ChildStdout>,
}

impl Client
{
    pub fn start(command: &str, path: &Path) -> Self
    {
        Self::start_with_catalog(command, path, None)
    }

    pub fn start_with_catalog(command: &str, path: &Path, catalog: Option<&Path>) -> Self
    {
        Self::start_with_environment(command, path, catalog, &[])
    }

    pub fn start_with_environment(command: &str, path: &Path, catalog: Option<&Path>, removed: &[&str]) -> Self
    {
        let executable = std::env::var_os("TRACEWAVE_PUBLIC_CORE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_tracewave-core").into());
        let mut process = Command::new(executable);
        process.arg(command).arg(path).stdin(Stdio::piped()).stdout(Stdio::piped());
        if let Some(catalog) = catalog
        {
            process.env("TRACEWAVE_CATALOG", catalog);
        }
        else
        {
            process.env_remove("TRACEWAVE_CATALOG");
        }
        for variable in removed
        {
            process.env_remove(variable);
        }
        let mut child = process.spawn().unwrap();
        let sender = child.stdin.take().unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        Self { child, sender, reader }
    }

    pub fn send(&mut self, request: &Value)
    {
        serde_json::to_writer(&mut self.sender, request).unwrap();
        self.sender.write_all(b"\n").unwrap();
        self.sender.flush().unwrap();
    }

    pub fn call(&mut self, request: Value) -> Value
    {
        self.send(&request);
        let mut line = String::new();
        assert!(self.reader.read_line(&mut line).unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }
}

impl Drop for Client
{
    fn drop(&mut self)
    {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn rpc(method: &str, params: Value) -> Value
{
    json!({"jsonrpc":"2.0","id":"검증 요청","method":method,"params":params})
}
