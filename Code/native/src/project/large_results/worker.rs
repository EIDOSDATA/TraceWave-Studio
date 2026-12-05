//! @brief 대용량 I/O를 작업 스레드로 분리하고 소유 기록자가 실제 결과를 게시한다.

use super::*;
use crate::canonical::sha256;
use std::fs::{self,File};
use std::io::{self,Read,Write};
use std::sync::{Arc,atomic::{AtomicBool,Ordering}};
use std::thread::{self,JoinHandle};
use tempfile::{NamedTempFile,TempDir};

pub(in crate::project) struct LargeTask
{
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<Ready>>>,
}

enum Ready
{
    Register {record:Record,file:NamedTempFile,index:NamedTempFile},
    Transfer {id:Uuid,file:NamedTempFile,artifact:Value},
}

enum Work
{
    Register {intake:Intake,incoming:PathBuf,folder:PathBuf,base:String,id:Uuid},
    Transfer {record:Record,source:PathBuf,base:String,owner:Uuid},
}

impl LargeTask
{
    fn start(work: Work) -> Result<Self>
    {
        let cancel = Arc::new(AtomicBool::new(false));
        let signal = Arc::clone(&cancel);
        let handle = thread::Builder::new().name("tracewave-large-result".to_owned()).spawn(move || work.run(&signal))?;
        Ok(Self {cancel,thread:Some(handle)})
    }

    pub(in crate::project) fn request_cancel(&self)
    {
        self.cancel.store(true,Ordering::Release);
    }

    fn poll(&mut self) -> Option<Result<Ready>>
    {
        if !self.thread.as_ref()?.is_finished()
        {
            return None;
        }
        let outcome = self.thread.take().expect("완료한 작업 스레드가 필요합니다.").join();
        Some(outcome.unwrap_or(Err(Error::Integrity("대용량 결과 작업이 예상과 다르게 중단됐습니다."))))
    }
}

impl Drop for LargeTask
{
    fn drop(&mut self)
    {
        if let Some(thread) = self.thread.take()
        {
            self.request_cancel();
            let _ = thread.join();
        }
    }
}

impl Project
{
    pub(crate) fn has_large_work(&self) -> bool
    {
        self.state.jobs.values().any(|job| job.operation.uses_large_worker()
            && matches!(job.state(),"queued" | "running" | "cancel_requested"))
    }

    /// @brief 준수한 I/O 결과를 파일과 상태에 게시하며 중단된 작업의 임시 결과는 노출하지 않는다.
    pub(crate) fn tick_large_results(&mut self, now: i64) -> Result<()>
    {
        if let Some((key,mut task)) = self.active_large.take()
        {
            if self.state.jobs[&key].state() == "cancel_requested"
            {
                task.request_cancel();
            }
            let Some(result) = task.poll() else
            {
                self.active_large = Some((key,task));
                return Ok(());
            };
            return self.finish_large(key,now,result);
        }
        let Some((key,job)) = self.state.jobs.iter().filter(|(_,job)| job.operation.uses_large_worker()
            && matches!(job.state(),"queued" | "running" | "cancel_requested")).min_by_key(|(_,job)| (job.accepted_at,job.id)) else
        {
            return Ok(());
        };
        let key = *key;
        if job.state() != "queued"
        {
            let status = if job.state() == "cancel_requested" {"cancelled"} else {"interrupted"};
            let mut state = self.state.clone();
            state.jobs.get_mut(&key).expect("보존 작업이 필요합니다.").add_event(status,now,None);
            return self.publish_state(state);
        }
        let work = self.large_work(job);
        let mut state = self.state.clone();
        state.jobs.get_mut(&key).expect("접수 작업이 필요합니다.").add_event("running",now,None);
        self.publish_state(state)?;
        match work.and_then(LargeTask::start)
        {
            Ok(task) =>
            {
                self.active_large = Some((key,task));
                Ok(())
            }
            Err(error) => self.finish_large(key,now,Err(error)),
        }
    }

    pub(crate) fn stop_large_results(&mut self, now: i64) -> Result<()>
    {
        let Some((key,task)) = self.active_large.take() else {return Ok(());};
        task.request_cancel();
        drop(task);
        let mut state = self.state.clone();
        let job = state.jobs.get_mut(&key).expect("종료한 작업이 필요합니다.");
        let status = if job.state() == "cancel_requested" {"cancelled"} else {"interrupted"};
        job.add_event(status,now,None);
        self.publish_state(state)
    }

    fn large_work(&self, job: &Job) -> Result<Work>
    {
        match &job.operation
        {
            Operation::LargeRegister {intake} =>
            {
                let base = self.large_base(job.id)?;
                let folder = self.owned_subfolder(&base)?;
                Ok(Work::Register {intake:intake.clone(),incoming:self.large_inbox(intake.token)?,folder,base,id:job.id})
            }
            Operation::LargeTransfer {id} =>
            {
                let record = self.large_record(*id)?;
                let (source,_) = self.large_source(record)?;
                Ok(Work::Transfer {record:record.clone(),source,base:self.large_base(*id)?,owner:self.id()})
            }
            _ => Err(Error::Integrity("지원하지 않는 대용량 결과 작업입니다.")),
        }
    }

    fn finish_large(&mut self,key: Uuid,now: i64,result: Result<Ready>) -> Result<()>
    {
        let mut state = self.state.clone();
        let job = state.jobs.get_mut(&key).expect("게시할 대용량 작업이 필요합니다.");
        if job.state() == "cancel_requested"
        {
            job.add_event("cancelled",now,None);
            return self.publish_state(state);
        }
        let result = result.and_then(|ready| {
            match ready
            {
                Ready::Register {record,file,index} =>
                {
                    persist(file,&self.root.join(record.artifact["uri"].as_str().expect("소유 원문 경로가 필요합니다.")),&record.artifact)?;
                    persist(index,&self.root.join(record.seal["uri"].as_str().expect("소유 블록 색인 경로가 필요합니다.")),&record.seal)?;
                    let summary = record.summary();
                    state.large_results.insert(record.token,record);
                    Ok(summary)
                }
                Ready::Transfer {id,file,artifact} =>
                {
                    persist(file,&self.root.join(artifact["uri"].as_str().expect("소유 이관 원문의 경로가 필요합니다.")),&artifact)?;
                    Ok(json!({"kind":"transfer","id":id,"artifact":artifact}))
                }
            }
        });
        match result
        {
            Ok(result) => job.add_event("completed",now,Some(("operation_result",result))),
            Err(error) => job.add_event("failed",now,Some(("error",json!({
                "code":error.to_string().split_whitespace().next().unwrap_or("E_IO"),"message_ko":error.to_string(),
            })))),
        }
        self.publish_state(state)
    }
}

impl Work
{
    fn run(self,cancel: &AtomicBool) -> Result<Ready>
    {
        match self
        {
            Self::Register {intake,incoming,folder,base,id} =>
            {
                // 권한이 있는 작업 디렉터리로 수신 토큰을 옮겨 원래 사용자 사본을 건드리지 않는다.
                let staged = TempDir::new_in(&folder)?;
                let original = staged.path().join("incoming.h5");
                let (_,length) = source::regular_file(&incoming)?;
                if length != intake.bytes
                {
                    return Err(Error::Integrity("접수한 대용량 결과 원문의 길이가 바뀌었습니다."));
                }
                fs::rename(&incoming,&original)?;
                let (input,length) = source::regular_file(&original)?;
                if length != intake.bytes
                {
                    return Err(Error::Integrity("등록 중 대용량 결과 원문의 길이가 바뀌었습니다."));
                }
                let mut input = Cancellable {input,cancel};
                let mut file = NamedTempFile::new_in(&folder)?;
                let (kind,name,source_name,origin,index) = match intake.kind
                {
                    Some(kind) =>
                    {
                        let index = source::Index::copy(&mut input,&mut file,length)?;
                        (kind,intake.name,intake.source_name,None,index)
                    }
                    None =>
                    {
                        let imported = package::extract(&mut input,&mut file,length)?;
                        (imported.kind,imported.name,imported.source_name,Some(imported.origin),imported.index)
                    }
                };
                if index.bytes > intake.remaining
                {
                    return Err(Error::Resource("등록 원문이 프로젝트의 외부 결과 용량 상한을 초과했습니다."));
                }
                file.as_file().sync_all()?;
                let hdf = hdf::Hdf::open(source::IndexedSource::new(file.reopen()?,index.bytes,index.clone())?)?;
                let details = match kind
                {
                    Kind::Traces => traces::Traces::read(&hdf,true)?.describe(),
                    Kind::Field => fields::Field::read(&hdf)?.summary(),
                };
                let seal = canonical_bytes(&serde_json::to_value(&index)?)?;
                let mut seal_file = NamedTempFile::new_in(&folder)?;
                seal_file.write_all(&seal)?;
                seal_file.as_file().sync_all()?;
                Ok(Ready::Register {
                    record:Record {id,token:intake.token,kind,name,source_name,revision_id:intake.revision_id,origin,details,
                        artifact:reference(format!("{base}/source.h5"),index.bytes,&index.sha256),
                        seal:reference(format!("{base}/index.json"),seal.len() as u64,&sha256(&seal))},
                    file,index:seal_file,
                })
            }
            Self::Transfer {record,source,base,owner} =>
            {
                let folder = source.parent().ok_or(Error::Integrity("등록 원문의 소유 폴더가 없습니다."))?;
                let (input,length) = source::regular_file(&source)?;
                if record.artifact["bytes"] != length
                {
                    return Err(Error::Integrity("이관할 대용량 원문의 크기가 출처와 다릅니다."));
                }
                let mut input = Cancellable {input,cancel};
                let mut file = NamedTempFile::new_in(folder)?;
                let origin = record.origin.unwrap_or_else(|| json!({"project_id":owner,"revision_id":record.revision_id}));
                let header = json!({"kind":record.kind,"name":record.name,"source_name":record.source_name,"origin":origin,
                    "payload":{"bytes":record.artifact["bytes"],"sha256":record.artifact["sha256"]}});
                let mut artifact = package::write(&mut input,&mut file,&header)?;
                file.as_file().sync_all()?;
                artifact["uri"] = json!(format!("{base}/transfer.rfadres"));
                Ok(Ready::Transfer {id:record.id,file,artifact})
            }
        }
    }
}

struct Cancellable<'a>
{
    input: File,
    cancel: &'a AtomicBool,
}

impl Read for Cancellable<'_>
{
    fn read(&mut self,buffer: &mut [u8]) -> io::Result<usize>
    {
        if self.cancel.load(Ordering::Acquire)
        {
            return Err(io::Error::other("대용량 결과 작업을 중지했습니다."));
        }
        self.input.read(buffer)
    }
}

fn persist(temporary: NamedTempFile,path: &Path,expected: &Value) -> Result<()>
{
    match temporary.persist_noclobber(path)
    {
        Ok(file) => file.sync_all().map_err(Error::from),
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists =>
        {
            let (mut existing,length) = source::regular_file(path)?;
            if expected["bytes"] != length
            {
                return Err(Error::Integrity("같은 결과 경로에 다른 길이의 파일이 있습니다."));
            }
            let index = source::Index::copy(&mut existing,&mut io::sink(),length)?;
            if expected["sha256"] != index.sha256
            {
                return Err(Error::Integrity("같은 결과 경로에 다른 원문 해시의 파일이 있습니다."));
            }
            Ok(())
        }
        Err(error) => Err(error.error.into()),
    }
}
