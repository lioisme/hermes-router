//! 单实例租约(NEPTUNIUM_V1 D10a;业主令⑧「原生实现…杜绝锁库、泄露」)。
//!
//! **不变量**:同一 `{db}` 路径在**任一时点至多一个进程持写权** —— 由 OS 级
//! 排他文件租约给出,而不是靠调用点自觉。机制 = **标准库** `std::fs::File::try_lock`
//! (Rust 1.89 起稳定;POSIX = `flock(2)`,Windows = `LockFileEx`),零新依赖、
//! 零外部命令、零 journal mode 变更。
//!
//! 为什么这是「原生」而不是补丁:
//!
//! * 判据由**内核**执行 —— 租约挂在打开的文件描述上,进程正常退出 / panic /
//!   `SIGKILL` / 容器被杀都由内核回收 ⇒ **无残留锁、无 pid 活性探测、无超时**;
//! * 拿不到锁 = 第二写者 ⇒ 在**迁移前**fail-fast,把 AGENTS.md 触发面①
//!   (「同库多进程,…,第二写者恒撞」)从「运行期偶发 `db_busy`」变成
//!   「启动期一句可判错误 + 非零退出码」;
//! * 锁文件 `{db}.lock` 与 SQLite 的 `-wal`/`-shm` 同层且不冲突,写入持有者
//!   pid 仅作诊断(判定权威仍是内核租约本身)。
//!
//! 边界:`:memory:` / 空路径无跨进程共享面 ⇒ 不取租约(`Ok(None)`)。

use std::fs::{File, TryLockError};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// 租约获取失败(两类:别人持有 / 锁文件不可用)。
#[derive(Debug)]
pub enum LeaseError {
    /// 同路径已有**存活进程**持租约 ⇒ 本进程是第二写者,拒绝启动。
    ///
    /// `holder_pid` 为诊断位(读锁文件所得;持锁者可能已换人,以内核判定为准)。
    AlreadyHeld {
        lock_path: PathBuf,
        holder_pid: Option<u32>,
    },
    /// 锁文件不可创建/不可加锁(目录不存在、权限不足等)。
    Io {
        lock_path: PathBuf,
        source: std::io::Error,
    },
}

impl std::fmt::Display for LeaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyHeld {
                lock_path,
                holder_pid,
            } => {
                write!(
                    f,
                    "database {} is already locked by a live process (lock file {}",
                    lock_path.display(),
                    lock_path.display()
                )?;
                match holder_pid {
                    Some(pid) => write!(f, ", holder pid {pid}"),
                    None => Ok(()),
                }?;
                write!(f, "); refusing to start as a second writer")
            }
            Self::Io { lock_path, source } => write!(
                f,
                "cannot acquire database lease on {}: {source}",
                lock_path.display()
            ),
        }
    }
}

impl std::error::Error for LeaseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::AlreadyHeld { .. } => None,
            Self::Io { source, .. } => Some(source),
        }
    }
}

/// POSIX flock(2) 非阻塞排他锁(std 在 Android 返回 Unsupported 时的回落)。
/// 返回 Ok(false) = 另一进程持有;Ok(true) = 本进程已持锁。
#[cfg(unix)]
fn try_flock(file: &File) -> std::io::Result<bool> {
    use std::os::unix::io::AsRawFd;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        return Ok(true);
    }
    let err = std::io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::EWOULDBLOCK) {
        Ok(false)
    } else {
        Err(err)
    }
}

#[cfg(not(unix))]
fn try_flock(_file: &File) -> std::io::Result<bool> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "flock fallback is unavailable on this platform",
    ))
}

/// 单实例租约(**进程存活期持有**;`Drop` = 关闭文件描述 = 内核即时释放)。
#[derive(Debug)]
pub struct DbLease {
    lock_path: PathBuf,
    /// 只作租约载体:本字段存活 = 租约存活(字段顺序无关,`File` 无 Drop 钩子)。
    file: File,
}

impl DbLease {
    /// 取 `{db}.lock` 的**排他**租约。
    ///
    /// 返回 `Ok(None)` = 该路径无跨进程共享面(`:memory:`/空路径),不取租约;
    /// 返回 `Err(AlreadyHeld)` = 另有存活进程持有同一库 ⇒ 调用方必须 fail-fast。
    pub fn acquire(db_path: &str) -> Result<Option<Self>, LeaseError> {
        let Some(lock_path) = lock_path_of(db_path) else {
            return Ok(None);
        };
        let file = File::options()
            .create(true)
            .read(true)
            .write(true)
            // 不截断:取锁**前**截断会抹掉在持锁者的 pid(诊断位);本进程的 pid
            // 在成功持锁后由 `write_pid` 显式截断重写。
            .truncate(false)
            .open(&lock_path)
            .map_err(|source| LeaseError::Io {
                lock_path: lock_path.clone(),
                source,
            })?;
        match file.try_lock() {
            Ok(()) => {}
            // 内核判定:同文件描述另有一份排他租约 ⇒ 第二写者。
            Err(TryLockError::WouldBlock) => {
                return Err(LeaseError::AlreadyHeld {
                    holder_pid: read_pid(&file),
                    lock_path,
                });
            }
            Err(TryLockError::Error(source)) => {
                // Android(bionic)的 std 适配层把 flock 标为 Unsupported;
                // 内核本身提供 flock(2) ⇒ 显式回落,保持单写者租约语义。
                if source.kind() == std::io::ErrorKind::Unsupported {
                    match try_flock(&file) {
                        Ok(true) => {}
                        Ok(false) => {
                            return Err(LeaseError::AlreadyHeld {
                                holder_pid: read_pid(&file),
                                lock_path,
                            });
                        }
                        Err(source) => {
                            return Err(LeaseError::Io { lock_path, source });
                        }
                    }
                } else {
                    return Err(LeaseError::Io { lock_path, source });
                }
            }
        }
        // 持锁后写 pid:锁内单写者 ⇒ 写入无竞态;仅诊断,判定权在内核租约。
        let _ = write_pid(&file);
        Ok(Some(Self { lock_path, file }))
    }

    /// 锁文件路径(`{db}.lock`;诊断/测试用)。
    pub fn lock_path(&self) -> &Path {
        &self.lock_path
    }

    /// 锁文件里登记的持有者 pid(诊断位:此刻持有者就是本进程;读不到 = `None`)。
    pub fn holder_pid(&self) -> Option<u32> {
        read_pid(&self.file)
    }
}

/// `{db}` → `{db}.lock`(`:memory:` / 空白路径 = `None`,无租约语义)。
///
/// **别名折叠**:父目录经 `std::fs::canonicalize` 规范化(相对/绝对、
/// `./x` 与 `x`、符号链接目录 ⇒ **同一把锁**)。判据里的「同一库」不允许被
/// 路径写法绕过 —— `--db hermes-router.db` 与 `DATABASE_URL=/abs/…/hermes-router.db`
/// 指向同一文件时必须撞同一把锁。父目录不存在(全新安装)时退回原样,
/// 由后续 `open` 给出明确 IO 错误。
pub fn lock_path_of(db_path: &str) -> Option<PathBuf> {
    let p = db_path.trim();
    if p.is_empty() || p == ":memory:" {
        return None;
    }
    let db = Path::new(p);
    let dir = db
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    match db.file_name() {
        Some(name) => Some(dir.join(format!("{}.lock", name.to_string_lossy()))),
        // 无文件名分量(如以 `..` 结尾):退回字面派生,交由 open 定成败
        None => Some(PathBuf::from(format!("{p}.lock"))),
    }
}

/// 读锁文件里的持有者 pid(诊断位;读不到 = `None`,不改变判定)。
fn read_pid(file: &File) -> Option<u32> {
    let mut buf = String::new();
    let mut f = file;
    f.read_to_string(&mut buf).ok()?;
    buf.trim().parse().ok()
}

/// 把本进程 pid 写进锁文件(截断重写;失败忽略 —— 诊断位不影响租约)。
fn write_pid(file: &File) -> std::io::Result<()> {
    let mut f = file;
    f.set_len(0)?;
    f.seek(SeekFrom::Start(0))?;
    write!(f, "{}", std::process::id())?;
    f.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db_path(dir: &tempfile::TempDir, name: &str) -> String {
        dir.path().join(name).to_string_lossy().into_owned()
    }

    /// D10a 主判据①:同路径第二持有者必被拒(第二写者零容忍)。
    #[test]
    fn second_lease_on_same_path_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let db = db_path(&dir, "hermes-router.db");
        let first = DbLease::acquire(&db)
            .expect("首次获取必须成功")
            .expect("文件库必须持租约");
        assert_eq!(first.lock_path(), lock_path_of(&db).unwrap());
        assert_eq!(
            first.lock_path().file_name().unwrap(),
            "hermes-router.db.lock",
            "锁文件名 = {{db 文件名}}.lock"
        );
        if let Some(pid) = first.holder_pid() {
            assert_eq!(pid, std::process::id(), "持锁者须登记本进程 pid");
        }

        let err = DbLease::acquire(&db).expect_err("同路径第二次获取必须失败");
        match err {
            LeaseError::AlreadyHeld {
                lock_path,
                holder_pid,
            } => {
                assert_eq!(lock_path, lock_path_of(&db).unwrap());
                // 诊断位:同进程重入时 pid 可读回自身(POSIX;Windows 强制锁下
                // 可能读不到 ⇒ 只断言「不误报他者」)。
                if let Some(pid) = holder_pid {
                    assert_eq!(pid, std::process::id());
                }
            }
            other => panic!("期望 AlreadyHeld,得到 {other:?}"),
        }
    }

    /// 路径**别名折叠**:同一库的不同写法(绝对/相对、`./`、`sub/..`)必须撞
    /// 同一把锁 —— 否则「同一库」的判据会被写法绕过(父目录 canonicalize)。
    #[test]
    fn path_aliases_collapse_to_the_same_lease() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        let db = db_path(&dir, "hermes-router.db");
        let _held = DbLease::acquire(&db).unwrap().unwrap();
        for alias in [
            format!("{}/./hermes-router.db", dir.path().display()),
            format!("{}/sub/../hermes-router.db", dir.path().display()),
        ] {
            assert!(
                matches!(
                    DbLease::acquire(&alias),
                    Err(LeaseError::AlreadyHeld { .. })
                ),
                "别名必须撞同一把锁:{alias}"
            );
        }
    }

    /// D10a 主判据②:释放(drop ⇒ 关闭 fd)后可再次获取 ⇒ 无残留锁;
    /// 且「再次获取」仍是排他的(第三个持有者照样被拒)。
    #[test]
    fn lease_reusable_after_release() {
        let dir = tempfile::tempdir().unwrap();
        let db = db_path(&dir, "hermes-router.db");
        let first = DbLease::acquire(&db).unwrap().unwrap();
        drop(first);
        let second = DbLease::acquire(&db)
            .expect("释放后必须可再次获取")
            .expect("文件库必须持租约");
        assert!(DbLease::acquire(&db).is_err(), "重获后仍须排他");
        drop(second);
        assert!(
            DbLease::acquire(&db).unwrap().is_some(),
            "二次释放后仍可获取(无残留)"
        );
    }

    /// D10a 主判据③:不同路径互不干扰(租约按库路径派生,不是进程级全局)。
    #[test]
    fn leases_on_distinct_paths_are_independent() {
        let dir = tempfile::tempdir().unwrap();
        let a = db_path(&dir, "a.db");
        let b = db_path(&dir, "b.db");
        let la = DbLease::acquire(&a).unwrap().unwrap();
        let lb = DbLease::acquire(&b).unwrap().unwrap();
        assert_ne!(la.lock_path(), lb.lock_path());
        assert!(DbLease::acquire(&a).is_err());
        assert!(DbLease::acquire(&b).is_err());
        // 释放其一不影响另一
        drop(la);
        assert!(DbLease::acquire(&a).is_ok());
        assert!(DbLease::acquire(&b).is_err());
    }

    /// 内存库/空路径无跨进程共享面 ⇒ 不取租约,也不产生 `.lock` 文件。
    #[test]
    fn memory_db_takes_no_lease() {
        assert!(DbLease::acquire(":memory:").unwrap().is_none());
        assert!(DbLease::acquire("   ").unwrap().is_none());
        assert_eq!(lock_path_of(":memory:"), None);
        let lp = lock_path_of("hermes-router.db").expect("文件库必须有锁路径");
        assert_eq!(lp.file_name().unwrap(), "hermes-router.db.lock");
        assert!(
            lp.is_absolute(),
            "父目录规范化 ⇒ 相对/绝对写法折叠到同一把锁:{lp:?}"
        );
    }

    /// 目录不存在 ⇒ 明确 IO 错误(不是静默放行第二写者)。
    #[test]
    fn missing_directory_is_an_error_not_a_pass() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("nope").join("hermes-router.db");
        let err = DbLease::acquire(&missing.to_string_lossy()).expect_err("必须报错");
        assert!(matches!(err, LeaseError::Io { .. }), "得到 {err:?}");
    }
}
