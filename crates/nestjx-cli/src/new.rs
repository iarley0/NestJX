use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use crate::{
    args::{NestJxSourceOverride, NewArgs},
    error::CliError,
};

const MAX_APP_NAME_LEN: usize = 64;
const EXE_ANCESTOR_SEARCH_DEPTH: usize = 5;

/// Rust strict, reserved, and weak keywords that cannot be used as crate names.
const RUST_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while", "abstract", "become", "box", "do", "final", "gen", "macro",
    "override", "priv", "try", "typeof", "unsized", "virtual", "yield", "union",
];

/// Resolved `nestjx-native` dependency specification emitted into the scaffolded `Cargo.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeDependency {
    LocalPath(PathBuf),
    Registry(String),
}

impl NativeDependency {
    #[must_use]
    pub fn to_toml_value(&self) -> String {
        match self {
            Self::LocalPath(path) => {
                let normalized = normalize_toml_path(path);
                format!("{{ path = \"{normalized}\" }}")
            }
            Self::Registry(version) => format!("\"{version}\""),
        }
    }
}

/// Environment context injected into `nestjx new` so resolution can be tested deterministically.
#[derive(Debug, Clone)]
pub struct NewContext {
    pub current_dir: PathBuf,
    pub current_exe: Option<PathBuf>,
    pub workspace_env: Option<PathBuf>,
    pub version: String,
}

impl NewContext {
    pub fn from_env() -> Result<Self, CliError> {
        let current_dir = std::env::current_dir()
            .map_err(|err| CliError::io("failed to determine current working directory", err))?;
        let current_exe = std::env::current_exe().ok();
        let workspace_env = std::env::var_os("NESTJX_WORKSPACE_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        Ok(Self {
            current_dir,
            current_exe,
            workspace_env,
            version: env!("CARGO_PKG_VERSION").to_owned(),
        })
    }
}

/// Outcome returned by [`scaffold_project`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScaffoldResult {
    pub project_dir: PathBuf,
    pub dependency: NativeDependency,
}

/// Validates `<app>` name: ASCII `[a-zA-Z0-9_-]`, starts with ASCII letter,
/// no path separators or traversal, and not a Rust keyword.
pub fn validate_app_name(name: &str) -> Result<(), CliError> {
    if name.is_empty() {
        return Err(CliError::Validation("app name cannot be empty".to_owned()));
    }
    if name.len() > MAX_APP_NAME_LEN {
        return Err(CliError::Validation(format!(
            "app name `{name}` exceeds maximum length of {MAX_APP_NAME_LEN} characters"
        )));
    }
    if name.contains(['/', '\\']) || name == "." || name == ".." || name.contains("..") {
        return Err(CliError::Validation(format!(
            "app name `{name}` must not contain path separators or traversal segments"
        )));
    }
    let Some(first) = name.bytes().next() else {
        return Err(CliError::Validation("app name cannot be empty".to_owned()));
    };
    if !first.is_ascii_alphabetic() {
        return Err(CliError::Validation(format!(
            "app name `{name}` must start with an ASCII letter (a-z, A-Z)"
        )));
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(CliError::Validation(format!(
            "app name `{name}` may contain only ASCII letters, digits, `-`, and `_`"
        )));
    }
    let ident_name = name.replace('-', "_");
    if RUST_KEYWORDS
        .iter()
        .any(|kw| *kw == name || *kw == ident_name)
    {
        return Err(CliError::Validation(format!(
            "app name `{name}` is a reserved Rust keyword"
        )));
    }
    Ok(())
}

/// Resolves the `nestjx-native` dependency using the 4-tier strategy:
/// 1. `--registry` -> crates.io version
/// 2. `--nestjx-path <dir>` -> validated local crate path
/// 3. `NESTJX_WORKSPACE_DIR` -> validated local crate path
/// 4. Ancestors of `current_exe` (up to 5 levels), then ancestors of `current_dir`
/// 5. Fallback -> crates.io version
pub fn resolve_native_dependency(
    override_mode: &NestJxSourceOverride,
    ctx: &NewContext,
) -> Result<NativeDependency, CliError> {
    match override_mode {
        NestJxSourceOverride::Registry => Ok(NativeDependency::Registry(ctx.version.clone())),
        NestJxSourceOverride::LocalPath(dir) => {
            let crate_dir = validate_local_native_crate(dir, "--nestjx-path")?;
            Ok(NativeDependency::LocalPath(crate_dir))
        }
        NestJxSourceOverride::Auto => {
            if let Some(env_dir) = &ctx.workspace_env {
                let crate_dir = validate_local_native_crate(env_dir, "NESTJX_WORKSPACE_DIR")?;
                return Ok(NativeDependency::LocalPath(crate_dir));
            }
            if let Some(exe) = &ctx.current_exe
                && let Some(crate_dir) =
                    find_native_crate_in_ancestors(exe, EXE_ANCESTOR_SEARCH_DEPTH)
            {
                return Ok(NativeDependency::LocalPath(crate_dir));
            }
            if let Some(crate_dir) = find_native_crate_in_ancestors(&ctx.current_dir, usize::MAX) {
                return Ok(NativeDependency::LocalPath(crate_dir));
            }
            Ok(NativeDependency::Registry(ctx.version.clone()))
        }
    }
}

fn validate_local_native_crate(dir: &Path, label: &str) -> Result<PathBuf, CliError> {
    let nested = dir.join("crates").join("nestjx-native");
    if nested.join("Cargo.toml").is_file() {
        return fs::canonicalize(&nested).map_err(|err| {
            CliError::io(format!("failed to canonicalize {}", nested.display()), err)
        });
    }
    let direct_manifest = dir.join("Cargo.toml");
    if direct_manifest.is_file() {
        let contents = fs::read_to_string(&direct_manifest).map_err(|err| {
            CliError::io(format!("failed to read {}", direct_manifest.display()), err)
        })?;
        if contents.contains("name = \"nestjx-native\"") {
            return fs::canonicalize(dir).map_err(|err| {
                CliError::io(format!("failed to canonicalize {}", dir.display()), err)
            });
        }
    }
    Err(CliError::Validation(format!(
        "{label} `{}` does not contain `crates/nestjx-native/Cargo.toml` or a `nestjx-native` crate",
        dir.display()
    )))
}

fn find_native_crate_in_ancestors(start: &Path, max_levels: usize) -> Option<PathBuf> {
    let base = if start.is_file() {
        start.parent()?
    } else {
        start
    };
    for ancestor in base.ancestors().take(max_levels) {
        let candidate = ancestor.join("crates").join("nestjx-native");
        if candidate.join("Cargo.toml").is_file() {
            return fs::canonicalize(&candidate).ok().or(Some(candidate));
        }
    }
    None
}

/// Normalizes a filesystem path for TOML string literals (cross-platform `/` separators).
#[must_use]
pub fn normalize_toml_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(raw.as_ref());
    stripped.replace('\\', "/").replace('"', "\\\"")
}

/// Scaffolds a standalone pure-Rust NestJX project on disk.
pub fn scaffold_project(
    args: &NewArgs,
    ctx: &NewContext,
    stdout: &mut dyn Write,
) -> Result<ScaffoldResult, CliError> {
    validate_app_name(&args.app_name)?;
    let dependency = resolve_native_dependency(&args.source_override, ctx)?;
    let project_dir = ctx.current_dir.join(&args.app_name);

    ensure_empty_target_dir(&project_dir)?;

    let src_dir = project_dir.join("src");
    let tests_dir = project_dir.join("tests");
    fs::create_dir_all(&src_dir)
        .map_err(|err| CliError::io(format!("failed to create {}", src_dir.display()), err))?;
    fs::create_dir_all(&tests_dir)
        .map_err(|err| CliError::io(format!("failed to create {}", tests_dir.display()), err))?;

    let lib_ident = args.app_name.replace('-', "_");

    write_file(
        &project_dir.join("Cargo.toml"),
        &render_cargo_toml(&args.app_name, &dependency),
    )?;
    write_file(&project_dir.join(".gitignore"), "/target\n")?;
    write_file(&src_dir.join("lib.rs"), &render_lib_rs(&args.app_name))?;
    write_file(&src_dir.join("main.rs"), &render_main_rs(&lib_ident))?;
    write_file(
        &tests_dir.join("app_smoke.rs"),
        &render_smoke_test_rs(&lib_ident, &args.app_name),
    )?;

    let _ = writeln!(
        stdout,
        "Created NestJX native app `{}` at {}",
        args.app_name,
        project_dir.display()
    );
    let _ = writeln!(stdout, "  cd {}", args.app_name);
    let _ = writeln!(stdout, "  cargo test");
    let _ = writeln!(stdout, "  nestjx dev");

    Ok(ScaffoldResult {
        project_dir,
        dependency,
    })
}

fn ensure_empty_target_dir(dir: &Path) -> Result<(), CliError> {
    if dir.exists() {
        if !dir.is_dir() {
            return Err(CliError::Validation(format!(
                "target path `{}` already exists and is not a directory",
                dir.display()
            )));
        }
        let mut entries = fs::read_dir(dir)
            .map_err(|err| CliError::io(format!("failed to inspect {}", dir.display()), err))?;
        if entries
            .next()
            .transpose()
            .map_err(|err| {
                CliError::io(format!("failed to read entries in {}", dir.display()), err)
            })?
            .is_some()
        {
            return Err(CliError::Validation(format!(
                "target directory `{}` already exists and is not empty",
                dir.display()
            )));
        }
    } else {
        fs::create_dir_all(dir)
            .map_err(|err| CliError::io(format!("failed to create {}", dir.display()), err))?;
    }
    Ok(())
}

fn write_file(path: &Path, contents: &str) -> Result<(), CliError> {
    fs::write(path, contents)
        .map_err(|err| CliError::io(format!("failed to write {}", path.display()), err))
}

fn render_cargo_toml(app_name: &str, dependency: &NativeDependency) -> String {
    let dep_value = dependency.to_toml_value();
    format!(
        r#"[workspace]

[package]
name = "{app_name}"
version = "0.1.0"
edition = "2024"

[dependencies]
nestjx-native = {dep_value}
serde = {{ version = "1", features = ["derive"] }}
serde_json = "1"
tokio = {{ version = "1", features = ["macros", "rt-multi-thread", "net", "io-util", "signal"] }}
"#
    )
}

fn render_lib_rs(app_name: &str) -> String {
    format!(
        r#"use nestjx_native::prelude::*;
use serde::{{Deserialize, Serialize}};

/// Greeting payload returned by `GET /`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, OpenApiSchema)]
pub struct GreetingResponse {{
    pub app: String,
    pub message: String,
}}

/// Health check payload returned by `GET /health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, OpenApiSchema)]
pub struct HealthResponse {{
    pub status: String,
}}

/// Injectable application service providing greeting and health data.
#[injectable]
#[derive(Debug)]
pub struct AppService;

impl AppService {{
    #[must_use]
    pub fn greeting(&self) -> GreetingResponse {{
        GreetingResponse {{
            app: "{app_name}".to_owned(),
            message: "Hello from NestJX native Rust!".to_owned(),
        }}
    }}

    #[must_use]
    pub fn health(&self) -> HealthResponse {{
        HealthResponse {{
            status: "ok".to_owned(),
        }}
    }}
}}

/// Root HTTP controller injecting `AppService`.
#[injectable]
#[derive(Debug)]
pub struct AppController {{
    service: Arc<AppService>,
}}

#[controller]
impl AppController {{
    /// Return a greeting from the injected `AppService`.
    #[get("/")]
    #[openapi(response = GreetingResponse)]
    pub fn index(&self) -> Json<GreetingResponse> {{
        Json(self.service.greeting())
    }}

    /// Return service health status.
    #[get("/health")]
    #[openapi(response = HealthResponse)]
    pub fn health(&self) -> Json<HealthResponse> {{
        Json(self.service.health())
    }}
}}

/// Root NestJX module wiring `AppService` and `AppController`.
#[module(providers = [AppService], controllers = [AppController])]
#[derive(Debug)]
pub struct AppModule;

/// Builds the configured `NestJxApp` with OpenAPI 3.1.0 documentation at `/docs`.
pub fn build_app() -> Result<NestJxApp, AppError> {{
    Ok(NestJxApp::create::<AppModule>()?.openapi(
        OpenApiConfig::new("{app_name}", env!("CARGO_PKG_VERSION"))
            .description("Pure-Rust NestJX application")
            .schema::<GreetingResponse>()
            .schema::<HealthResponse>(),
    ))
}}
"#
    )
}

fn render_main_rs(lib_ident: &str) -> String {
    format!(
        r#"use std::net::{{IpAddr, Ipv4Addr, SocketAddr}};

use {lib_ident}::build_app;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {{
    let port = std::env::var("PORT")
        .ok()
        .and_then(|raw| raw.parse::<u16>().ok())
        .unwrap_or(3000);
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);

    let running = build_app()?.listen(addr).await?;
    println!("Listening on http://{{}}", running.address());
    println!("OpenAPI docs available at http://{{}}/docs", running.address());

    shutdown_signal().await;
    running.stop().await?;
    Ok(())
}}

async fn shutdown_signal() {{
    #[cfg(unix)]
    {{
        use tokio::signal::unix::{{SignalKind, signal}};

        let ctrl_c = async {{
            let _ = tokio::signal::ctrl_c().await;
        }};
        let terminate = async {{
            if let Ok(mut sigterm) = signal(SignalKind::terminate()) {{
                let _ = sigterm.recv().await;
            }} else {{
                std::future::pending::<()>().await;
            }}
        }};

        tokio::select! {{
            () = ctrl_c => {{}}
            () = terminate => {{}}
        }}
    }}

    #[cfg(not(unix))]
    {{
        let _ = tokio::signal::ctrl_c().await;
    }}
}}
"#
    )
}

fn render_smoke_test_rs(lib_ident: &str, app_name: &str) -> String {
    format!(
        r#"use std::net::{{IpAddr, Ipv4Addr, SocketAddr}};

use {lib_ident}::{{GreetingResponse, HealthResponse, build_app}};
use tokio::{{
    io::{{AsyncReadExt, AsyncWriteExt}},
    net::TcpStream,
}};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

async fn http_get(addr: SocketAddr, path: &str) -> TestResult<(u16, Vec<u8>)> {{
    let mut stream = TcpStream::connect(addr).await?;
    let request = format!("GET {{path}} HTTP/1.1\r\nHost: {{addr}}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await?;
    stream.flush().await?;

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await?;

    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("missing HTTP header terminator")?;
    let head = std::str::from_utf8(&raw[..header_end])?;
    let status_line = head.lines().next().ok_or("missing status line")?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .ok_or("missing status code")?
        .parse()?;
    Ok((status, raw[header_end + 4..].to_vec()))
}}

#[tokio::test]
async fn serves_root_health_and_openapi_docs() -> TestResult {{
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
    let running = build_app()?.listen(addr).await?;
    let bound = running.address();

    let (status, body) = http_get(bound, "/").await?;
    assert_eq!(status, 200);
    let greeting: GreetingResponse = serde_json::from_slice(&body)?;
    assert_eq!(greeting.app, "{app_name}");
    assert_eq!(greeting.message, "Hello from NestJX native Rust!");

    let (status, body) = http_get(bound, "/health").await?;
    assert_eq!(status, 200);
    let health: HealthResponse = serde_json::from_slice(&body)?;
    assert_eq!(health.status, "ok");

    let (status, body) = http_get(bound, "/docs").await?;
    assert_eq!(status, 200);
    let html = String::from_utf8(body)?;
    assert!(html.contains("/docs/openapi.json"));

    let (status, body) = http_get(bound, "/docs/openapi.json").await?;
    assert_eq!(status, 200);
    let spec: serde_json::Value = serde_json::from_slice(&body)?;
    assert_eq!(spec["openapi"], "3.1.0");
    assert!(spec["paths"]["/"]["get"].is_object());
    assert!(spec["paths"]["/health"]["get"].is_object());

    running.stop().await?;
    Ok(())
}}
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_app_names_strictly() {
        assert!(validate_app_name("smoke-app").is_ok());
        assert!(validate_app_name("my_service_2").is_ok());
        assert!(validate_app_name("App1").is_ok());

        assert!(validate_app_name("").is_err());
        assert!(validate_app_name("1app").is_err());
        assert!(validate_app_name("-app").is_err());
        assert!(validate_app_name("../escape").is_err());
        assert!(validate_app_name("a/b").is_err());
        assert!(validate_app_name(r"a\b").is_err());
        assert!(validate_app_name("match").is_err());
        assert!(validate_app_name("async").is_err());
        assert!(validate_app_name("my app").is_err());
        assert!(validate_app_name("my.app").is_err());
    }

    #[test]
    fn normalizes_windows_and_unix_paths_for_toml() {
        assert_eq!(
            normalize_toml_path(Path::new(r"\\?\C:\Users\dev\NestJX\crates\nestjx-native")),
            "C:/Users/dev/NestJX/crates/nestjx-native"
        );
        assert_eq!(
            normalize_toml_path(Path::new("/tmp/nestjx/crates/nestjx-native")),
            "/tmp/nestjx/crates/nestjx-native"
        );
    }

    #[test]
    fn four_tier_resolution_respects_precedence() {
        let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .unwrap()
            .to_path_buf();
        let expected_native = fs::canonicalize(workspace.join("crates/nestjx-native")).unwrap();

        // Tier 1: --registry overrides local checkout.
        let ctx = NewContext {
            current_dir: workspace.clone(),
            current_exe: Some(workspace.join("target/debug/nestjx")),
            workspace_env: Some(workspace.clone()),
            version: "0.6.0".to_owned(),
        };
        assert_eq!(
            resolve_native_dependency(&NestJxSourceOverride::Registry, &ctx).unwrap(),
            NativeDependency::Registry("0.6.0".to_owned())
        );

        // Tier 2: --nestjx-path works with workspace root or direct crate path.
        assert_eq!(
            resolve_native_dependency(&NestJxSourceOverride::LocalPath(workspace.clone()), &ctx)
                .unwrap(),
            NativeDependency::LocalPath(expected_native.clone())
        );
        assert_eq!(
            resolve_native_dependency(
                &NestJxSourceOverride::LocalPath(workspace.join("crates/nestjx-native")),
                &ctx
            )
            .unwrap(),
            NativeDependency::LocalPath(expected_native.clone())
        );

        // Tier 3: NESTJX_WORKSPACE_DIR when exe and cwd are outside repo.
        let outside_ctx = NewContext {
            current_dir: PathBuf::from("/tmp"),
            current_exe: Some(PathBuf::from("/usr/local/bin/nestjx")),
            workspace_env: Some(workspace.clone()),
            version: "0.6.0".to_owned(),
        };
        assert_eq!(
            resolve_native_dependency(&NestJxSourceOverride::Auto, &outside_ctx).unwrap(),
            NativeDependency::LocalPath(expected_native.clone())
        );

        // Tier 4: exe ancestor walk from /tmp resolves repo's target/release/nestjx.
        let exe_ctx = NewContext {
            current_dir: PathBuf::from("/tmp"),
            current_exe: Some(workspace.join("target/release/nestjx")),
            workspace_env: None,
            version: "0.6.0".to_owned(),
        };
        assert_eq!(
            resolve_native_dependency(&NestJxSourceOverride::Auto, &exe_ctx).unwrap(),
            NativeDependency::LocalPath(expected_native)
        );

        // Tier 5: fallback to registry version when no local checkout exists.
        let isolated_ctx = NewContext {
            current_dir: PathBuf::from("/tmp"),
            current_exe: Some(PathBuf::from("/usr/local/bin/nestjx")),
            workspace_env: None,
            version: "0.6.0".to_owned(),
        };
        assert_eq!(
            resolve_native_dependency(&NestJxSourceOverride::Auto, &isolated_ctx).unwrap(),
            NativeDependency::Registry("0.6.0".to_owned())
        );
    }
}
