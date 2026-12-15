//! Job Object Windows par terminal : le processus lancé et tous ses descendants
//! sont tués quand le terminal est fermé, ou quand l'app s'arrête (même en plantant),
//! car le système ferme alors la poignée du job.

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};

    /// Poignée d'un job « tuer à la fermeture » ; le fermer tue les processus rattachés.
    pub struct KillOnClose(HANDLE);

    // SAFETY: une poignée de job Windows peut être utilisée et fermée depuis n'importe quel thread.
    unsafe impl Send for KillOnClose {}
    unsafe impl Sync for KillOnClose {}

    impl KillOnClose {
        /// Crée le job et y rattache le processus `pid` ; `None` si Windows refuse.
        pub fn attach(pid: u32) -> Option<KillOnClose> {
            // SAFETY: appels FFI avec des pointeurs valides ; chaque poignée obtenue est
            // vérifiée puis fermée exactement une fois (ici ou dans `Drop`).
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return None;
                }
                let job = KillOnClose(job);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if ok == 0 {
                    return None;
                }
                let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
                if process.is_null() {
                    return None;
                }
                let assigned = AssignProcessToJobObject(job.0, process);
                CloseHandle(process);
                (assigned != 0).then_some(job)
            }
        }
    }

    impl Drop for KillOnClose {
        fn drop(&mut self) {
            // SAFETY: poignée valide, possédée par cette valeur, fermée une seule fois.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
pub use imp::KillOnClose;

/// Hors Windows : rien à faire (les PTY Unix suivent le groupe de processus).
#[cfg(not(windows))]
pub struct KillOnClose;

#[cfg(not(windows))]
impl KillOnClose {
    pub fn attach(_pid: u32) -> Option<KillOnClose> {
        None
    }
}
