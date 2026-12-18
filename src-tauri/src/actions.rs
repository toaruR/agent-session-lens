//! Explicit actions on a project resolved by the aggregator. No shell command strings.
use crate::open::{self, Target};
use lens_core::process::spawn_with;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    VsCode,
    Cursor,
    Folder,
    Docker,
    Browser,
    Fork,
}

pub fn run(t: Target, action: Action) -> Result<String, String> {
    let path = Path::new(&t.path);
    if !path.is_absolute() || !path.is_dir() {
        return Err("プロジェクトのフォルダが見つかりません".into());
    }
    match action {
        Action::Folder => open::reveal_project(&t)?,
        Action::VsCode | Action::Cursor => open::editor(&t, matches!(action, Action::Cursor))?,
        _ if t.distro.is_some() => {
            return Err("Docker と Git は Windows のローカルプロジェクトで利用できます".into())
        }
        Action::Docker => return toggle(path),
        Action::Browser | Action::Fork => {
            if !path.join(".git").exists() {
                return Err("対象のルートに Git リポジトリがありません".into());
            }
            let root = git(path, &["rev-parse", "--show-toplevel"])?;
            if !same_path(&root, path) {
                return Err("Git のルートが対象プロジェクトと一致しません".into());
            }
            if matches!(action, Action::Fork) {
                open::fork(path)?;
            } else {
                open::browser(&push_url(path)?)?;
            }
        }
    }
    Ok(String::new())
}

// Keep stderr (potential credentials or interpolated environment values) out of UI errors.
fn output(dir: &Path, tool: &str, args: &[&str]) -> Result<std::process::Output, String> {
    let child = spawn_with(tool, args, |cmd| {
        cmd.current_dir(dir);
        for key in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_COMMON_DIR",
            "COMPOSE_FILE",
            "COMPOSE_PROJECT_NAME",
        ] {
            cmd.env_remove(key);
        }
    })
    .map_err(|_| format!("{tool} を起動できません"))?;
    child
        .child
        .wait_with_output()
        .map_err(|_| format!("{tool} の結果を取得できません"))
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = output(dir, "git", args)?;
    if !out.status.success() {
        return Err("Git リポジトリまたはリモートの設定を確認してください".into());
    }
    String::from_utf8(out.stdout)
        .map(|s| s.trim_end_matches(['\r', '\n']).to_owned())
        .map_err(|_| "Git の出力を読み取れません".into())
}

fn config(dir: &Path, key: &str) -> Result<Option<String>, String> {
    let out = output(dir, "git", &["config", "--get-all", key])?;
    if out.status.code() == Some(1) {
        return Ok(None);
    }
    let value = String::from_utf8(out.stdout).unwrap_or_default();
    if !out.status.success() || value.lines().count() != 1 {
        return Err("Git の送信先を特定できません".into());
    }
    Ok(value.lines().next().map(str::to_owned))
}

fn push_url(dir: &Path) -> Result<String, String> {
    let err = "Git の push 先を一つに特定できません";
    let branch = git(dir, &["branch", "--show-current"])?;
    let remotes = git(dir, &["remote"])?;
    let mut keys = vec!["remote.pushDefault".to_string()];
    if !branch.is_empty() {
        keys.insert(0, format!("branch.{branch}.pushRemote"));
        keys.push(format!("branch.{branch}.remote"));
    }
    let mut selected = None;
    for key in keys {
        if let Some(value) = config(dir, &key)? {
            selected = Some(value);
            break;
        }
    }
    let remote = selected.as_deref().unwrap_or_else(|| {
        if remotes.lines().count() == 1 {
            &remotes
        } else {
            "origin"
        }
    });
    if remote.starts_with('-') || !remotes.lines().any(|r| r == remote) {
        return Err(err.into());
    }
    let urls = git(dir, &["remote", "get-url", "--push", "--all", remote])?;
    if urls.lines().count() != 1 {
        return Err(err.into());
    }
    web_url(&urls).ok_or_else(|| "この push 先はブラウザで開けません".into())
}

fn web_url(raw: &str) -> Option<String> {
    if raw.contains(['\\', '?', '#']) || raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let raw = raw.trim_end_matches('/');
    let raw = raw.strip_suffix(".git").unwrap_or(raw);
    let mut url = if raw.starts_with("ssh://") || raw.starts_with("git://") {
        let ssh = tauri::Url::parse(raw).ok()?;
        if ssh.password().is_some() || ssh.port().is_some() {
            return None;
        }
        tauri::Url::parse(&format!("https://{}{}", ssh.host_str()?, ssh.path())).ok()?
    } else if !raw.contains("://") {
        let (user_host, path) = raw.split_once(':')?;
        let (_, host) = user_host.split_once('@')?;
        if host.is_empty() || host.contains(['/', '@', ':']) {
            return None;
        }
        tauri::Url::parse(&format!("https://{host}/{path}")).ok()?
    } else {
        tauri::Url::parse(raw).ok()?
    };
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() || url.path() == "/" {
        return None;
    }
    url.set_password(None).ok()?;
    url.set_username("").ok()?;
    Some(url.into())
}

fn compose_file(root: &Path) -> Result<PathBuf, String> {
    let err = "docker-compose.yml の場所を確認できません";
    let check = |dir: &Path| {
        let path = dir.join("docker-compose.yml");
        match path.symlink_metadata() {
            Ok(m) if m.is_file() && !is_link(&m) => Ok(Some(path)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            _ => Err(err),
        }
    };
    if let Some(file) = check(root)? {
        return Ok(file);
    }
    let mut found = None;
    for entry in root.read_dir().map_err(|_| err)? {
        let dir = entry.map_err(|_| err)?.path();
        let meta = dir.symlink_metadata().map_err(|_| err)?;
        if !meta.is_dir() || is_link(&meta) {
            continue;
        }
        if let Some(file) = check(&dir)? {
            if found.replace(file).is_some() {
                return Err("直下に docker-compose.yml が複数あるため操作しません".into());
            }
        }
    }
    found.ok_or_else(|| "docker-compose.yml が見つかりません".into())
}

#[cfg(windows)]
fn is_link(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
fn is_link(m: &std::fs::Metadata) -> bool {
    m.is_symlink()
}

fn same_path(raw: &str, expected: &Path) -> bool {
    let path = Path::new(raw);
    path.is_absolute()
        && path
            .canonicalize()
            .is_ok_and(|p| Some(p) == expected.canonicalize().ok())
}

fn stack_running(rows: &str, config: &serde_json::Value, file: &Path) -> Result<bool, String> {
    let err = "Compose の対象を特定できないため操作しません";
    let dir = file.parent().ok_or(err)?;
    let mut running = false;
    for row in rows.lines() {
        let (labels, status) = row.rsplit_once(' ').ok_or(err)?;
        let labels: serde_json::Value = serde_json::from_str(labels).map_err(|_| err)?;
        let label = |key: &str| labels[key].as_str().ok_or(err);
        if label("com.docker.compose.project")? != config["name"]
            || !same_path(label("com.docker.compose.project.config_files")?, file)
            || !same_path(label("com.docker.compose.project.working_dir")?, dir)
        {
            return Err("同名の別の Compose プロジェクトがあるため操作しません".into());
        }
        let service = label("com.docker.compose.service")?;
        if config["services"].get(service).is_none()
            || !label("com.docker.compose.oneoff")?.eq_ignore_ascii_case("false")
        {
            return Err(err.into());
        }
        match status {
            "running" => running = true,
            "exited" | "created" => {}
            _ => return Err(err.into()),
        }
    }
    Ok(running)
}

fn toggle(root: &Path) -> Result<String, String> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.try_lock().map_err(|_| "Docker を操作中です")?;
    let file = compose_file(root)?;
    let dir = file.parent().ok_or("Compose の場所を特定できません")?;
    let docker = |args: &[&str]| {
        let out = output(dir, "docker", args)?;
        if !out.status.success() {
            return Err("Docker Desktop と Compose の設定を確認してください".to_string());
        }
        String::from_utf8(out.stdout).map_err(|_| "Docker の結果を読み取れません".to_string())
    };
    let compose =
        |args: &[&str]| docker(&[&["compose", "-f", "docker-compose.yml"][..], args].concat());
    let err = "Compose の対象を特定できないため操作しません";
    let config: serde_json::Value =
        serde_json::from_str(&compose(&["config", "--format", "json"])?).map_err(|_| err)?;
    let name = config["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(err)?;
    // Compose filters by project name, which can collide across different checkouts.
    let ids = docker(&[
        "ps",
        "-aq",
        "--filter",
        &format!("label=com.docker.compose.project={name}"),
    ])?;
    let mut running = false;
    if !ids.trim().is_empty() {
        let mut args = vec![
            "inspect",
            "--type",
            "container",
            "--format",
            r#"{{json .Config.Labels}} {{.State.Status}}"#,
        ];
        args.extend(ids.lines());
        let rows = docker(&args)?;
        if rows.lines().count() != ids.lines().count() {
            return Err(err.into());
        }
        running = stack_running(&rows, &config, &file)?;
    }
    if running {
        compose(&["-p", name, "stop"])?;
        Ok(format!("{name} を停止しました"))
    } else {
        compose(&["-p", name, "up", "-d", "--no-recreate"])?;
        Ok(format!("{name} を起動しました"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn push_urls_strip_credentials_and_reject_other_protocols() {
        for input in [
            "git@host:team/repo.git",
            "ssh://git@host/team/repo.git",
            "https://user:secret@host/team/repo.git/",
        ] {
            assert_eq!(web_url(input).as_deref(), Some("https://host/team/repo"));
        }
        for input in [
            "file:///tmp/repo",
            "javascript:alert(1)",
            "https://host/a?token=1",
            r"C:\repo",
            "ssh://git@host:2222/path",
        ] {
            assert!(web_url(input).is_none());
        }
    }

    #[test]
    fn compose_rejects_collisions_one_offs_and_unknown_states() {
        let dir = std::env::current_dir().unwrap();
        let file = dir.join("Cargo.toml");
        let config = serde_json::json!({"name":"demo","services":{"web":{}}});
        let mut labels = serde_json::json!({
            "com.docker.compose.project":"demo", "com.docker.compose.project.working_dir":dir,
            "com.docker.compose.project.config_files":file, "com.docker.compose.service":"web",
            "com.docker.compose.oneoff":"False"
        });
        let check = |row: &str| stack_running(row, &config, &file);
        assert!(check(&format!("{labels} exited\n{labels} running")).unwrap());
        assert!(!check(&format!("{labels} exited")).unwrap());
        assert!(check(&format!("{labels} restarting")).is_err());
        for (key, value) in [
            ("project.config_files", "other"),
            ("service", "old"),
            ("oneoff", "True"),
        ] {
            let k = format!("com.docker.compose.{key}");
            let old = labels[&k].take();
            labels[&k] = value.into();
            assert!(check(&format!("{labels} running")).is_err());
            labels[&k] = old;
        }
    }

    #[test]
    fn discovery_is_shallow_unique_and_prefers_root() {
        let root = std::env::temp_dir().join(format!("lens-menu-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("one/deep")).unwrap();
        fs::write(root.join("one/deep/docker-compose.yml"), "").unwrap();
        assert!(compose_file(&root).is_err());
        let one = root.join("one/docker-compose.yml");
        fs::write(&one, "").unwrap();
        assert_eq!(compose_file(&root).unwrap(), one);
        fs::create_dir(root.join("two")).unwrap();
        fs::write(root.join("two/docker-compose.yml"), "").unwrap();
        assert!(compose_file(&root).is_err());
        let primary = root.join("docker-compose.yml");
        fs::write(&primary, "").unwrap();
        assert_eq!(compose_file(&root).unwrap(), primary);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn branch_push_remote_and_multiple_destinations() {
        let root = std::env::temp_dir().join(format!("lens-git-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        git(&root, &["init", "-b", "main"]).unwrap();
        git(&root, &["remote", "add", "origin", "https://host/o.git"]).unwrap();
        git(&root, &["remote", "add", "other", "https://host/fetch.git"]).unwrap();
        git(
            &root,
            &["config", "remote.other.pushurl", "git@host:team/send.git"],
        )
        .unwrap();
        git(&root, &["config", "branch.main.pushRemote", "other"]).unwrap();
        assert_eq!(push_url(&root).unwrap(), "https://host/team/send");
        git(
            &root,
            &[
                "config",
                "--add",
                "remote.other.pushurl",
                "https://host/second",
            ],
        )
        .unwrap();
        assert!(push_url(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
