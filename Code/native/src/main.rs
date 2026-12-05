//! @brief 네이티브 프로젝트의 CLI 조회와 공개 stdio 진입점이다.

use std::{env, fs::File, io::{self, Read}, path::Path};
use tracewave_core::{Catalog, Error, Project, Session, Transport, build_pcb_catalog, build_project_archive,
    evaluate_rf_reference, native_cad_worker, native_openems, preview_project_archive, restore_project_archive,
    review_archive_for_restore, review_project_archive};

fn main() -> Result<(), Box<dyn std::error::Error>>
{
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    if let [command, path, scope, tail @ ..] = arguments.as_slice()
    {
        if command == "archive-export-preview" || command == "archive-export-build"
        {
            let include_sources = match scope.to_str()
            {
                Some("include") => true,
                Some("omit") => false,
                _ => return Err("등록 원문의 포함 범위를 include 또는 omit으로 지정하십시오.".into()),
            };
            let project = Project::open(Path::new(path))?;
            let result = match (command.to_str(), tail)
            {
                (Some("archive-export-preview"), []) => preview_project_archive(&project, include_sources)?,
                (Some("archive-export-build"), [output, hash]) =>
                    build_project_archive(&project, include_sources, hash.to_str().ok_or("발행 검토의 SHA-256이 필요합니다.")?, Path::new(output))?,
                _ => return Err("보존 ZIP 발행에는 출력 ZIP 경로 및 검토 해시가 필요합니다.".into()),
            };
            serde_json::to_writer(io::stdout().lock(), &result)?;
            println!();
            return Ok(());
        }
    }
    if let [command, database, action, tail @ ..] = arguments.as_slice()
    {
        if command == "catalog"
        {
            let catalog = Catalog::new(Some(Path::new(database)));
            let value = match (action.to_str(), tail)
            {
                (Some("status"), []) => catalog.status(),
                (Some("build"), [source]) => build_pcb_catalog(Path::new(source),Path::new(database),false)?,
                (Some("build"), [source, replace]) if replace == "--replace" =>
                    build_pcb_catalog(Path::new(source),Path::new(database),true)?,
                (Some("search" | "get"), [input]) =>
                {
                    let mut raw = Vec::new();
                    File::open(input)?.take(65537).read_to_end(&mut raw)?;
                    if raw.len() > 65536
                    {
                        return Err("카탈로그 조회 입력이 64 KiB를 초과했습니다.".into());
                    }
                    let input = serde_json::from_slice(&raw)?;
                    if action == "search" { catalog.search(input)? } else { catalog.get(input)? }
                }
                _ => return Err("사용법 tracewave-core catalog <SQLite 파일> <status | search/get <입력 JSON> | build <원문 폴더> [--replace]>".into()),
            };
            serde_json::to_writer(io::stdout().lock(), &value)?;
            println!();
            return Ok(());
        }
    }
    if let [command, path, executable, input] = arguments.as_slice()
    {
        if command == "archive-restore"
        {
            let hash = input.to_str().ok_or("복원 검토의 SHA-256이 필요합니다.")?;
            let result = restore_project_archive(Path::new(path), Path::new(executable), hash)?;
            serde_json::to_writer(io::stdout().lock(), &result)?;
            println!();
            return Ok(());
        }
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
        if command == "rf-reference"
        {
            const LIMIT: usize = 4 * 1024 * 1024;
            let mut raw = Vec::new();
            File::open(worker)?.take((LIMIT + 1) as u64).read_to_end(&mut raw)?;
            if raw.len() > LIMIT
            {
                return Err(Error::Resource("독립 RF 기준 입력이 4 MiB를 초과했습니다.").to_string().into());
            }
            let input = serde_json::from_slice(&raw).map_err(Error::from).map_err(|error| error.to_string())?;
            let kind = path.to_str().ok_or("독립 RF 기준식 종류가 필요합니다.")?;
            let report = evaluate_rf_reference(kind, &input).map_err(|error| error.to_string())?;
            serde_json::to_writer(io::stdout().lock(), &report)?;
            println!();
            return Ok(());
        }
        if command == "archive-review"
        {
            let result = review_archive_for_restore(Path::new(path), Path::new(worker))?;
            serde_json::to_writer(io::stdout().lock(), &result)?;
            println!();
            return Ok(());
        }
        if command == "init"
        {
            let mut raw = Vec::new();
            File::open(worker)?.take(24 * 1024 * 1024 + 1).read_to_end(&mut raw)?;
            if raw.len() > 24 * 1024 * 1024
            {
                return Err("개정 원본이 24 MiB를 초과했습니다.".into());
            }
            let original = serde_json::from_slice(&raw)?;
            let project = Project::create(Path::new(path), &original)?;
            println!("{}", project.saved_revision());
            return Ok(());
        }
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
        return Err("사용법 tracewave-core <init|inspect|serve|mcp|cad|assemble|solve|network> <프로젝트 폴더> [입력] 또는 archive-review <보존 ZIP>, rf-reference <기준식> <입력 JSON>".into());
    };
    if command == "archive-review"
    {
        serde_json::to_writer(io::stdout().lock(), &review_project_archive(Path::new(path))?)?;
        println!();
        return Ok(());
    }
    if command == "serve-workspace" || command == "mcp-workspace"
    {
        let transport = if command == "serve-workspace" { Transport::JsonRpc } else { Transport::Mcp };
        let mut session = configure_engines(Session::new_workspace(Path::new(path), transport)?);
        if !session.serve(io::BufReader::new(io::stdin()), io::stdout().lock())?
        {
            std::process::exit(2);
        }
        return Ok(());
    }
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
    let mut session = configure_engines(Session::new(project, transport));
    if !session.serve(io::BufReader::new(io::stdin()), io::stdout().lock())?
    {
        std::process::exit(2);
    }
    Ok(())
}

fn configure_engines(mut session: Session) -> Session
{
    if let Some(path) = env::var_os("TRACEWAVE_CATALOG")
    {
        session = session.with_catalog(Path::new(&path));
    }
    if let Some(path) = native_cad_worker()
    {
        session = session.with_cad_worker(&path);
    }
    if let Some(path) = native_openems()
    {
        session = session.with_openems(&path);
    }
    session
}
