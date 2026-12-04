//! @brief 네이티브 작업자의 소유권과 실제 프로세스 종료를 관리한다.

use crate::Result;
use std::process::{Child, Command, ExitStatus};

pub(crate) struct WorkerProcess
{
    child: Child,
    #[cfg(windows)]
    job: Option<std::os::windows::io::OwnedHandle>,
}

impl WorkerProcess
{
    pub fn spawn(command: &mut Command) -> Result<Self>
    {
        let process = Self {child:command.spawn()?, #[cfg(windows)] job:None};
        #[cfg(windows)]
        let process = process.attach_job()?;
        Ok(process)
    }

    pub fn id(&self) -> u32
    {
        self.child.id()
    }

    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>>
    {
        Ok(self.child.try_wait()?)
    }

    pub fn stop(&mut self) -> Result<bool>
    {
        if self.child.try_wait()?.is_some()
        {
            return Ok(false);
        }
        match self.child.kill()
        {
            Ok(()) =>
            {
                self.child.wait()?;
                Ok(true)
            }
            Err(error) => match self.child.try_wait()
            {
                Ok(Some(_)) => Ok(false),
                _ => Err(error.into()),
            },
        }
    }

    #[cfg(windows)]
    fn attach_job(mut self) -> Result<Self>
    {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JobObjectExtendedLimitInformation,
            SetInformationJobObject};

        // @brief 비상속 작업 객체는 호스트가 강제로 종료되어도 소유 자식을 종료한다.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null()
        {
            return Err(std::io::Error::last_os_error().into());
        }
        let job = unsafe { OwnedHandle::from_raw_handle(handle) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let configured = unsafe {
            SetInformationJobObject(handle, JobObjectExtendedLimitInformation, std::ptr::from_ref(&limits).cast(),
                std::mem::size_of_val(&limits) as u32)
        };
        if configured == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        let assigned = unsafe { AssignProcessToJobObject(handle, self.child.as_raw_handle()) };
        if assigned == 0
        {
            let error = std::io::Error::last_os_error();
            if self.child.try_wait()?.is_none()
            {
                return Err(error.into());
            }
        }
        self.job = Some(job);
        Ok(self)
    }
}

impl Drop for WorkerProcess
{
    fn drop(&mut self)
    {
        let _ = self.stop();
    }
}
