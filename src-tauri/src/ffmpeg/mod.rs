//! ffmpeg / ffprobe ツール連携。
//!
//! WebM（Lofty 非対応）のメタデータ読み取りと、ffmpeg 本体の初回ダウンロードを担う。

use std::io::Read;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub mod download;
pub mod locate;
pub mod probe;

pub use locate::find;

/// 実行ファイル名（Windows は `.exe` を付与）。
pub(crate) fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Windows でサブプロセスのコンソール窓を表示しないようにする（`CREATE_NO_WINDOW`）。
pub(crate) fn no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// タイムアウト付きで子プロセスを実行し、その出力を返す。
///
/// `Command::output()` は終了を無期限待機するため、破損・巨大・細工された入力で
/// 外部ツール（ffprobe/ffmpeg/fpcalc 等）がハングすると呼び出しスレッドが永久固定される。
/// 本関数は `timeout` を超えたら子プロセスを kill し `TimedOut` エラーを返す。
/// stdout/stderr は専用スレッドで読み切り、パイプバッファ詰まりによるデッドロックを防ぐ。
pub(crate) fn output_with_timeout(cmd: &mut Command, timeout: Duration) -> std::io::Result<Output> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = no_window(cmd).spawn()?;
    // パイプは別スレッドで吸い出す（バッファが詰まると子プロセスが書込でブロックするため）
    let mut out_pipe = child.stdout.take().expect("stdout is piped");
    let mut err_pipe = child.stderr.take().expect("stderr is piped");
    let out_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out_pipe.read_to_end(&mut buf);
        buf
    });
    let err_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = err_pipe.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let stdout = out_handle.join().unwrap_or_default();
                let stderr = err_handle.join().unwrap_or_default();
                return Ok(Output {
                    status,
                    stdout,
                    stderr,
                });
            }
            Ok(None) => {}
            Err(e) => {
                // try_wait 自体の失敗(OSレベル)でも、他経路と同様に子を始末してから返す
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        }
        if Instant::now() >= deadline {
            // タイムアウト時は読み取りスレッドを意図的にデタッチする。
            // 直接実行する ffprobe/ffmpeg/fpcalc は kill で書込端が閉じて EOF となり、
            // read_to_end が即終了するため join せずとも滞留しない（パイプを継承する孫は無い）。
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "プロセスがタイムアウトしました",
            ));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// コマンドが `-version` で起動できるか確認する（短いタイムアウト付き）。
/// ffmpeg/ffprobe/fpcalc のシステム PATH 検出に共通利用する。
pub(crate) fn command_works(cmd: &str) -> bool {
    let mut command = Command::new(cmd);
    command.arg("-version");
    output_with_timeout(&mut command, Duration::from_secs(10))
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// 正常終了時に出力を取得でき、status が成功になる。
    #[test]
    fn output_with_timeout_returns_output_on_success() {
        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", "echo", "hello"]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", "echo hello"]);
            c
        };
        let out =
            output_with_timeout(&mut cmd, Duration::from_secs(10)).expect("実行に成功するはず");
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).contains("hello"));
    }

    /// 終了しないプロセスは timeout で kill され ErrorKind::TimedOut を返す。
    #[test]
    fn output_with_timeout_returns_timed_out_on_hang() {
        let mut cmd = if cfg!(windows) {
            // ping -n 10 127.0.0.1 は約9秒かかる（疑似スリープ）
            let mut c = Command::new("ping");
            c.args(["-n", "10", "127.0.0.1"]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", "sleep 10"]);
            c
        };
        let err = output_with_timeout(&mut cmd, Duration::from_millis(300)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
    }

    /// パイプバッファ(約64KiB)を大きく超える出力でも、別スレッド読取でデッドロックしない。
    #[test]
    fn output_with_timeout_reads_large_output_without_deadlock() {
        let mut tmp = tempfile::NamedTempFile::new().unwrap();
        tmp.write_all(&vec![b'a'; 200_000]).unwrap();
        let path = tmp.path();
        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.arg("/C").arg("type").arg(path);
            c
        } else {
            let mut c = Command::new("cat");
            c.arg(path);
            c
        };
        let out =
            output_with_timeout(&mut cmd, Duration::from_secs(30)).expect("実行に成功するはず");
        assert!(out.status.success());
        assert!(out.stdout.len() >= 200_000);
    }
}
