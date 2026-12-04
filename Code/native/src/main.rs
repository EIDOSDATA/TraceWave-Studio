//! @brief 네이티브 프로젝트의 CLI 조회와 공개 stdio 진입점이다.

use std::{env, io, path::Path};
use tracewave_core::{Project, Session, Transport};

fn main() -> Result<(), Box<dyn std::error::Error>>
{
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    if let [command, path, executable, input] = arguments.as_slice()
    {
        if command == "assemble"
        {
            let project = Project::open(Path::new(path))?;
            let manifest = project.assemble_cad(Path::new(executable), Path::new(input))?;
            println!("{}", manifest.display());
            return Ok(());
        }
        if command == "solve"
        {
            let project = Project::open(Path::new(path))?;
            let manifest = project.solve_openems(Path::new(executable), Path::new(input),
                &std::sync::atomic::AtomicBool::new(false))?;
            println!("{}", manifest.display());
            return Ok(());
        }
    }
    if let [command, path, worker] = arguments.as_slice()
    {
        if command == "cad"
        {
            let project = Project::open(Path::new(path))?;
            let manifest = project.build_cad(Path::new(worker))?;
            println!("{}", manifest.display());
            return Ok(());
        }
        if command == "network"
        {
            let key = worker.to_str().ok_or("실행 ID는 UUID가 필요합니다.")?.parse()?;
            let project = Project::open(Path::new(path))?;
            serde_json::to_writer(io::stdout().lock(), &project.openems_network(key)?)?;
            println!();
            return Ok(());
        }
    }
    let [command, path] = arguments.as_slice() else
    {
        return Err("사용법 tracewave-core <inspect|serve|mcp|cad|assemble|solve|network> <프로젝트 폴더> [작업자 또는 실행 ID] [입력]".into());
    };
    let project = Project::open(Path::new(path))?;
    if command == "inspect"
    {
        let document = project.read_revision(project.saved_revision())?;
        serde_json::to_writer(io::stdout().lock(), &document)?;
        println!();
        return Ok(());
    }
    let transport = match command.to_str()
    {
        Some("serve") => Transport::JsonRpc,
        Some("mcp") => Transport::Mcp,
        _ => return Err("지원하지 않는 명령입니다.".into()),
    };
    if !Session::new(project, transport).serve(io::stdin().lock(), io::stdout().lock())?
    {
        std::process::exit(2);
    }
    Ok(())
}
