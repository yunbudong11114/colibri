//! Optional, verified voice models. The native engine remains package-managed.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Deserialize)]
struct Asset {
    name: String,
    remote: String,
    bytes: u64,
    sha256: String,
}
#[derive(Deserialize)]
struct Manifest {
    revision: String,
    files: Vec<Asset>,
}
fn manifest() -> Manifest {
    serde_json::from_str(include_str!("../assets/voice-model.json"))
        .expect("built-in voice manifest")
}
fn root(home: &Path) -> PathBuf {
    home.join("voice")
}
fn model(home: &Path) -> PathBuf {
    root(home).join("model-v1")
}
fn stopped() -> Result<(), String> {
    if crate::cancellation::cancelled() {
        Err("安装已取消，未完成的下载已清理。".into())
    } else {
        Ok(())
    }
}
pub(crate) fn lease(home: &Path, exclusive: bool) -> Result<File, String> {
    fs::create_dir_all(root(home)).map_err(|e| e.to_string())?;
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(root(home).join(".lock"))
        .map_err(|e| e.to_string())?;
    let mode = if exclusive {
        libc::LOCK_EX
    } else {
        libc::LOCK_SH
    };
    if unsafe { libc::flock(file.as_raw_fd(), mode | libc::LOCK_NB) } != 0 {
        return Err("离线语音正在使用或安装中，请稍后重试。".into());
    }
    Ok(file)
}
pub(crate) fn engine_directory() -> Option<PathBuf> {
    let mut paths = Vec::new();
    if let Some(path) = std::env::var_os("COLIBRI_OFFLINE_SPEECH") {
        paths.push(PathBuf::from(path));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            paths.push(parent.join("offline-speech"));
        }
    }
    #[cfg(target_os = "linux")]
    paths.push(PathBuf::from("/usr/lib/colibri/offline-speech"));
    paths.into_iter().find(|p| p.join("sherpa-ncnn").is_file())
}
fn complete(path: &Path, assets: &[Asset], verify: bool) -> bool {
    assets.iter().all(|asset| {
        let file = path.join(&asset.name);
        if !fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() == asset.bytes) {
            return false;
        }
        !verify || digest(&file).is_ok_and(|hash| hash == asset.sha256)
    })
}
fn digest(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 8192];
    loop {
        stopped()?;
        let n = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
pub(crate) fn installed_directory(home: &Path) -> Option<PathBuf> {
    let assets = manifest().files;
    let managed = model(home);
    if complete(&managed, &assets, false) {
        return Some(managed);
    }
    None
}
pub(crate) fn command(text: &str) -> Option<&str> {
    use crate::slash::{parse, Command, Voice};
    match parse(text)? {
        Command::Voice(action) => Some(match action {
            Voice::Status => "status",
            Voice::Install => "install",
            Voice::Uninstall => "uninstall",
            Voice::Record => "record",
            Voice::Help => "help",
        }),
        _ => None,
    }
}

pub(crate) fn run(home: &Path, action: &str, progress: impl Fn(&str)) -> Result<String, String> {
    match action {
        "status" => {
            let engine = engine_directory().is_some();
            let path = installed_directory(home);
            Ok(match (engine, path) {
                (true, Some(path)) => format!("离线语音已就绪。\n模型目录：{}", path.display()),
                (true, None) => "离线语音尚未安装。\n输入 /voice install 安装模型（约 50.6 MiB）。".into(),
                (false, _) => "当前平台尚未提供离线语音引擎。掌机安装包包含兼容引擎。".into(),
            })
        }
        "record" => Ok("此入口不支持远程启动录音，请使用本地 App 或支持录音的本地 REPL。".into()),
        "install" => install(home, progress),
        "uninstall" => {
            let _lock = lease(home, true)?;
            clean_staging(home)?;
            if model(home).exists() { fs::remove_dir_all(model(home)).map_err(|e| e.to_string())?; }
            Ok("个人离线语音模型已卸载。输入 /voice install 可重新安装。".into())
        }
        _ => Ok("用法：/voice 或 /voice status 查看状态，/voice install 安装，/voice uninstall 卸载，/voice record 本地录音。\n安装时 /stop 取消。".into()),
    }
}
fn install(home: &Path, progress: impl Fn(&str)) -> Result<String, String> {
    engine_directory().ok_or("当前平台尚未提供兼容的离线语音引擎。")?;
    let _lock = lease(home, true)?;
    let manifest = manifest();
    stopped()?;
    clean_staging(home)?;
    progress("正在检查语音模型");
    if complete(&model(home), &manifest.files, true) {
        return Ok("离线语音已安装，无需重复下载。".into());
    }
    let total: u64 = manifest.files.iter().map(|a| a.bytes).sum();
    check_space(&root(home), total + 16 * 1024 * 1024)?;
    let staging = crate::config_io::Scratch::new(&root(home)).map_err(|e| e.to_string())?;
    let base = format!("https://huggingface.co/csukuangfj/sherpa-ncnn-streaming-zipformer-small-bilingual-zh-en-2023-02-16/resolve/{}", manifest.revision);
    let sources = [
        base.clone(),
        base.replace("huggingface.co", "hf-mirror.com"),
    ];
    download_all(&sources, &manifest.files, &staging.0, &progress)?;
    stopped()?;
    progress("正在安装语音模型");
    if model(home).exists() {
        fs::remove_dir_all(model(home)).map_err(|e| e.to_string())?;
    }
    fs::rename(&staging.0, model(home)).map_err(|e| e.to_string())?;
    Ok("离线语音安装完成，可以开始录音。".into())
}
fn clean_staging(home: &Path) -> Result<(), String> {
    // The exclusive lease excludes live installers. Only our own temporary
    // directories are removed, before calculating the available disk space.
    for entry in fs::read_dir(root(home)).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name().to_string_lossy().starts_with(".colibri-")
            && entry.file_type().map_err(|e| e.to_string())?.is_dir()
        {
            fs::remove_dir_all(entry.path()).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn check_space(path: &Path, required: u64) -> Result<(), String> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    if unsafe { libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return Err("无法检查模型安装目录的剩余空间。".into());
    }
    let stat = unsafe { stat.assume_init() };
    let available = (stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64);
    if available < required {
        return Err(format!(
            "存储空间不足，需要至少 {} MiB 可用空间。",
            required.div_ceil(1024 * 1024)
        ));
    }
    Ok(())
}
fn download_all(
    bases: &[String],
    assets: &[Asset],
    directory: &Path,
    progress: &impl Fn(&str),
) -> Result<(), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(5))
        .timeout_write(Duration::from_secs(5))
        .build();
    let total: u64 = assets.iter().map(|a| a.bytes).sum();
    let mut completed = 0;
    let mut preferred = 0;
    if bases.is_empty() {
        return Err("没有可用的模型下载源。".into());
    }
    for asset in assets {
        stopped()?;
        let mut error = String::new();
        for attempt in 0..3 {
            stopped()?;
            let source_index = (preferred + attempt).min(bases.len() - 1);
            let result = download(
                &agent,
                &format!("{}/{}", bases[source_index], asset.remote),
                &directory.join(&asset.name),
                asset,
                completed,
                total,
                progress,
            );
            match result {
                Ok(()) => {
                    preferred = source_index;
                    error.clear();
                    break;
                }
                Err(e) => {
                    error = e;
                    stopped()?;
                    if attempt < 2 {
                        progress(if source_index == 0 && bases.len() > 1 {
                            "切换备用模型源"
                        } else {
                            "连接中断，正在重试"
                        });
                    }
                }
            }
        }
        if !error.is_empty() {
            return Err(format!(
                "语音模型下载失败：{error}\n请检查网络后重新输入 /voice install。"
            ));
        }
        completed += asset.bytes;
    }
    Ok(())
}
fn download(
    agent: &ureq::Agent,
    url: &str,
    path: &Path,
    asset: &Asset,
    completed: u64,
    total: u64,
    progress: &impl Fn(&str),
) -> Result<(), String> {
    let response = agent.get(url).call().map_err(|error| match error {
        ureq::Error::Status(code, _) => format!("下载服务器返回 HTTP {code}"),
        ureq::Error::Transport(_) => "网络连接失败或超时".to_string(),
    })?;
    if response.status() != 200 {
        return Err("下载服务器未返回完整文件。".into());
    }
    let mut reader = response.into_reader();
    let mut output = File::create(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 8192];
    let mut bytes = 0u64;
    let mut last = Instant::now() - Duration::from_secs(1);
    loop {
        stopped()?;
        let count = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        bytes += count as u64;
        if bytes > asset.bytes {
            return Err("模型文件超过预期大小。".into());
        }
        output
            .write_all(&buffer[..count])
            .map_err(|e| e.to_string())?;
        hash.update(&buffer[..count]);
        if last.elapsed() >= Duration::from_millis(300) {
            progress(&format!(
                "下载语音模型 · {}%",
                (completed + bytes) * 100 / total.max(1)
            ));
            last = Instant::now();
        }
    }
    if bytes != asset.bytes || format!("{:x}", hash.finalize()) != asset.sha256 {
        return Err("模型文件不完整或校验失败。".into());
    }
    output.sync_all().map_err(|e| e.to_string())?;
    progress(&format!(
        "下载语音模型 · {}%",
        (completed + bytes) * 100 / total.max(1)
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    struct Server {
        url: String,
        stop: Arc<AtomicBool>,
        worker: Option<std::thread::JoinHandle<()>>,
    }
    impl Server {
        fn new(body: Vec<u8>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            listener.set_nonblocking(true).unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let flag = stop.clone();
            let worker = std::thread::spawn(move || {
                while !flag.load(Ordering::SeqCst) {
                    if let Ok((mut stream, _)) = listener.accept() {
                        stream
                            .set_read_timeout(Some(Duration::from_secs(1)))
                            .unwrap();
                        let mut request = [0; 2048];
                        let _ = stream.read(&mut request);
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(&body);
                    } else {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
            });
            Self {
                url,
                stop,
                worker: Some(worker),
            }
        }
    }
    impl Drop for Server {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            self.worker.take().unwrap().join().unwrap();
        }
    }
    fn asset(data: &[u8]) -> Asset {
        Asset {
            name: "test.bin".into(),
            remote: "test.bin".into(),
            bytes: data.len() as u64,
            sha256: format!("{:x}", Sha256::digest(data)),
        }
    }
    #[test]
    fn download_checks_size_and_hash_without_publishing_partial_models() {
        let scratch = crate::config_io::Scratch::new(&std::env::temp_dir()).unwrap();
        let server = Server::new(b"valid-model".to_vec());
        let assets = vec![asset(b"valid-model")];
        download_all(&[server.url.clone()], &assets, &scratch.0, &|_| {}).unwrap();
        assert!(complete(&scratch.0, &assets, true));
        let wrong = vec![asset(b"wrong-model")];
        assert!(download_all(&[server.url.clone()], &wrong, &scratch.0, &|_| {}).is_err());
        assert!(!complete(&scratch.0, &wrong, true));
    }
    #[test]
    fn failed_origin_uses_verified_backup_source() {
        let scratch = crate::config_io::Scratch::new(&std::env::temp_dir()).unwrap();
        let server = Server::new(b"model".to_vec());
        let sources = vec!["http://127.0.0.1:1".into(), server.url.clone()];
        let assets = vec![asset(b"model")];
        download_all(&sources, &assets, &scratch.0, &|_| {}).unwrap();
        assert!(complete(&scratch.0, &assets, true));
    }

    #[test]
    fn cancellation_stops_before_creating_files() {
        let scratch = crate::config_io::Scratch::new(&std::env::temp_dir()).unwrap();
        let token = crate::cancellation::Cancellation::default();
        token.cancel();
        let _scope = crate::cancellation::Scope::enter(token);
        assert!(download_all(
            &["http://127.0.0.1:1".into()],
            &[asset(b"x")],
            &scratch.0,
            &|_| {}
        )
        .is_err());
        assert!(!scratch.0.join("test.bin").exists());
    }
    #[test]
    fn cancellation_during_stream_leaves_no_published_model() {
        let scratch = crate::config_io::Scratch::new(&std::env::temp_dir()).unwrap();
        let bytes = vec![42u8; 65536];
        let server = Server::new(bytes.clone());
        let token = crate::cancellation::Cancellation::default();
        let _scope = crate::cancellation::Scope::enter(token.clone());
        let result = download_all(&[server.url.clone()], &[asset(&bytes)], &scratch.0, &|_| {
            token.cancel()
        });
        assert!(result.is_err());
        assert!(!model(&scratch.0).exists());
        assert!(fs::metadata(scratch.0.join("test.bin")).unwrap().len() < bytes.len() as u64);
    }

    #[test]
    fn recording_lease_blocks_installer_and_uninstall() {
        let scratch = crate::config_io::Scratch::new(&std::env::temp_dir()).unwrap();
        let recording = lease(&scratch.0, false).unwrap();
        assert!(lease(&scratch.0, true).is_err());
        assert!(run(&scratch.0, "uninstall", |_| {}).is_err());
        drop(recording);
        let installer = lease(&scratch.0, true).unwrap();
        assert!(lease(&scratch.0, false).is_err());
        drop(installer);
        assert!(lease(&scratch.0, false).is_ok());
    }
    #[test]
    fn uninstall_removes_only_managed_model_and_staging() {
        let scratch = crate::config_io::Scratch::new(&std::env::temp_dir()).unwrap();
        fs::create_dir_all(model(&scratch.0)).unwrap();
        fs::write(model(&scratch.0).join("test"), b"model").unwrap();
        fs::write(scratch.0.join("memory.txt"), b"keep").unwrap();
        let abandoned = root(&scratch.0).join(".colibri-abandoned");
        fs::create_dir(&abandoned).unwrap();
        fs::write(abandoned.join("partial"), b"partial").unwrap();
        run(&scratch.0, "uninstall", |_| {}).unwrap();
        assert!(!model(&scratch.0).exists());
        assert!(!abandoned.exists());
        assert!(!root(&scratch.0).join("disabled").exists());
        assert_eq!(fs::read(scratch.0.join("memory.txt")).unwrap(), b"keep");
        assert!(installed_directory(&scratch.0).is_none());
    }
    #[test]
    fn command_parsing_and_space_guard() {
        assert_eq!(command("/voice"), Some("status"));
        assert_eq!(command(" /voice install "), Some("install"));
        assert_eq!(command("/voice install extra"), None);
        assert_eq!(command("/voiceprint"), None);
        let scratch = crate::config_io::Scratch::new(&std::env::temp_dir()).unwrap();
        assert!(check_space(&scratch.0, u64::MAX).is_err());
    }
}
