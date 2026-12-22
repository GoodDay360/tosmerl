use std::{
    fs::File,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

use tempfile::TempDir;
use uuid::Uuid;

const BIN: &str = env!("CARGO_BIN_EXE_tosmerl-server");
const TEST_DB_PASSWORD: &str = "DbSecr@t#Value7";
const TEST_ADMIN_PASSWORD: &str = "AdminSecr@t#Value9";

fn full_config_env() -> Vec<(&'static str, &'static str)> {
    vec![
        ("APP_ENV", "development"),
        ("SERVER_MODE", "full"),
        ("SERVER_HOST", "127.0.0.1"),
        ("SERVER_PORT", "8080"),
        ("PUBLIC_API_ENABLED", "true"),
        ("DATABASE_HOST", "127.0.0.1"),
        ("DATABASE_PORT", "5432"),
        ("DATABASE_NAME", "tosmerl"),
        ("DATABASE_USER", "tosmerl"),
        ("DATABASE_PASSWORD", TEST_DB_PASSWORD),
        ("DATABASE_SSL_MODE", "prefer"),
        ("DATABASE_MAX_CONNECTIONS", "10"),
        ("FRONTEND_URL", "http://localhost:5173"),
        ("SIMKL_CLIENT_ID", "real-looking-client-id"),
        ("ADMIN_USER", "admin"),
        ("ADMIN_PASSWORD", TEST_ADMIN_PASSWORD),
    ]
}

fn run_full_config_command(
    dir: &TempDir,
    overrides: &[(&str, Option<&str>)],
) -> (std::process::ExitStatus, String, String) {
    let mut command = base_command(dir);
    command.args(["--mode", "full"]);
    for (key, value) in full_config_env() {
        if let Some((_, override_value)) = overrides
            .iter()
            .find(|(override_key, _)| *override_key == key)
        {
            if let Some(value) = override_value {
                command.env(key, value);
            }
        } else {
            command.env(key, value);
        }
    }
    for (key, value) in overrides {
        if !full_config_env().iter().any(|(env_key, _)| env_key == key) {
            if let Some(value) = value {
                command.env(key, value);
            }
        }
    }
    run_output(command)
}

fn assert_no_test_passwords(stdout: &str, stderr: &str) {
    for output in [stdout, stderr] {
        assert!(
            !output.contains(TEST_DB_PASSWORD),
            "password leaked: {output}"
        );
        assert!(
            !output.contains(TEST_ADMIN_PASSWORD),
            "admin password leaked: {output}"
        );
    }
}

fn temp_dir() -> TempDir {
    tempfile::tempdir().expect("temp dir")
}

fn base_command(dir: &TempDir) -> Command {
    let mut command = Command::new(BIN);
    command.current_dir(dir.path()).env_clear();
    command
}

fn load_dotenv_for_db() -> Vec<(String, String)> {
    let _ = dotenvy::from_filename(".env");
    [
        "DATABASE_HOST",
        "DATABASE_PORT",
        "DATABASE_NAME",
        "DATABASE_USER",
        "DATABASE_PASSWORD",
    ]
    .iter()
    .map(|name| {
        let value = std::env::var(name).unwrap_or_else(|_| panic!("{name} must exist in .env"));
        ((*name).to_string(), value)
    })
    .collect()
}

fn run_output(mut command: Command) -> (std::process::ExitStatus, String, String) {
    let output = command.output().expect("run binary");
    (
        output.status,
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind ephemeral port");
    listener.local_addr().unwrap().port()
}

fn http_get(port: u16, path: &str) -> Option<String> {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(400)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut response = String::new();
    stream.read_to_string(&mut response).ok()?;
    Some(response)
}

fn wait_for_health(port: u16, timeout: Duration) -> Option<String> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if let Some(response) = http_get(port, "/health") {
            if response.starts_with("HTTP/1.1 200") {
                return Some(response);
            }
        }
        sleep(Duration::from_millis(100));
    }
    None
}

#[test]
fn help_and_version_do_not_load_config() {
    let dir = temp_dir();
    let (status, stdout, stderr) = run_output({
        let mut command = base_command(&dir);
        command.arg("--help");
        command
    });
    assert!(status.success(), "stderr: {stderr}");
    assert!(stdout.contains("full"));
    assert!(stdout.contains("sync-only"));
    assert!(stdout.contains("--mode"));
    assert!(stdout.contains("user"));
    assert!(stdout.contains("api-access"));
    assert!(stdout.contains("token"));
    assert!(stdout.contains("openapi"));

    let (status, stdout, stderr) = run_output({
        let mut command = base_command(&dir);
        command.arg("--version");
        command
    });
    assert!(status.success(), "stderr: {stderr}");
    assert!(stdout.contains("tosmerl-server"));
    assert!(stdout.contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn openapi_needs_no_database_or_config() {
    let dir = temp_dir();
    let (status, stdout, stderr) = run_output({
        let mut command = base_command(&dir);
        command.arg("openapi");
        command
    });
    assert!(status.success(), "stderr: {stderr}");
    let document: serde_json::Value = serde_json::from_str(&stdout).expect("valid JSON");
    assert_eq!(document["openapi"], "3.1.0");
}

#[test]
fn unknown_mode_exits_2_and_lists_valid_modes() {
    let dir = temp_dir();
    let (status, _stdout, stderr) = run_output({
        let mut command = base_command(&dir);
        command.env("SERVER_MODE", "not-a-mode");
        command.args(["user", "list"]);
        command
    });
    assert_eq!(status.code(), Some(2));
    assert!(stderr.contains("full, sync-only"), "stderr: {stderr}");

    let (status, _stdout, stderr) = run_output({
        let mut command = base_command(&dir);
        command.args(["--mode", "nope", "user", "list"]);
        command
    });
    assert_eq!(status.code(), Some(2));
    assert!(stderr.contains("full, sync-only"), "stderr: {stderr}");
}

#[test]
fn missing_required_env_exits_1_naming_variable() {
    let dir = temp_dir();
    let (status, _stdout, stderr) = run_output({
        let mut command = base_command(&dir);
        command.args(["--mode", "full"]);
        command
    });
    assert_eq!(status.code(), Some(1));
    assert!(stderr.contains("SERVER_HOST"), "stderr: {stderr}");
    assert!(!stderr.contains("DATABASE_PASSWORD"));
}

#[test]
fn missing_required_database_env_exits_1_naming_variable() {
    let dir = temp_dir();
    for variable in [
        "DATABASE_HOST",
        "DATABASE_PORT",
        "DATABASE_NAME",
        "DATABASE_USER",
        "DATABASE_PASSWORD",
    ] {
        let (status, stdout, stderr) = run_full_config_command(&dir, &[(variable, None)]);
        assert_eq!(status.code(), Some(1), "missing {variable}: {stderr}");
        assert!(
            stderr.contains(variable),
            "missing {variable} error must name it: {stderr}"
        );
        assert_no_test_passwords(&stdout, &stderr);
    }
}

#[test]
fn invalid_database_env_exits_1_naming_variable_without_printing_password() {
    let dir = temp_dir();
    let cases: [(&str, &str); 7] = [
        ("DATABASE_HOST", "bad host name"),
        ("DATABASE_PORT", "not-a-port"),
        ("DATABASE_NAME", "   "),
        ("DATABASE_USER", "   "),
        ("DATABASE_PASSWORD", ""),
        ("DATABASE_SSL_MODE", "bogus"),
        ("DATABASE_MAX_CONNECTIONS", "0"),
    ];
    for (variable, value) in cases {
        let (status, stdout, stderr) = run_full_config_command(&dir, &[(variable, Some(value))]);
        assert_eq!(status.code(), Some(1), "invalid {variable}: {stderr}");
        assert!(
            stderr.contains(variable),
            "invalid {variable} error must name it: {stderr}"
        );
        assert_no_test_passwords(&stdout, &stderr);
    }
}

#[test]
fn optional_database_settings_default_when_omitted() {
    let dir = temp_dir();
    // Removing the optional SSL/pool settings must not produce an error naming
    // them; validation proceeds to the required Simkl client ID instead.
    let (status, stdout, stderr) = run_full_config_command(
        &dir,
        &[
            ("DATABASE_SSL_MODE", None),
            ("DATABASE_MAX_CONNECTIONS", None),
            ("SIMKL_CLIENT_ID", None),
        ],
    );
    assert_eq!(status.code(), Some(1));
    assert!(stderr.contains("SIMKL_CLIENT_ID"), "stderr: {stderr}");
    assert!(!stderr.contains("DATABASE_SSL_MODE"), "stderr: {stderr}");
    assert!(
        !stderr.contains("DATABASE_MAX_CONNECTIONS"),
        "stderr: {stderr}"
    );
    assert_no_test_passwords(&stdout, &stderr);
}

#[test]
fn sync_only_refuses_public_api_disabled() {
    let dir = temp_dir();
    let (status, _stdout, stderr) = run_output({
        let mut command = base_command(&dir);
        command.args(["--mode", "sync-only"]);
        command.env("SERVER_HOST", "127.0.0.1");
        command.env("SERVER_PORT", "8080");
        command.env("PUBLIC_API_ENABLED", "false");
        command
    });
    assert_eq!(status.code(), Some(1));
    assert!(stderr.contains("PUBLIC_API_ENABLED"), "stderr: {stderr}");
}

#[test]
fn production_refuses_placeholder_admin_password_without_leaking_value() {
    let dir = temp_dir();
    let (status, _stdout, stderr) = run_output({
        let mut command = base_command(&dir);
        command.args(["--mode", "full"]);
        command.env("APP_ENV", "production");
        command.env("SERVER_HOST", "127.0.0.1");
        command.env("SERVER_PORT", "8080");
        command.env("DATABASE_HOST", "127.0.0.1");
        command.env("DATABASE_PORT", "5432");
        command.env("DATABASE_NAME", "tosmerl");
        command.env("DATABASE_USER", "tosmerl");
        command.env("DATABASE_PASSWORD", "not-used-because-config-fails");
        command.env("FRONTEND_URL", "https://app.example.com");
        command.env("SIMKL_CLIENT_ID", "real-looking-client-id");
        command.env("ADMIN_USER", "admin");
        command.env("ADMIN_PASSWORD", "CHANGE_ME_ADMIN_PASSWORD");
        command
    });
    assert_eq!(status.code(), Some(1));
    assert!(stderr.contains("ADMIN_PASSWORD"), "stderr: {stderr}");
    assert!(!stderr.contains("CHANGE_ME_ADMIN_PASSWORD"));
}

#[test]
fn user_create_requires_interactive_terminal_and_no_password_argument() {
    let dir = temp_dir();
    let username = format!("nontty_{}", &Uuid::new_v4().simple().to_string()[..8]);
    let mut command = base_command(&dir);
    command.args(["user", "create", &username]);
    command.stdin(Stdio::null());
    for (key, value) in load_dotenv_for_db() {
        command.env(key, value);
    }
    let (status, stdout, stderr) = run_output(command);
    assert_eq!(status.code(), Some(1));
    assert!(stderr.contains("interactive terminal"), "stderr: {stderr}");
    assert!(!stdout.contains("password_set"));
}

#[test]
fn sync_only_starts_without_simkl_or_admin_and_with_cli_mode_override() {
    let dir = temp_dir();
    let port = free_port();
    let out_path = dir.path().join("server-stdout.log");
    let err_path = dir.path().join("server-stderr.log");
    let out_file = File::create(&out_path).unwrap();
    let err_file = File::create(&err_path).unwrap();

    let mut command = base_command(&dir);
    command.args(["--mode", "sync-only"]);
    command.env("SERVER_HOST", "127.0.0.1");
    command.env("SERVER_PORT", port.to_string());
    command.env("PUBLIC_API_ENABLED", "true");
    // An invalid SERVER_MODE is ignored because --mode wins.
    command.env("SERVER_MODE", "invalid-env-mode");
    for (key, value) in load_dotenv_for_db() {
        command.env(key, value);
    }
    command.stdout(Stdio::from(out_file));
    command.stderr(Stdio::from(err_file));
    let child = command.spawn().expect("spawn sync-only server");
    let mut child = ChildGuard(child);

    let health = wait_for_health(port, Duration::from_secs(10));
    let stdout_log = std::fs::read_to_string(&out_path).unwrap_or_default();
    let stderr_log = std::fs::read_to_string(&err_path).unwrap_or_default();
    if health.is_none() {
        let _ = child.0.kill();
        let _ = child.0.wait();
        panic!("sync-only server did not start\nstdout:\n{stdout_log}\nstderr:\n{stderr_log}");
    }
    let health = health.unwrap();
    assert!(health.contains("{\"status\":\"ok\"}"), "health: {health}");
    assert!(
        stdout_log.contains("mode=sync-only"),
        "stdout: {stdout_log}"
    );
    assert!(
        stdout_log.contains("simkl=disabled"),
        "stdout: {stdout_log}"
    );
    assert!(
        stdout_log.contains("frontend=disabled"),
        "stdout: {stdout_log}"
    );
    assert!(
        !stderr_log.contains("SIMKL_CLIENT_ID"),
        "stderr: {stderr_log}"
    );
    assert!(
        !stderr_log.contains("ADMIN_PASSWORD"),
        "stderr: {stderr_log}"
    );

    let website = http_get(port, "/api/auth/session").expect("website route response");
    assert!(website.starts_with("HTTP/1.1 404"), "website: {website}");
    let sync = http_get(port, "/api/v1/server").expect("sync route response");
    assert!(sync.starts_with("HTTP/1.1 401"), "sync: {sync}");
    assert!(sync.contains("TOKEN_MISSING"), "sync: {sync}");

    let _ = child.0.kill();
    let _ = child.0.wait();
}
