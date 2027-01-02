//! A grid command and a Fit worker can open the same RAW simultaneously.
//! Use a bounded set of advisory locks in the disposable cache. A waiter
//! holds a shared lock for its requested size until the decoder finishes.
//! A crash releases both kinds of lock. No lock or marker authenticates pixels.
use super::*;
use std::{
    fs::{File, TryLockError},
    time::{Duration, Instant},
};

pub(super) struct Lease {
    decoder: File,
    dir: PathBuf,
    stripe: u8,
}

fn lock_file(path: &Path, create: bool) -> Result<File> {
    Ok(File::options()
        .read(true)
        .write(true)
        .create(create)
        .truncate(false)
        .open(path)?)
}

fn matches_key(path: &Path, key: &[u8; 32]) -> bool {
    let mut bytes = [0; 32];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut bytes))
        .is_ok()
        && &bytes == key
}

impl Lease {
    fn signal(&self, edge: u32, create: bool) -> Result<File> {
        let name = format!("want-{}-{edge}", self.stripe);
        lock_file(&within(&self.dir, &self.dir.join(name))?, create)
    }

    pub(super) fn requested(&self, edge: u32) -> bool {
        self.signal(edge, false)
            .is_ok_and(|f| matches!(f.try_lock(), Err(TryLockError::WouldBlock)))
    }
}

pub(super) fn acquire(dir: PathBuf, key: &[u8; 32], edge: u32, limit: Duration) -> Result<Lease> {
    ensure!(!dir.is_symlink(), "Unsafe preview jobs directory");
    fs::create_dir_all(&dir)?;
    let stripe = key[0];
    let path = within(&dir, &dir.join(format!("decode-{stripe}")))?;
    let marker = within(&dir, &dir.join(format!("decode-{stripe}.key")))?;
    let lease = Lease {
        decoder: lock_file(&path, true)?,
        dir,
        stripe,
    };
    let start = Instant::now();
    let mut signal = None;
    let mut recheck = Duration::ZERO;
    loop {
        match lease.decoder.try_lock() {
            Ok(()) => {
                if !matches_key(&marker, key) {
                    atomic(&marker, key, true)?;
                }
                return Ok(lease);
            }
            Err(TryLockError::Error(e)) => return Err(e.into()),
            Err(TryLockError::WouldBlock) => {}
        }
        let elapsed = start.elapsed();
        ensure!(elapsed < limit, "Preview wait expired");
        // Keep lock handoff responsive without reopening the owner marker
        // on every poll. Recheck it in case another source took the stripe.
        if elapsed >= recheck {
            if matches_key(&marker, key) {
                if signal.is_none() {
                    let file = lease.signal(edge, true)?;
                    file.try_lock_shared()?;
                    signal = Some(file);
                }
                recheck = elapsed + Duration::from_millis(250);
            } else {
                // Give a newly acquired decoder one poll to publish its key.
                ensure!(elapsed < Duration::from_millis(10), "Preview stripe busy");
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_secs(5);

    fn wait_for_demand(owner: &Lease, edge: u32) {
        let start = Instant::now();
        while !owner.requested(edge) {
            assert!(start.elapsed() < LIMIT);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn demand_lasts_only_while_a_matching_request_waits() {
        let dir = tempfile::tempdir().unwrap();
        let jobs = dir.path().to_owned();
        for (first, second) in [(300, 1600), (1600, 300), (1600, 1600)] {
            let owner = acquire(jobs.clone(), &[1; 32], first, LIMIT).unwrap();
            assert!(!owner.requested(second));
            let path = jobs.clone();
            let waiter = std::thread::spawn(move || acquire(path, &[1; 32], second, LIMIT));
            wait_for_demand(&owner, second);
            if first != second {
                assert!(!owner.requested(first));
            }
            drop(owner);
            let next = waiter.join().unwrap().unwrap();
            assert!(!next.requested(second));
        }
    }

    #[test]
    fn different_source_busy_timeout_and_abandoned_marker() {
        let dir = tempfile::tempdir().unwrap();
        let jobs = dir.path().to_owned();
        let owner = acquire(jobs.clone(), &[1; 32], 300, LIMIT).unwrap();
        let mut other = [2; 32];
        other[0] = 1;
        let err = acquire(jobs.clone(), &other, 1600, LIMIT).err().unwrap();
        assert_eq!(err.to_string(), "Preview stripe busy");
        assert!(!owner.requested(1600));
        assert!(acquire(jobs.clone(), &[1; 32], 1600, Duration::from_millis(25)).is_err());
        assert!(!owner.requested(1600));
        assert!(acquire(jobs.clone(), &[2; 32], 1600, Duration::ZERO).is_ok());
        drop(owner);
        let _next = acquire(jobs.clone(), &other, 1600, Duration::ZERO).unwrap();
        assert!(matches_key(&jobs.join("decode-1.key"), &other));
    }

    #[test]
    fn waiter_steps_aside_when_another_source_takes_the_stripe() {
        let dir = tempfile::tempdir().unwrap();
        let jobs = dir.path().to_owned();
        let owner = acquire(jobs.clone(), &[1; 32], 300, LIMIT).unwrap();
        let path = jobs.clone();
        let waiter = std::thread::spawn(move || acquire(path, &[1; 32], 1600, LIMIT));
        wait_for_demand(&owner, 1600);
        // Simulate a new decoder winning the lock between two waiter polls.
        let mut other = [1; 32];
        other[1] = 9;
        atomic(&jobs.join("decode-1.key"), &other, true).unwrap();
        let error = waiter.join().unwrap().err().unwrap();
        assert_eq!(error.to_string(), "Preview stripe busy");
        assert!(!owner.requested(1600));
    }

    #[cfg(unix)]
    #[test]
    fn refuse_symlinked_job_files() {
        let dir = tempfile::tempdir().unwrap();
        let jobs = dir.path().to_owned();
        let target = jobs.join("outside");
        std::os::unix::fs::symlink(&target, jobs.join("decode-1.key")).unwrap();
        assert!(acquire(jobs, &[1; 32], 300, LIMIT).is_err());
        assert!(!target.exists());
    }
}
